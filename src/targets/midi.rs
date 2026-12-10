//! Score IR → Standard MIDI File, format 1 (`docs/targets.md` §4).
//!
//! - Track 0 (conductor): tempo, time-signature and key-signature metas.
//! - One track per [`Group`](super::perform::Group): track name, program
//!   changes, notes, CC 64 (pedal), CC 11 (expression = `dyn` level).
//! - Channels: melodic groups get 0–15 skipping 9 (0-based), in group
//!   order; drum groups all play on 9.
//! - `tick = round(at · 4 · ticks_per_quarter)`. With the default 480 this is
//!   exact for every denominator dividing 1920.

use super::TargetError;
use super::instruments::gm_program;
use super::perform::{PerfKind, Performance, perform};
use crate::scoreir::print::fmt_time;
use crate::scoreir::{Line, Mode, Score, Time};

/// Drum channel, 0-based (channel 10 in MIDI's 1-based numbering).
pub const DRUM_CHANNEL: u8 = 9;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct MidiOptions {
    pub ticks_per_quarter: u16,
}

impl Default for MidiOptions {
    fn default() -> MidiOptions {
        MidiOptions { ticks_per_quarter: 480 }
    }
}

const CC_EXPRESSION: u8 = 11;
const CC_SUSTAIN: u8 = 64;
const NOTE_OFF_VELOCITY: u8 = 64;
/// Largest delta time a variable-length quantity can hold.
const MAX_DELTA: u64 = 0x0FFF_FFFF;

