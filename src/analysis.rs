//! Facts about a score as music, not tied to any output: the semantic
//! erasure used by the correctness property (`docs/scoreir.md` §9) and the
//! vertical slices that counterpoint checks compare.
//!
//! Functions here assume a well-formed score
//! ([`is_well_formed`](crate::scoreir::is_well_formed)).

use crate::scoreir::{Pitch, Score, Time, Voice};
use std::collections::{BTreeMap, BTreeSet};

/// The score as a set of `(onset, MIDI key, duration)`, forgetting voices,
/// spelling, velocity and controls. Equals the Haskore-style `⟦m⟧` of the
/// Music IR the score was lowered from (`docs/scoreir.md` §9).
pub fn erase(score: &Score) -> BTreeSet<(Time, i32, Time)> {
    score
        .notes()
        .map(|n| (n.at, n.pitch.midi(), n.dur))
        .collect()
}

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
