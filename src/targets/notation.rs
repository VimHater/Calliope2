//! Shared layer of the drawn targets (LilyPond, visualizer): staves, bars,
//! and each voice as chords and rests (`docs/targets.md` §5).
//!
//! Functions here assume a well-formed score
//! ([`is_well_formed`](crate::scoreir::is_well_formed)).

use crate::scoreir::{Note, Score, Time, Voice};

// ---------------------------------------------------------------------------
// Staves
// ---------------------------------------------------------------------------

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

// ---------------------------------------------------------------------------
// Chords and rests
// ---------------------------------------------------------------------------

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
