//! [`Doc`] → Score IR: write out repeats, lay measures end to end, merge ties,
//! allocate parts / voices / staves, and turn dynamics, hairpins and pedal
//! marks into control lines.

use crate::read::{Doc, Event, Measure, PartDoc, Pedal, Wedge};
use crate::{Error, Kind, Loc, Report};
use calliope::scoreir::{
    DEFAULT_VEL, Instrument, Key, Letter, Line, Mode, Note, Part, Pitch, PitchClass, Score, Time, Voice, validate,
};
use calliope::targets::instruments::TABLE;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Level before the first dynamic mark, in parts that have dynamics (mf).
const START_LEVEL: u8 = 72;
/// Hairpins ramp in steps of this length.
const RAMP_STEP: (u64, u64) = (1, 16);
/// A hairpin with no dynamic mark after it moves this far.
const RAMP_DEFAULT: i32 = 16;

pub fn build(doc: &Doc, report: &mut Report) -> Result<Score, Error> {
    let first = &doc.parts[0];
    let n = first.measures.len();
    if let Some(p) = doc.parts.iter().find(|p| p.measures.len() != n) {
        return Err(Error::Unsupported(format!(
            "part {} has {} measures, part {} has {n}",
            p.id,
            p.measures.len(),
            first.id
        )));
    }
    report.measures_written = n;
    let order = play_order(&first.measures, &first.id, report);
    report.measures_played = order.len();

    // Measure starts. A measure is as long as its longest part; an empty one
    // lasts a bar of the meter in force.
    let mut starts = Vec::with_capacity(order.len());
    let mut t = Time::default();
    let mut bar = Time::new(1, 1);
    for &i in &order {
        for (_, e) in &first.measures[i].events {
            if let Event::Meter { num, den } = e {
                bar = Time::new(u64::from(*num), u64::from(*den));
            }
        }
        let len = doc.parts.iter().map(|p| p.measures[i].len).max().unwrap_or_default();
        starts.push(t);
        t += if len == Time::default() { bar } else { len };
    }
    let played: Vec<(usize, Time)> = order.iter().copied().zip(starts).collect();

    let mut score = Score::new();
    globals(doc, &played, &mut score, report);

    let mut next_voice: Voice = 1;
    let mut names = BTreeSet::new();
    for (pi, part) in doc.parts.iter().enumerate() {
        let p = (pi + 1) as Part;
        let mut name = if part.name.is_empty() { format!("Part {p}") } else { part.name.clone() };
        if names.contains(&name) {
            let base = name.clone();
            name = (2..).map(|k| format!("{base} {k}")).find(|n| !names.contains(n)).expect("unbounded");
        }
        names.insert(name.clone());
        score.push(Line::Part { at: Time::default(), part: p, name });
        if let Some(instrument) = instrument(part) {
            score.push(Line::Instr { at: Time::default(), part: p, instrument });
        }
        let voices = part_notes(part, p, &played, &mut next_voice, &mut score, report);
        dynamics(part, &played, &voices, &mut score, report);
        pedal(part, p, &played, &mut score, report);
    }

    report.parts = doc.parts.len();
    report.voices = (next_voice - 1) as usize;
    report.notes = score.notes().count();
    score.sort_canonical();
    let violations = validate(&score);
    if violations.is_empty() { Ok(score) } else { Err(Error::Invalid(violations)) }
}

/// Measure indices in the order they are played: `|: … :|` sections repeat,
/// and a measure inside a volta plays only on the passes its numbers name.
fn play_order(ms: &[Measure], part: &str, report: &mut Report) -> Vec<usize> {
    let mut order = Vec::new();
    let mut i = 0;
    let mut section = 0; // where `:|` jumps back to
    let mut pass = 1;
    let limit = 20 * ms.len() + 20;
    while i < ms.len() {
        if order.len() > limit {
            report.add(Kind::Approximated, "repeat structure loops (stopped)", &Loc { part: part.into(), measure: String::new() });
            break;
        }
        let m = &ms[i];
        if !m.endings.is_empty() && !m.endings.contains(&pass) {
            i += 1;
            continue;
        }
        let last = order.last().copied();
        let jumped = last.is_some_and(|l| i <= l);
        if m.endings.is_empty() && pass > 1 && !jumped && last.is_some_and(|l| !ms[l].endings.is_empty()) {
            // Moved on past the last volta: a new section starts here.
            pass = 1;
            section = i;
        }
        if m.forward_repeat && pass == 1 {
            section = i;
        }
        order.push(i);
        match m.backward_repeat {
            Some(times) if pass < times => {
                pass += 1;
                i = section;
            }
            Some(_) => {
                pass = 1;
                section = i + 1;
                i += 1;
            }
            None => i += 1,
        }
    }
    order
}

