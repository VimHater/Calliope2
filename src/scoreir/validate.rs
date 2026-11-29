//! Invariants of `docs/scoreir.md` §4.
//!
//! [`validate`] reports *every* violation, not just the first, so one run over
//! a broken file (e.g. `docs/examples/scoreir/90_invalid.sir`) lists all of
//! them. Back ends assume a score with no violations.
//!
//! Each rule is checked independently and does not assume the others hold:
//! the per-voice rules (5, 7) look at a voice's lines in onset order even when
//! the file is unsorted (rule 1).

use super::print::fmt_time;
use super::{Instrument, Line, LineKind, MAX_LEVEL, Note, Score, Time, Voice};
use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};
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

/// All violations, ordered by line index (whole-score ones first), then rule.
pub fn validate(score: &Score) -> Vec<Violation> {
    let mut out = Out(Vec::new());
    check_order(score, &mut out);
    check_durations(score, &mut out);
    check_slots(score, &mut out);
    check_chords(score, &mut out);
    check_levels(score, &mut out);
    check_pedals(score, &mut out);
    let mut v = out.0;
    v.sort_by_key(|x| (x.index, x.rule));
    v
}

/// `validate(score).is_empty()`.
pub fn is_well_formed(score: &Score) -> bool {
    validate(score).is_empty()
}

// ---------------------------------------------------------------------------

struct Out(Vec<Violation>);

impl Out {
    fn push(&mut self, rule: Rule, index: Option<usize>, message: String) {
        self.0.push(Violation {
            rule,
            index,
            message,
        });
    }
}

/// A line as text without column padding: `pedal 1 up`.
fn describe(line: &Line) -> String {
    let text = line.to_string();
    let body = text.split_once(' ').map_or(text.as_str(), |(_, rest)| rest);
    body.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn kind_name(kind: LineKind) -> &'static str {
    match kind {
        LineKind::Tempo => "tempo",
        LineKind::Meter => "meter",
        LineKind::Key => "key",
        LineKind::Instr => "instr",
        LineKind::Staff => "staff",
        LineKind::Pedal => "pedal",
        LineKind::Dyn => "dyn",
        LineKind::Note => "note",
    }
}

fn at(t: Time) -> String {
    format!("@{}", fmt_time(t))
}

/// Line indices in onset order; equal onsets keep file order.
fn by_onset(score: &Score) -> Vec<usize> {
    let mut idx: Vec<usize> = (0..score.lines.len()).collect();
    idx.sort_by_key(|&i| score.lines[i].at());
    idx
}

// ---- rules 1 and 2 --------------------------------------------------------

fn check_order(score: &Score, out: &mut Out) {
    for (i, pair) in score.lines.windows(2).enumerate() {
        let (prev, cur) = (&pair[0], &pair[1]);
        if cur.at() < prev.at() {
            out.push(
                Rule::Sorted,
                Some(i + 1),
                format!("not sorted: {} comes after {}", at(cur.at()), at(prev.at())),
            );
        } else if prev.canonical_cmp(cur) == Ordering::Greater {
            out.push(
                Rule::CanonicalOrder,
                Some(i + 1),
                format!(
                    "at {}: `{}` must come before `{}`",
                    at(cur.at()),
                    describe(cur),
                    describe(prev)
                ),
            );
        }
    }
}

// ---- rule 3 ---------------------------------------------------------------

fn check_durations(score: &Score, out: &mut Out) {
    for (i, line) in score.lines.iter().enumerate() {
        if let Line::Note(n) = line
            && n.dur == Time::default()
        {
            out.push(
                Rule::PositiveDuration,
                Some(i),
                format!("{} in voice {} at {} has zero duration", n.pitch, n.voice, at(n.at)),
            );
        }
    }
}

// ---- rule 4 ---------------------------------------------------------------

