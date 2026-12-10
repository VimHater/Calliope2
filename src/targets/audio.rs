//! Score IR → audio (`docs/targets.md` §6): render through a SoundFont,
//! write WAV, or play through the default output device.
//!
//! - **Synth:** one [`rustysynth`] synthesizer for the whole score, driven by
//!   the [`perform`] event list on the MIDI channels of [`midi::channels`]
//!   (drums on channel 9, bank 128). Pedal is CC 64, `dyn` is CC 11.
//! - **Timing:** each event is applied at `round(seconds · rate)`. The synth
//!   renders in blocks of [`BLOCK`] frames, so an event sounds up to one block
//!   late (0.7 ms at 48 kHz).
//! - **Tail:** after the score ends, rendering goes on until the output is
//!   silent (below −80 dB for 0.1 s) or [`MAX_TAIL_SECONDS`] have passed.
//! - **Level:** a fixed master gain ([`MASTER_VOLUME`]), so a `pp` piece
//!   stays quieter than an `ff` one. If the mix still peaks above full
//!   scale, the whole render is scaled down to just under it (with a
//!   warning) instead of clipping.
//! - **Playback:** `native/play.c`, a small shim over miniaudio. The whole
//!   piece is rendered first, then played.

use super::TargetError;
use super::instruments::gm_program;
use super::midi;
use super::perform::{PerfKind, Seconds, TempoMap, perform};
use crate::scoreir::{Instrument, Score};
use rustysynth::{SoundFont, Synthesizer, SynthesizerSettings};
use std::sync::Arc;

/// The built-in General MIDI SoundFont: GeneralUser GS v2.0.3
/// (`third_party/soundfonts/`, see its license file there). `build.rs`
/// sets `CALLIOPE_DEFAULT_SF2` to its absolute path.
pub static GENERAL_USER_GS: &[u8] = include_bytes!(env!("CALLIOPE_DEFAULT_SF2"));

/// Synth block length in frames: the timing resolution of events.
pub const BLOCK: usize = 32;
/// Voices sounding at once before the synth steals the oldest.
const POLYPHONY: usize = 256;
/// Longest release / reverb tail after the last note.
pub const MAX_TAIL_SECONDS: u32 = 10;
/// The tail ends after this long below [`SILENCE`].
const QUIET_SECONDS_DIV: u32 = 10; // 1/10 s
/// −80 dBFS.
const SILENCE: f32 = 1e-4;
/// rustysynth's master volume (its default is 0.5). With GeneralUser GS a
/// single `vel=80` piano note peaks around −14 dBFS.
pub const MASTER_VOLUME: f32 = 2.0;
/// Peak level after scaling down a render that clipped.
const HEADROOM: f32 = 0.98;

const CC_EXPRESSION: i32 = 11;
const CC_SUSTAIN: i32 = 64;

/// Stereo samples, `[left, right]`, nominally in `-1.0..=1.0`.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Pcm {
    pub sample_rate: u32,
    pub frames: Vec<[f32; 2]>,
}

impl Pcm {
    /// Frame index of a time in seconds, rounded to the nearest frame.
    pub fn frame(&self, s: Seconds) -> usize {
        frame_at(s, self.sample_rate)
    }
}

/// A render and what it could not do exactly.
#[derive(Clone, PartialEq, Debug)]
pub struct Rendered {
    pub pcm: Pcm,
    /// E.g. an `sfz` instrument played as a piano. One line each.
    pub warnings: Vec<String>,
}

/// Parse a SoundFont 2 file (the built-in one is [`GENERAL_USER_GS`]).
pub fn load_soundfont(bytes: &[u8]) -> Result<Arc<SoundFont>, TargetError> {
    let mut reader = bytes;
    SoundFont::new(&mut reader)
        .map(Arc::new)
        .map_err(|e| TargetError::Audio(format!("cannot read the SoundFont: {e}")))
}