/// Tempo (from any part), meter and key (from the first part), written only
/// where they change, with defaults at `@0`.
fn globals(doc: &Doc, played: &[(usize, Time)], score: &mut Score, report: &mut Report) {
    let first = &doc.parts[0];
    let mut tempo: BTreeMap<Time, (Time, u32)> = BTreeMap::new();
    let mut meter: BTreeMap<Time, (u32, u32)> = BTreeMap::new();
    let mut key: BTreeMap<Time, Key> = BTreeMap::new();
    for (pi, part) in doc.parts.iter().enumerate() {
        for &(i, start) in played {
            let loc = Loc { part: part.id.clone(), measure: part.measures[i].number.clone() };
            for &(at, e) in &part.measures[i].events {
                let at = start + at;
                match e {
                    Event::Tempo { unit, bpm } => {
                        tempo.entry(at).or_insert((unit, bpm));
                    }
                    Event::Meter { num, den } if pi == 0 => {
                        meter.insert(at, (num, den));
                    }
                    Event::Key(k) if pi == 0 => {
                        key.insert(at, k);
                    }
                    Event::Meter { num, den } => {
                        if meter.range(..=at).next_back().map(|x| *x.1) != Some((num, den)) {
                            report.add(Kind::Approximated, "a part has its own meter (the first part's is used)", &loc);
                        }
                    }
                    Event::Key(k)
                        if key.range(..=at).next_back().map(|x| *x.1) != Some(k) => {
                            report.add(Kind::Approximated, "a part has its own key (the first part's is used)", &loc);
                        }
                    _ => {}
                }
            }
        }
    }
    let zero = Time::default();
    let start_loc = Loc { part: first.id.clone(), measure: String::new() };
    tempo.entry(zero).or_insert_with(|| {
        report.add(Kind::Approximated, "no tempo at the start (quarter = 120 assumed)", &start_loc);
        (Time::new(1, 4), 120)
    });
    meter.entry(zero).or_insert_with(|| {
        report.add(Kind::Approximated, "no meter at the start (4/4 assumed)", &start_loc);
        (4, 4)
    });
    key.entry(zero).or_insert_with(|| {
        report.add(Kind::Approximated, "no key at the start (C major assumed)", &start_loc);
        Key { tonic: PitchClass { letter: Letter::C, acc: 0 }, mode: Mode::Major }
    });
    for (at, v) in changes(tempo) {
        score.push(Line::Tempo { at, unit: v.0, bpm: v.1 });
    }
    for (at, v) in changes(meter) {
        score.push(Line::Meter { at, num: v.0, den: v.1 });
    }
    for (at, key) in changes(key) {
        score.push(Line::Key { at, key });
    }
}

/// Drop entries equal to the previous one.
fn changes<T: PartialEq + Copy>(m: BTreeMap<Time, T>) -> Vec<(Time, T)> {
    let mut out: Vec<(Time, T)> = Vec::new();
    for (at, v) in m {
        if out.last().map(|x| x.1) != Some(v) {
            out.push((at, v));
        }
    }
    out
}

/// A GM program becomes the table's instrument name when there is one
/// (`gm 40` → `Violin`); piano is the default and gets no line.
fn instrument(part: &PartDoc) -> Option<Instrument> {
    match &part.instrument {
        None => None,
        Some(Instrument::Gm(p)) => match TABLE.iter().find(|i| i.gm == *p) {
            Some(i) if i.name == "Piano" => None,
            Some(i) => Some(Instrument::Named(i.name.to_string())),
            None => Some(Instrument::Gm(*p)),
        },
        Some(other) => Some(other.clone()),
    }
}

/// A note laid out in score time, before voice allocation.
struct PNote {
    at: Time,
    dur: Time,
    voice: String,
    staff: u32,
    pitch: Pitch,
    measure: String,
}

impl PNote {
    fn end(&self) -> Time {
        self.at + self.dur
    }
}

