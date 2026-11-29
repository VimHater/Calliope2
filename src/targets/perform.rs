//! Shared layer of the sounding targets (MIDI, audio, visualizer playhead),
//! `docs/targets.md` §3.2.
//!
//! - [`TempoMap`], [`pedal_spans`], [`levels`]: the score's controls as
//!   functions of score time.
//! - [`perform`]: the whole score as note-on/off events per instrument
//!   group, with the overlaps, re-strikes and re-pedals already solved.
//!
//! Everything stays in score time ([`Time`], whole notes); MIDI converts to
//! ticks, audio to samples.
//!
//! The functions other than [`perform`] assume a well-formed score
//! ([`is_well_formed`](crate::scoreir::is_well_formed)); [`perform`] checks.

use super::TargetError;
use super::instruments;
use crate::scoreir::{DEFAULT_DYN, Instrument, Line, Score, Time, Voice, validate};
use num_rational::Ratio;
use std::collections::{BTreeMap, BTreeSet};

/// Real time in seconds, exact.
pub type Seconds = Ratio<u64>;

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
    /// Panics if there is no `tempo` at `@0` (rule 4).
    pub fn new(score: &Score) -> TempoMap {
        let mut segments: Vec<(Time, Seconds, Seconds)> = Vec::new();
        for line in &score.lines {
            if let Line::Tempo { at, unit, bpm } = *line {
                let per_whole = Ratio::from_integer(60) / (unit * Ratio::from_integer(u64::from(bpm)));
                let start = match segments.last() {
                    None => {
                        assert!(at == Time::default(), "first `tempo` must be at @0");
                        Seconds::default()
                    }
                    Some(&(t0, s0, w0)) => s0 + (at - t0) * w0,
                };
                segments.push((at, start, per_whole));
            }
        }
        assert!(!segments.is_empty(), "score has no `tempo` line");
        TempoMap { segments }
    }

    /// Seconds from the start to score time `t`. Under `tempo unit = bpm`
    /// a whole note lasts `60 / (unit · bpm)` seconds.
    pub fn seconds(&self, t: Time) -> Seconds {
        let i = self.segments.partition_point(|s| s.0 <= t) - 1;
        let (t0, s0, w0) = self.segments[i];
        s0 + (t - t0) * w0
    }
}

/// One-off `TempoMap::new(score).seconds(t)`.
pub fn seconds(score: &Score, t: Time) -> Seconds {
    TempoMap::new(score).seconds(t)
}

// ---------------------------------------------------------------------------
// Pedal and dynamics
// ---------------------------------------------------------------------------

/// A stretch during which a voice's sustain pedal is down.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PedalSpan {
    pub down: Time,
    pub up: Time,
}

/// Pedal spans of voice `v` in time order. A re-pedal ends one span and
/// starts the next at the same instant; a pedal still down at the end is
/// released at [`Score::end`] (or where it went down, if that is later:
/// such a span is empty and omitted).
pub fn pedal_spans(score: &Score, v: Voice) -> Vec<PedalSpan> {
    let mut spans = Vec::new();
    let mut open: Option<Time> = None;
    for line in &score.lines {
        if let Line::Pedal { at, voice, down } = *line
            && voice == v
        {
            if let Some(d) = open.take() {
                spans.push(PedalSpan { down: d, up: at });
            }
            if down {
                open = Some(at);
            }
        }
    }
    if let Some(d) = open {
        let end = score.end();
        if end > d {
            spans.push(PedalSpan { down: d, up: end });
        }
    }
    spans
}

/// A value that changes in steps at given times.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct StepFn<T> {
    /// Value before the first step.
    pub initial: T,
    /// `(time, new value)`, strictly ascending in time.
    pub steps: Vec<(Time, T)>,
}

impl<T> StepFn<T> {
    /// Value in force at `t` (a step at exactly `t` applies).
    pub fn at_ref(&self, t: Time) -> &T {
        let i = self.steps.partition_point(|(s, _)| *s <= t);
        if i == 0 { &self.initial } else { &self.steps[i - 1].1 }
    }
}

impl<T: Copy> StepFn<T> {
    /// Value in force at `t` (a step at exactly `t` applies).
    pub fn at(&self, t: Time) -> T {
        *self.at_ref(t)
    }
}