/// The whole score as SMF bytes.
pub fn write(score: &Score, opts: &MidiOptions) -> Result<Vec<u8>, TargetError> {
    let perf = perform(score)?;
    let tpq = opts.ticks_per_quarter;
    if tpq == 0 || tpq > 0x7FFF {
        return Err(TargetError::MidiLimit(format!("ticks per quarter {tpq} not in 1..=32767")));
    }

    let channels = channels(&perf)?;

    let mut tracks = vec![conductor(score, tpq)?];
    for (g, group) in perf.groups.iter().enumerate() {
        let ch = channels[g];
        let mut t = Track::new(tpq);
        t.meta(Time::default(), 0x03, group.name.as_bytes())?;
        for e in perf.events.iter().filter(|e| e.group == g) {
            match e.kind {
                PerfKind::Instrument => {
                    if let Some(program) = gm_program(group.instruments.at_ref(e.at))? {
                        t.event(e.at, &[0xC0 | ch, program])?;
                    }
                }
                PerfKind::NoteOff { key } => t.event(e.at, &[0x80 | ch, key, NOTE_OFF_VELOCITY])?,
                PerfKind::Pedal { down } => {
                    t.event(e.at, &[0xB0 | ch, CC_SUSTAIN, if down { 127 } else { 0 }])?;
                }
                PerfKind::Level { level } => t.event(e.at, &[0xB0 | ch, CC_EXPRESSION, level])?,
                PerfKind::NoteOn { key, vel } => t.event(e.at, &[0x90 | ch, key, vel])?,
            }
        }
        tracks.push(t);
    }

    let mut out = Vec::new();
    out.extend_from_slice(b"MThd");
    out.extend_from_slice(&6u32.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    let n = u16::try_from(tracks.len())
        .map_err(|_| TargetError::MidiLimit(format!("{} tracks", tracks.len())))?;
    out.extend_from_slice(&n.to_be_bytes());
    out.extend_from_slice(&tpq.to_be_bytes());
    for t in tracks {
        let body = t.finish();
        out.extend_from_slice(b"MTrk");
        out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        out.extend_from_slice(&body);
    }
    Ok(out)
}

/// MIDI channel (0-based) of each group: melodic groups get 0–15 skipping
/// [`DRUM_CHANNEL`], in group order; drum groups all get [`DRUM_CHANNEL`].
/// Shared with the audio renderer, which drives one 16-channel synth.
pub fn channels(perf: &Performance) -> Result<Vec<u8>, TargetError> {
    let melodic = perf.groups.iter().filter(|g| !g.drums).count();
    if melodic > 15 {
        return Err(TargetError::TooManyChannels(melodic));
    }
    let mut free = (0u8..16).filter(|&c| c != DRUM_CHANNEL);
    Ok(perf
        .groups
        .iter()
        .map(|g| if g.drums { DRUM_CHANNEL } else { free.next().expect("checked above") })
        .collect())
}

/// Track 0: tempo, meter and key lines in score order.
fn conductor(score: &Score, tpq: u16) -> Result<Track, TargetError> {
    let mut t = Track::new(tpq);
    for line in &score.lines {
        match *line {
            Line::Tempo { at, unit, bpm } => {
                // µs per quarter = 60e6 / (4 · unit · bpm), rounded.
                let num = 60_000_000u128 * u128::from(*unit.denom());
                let den = 4 * u128::from(*unit.numer()) * u128::from(bpm);
                let us = (2 * num + den) / (2 * den);
                if !(1..=0xFF_FFFF).contains(&us) {
                    return Err(TargetError::MidiLimit(format!(
                        "tempo {}/{} = {bpm} at @{} is {us} µs per quarter (max 16777215)",
                        unit.numer(),
                        unit.denom(),
                        fmt_time(at)
                    )));
                }
                t.meta(at, 0x51, &(us as u32).to_be_bytes()[1..])?;
            }
            Line::Meter { at, num, den } => {
                let nn = u8::try_from(num).map_err(|_| {
                    TargetError::MidiLimit(format!("meter {num}/{den} at @{}: numerator above 255", fmt_time(at)))
                })?;
                // dd = log2(den), exact: den is a power of two (parser).
                t.meta(at, 0x58, &[nn, den.trailing_zeros() as u8, 24, 8])?;
            }
            Line::Key { at, key } => {
                // A key with more than 7 sharps or flats has no MIDI form.
                if let Some(sf) = key.fifths() {
                    let mi = u8::from(key.mode == Mode::Minor);
                    t.meta(at, 0x59, &[sf as u8, mi])?;
                }
            }
            _ => {}
        }
    }
    Ok(t)
}

/// One `MTrk` body under construction. Events must come in time order.
struct Track {
    tpq: u16,
    bytes: Vec<u8>,
    last_tick: u64,
}

impl Track {
    fn new(tpq: u16) -> Track {
        Track { tpq, bytes: Vec::new(), last_tick: 0 }
    }

    /// `round(at · 4 · tpq)`.
    fn tick(&self, at: Time) -> Result<u64, TargetError> {
        let num = u128::from(*at.numer()) * 4 * u128::from(self.tpq);
        let den = u128::from(*at.denom());
        u64::try_from((2 * num + den) / (2 * den))
            .map_err(|_| TargetError::MidiLimit(format!("time @{} is too late", fmt_time(at))))
    }

    fn delta(&mut self, at: Time) -> Result<(), TargetError> {
        let tick = self.tick(at)?;
        let delta = tick - self.last_tick;
        if delta > MAX_DELTA {
            return Err(TargetError::MidiLimit(format!(
                "gap of {delta} ticks before @{} (max {MAX_DELTA})",
                fmt_time(at)
            )));
        }
        self.last_tick = tick;
        write_vlq(&mut self.bytes, delta as u32);
        Ok(())
    }

    fn event(&mut self, at: Time, data: &[u8]) -> Result<(), TargetError> {
        self.delta(at)?;
        self.bytes.extend_from_slice(data);
        Ok(())
    }

    fn meta(&mut self, at: Time, kind: u8, data: &[u8]) -> Result<(), TargetError> {
        let len = u32::try_from(data.len())
            .ok()
            .filter(|&n| n as u64 <= MAX_DELTA)
            .ok_or_else(|| TargetError::MidiLimit("meta event too long".into()))?;
        self.delta(at)?;
        self.bytes.extend_from_slice(&[0xFF, kind]);
        write_vlq(&mut self.bytes, len);
        self.bytes.extend_from_slice(data);
        Ok(())
    }

    /// Body with end-of-track at the last event's tick.
    fn finish(mut self) -> Vec<u8> {
        self.bytes.extend_from_slice(&[0x00, 0xFF, 0x2F, 0x00]);
        self.bytes
    }
}

/// Variable-length quantity: 7 bits per byte, high bit set on all but the
/// last. `n` must be at most `0x0FFF_FFFF`.
fn write_vlq(out: &mut Vec<u8>, n: u32) {
    debug_assert!(u64::from(n) <= MAX_DELTA);
    let mut groups = [0u8; 4];
    let mut len = 0;
    let mut v = n;
    loop {
        groups[len] = (v & 0x7F) as u8;
        len += 1;
        v >>= 7;
        if v == 0 {
            break;
        }
    }
    for i in (0..len).rev() {
        out.push(groups[i] | if i > 0 { 0x80 } else { 0 });
    }
}

#[cfg(test)]
mod tests {
    use super::write_vlq;

    #[test]
    fn vlq() {
        for (n, bytes) in [
            (0, &[0x00][..]),
            (0x7F, &[0x7F]),
            (0x80, &[0x81, 0x00]),
            (480, &[0x83, 0x60]),
            (0x3FFF, &[0xFF, 0x7F]),
            (0x0FFF_FFFF, &[0xFF, 0xFF, 0xFF, 0x7F]),
        ] {
            let mut out = Vec::new();
            write_vlq(&mut out, n);
            assert_eq!(out, bytes, "{n:#x}");
        }
    }
}
