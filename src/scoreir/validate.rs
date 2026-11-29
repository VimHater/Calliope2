//! Invariants of `docs/scoreir.md` §4.
//!
//! [`validate`] reports *every* violation, not just the first, so one run over
//! a broken file (e.g. `docs/examples/scoreir/90_invalid.sir`) lists all of
//! them. Back ends and [`views`](super::views) assume a score with no
//! violations.

use super::Score;
use std::fmt;

/// The numbered rules of §4.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
#[repr(u8)]
pub enum Rule {
    /// 1. Lines in non-decreasing onset order.
    Sorted = 1,
    /// 2. Canonical order among lines with equal onset.
    CanonicalOrder = 2,
    /// 3. Every note `dur > 0`.
    PositiveDuration = 3,
    /// 4. `tempo`/`meter`/`key` at `@0`; at most one control per slot;
    ///    `staff` only at `@0`.
    OneControlPerSlot = 4,
    /// 5. Each voice is a sequence of non-overlapping chords with equal
    ///    durations and distinct pitches.
    ChordSequence = 5,
    /// 6. `vel`, `dyn` level and `gm` program in `0..=127`.
    Levels = 6,
    /// 7. `pedal v up` only while voice `v`'s pedal is down.
    PedalState = 7,
}

impl Rule {
    /// Rule number as written in the doc and in `ERROR [n]` test comments.
    pub fn number(self) -> u8 {
        self as u8
    }
}

/// One broken invariant.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Violation {
    pub rule: Rule,
    /// Index into `score.lines` of the offending line, or `None` for a
    /// whole-score problem (e.g. no `tempo` at `@0`).
    pub index: Option<usize>,
    /// Human-readable explanation, e.g. "overlap in voice 1: D4 sounds until @5/4".
    pub message: String,
}

impl fmt::Display for Violation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.rule.number(), self.message)
    }
}

/// All violations, ordered by line index (whole-score ones first).
pub fn validate(score: &Score) -> Vec<Violation> {
    todo!("validate({} lines)", score.lines.len())
}

/// `validate(score).is_empty()`.
pub fn is_well_formed(score: &Score) -> bool {
    validate(score).is_empty()
}