/// Render the whole score, plus its release tail, at `sample_rate` Hz.
pub fn render(score: &Score, font: &Arc<SoundFont>, sample_rate: u32) -> Result<Rendered, TargetError> {
    let perf = perform(score)?;
    let channels = midi::channels(&perf)?;
    let tempo = TempoMap::new(score);

    let mut settings = SynthesizerSettings::new(
        i32::try_from(sample_rate).map_err(|_| TargetError::Audio(format!("sample rate {sample_rate} Hz")))?,
    );
    settings.block_size = BLOCK;
    settings.maximum_polyphony = POLYPHONY;
    let mut synth = Synthesizer::new(font, &settings)
        .map_err(|e| TargetError::Audio(format!("sample rate {sample_rate} Hz: {e}")))?;
    synth.set_master_volume(MASTER_VOLUME);

    let mut r = Renderer { synth, pcm: Pcm { sample_rate, frames: Vec::new() } };
    let mut warnings = Vec::new();

    for e in &perf.events {
        r.render_to(frame_at(tempo.seconds(e.at), sample_rate));
        let ch = i32::from(channels[e.group]);
        let group = &perf.groups[e.group];
        match e.kind {
            PerfKind::Instrument => {
                let instrument = group.instruments.at_ref(e.at);
                let program = match gm_program(instrument)? {
                    Some(p) => Some(p),
                    None if *instrument == Instrument::Drums => None, // channel 9 is the kit
                    None => {
                        warnings.push(format!(
                            "part {} ({}): `{instrument}` is not supported by the SoundFont renderer; playing Piano",
                            group.part, group.name,
                        ));
                        Some(0)
                    }
                };
                if let Some(p) = program {
                    r.synth.process_midi_message(ch, 0xC0, i32::from(p), 0);
                }
            }
            PerfKind::NoteOff { key } => r.synth.note_off(ch, i32::from(key)),
            PerfKind::Pedal { down } => {
                r.synth.process_midi_message(ch, 0xB0, CC_SUSTAIN, if down { 127 } else { 0 });
            }
            PerfKind::Level { level } => r.synth.process_midi_message(ch, 0xB0, CC_EXPRESSION, i32::from(level)),
            PerfKind::NoteOn { key, vel } => r.synth.note_on(ch, i32::from(key), i32::from(vel)),
        }
    }
    warnings.dedup();

    // Up to the end of the score, then the tail.
    r.render_to(frame_at(tempo.seconds(score.end()), sample_rate));
    r.tail();

    let peak = r.pcm.frames.iter().flatten().fold(0f32, |m, x| m.max(x.abs()));
    if peak > 1.0 {
        let gain = HEADROOM / peak;
        for x in r.pcm.frames.iter_mut().flatten() {
            *x *= gain;
        }
        warnings.push(format!("the mix peaked at {peak:.2} × full scale; scaled down by {gain:.2}"));
    }
    Ok(Rendered { pcm: r.pcm, warnings })
}

struct Renderer {
    synth: Synthesizer,
    pcm: Pcm,
}

impl Renderer {
    /// Render until `frame` frames exist (no-op if already there).
    fn render_to(&mut self, frame: usize) {
        let n = frame.saturating_sub(self.pcm.frames.len());
        if n > 0 {
            self.render(n);
        }
    }

    /// Render `n` more frames; returns their peak.
    fn render(&mut self, n: usize) -> f32 {
        let (mut left, mut right) = (vec![0f32; n], vec![0f32; n]);
        self.synth.render(&mut left, &mut right);
        let mut peak = 0f32;
        self.pcm.frames.extend(left.iter().zip(&right).map(|(&l, &r)| {
            peak = peak.max(l.abs()).max(r.abs());
            [l, r]
        }));
        peak
    }

    /// Release tail: until a quiet stretch, at most [`MAX_TAIL_SECONDS`].
    fn tail(&mut self) {
        let chunk = (self.pcm.sample_rate / QUIET_SECONDS_DIV) as usize;
        let chunks = MAX_TAIL_SECONDS * QUIET_SECONDS_DIV;
        for _ in 0..chunks {
            if self.render(chunk) < SILENCE {
                break;
            }
        }
    }
}