impl<T: Clone + PartialEq> StepFn<T> {
    /// From `(time, value)` changes in time order: a change at `@0` sets
    /// `initial`, and a change to the value already in force is dropped. So
    /// two step functions are equal iff they agree at every time.
    fn normalized(initial: T, changes: impl IntoIterator<Item = (Time, T)>) -> StepFn<T> {
        let mut f = StepFn { initial, steps: Vec::new() };
        for (t, v) in changes {
            if t == Time::default() {
                f.initial = v;
            } else if v != f.steps.last().map_or(&f.initial, |s| &s.1).clone() {
                f.steps.push((t, v));
            }
        }
        f
    }

    /// `initial`, then every step's value.
    pub fn values(&self) -> impl Iterator<Item = &T> {
        std::iter::once(&self.initial).chain(self.steps.iter().map(|s| &s.1))
    }
}

/// `dyn` level of voice `v` over time; [`DEFAULT_DYN`] before its first
/// `dyn` line. Normalized: no step repeats the level in force.
pub fn levels(score: &Score, v: Voice) -> StepFn<u8> {
    let changes = score.lines.iter().filter_map(|l| match *l {
        Line::Dyn { at, voice, level } if voice == v => Some((at, level)),
        _ => None,
    });
    StepFn::normalized(DEFAULT_DYN, changes)
}

/// Instrument of voice `v` over time; [`instruments::DEFAULT`] before its
/// first `instr` line. Normalized like [`levels`].
pub fn instruments(score: &Score, v: Voice) -> StepFn<Instrument> {
    let changes = score.lines.iter().filter_map(|l| match l {
        Line::Instr { at, voice, instrument } if *voice == v => Some((*at, instrument.clone())),
        _ => None,
    });
    StepFn::normalized(Instrument::Named(instruments::DEFAULT.to_string()), changes)
}

// ---------------------------------------------------------------------------
// Performance
// ---------------------------------------------------------------------------

/// The score as events per instrument group, in score time.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Performance {
    /// Ordered by lowest voice. One MIDI channel / synth each.
    pub groups: Vec<Group>,
    /// Sorted by `(at, kind order, group, key)`; see [`PerfKind`].
    pub events: Vec<PerfEvent>,
}

/// Voices that sound through one channel: same instrument over time and same
/// `dyn` levels over time (so the group's expression is the voices').
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Group {
    /// Ascending.
    pub voices: Vec<Voice>,
    /// Instrument changes; `initial` holds from `@0`.
    pub instruments: StepFn<Instrument>,
    pub levels: StepFn<u8>,
    /// Every instrument is `drums`.
    pub drums: bool,
    /// Staff name shared by all voices, else the first instrument's text
    /// (`Piano`, `gm 40`, `drums`, `sfz "…"`).
    pub name: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct PerfEvent {
    pub at: Time,
    /// Index into [`Performance::groups`].
    pub group: usize,
    pub kind: PerfKind,
}

/// Declared in the order events at one instant are applied: instrument
/// first, releases before attacks.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum PerfKind {
    /// Switch to the group's instrument in force at this time (at `@0` and
    /// at every change).
    Instrument,
    NoteOff { key: u8 },
    /// `down: false` sorts first, so a re-pedal is up then down.
    Pedal { down: bool },
    /// Emitted at `@0` only when not [`DEFAULT_DYN`].
    Level { level: u8 },
    NoteOn { key: u8, vel: u8 },
}

/// Validate `score` and turn it into a [`Performance`].
///
/// | Situation | Handling |
/// |---|---|
/// | note-off and note-on at one time | off first, so repeated notes re-strike |
/// | two voices of a group overlap on one key | one sounding note per key: an onset while it sounds re-strikes (off + on); the off comes when the last holder ends |
/// | `vel=0` | dropped |
/// | pitch outside MIDI `0..=127` | [`TargetError::PitchOutOfRange`] |
/// | pedals of a group's voices | pedal is down while any voice's is; a re-pedal in any voice is up + down |
pub fn perform(score: &Score) -> Result<Performance, TargetError> {
    let violations = validate(score);
    if !violations.is_empty() {
        return Err(TargetError::Invalid(violations));
    }
    let groups = group_voices(score)?;

    let mut events = Vec::new();
    for (g, group) in groups.iter().enumerate() {
        let push = |events: &mut Vec<PerfEvent>, at, kind| events.push(PerfEvent { at, group: g, kind });

        push(&mut events, Time::default(), PerfKind::Instrument);
        for &(at, _) in &group.instruments.steps {
            push(&mut events, at, PerfKind::Instrument);
        }

        if group.levels.initial != DEFAULT_DYN {
            push(&mut events, Time::default(), PerfKind::Level { level: group.levels.initial });
        }
        for &(at, level) in &group.levels.steps {
            push(&mut events, at, PerfKind::Level { level });
        }

        for (at, kind) in group_pedal(score, &group.voices) {
            push(&mut events, at, kind);
        }
        for (at, kind) in group_notes(score, &group.voices)? {
            push(&mut events, at, kind);
        }
    }
    events.sort_by_key(|e| (e.at, e.kind, e.group));
    Ok(Performance { groups, events })
}

