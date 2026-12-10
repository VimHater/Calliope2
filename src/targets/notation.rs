//! Shared layer of the drawn targets (LilyPond, visualizer): staves, bars,
//! and each voice as chords and rests (`docs/targets.md` §5).
//!
//! Functions here assume a well-formed score
//! ([`is_well_formed`](crate::scoreir::is_well_formed)).

use crate::scoreir::{Line, Note, Part, Score, Time, Voice};
use std::collections::BTreeMap;

// ---------------------------------------------------------------------------
// Parts and staves
// ---------------------------------------------------------------------------

/// A part as printed: its name and its staves, top to bottom.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct PartLayout {
    pub part: Part,
    /// From the `part` line; printed as the instrument name.
    pub name: String,
    /// In order of their lowest voice number. Two or more = a braced system.
    pub staves: Vec<Staff>,
}

/// A printed staff and the voices on it.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Staff {
    /// From the `voice` lines (local to the part); `None` for a voice
    /// declared without a staff name, which gets a staff of its own.
    pub name: Option<String>,
    /// Ascending voice numbers.
    pub voices: Vec<Voice>,
}

/// Parts in part-number order, each with its staves (`docs/scoreir.md`
/// §2.2). Every declared voice is printed; parts without voices are not.
pub fn parts(score: &Score) -> Vec<PartLayout> {
    let mut names: BTreeMap<Part, &str> = BTreeMap::new();
    let mut voices: BTreeMap<Voice, (Part, Option<&str>)> = BTreeMap::new();
    for line in &score.lines {
        match line {
            Line::Part { part, name, .. } => {
                names.entry(*part).or_insert(name);
            }
            Line::Voice { voice, part, staff, .. } => {
                voices.entry(*voice).or_insert((*part, staff.as_deref()));
            }
            _ => {}
        }
    }

    let mut out: Vec<PartLayout> = Vec::new();
    for (&part, &name) in &names {
        let mut staves: Vec<Staff> = Vec::new();
        for (&v, &(p, staff)) in &voices {
            if p != part {
                continue;
            }
            match staff {
                Some(s) => match staves.iter_mut().find(|x| x.name.as_deref() == Some(s)) {
                    Some(x) => x.voices.push(v),
                    None => staves.push(Staff { name: Some(s.to_string()), voices: vec![v] }),
                },
                None => staves.push(Staff { name: None, voices: vec![v] }),
            }
        }
        if !staves.is_empty() {
            out.push(PartLayout { part, name: name.to_string(), staves });
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Chords and rests
// ---------------------------------------------------------------------------

/// One step of a voice: a chord (one or more notes) or a rest filling a gap.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Event<'a> {
    /// Notes in ascending pitch order, all with duration `dur` (rule 5).
    Chord { at: Time, dur: Time, notes: Vec<&'a Note> },
    Rest { at: Time, dur: Time },
}

impl Event<'_> {
    pub fn at(&self) -> Time {
        match self {
            Event::Chord { at, .. } | Event::Rest { at, .. } => *at,
        }
    }

    pub fn dur(&self) -> Time {
        match self {
            Event::Chord { dur, .. } | Event::Rest { dur, .. } => *dur,
        }
    }

    pub fn end(&self) -> Time {
        self.at() + self.dur()
    }
}

/// Voice `v` as a gap-free sequence from `@0` to its last note's end:
/// chords in onset order, gaps filled with rests. Empty if `v` has no notes.
pub fn events(score: &Score, v: Voice) -> Vec<Event<'_>> {
    let mut notes: Vec<&Note> = score.notes().filter(|n| n.voice == v).collect();
    notes.sort_by(|a, b| a.at.cmp(&b.at).then(a.pitch.cmp(&b.pitch)));

    let mut out = Vec::new();
    let mut t = Time::default();
    for chord in notes.chunk_by(|a, b| a.at == b.at) {
        let (at, dur) = (chord[0].at, chord[0].dur);
        if at > t {
            out.push(Event::Rest { at: t, dur: at - t });
        }
        out.push(Event::Chord { at, dur, notes: chord.to_vec() });
        t = at + dur;
    }
    out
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
    /// `num/den` of the meter in force, or less for a bar cut short by a
    /// meter change.
    pub len: Time,
    /// `(num, den)` of the meter in force at `start`.
    pub meter: (u32, u32),
}

impl Bar {
    pub fn end(&self) -> Time {
        self.start + self.len
    }

    /// Full length of the meter: `num/den`. Larger than `len` only for a bar
    /// cut short.
    pub fn full_len(&self) -> Time {
        Time::new(u64::from(self.meter.0), u64::from(self.meter.1))
    }
}

/// Bars from `@0` until they cover [`Score::end`] (none for a score without
/// notes). A `meter` line takes effect at its onset; if that is not a
/// barline of the old meter, the bar in progress is cut short there (its
/// `len` is the shortened length). The last bar has its full length even if
/// the music ends earlier.
pub fn bars(score: &Score) -> Vec<Bar> {
    let meters: Vec<(Time, (u32, u32))> = score
        .lines
        .iter()
        .filter_map(|l| match *l {
            Line::Meter { at, num, den } => Some((at, (num, den))),
            _ => None,
        })
        .collect();
    let end = score.end();

    let mut out = Vec::new();
    let mut t = Time::default();
    let mut number = 1;
    while t < end {
        let i = meters.partition_point(|m| m.0 <= t);
        assert!(i > 0, "no `meter` at @0");
        let meter = meters[i - 1].1;
        let full = Time::new(u64::from(meter.0), u64::from(meter.1));
        let len = match meters.get(i) {
            Some(&(next, _)) if next < t + full => next - t,
            _ => full,
        };
        out.push(Bar { number, start: t, len, meter });
        t += len;
        number += 1;
    }
    out
}
