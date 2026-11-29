//! Derived views (`docs/scoreir.md` §6): computed from a [`Score`], never
//! stored in it. Shared by all back ends and by rule checks.
//!
//! Every function here assumes a well-formed score
//! ([`is_well_formed`](super::is_well_formed)); on other input the result is
//! unspecified but never undefined behaviour.

use super::{Note, Pitch, Score, Time, Voice};
use num_rational::Ratio;
use std::collections::{BTreeMap, BTreeSet};

/// Real time in seconds, exact.
pub type Seconds = Ratio<u64>;

// ---------------------------------------------------------------------------
// Voices and staves
// ---------------------------------------------------------------------------

/// Notes of each voice in onset order. Voices with no notes are absent.
pub fn voices(score: &Score) -> BTreeMap<Voice, Vec<&Note>> {
    todo!("voices({} lines)", score.lines.len())
}

/// A printed staff and the voices on it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Staff {
    /// From the `staff` line; `None` for a voice with no `staff` line
    /// (which gets a staff of its own).
    pub name: Option<String>,
    /// Ascending voice numbers.
    pub voices: Vec<Voice>,
}

/// Staves in order of their lowest voice number.
pub fn staves(score: &Score) -> Vec<Staff> {
    todo!("staves({} lines)", score.lines.len())
}

/// One step of a voice: a chord (one or more notes) or a rest filling a gap.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Event<'a> {
    Chord { at: Time, dur: Time, notes: Vec<&'a Note> },
    Rest { at: Time, dur: Time },
}

/// Voice `v` as a gap-free sequence from `@0` to its last note's end:
/// chords in onset order, gaps filled with rests. Empty if `v` has no notes.
pub fn events(score: &Score, v: Voice) -> Vec<Event<'_>> {
    todo!("events({} lines, voice {v})", score.lines.len())
}

// ---------------------------------------------------------------------------
// Bars
// ---------------------------------------------------------------------------

/// One measure.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Bar {
    /// 1-based.
    pub number: u32,
    pub start: Time,
    /// `num/den` of the meter in force.
    pub len: Time,
    pub meter: (u32, u32),
}

/// Bars from `@0` until they cover [`Score::end`]. A `meter` line takes
/// effect at its onset; if that is not a barline of the old meter, the bar
/// in progress is cut short there (its `len` is the shortened length).
pub fn bars(score: &Score) -> Vec<Bar> {
    todo!("bars({} lines)", score.lines.len())
}

// ---------------------------------------------------------------------------
// Time → seconds
// ---------------------------------------------------------------------------

/// The `tempo` lines as a piecewise-linear map from score time to seconds.
/// Build once, query many times.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TempoMap {
    /// `(score time, seconds at that time, seconds per whole note from there)`,
    /// ascending; the first entry is at `@0`.
    segments: Vec<(Time, Seconds, Seconds)>,
}

impl TempoMap {
    pub fn new(score: &Score) -> TempoMap {
        todo!("TempoMap::new({} lines)", score.lines.len())
    }

    /// Seconds from the start to score time `t`. Under `tempo unit = bpm`
    /// a whole note lasts `60 / (unit · bpm)` seconds.
    pub fn seconds(&self, t: Time) -> Seconds {
        todo!("TempoMap::seconds({t}) over {} segments", self.segments.len())
    }
}

/// One-off `TempoMap::new(score).seconds(t)`.
pub fn seconds(score: &Score, t: Time) -> Seconds {
    TempoMap::new(score).seconds(t)
}

// ---------------------------------------------------------------------------
// Vertical slices (counterpoint)
// ---------------------------------------------------------------------------

/// What sounds at one instant.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Slice {
    pub at: Time,
    /// Pitches sounding in each voice at `at` (ascending; more than one for a
    /// chord). Silent voices are absent.
    pub sounding: BTreeMap<Voice, Vec<Pitch>>,
}

/// A slice at every onset of any note, in time order. Consecutive slices
/// are what parallel-fifth and consonance checks compare.
pub fn slices(score: &Score) -> Vec<Slice> {
    todo!("slices({} lines)", score.lines.len())
}

// ---------------------------------------------------------------------------
// Semantics
// ---------------------------------------------------------------------------

/// The score as a set of `(onset, MIDI key, duration)`, forgetting voices,
/// spelling, velocity and controls. Equals the Haskore-style `⟦m⟧` of the
/// Music IR the score was lowered from (`docs/scoreir.md` §9).
pub fn erase(score: &Score) -> BTreeSet<(Time, i32, Time)> {
    score
        .notes()
        .map(|n| (n.at, n.pitch.midi(), n.dur))
        .collect()
}

// ---------------------------------------------------------------------------
// Pedal and dynamics
// ---------------------------------------------------------------------------

/// A stretch during which voice `v`'s sustain pedal is down.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PedalSpan {
    pub down: Time,
    pub up: Time,
}

/// Pedal spans of voice `v` in time order. A re-pedal ends one span and
/// starts the next at the same instant; a pedal still down at the end is
/// released at [`Score::end`].
pub fn pedal_spans(score: &Score, v: Voice) -> Vec<PedalSpan> {
    todo!("pedal_spans({} lines, voice {v})", score.lines.len())
}

/// A value that changes in steps at given times.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct StepFn<T> {
    /// Value before the first step.
    pub initial: T,
    /// `(time, new value)`, strictly ascending in time.
    pub steps: Vec<(Time, T)>,
}

impl<T: Copy> StepFn<T> {
    /// Value in force at `t` (a step at exactly `t` applies).
    pub fn at(&self, t: Time) -> T {
        self.steps
            .iter()
            .take_while(|(s, _)| *s <= t)
            .last()
            .map_or(self.initial, |(_, v)| *v)
    }
}

/// `dyn` level of voice `v` over time; [`DEFAULT_DYN`](super::DEFAULT_DYN)
/// before its first `dyn` line.
pub fn levels(score: &Score, v: Voice) -> StepFn<u8> {
    todo!("levels({} lines, voice {v})", score.lines.len())
}