fn group_voices(score: &Score) -> Result<Vec<Group>, TargetError> {
    let voices: BTreeSet<Voice> = score.lines.iter().filter_map(Line::voice).collect();
    let staff: BTreeMap<Voice, &str> = score
        .lines
        .iter()
        .filter_map(|l| match l {
            Line::Staff { voice, name, .. } => Some((*voice, name.as_str())),
            _ => None,
        })
        .collect();

    let mut groups: Vec<Group> = Vec::new();
    for v in voices {
        let inst = instruments(score, v);
        for i in inst.values() {
            instruments::gm_program(i)?;
        }
        let drums = inst.values().all(|i| *i == Instrument::Drums);
        if !drums && inst.values().any(|i| *i == Instrument::Drums) {
            return Err(TargetError::MixedDrums { voice: v });
        }
        let lv = levels(score, v);

        match groups
            .iter_mut()
            .find(|g| g.instruments == inst && g.levels == lv)
        {
            Some(g) => g.voices.push(v),
            None => groups.push(Group {
                voices: vec![v],
                instruments: inst,
                levels: lv,
                drums,
                name: String::new(),
            }),
        }
    }

    for g in &mut groups {
        let names: BTreeSet<Option<&str>> = g.voices.iter().map(|v| staff.get(v).copied()).collect();
        g.name = match names.into_iter().collect::<Vec<_>>()[..] {
            [Some(name)] => name.to_string(),
            _ => g.instruments.initial.to_string(),
        };
    }
    Ok(groups)
}

/// Note-on/off for the voices of one group, one sounding note per key.
fn group_notes(score: &Score, voices: &[Voice]) -> Result<Vec<(Time, PerfKind)>, TargetError> {
    // (time, is_on, key, vel); offs sort before ons at equal time.
    let mut edges: Vec<(Time, bool, u8, u8)> = Vec::new();
    for n in score.notes().filter(|n| voices.contains(&n.voice)) {
        let key = u8::try_from(n.pitch.midi())
            .ok()
            .filter(|k| *k <= 127)
            .ok_or(TargetError::PitchOutOfRange { at: n.at, voice: n.voice, pitch: n.pitch })?;
        if n.vel == 0 {
            continue;
        }
        edges.push((n.at, true, key, n.vel));
        edges.push((n.end(), false, key, 0));
    }
    edges.sort_by_key(|e| (e.0, e.1));

    let mut holders = [0u32; 128];
    let mut out = Vec::new();
    for (at, on, key, vel) in edges {
        let h = &mut holders[usize::from(key)];
        if on {
            if *h > 0 {
                out.push((at, PerfKind::NoteOff { key }));
            }
            *h += 1;
            out.push((at, PerfKind::NoteOn { key, vel }));
        } else {
            *h -= 1;
            if *h == 0 {
                out.push((at, PerfKind::NoteOff { key }));
            }
        }
    }
    Ok(out)
}

/// Pedal events for the voices of one group: down while any voice's pedal
/// is down; where one span ends and another starts, a re-pedal.
fn group_pedal(score: &Score, voices: &[Voice]) -> Vec<(Time, PerfKind)> {
    let spans: Vec<PedalSpan> = voices.iter().flat_map(|&v| pedal_spans(score, v)).collect();
    let times: BTreeSet<Time> = spans.iter().flat_map(|s| [s.down, s.up]).collect();

    let mut out = Vec::new();
    for t in times {
        let before = spans.iter().any(|s| s.down < t && t <= s.up);
        let after = spans.iter().any(|s| s.down <= t && t < s.up);
        let ends = spans.iter().any(|s| s.up == t);
        let starts = spans.iter().any(|s| s.down == t);
        if before && !after || before && after && ends && starts {
            out.push((t, PerfKind::Pedal { down: false }));
        }
        if after && (!before || ends && starts) {
            out.push((t, PerfKind::Pedal { down: true }));
        }
    }
    out
}