fn check_slots(score: &Score, out: &mut Out) {
    for kind in [LineKind::Tempo, LineKind::Meter, LineKind::Key] {
        let present = score
            .lines
            .iter()
            .any(|l| l.kind() == kind && l.at() == Time::default());
        if !present {
            out.push(
                Rule::OneControlPerSlot,
                None,
                format!("no `{}` at @0", kind_name(kind)),
            );
        }
    }

    let mut seen: HashSet<(Time, LineKind, Option<Voice>)> = HashSet::new();
    for (i, line) in score.lines.iter().enumerate() {
        let kind = line.kind();
        if kind == LineKind::Note {
            continue;
        }
        if !seen.insert((line.at(), kind, line.voice())) {
            let whose = line.voice().map_or(String::new(), |v| format!(" for voice {v}"));
            out.push(
                Rule::OneControlPerSlot,
                Some(i),
                format!("second `{}`{whose} at {}", kind_name(kind), at(line.at())),
            );
        }
        if kind == LineKind::Staff && line.at() != Time::default() {
            out.push(
                Rule::OneControlPerSlot,
                Some(i),
                format!("`staff` only allowed at @0, found at {}", at(line.at())),
            );
        }
    }
}

// ---- rule 5 ---------------------------------------------------------------

fn check_chords(score: &Score, out: &mut Out) {
    // Indices are needed for reporting, so not `Score::voices`.
    let mut voices: BTreeMap<Voice, Vec<(usize, &Note)>> = BTreeMap::new();
    for i in by_onset(score) {
        if let Line::Note(n) = &score.lines[i] {
            voices.entry(n.voice).or_default().push((i, n));
        }
    }

    for (voice, notes) in voices {
        // Latest end so far in this voice, and the note that reaches it.
        let mut sounding: Option<(Time, &Note)> = None;
        for chord in notes.chunk_by(|a, b| a.1.at == b.1.at) {
            let (first_i, first) = chord[0];
            let onset = first.at;

            if let Some((end, held)) = sounding
                && onset < end
            {
                out.push(
                    Rule::ChordSequence,
                    Some(first_i),
                    format!("overlap in voice {voice}: {} sounds until {}", held.pitch, at(end)),
                );
            }

            for (k, &(i, n)) in chord.iter().enumerate().skip(1) {
                if n.dur != first.dur {
                    out.push(
                        Rule::ChordSequence,
                        Some(i),
                        format!(
                            "chord at {} in voice {voice} has different durations: {} {}, {} {}",
                            at(onset),
                            first.pitch,
                            fmt_time(first.dur),
                            n.pitch,
                            fmt_time(n.dur)
                        ),
                    );
                }
                if chord[..k].iter().any(|(_, m)| m.pitch == n.pitch) {
                    out.push(
                        Rule::ChordSequence,
                        Some(i),
                        format!(
                            "chord at {} in voice {voice} has {} twice",
                            at(onset),
                            n.pitch
                        ),
                    );
                }
            }

            for &(_, n) in chord {
                if sounding.is_none_or(|(end, _)| n.end() > end) {
                    sounding = Some((n.end(), n));
                }
            }
        }
    }
}

// ---- rule 6 ---------------------------------------------------------------

fn check_levels(score: &Score, out: &mut Out) {
    for (i, line) in score.lines.iter().enumerate() {
        let (what, value) = match line {
            Line::Note(n) => ("velocity", n.vel),
            Line::Dyn { level, .. } => ("dyn level", *level),
            Line::Instr {
                instrument: Instrument::Gm(n),
                ..
            } => ("GM program", *n),
            _ => continue,
        };
        if value > MAX_LEVEL {
            out.push(
                Rule::Levels,
                Some(i),
                format!("{what} {value} at {} is above {MAX_LEVEL}", at(line.at())),
            );
        }
    }
}

// ---- rule 7 ---------------------------------------------------------------

fn check_pedals(score: &Score, out: &mut Out) {
    let mut down: HashMap<Voice, bool> = HashMap::new();
    for i in by_onset(score) {
        if let Line::Pedal {
            at: t,
            voice,
            down: press,
        } = score.lines[i]
        {
            let was_down = down.insert(voice, press).unwrap_or(false);
            if !press && !was_down {
                out.push(
                    Rule::PedalState,
                    Some(i),
                    format!("pedal released in voice {voice} at {} while not down", at(t)),
                );
            }
        }
    }
}