/// `round(s · rate)`.
fn frame_at(s: Seconds, rate: u32) -> usize {
    let n = u128::from(*s.numer()) * u128::from(rate);
    let d = u128::from(*s.denom());
    usize::try_from((2 * n + d) / (2 * d)).unwrap_or(usize::MAX)
}

/// 16-bit PCM stereo WAV.
pub fn wav(pcm: &Pcm) -> Result<Vec<u8>, TargetError> {
    let data_len = pcm
        .frames
        .len()
        .checked_mul(4)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| n.checked_add(36).is_some())
        .ok_or_else(|| TargetError::Audio("too long for a WAV file (4 GiB)".into()))?;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&2u16.to_le_bytes()); // channels
    out.extend_from_slice(&pcm.sample_rate.to_le_bytes());
    out.extend_from_slice(&(pcm.sample_rate * 4).to_le_bytes()); // bytes per second
    out.extend_from_slice(&4u16.to_le_bytes()); // bytes per frame
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for x in pcm.frames.iter().flatten() {
        let s = (x.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&s.to_le_bytes());
    }
    Ok(out)
}

unsafe extern "C" {
    fn calliope_play(frames: *const f32, n_frames: u64, rate: u32, null_backend: std::ffi::c_int) -> std::ffi::c_int;
    fn calliope_play_error(result: std::ffi::c_int) -> *const std::ffi::c_char;
}

/// Which device [`play`] uses.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Device {
    /// The system's default output.
    Default,
    /// miniaudio's null device: takes real time, makes no sound (tests).
    Null,
}

/// Play `pcm` from frame `from` to the end; returns when done.
pub fn play(pcm: &Pcm, from: usize, device: Device) -> Result<(), TargetError> {
    let frames = &pcm.frames[from.min(pcm.frames.len())..];
    // `[f32; 2]` has no padding: the slice is interleaved stereo.
    let ptr = frames.as_ptr().cast::<f32>();
    let null = std::ffi::c_int::from(device == Device::Null);
    // SAFETY: `ptr` points to `frames.len()` stereo frames that outlive the
    // call, which blocks until playback has finished and the device is closed.
    let r = unsafe { calliope_play(ptr, frames.len() as u64, pcm.sample_rate, null) };
    if r == 0 {
        return Ok(());
    }
    // SAFETY: miniaudio returns a static NUL-terminated string for any code.
    let msg = unsafe { std::ffi::CStr::from_ptr(calliope_play_error(r)) };
    Err(TargetError::Audio(format!("audio device: {}", msg.to_string_lossy())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round() {
        assert_eq!(frame_at(Seconds::new(1, 2), 48000), 24000);
        assert_eq!(frame_at(Seconds::new(1, 3), 44100), 14700);
        assert_eq!(frame_at(Seconds::new(1, 96001), 48000), 0);
        assert_eq!(frame_at(Seconds::new(1, 95999), 48000), 1);
    }

    #[test]
    fn wav_header() {
        let pcm = Pcm { sample_rate: 44100, frames: vec![[0.5, -1.5], [0.0, 1.0]] };
        let b = wav(&pcm).unwrap();
        assert_eq!(b.len(), 44 + 8);
        assert_eq!(&b[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(b[4..8].try_into().unwrap()), 44);
        assert_eq!(&b[8..16], b"WAVEfmt ");
        assert_eq!(u32::from_le_bytes(b[24..28].try_into().unwrap()), 44100);
        assert_eq!(u32::from_le_bytes(b[28..32].try_into().unwrap()), 176400);
        assert_eq!(&b[36..40], b"data");
        assert_eq!(u32::from_le_bytes(b[40..44].try_into().unwrap()), 8);
        let s: Vec<i16> = b[44..].chunks(2).map(|c| i16::from_le_bytes([c[0], c[1]])).collect();
        assert_eq!(s, [16384, -32767, 0, 32767]); // -1.5 clamped
    }
}
