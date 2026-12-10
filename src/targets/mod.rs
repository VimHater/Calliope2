//! Back ends: Score IR → MIDI, LilyPond, audio. Plan: `docs/targets.md`.
//!
//! Every target reads a well-formed [`Score`](crate::scoreir::Score). The
//! interpretation of a score (seconds, pedal spans, bars, rests) lives here,
//! not in the IR: [`perform`] for the sounding targets, [`notation`] for the
//! printed and drawn ones.

pub mod audio;
pub mod instruments;
pub mod lilypond;
pub mod midi;
pub mod notation;
pub mod perform;

use crate::scoreir::{Part, Pitch, Time, Violation, Voice};
use crate::scoreir::print::fmt_time;
use std::fmt;

/// Why a target could not produce its output (`docs/targets.md` §9).
#[derive(Debug, PartialEq, Eq)]
pub enum TargetError {
    /// The score breaks the `scoreir.md` §4 invariants.
    Invalid(Vec<Violation>),
    /// `instr v Name` with a name not in [`instruments::TABLE`].
    UnknownInstrument(String),
    /// `pitch.midi()` outside `0..=127`.
    PitchOutOfRange { at: Time, voice: Voice, pitch: Pitch },
    /// A part is `drums` at one time and a pitched instrument at another.
    MixedDrums { part: Part },
    /// More melodic groups than the 15 non-drum MIDI channels.
    TooManyChannels(usize),
    /// A value the Standard MIDI File format cannot hold.
    MidiLimit(String),
    /// A rhythm or drum key with no LilyPond notation.
    Unnotatable { at: Time, voice: Voice, reason: String },
    /// The `lilypond` program is not on `PATH` (nor in `CALLIOPE_LILYPOND`).
    LilypondNotFound,
    /// `lilypond` failed.
    Lilypond { status: Option<i32>, stderr: String },
    /// Rendering or playing audio (bad SoundFont, sample rate, device).
    Audio(String),
    /// Reading or writing a file.
    Io(String),
}

impl fmt::Display for TargetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TargetError::Invalid(v) => {
                write!(f, "score is not well-formed ({} violations)", v.len())?;
                for x in v {
                    write!(f, "\n  {x}")?;
                }
                Ok(())
            }
            TargetError::UnknownInstrument(name) => write!(f, "unknown instrument `{name}`"),
            TargetError::PitchOutOfRange { at, voice, pitch } => write!(
                f,
                "{pitch} in voice {voice} at @{} is outside the MIDI range C-1..G9",
                fmt_time(*at)
            ),
            TargetError::MixedDrums { part } => {
                write!(f, "part {part} switches between drums and a pitched instrument")
            }
            TargetError::TooManyChannels(n) => {
                write!(f, "{n} instrument groups need a MIDI channel, at most 15 are available")
            }
            TargetError::MidiLimit(msg) => write!(f, "cannot be written as MIDI: {msg}"),
            TargetError::Unnotatable { at, voice, reason } => {
                write!(f, "voice {voice} at @{}: cannot be notated: {reason}", fmt_time(*at))
            }
            TargetError::LilypondNotFound => {
                write!(f, "`lilypond` not found on PATH (or set CALLIOPE_LILYPOND)")
            }
            TargetError::Lilypond { status, stderr } => {
                let code = status.map_or("a signal".to_string(), |c| format!("exit code {c}"));
                write!(f, "lilypond failed with {code}:\n{}", stderr.trim_end())
            }
            TargetError::Audio(msg) => write!(f, "audio: {msg}"),
            TargetError::Io(msg) => f.write_str(msg),
        }
    }
}

impl std::error::Error for TargetError {}
