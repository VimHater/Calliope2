//! Back ends: Score IR → MIDI, LilyPond, audio. Plan: `docs/targets.md`.
//!
//! Every target reads a well-formed [`Score`](crate::scoreir::Score). The
//! interpretation of a score (seconds, pedal spans, bars, rests) lives here,
//! not in the IR: [`perform`] for the sounding targets, [`notation`] for the
//! printed and drawn ones.

pub mod instruments;
pub mod midi;
pub mod notation;
pub mod perform;

use crate::scoreir::{Pitch, Time, Violation, Voice};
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
    /// A voice is `drums` at one time and a pitched instrument at another.
    MixedDrums { voice: Voice },
    /// More melodic groups than the 15 non-drum MIDI channels.
    TooManyChannels(usize),
    /// A value the Standard MIDI File format cannot hold.
    MidiLimit(String),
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
            TargetError::MixedDrums { voice } => {
                write!(f, "voice {voice} switches between drums and a pitched instrument")
            }
            TargetError::TooManyChannels(n) => {
                write!(f, "{n} instrument groups need a MIDI channel, at most 15 are available")
            }
            TargetError::MidiLimit(msg) => write!(f, "cannot be written as MIDI: {msg}"),
        }
    }
}

impl std::error::Error for TargetError {}