/// Lay out the part's notes, merge ties, split voices to keep invariant 5,
/// and write `voice` and note lines. Returns the part's Score IR voices.
fn part_notes(
    part: &PartDoc,
    p: Part,
    played: &[(usize, Time)],
    next_voice: &mut Voice,
    score: &mut Score,
    report: &mut Report,
) -> Vec<Voice> {
    let loc = |measure: &str| Loc { part: part.id.clone(), measure: measure.to_string() };

    // Lay out and merge ties, in time order.
    let mut notes: Vec<PNote> = Vec::new();
    let mut open: HashMap<(String, i32), usize> = HashMap::new();
    for &(i, start) in played {
        let m = &part.measures[i];
        let mut ms: Vec<_> = m.notes.iter().collect();
        ms.sort_by_key(|n| n.at);
        for n in ms {
            let at = start + n.at;
            let key = (n.voice.clone(), n.pitch.midi());
            if n.tie_stop {
                let found = open
                    .get(&key)
                    .copied()
                    .or_else(|| open.iter().find(|(k, _)| k.1 == key.1).map(|(_, &ix)| ix))
                    .filter(|&ix| notes[ix].end() == at);
                if let Some(ix) = found {
                    notes[ix].dur += n.dur;
                    let k = (notes[ix].voice.clone(), key.1);
                    if !n.tie_start {
                        open.remove(&k);
                    }
                    continue;
                }
                report.add(Kind::Approximated, "tie end without a matching start (new note)", &loc(&m.number));
            }
            notes.push(PNote { at, dur: n.dur, voice: n.voice.clone(), staff: n.staff, pitch: n.pitch, measure: m.number.clone() });
            if n.tie_start {
                open.insert(key, notes.len() - 1);
            } else {
                open.remove(&key);
            }
        }
    }

    // Group by MusicXML voice (numeric order when numbers).
    let mut by_voice: BTreeMap<(u64, String), Vec<PNote>> = BTreeMap::new();
    for n in notes {
        let k = (n.voice.parse::<u64>().unwrap_or(u64::MAX), n.voice.clone());
        by_voice.entry(k).or_default().push(n);
    }
    let staves = by_voice.values().flatten().map(|n| n.staff).max().unwrap_or(1);

    let mut voices = Vec::new();
    for (_, mut vnotes) in by_voice {
        // The voice's staff: where most of its notes are.
        let mut count: BTreeMap<u32, usize> = BTreeMap::new();
        for n in &vnotes {
            *count.entry(n.staff).or_default() += 1;
        }
        let staff = count.iter().max_by_key(|(s, c)| (**c, std::cmp::Reverse(**s))).map(|(s, _)| *s).unwrap_or(1);
        for n in vnotes.iter().filter(|n| n.staff != staff) {
            report.add(Kind::Skipped, "cross-staff note (printed on its voice's staff)", &loc(&n.measure));
        }
        let staff_name = (staves > 1).then(|| format!("staff{staff}"));

        // Unisons doubled inside one voice: keep the longer.
        vnotes.sort_by(|a, b| a.at.cmp(&b.at).then(a.pitch.cmp(&b.pitch)).then(b.dur.cmp(&a.dur)));
        let before = vnotes.len();
        let mut seen = BTreeSet::new();
        let mut kept = Vec::with_capacity(before);
        for n in vnotes {
            if seen.insert((n.at, n.pitch.midi())) {
                kept.push(n);
            } else {
                report.add(Kind::Approximated, "the same pitch twice at once in one voice (merged)", &loc(&n.measure));
            }
        }

        // Lanes: lane 0 is the voice; a note that cannot join it (overlap, or
        // a chord note of another length) goes to the first lane it fits.
        struct Lane {
            voice: Voice,
            at: Time,
            dur: Time,
            end: Time,
        }
        let mut lanes: Vec<Lane> = Vec::new();
        for n in kept {
            let fits = |l: &Lane| n.at >= l.end || (n.at == l.at && n.dur == l.dur);
            let idx = match lanes.iter().position(fits) {
                Some(i) => i,
                None => {
                    lanes.push(Lane { voice: *next_voice, at: n.at, dur: n.dur, end: Time::default() });
                    score.push(Line::Voice { at: Time::default(), voice: *next_voice, part: p, staff: staff_name.clone() });
                    voices.push(*next_voice);
                    *next_voice += 1;
                    lanes.len() - 1
                }
            };
            if idx > 0 {
                let reason = if n.at == lanes[0].at {
                    "chord note of a different length"
                } else {
                    "overlaps the previous note of its voice"
                };
                report.add(Kind::Split, reason, &loc(&n.measure));
            }
            let lane = &mut lanes[idx];
            if !(n.at == lane.at && n.dur == lane.dur && lane.end > Time::default()) {
                lane.at = n.at;
                lane.dur = n.dur;
            }
            lane.end = lane.end.max(n.end());
            score.push(Line::Note(Note { at: n.at, dur: n.dur, voice: lane.voice, pitch: n.pitch, vel: DEFAULT_VEL }));
        }
    }
    voices
}

/// Dynamic marks and hairpins → `dyn` lines for every voice of the part.
fn dynamics(part: &PartDoc, played: &[(usize, Time)], voices: &[Voice], score: &mut Score, report: &mut Report) {
    let mut marks: Vec<(Time, u8)> = Vec::new();
    let mut wedges: Vec<(Time, Wedge, String)> = Vec::new();
    for &(i, start) in played {
        let m = &part.measures[i];
        for &(at, e) in &m.events {
            match e {
                Event::Dynamic(l) => marks.push((start + at, l)),
                Event::Wedge(w) => wedges.push((start + at, w, m.number.clone())),
                _ => {}
            }
        }
    }
    if marks.is_empty() && wedges.is_empty() {
        return;
    }
    marks.sort_by_key(|m| m.0);
    let level_at = |t: Time| marks.iter().rev().find(|m| m.0 <= t).map_or(START_LEVEL, |m| m.1);

    let mut points: Vec<(Time, u8)> = vec![(Time::default(), START_LEVEL)];
    let step = Time::new(RAMP_STEP.0, RAMP_STEP.1);
    for (k, &(t0, w, ref measure)) in wedges.iter().enumerate() {
        if w == Wedge::Stop {
            continue;
        }
        let Some(&(t1, _, _)) = wedges[k + 1..].iter().find(|x| x.1 == Wedge::Stop && x.0 > t0) else {
            report.add(Kind::Approximated, "hairpin without an end (ignored)", &Loc { part: part.id.clone(), measure: measure.clone() });
            continue;
        };
        let from = i32::from(level_at(t0));
        let up = w == Wedge::Crescendo;
        let target = marks
            .iter()
            .find(|m| m.0 >= t1)
            .map(|m| i32::from(m.1))
            .filter(|&l| if up { l > from } else { l < from })
            .unwrap_or(if up { from + RAMP_DEFAULT } else { from - RAMP_DEFAULT })
            .clamp(1, 127);
        let span = t1 - t0;
        let mut t = t0 + step;
        while t < t1 {
            let frac = (t - t0) / span;
            let l = from + ((target - from) as f64 * (*frac.numer() as f64 / *frac.denom() as f64)).round() as i32;
            points.push((t, l.clamp(0, 127) as u8));
            t += step;
        }
        points.push((t1, target as u8));
    }
    // Marks win over ramp points at the same time.
    points.extend(marks.iter().copied());
    points.sort_by_key(|p| p.0); // stable: later pushes stay later
    let mut levels: Vec<(Time, u8)> = Vec::new();
    for (t, l) in points {
        match levels.last_mut() {
            Some(last) if last.0 == t => last.1 = l,
            _ => levels.push((t, l)),
        }
    }
    levels.dedup_by(|b, a| a.1 == b.1);
    for &v in voices {
        for &(at, level) in &levels {
            score.push(Line::Dyn { at, voice: v, level });
        }
    }
}

/// Pedal marks → `pedal` lines: start / change while down re-pedals, a stop
/// while up is dropped.
fn pedal(part: &PartDoc, p: Part, played: &[(usize, Time)], score: &mut Score, report: &mut Report) {
    let mut events: Vec<(Time, Pedal, String)> = Vec::new();
    for &(i, start) in played {
        let m = &part.measures[i];
        for &(at, e) in &m.events {
            if let Event::Pedal(x) = e {
                events.push((start + at, x, m.number.clone()));
            }
        }
    }
    events.sort_by_key(|e| e.0);
    let mut down = false;
    let mut k = 0;
    while k < events.len() {
        let t = events[k].0;
        let same: Vec<_> = events[k..].iter().take_while(|e| e.0 == t).collect();
        k += same.len();
        let ends_down = same.last().map(|e| e.1) != Some(Pedal::Stop);
        let lifted = same.iter().any(|e| matches!(e.1, Pedal::Stop | Pedal::Change));
        let line = match (down, ends_down) {
            (true, true) if lifted || same.iter().any(|e| e.1 == Pedal::Start) => Some(true),
            (true, false) => Some(false),
            (false, true) => Some(true),
            (false, false) => {
                report.add(Kind::Approximated, "pedal release while up (dropped)", &Loc { part: part.id.clone(), measure: same[0].2.clone() });
                None
            }
            _ => None,
        };
        if let Some(d) = line {
            score.push(Line::Pedal { at: t, part: p, down: d });
        }
        down = ends_down;
    }
}
