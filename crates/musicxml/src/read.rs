//! MusicXML text → [`Doc`]: per part, per measure, the notes and the events
//! that matter for sound, with times relative to the measure start. Nothing
//! here knows about repeats or Score IR voices; `build` does that.

use crate::{Error, Kind, Loc, Report};
use calliope::scoreir::{DEFAULT_VEL, Instrument, Key, Letter, Mode, Pitch, PitchClass, Time};
use std::collections::HashMap;
use num_rational::Ratio;
use roxmltree::Node;

/// Position inside a measure, in whole notes. Signed: `<backup>` and
/// `<offset>` move backwards, and a broken file may move before the start.
type Pos = Ratio<i64>;

pub struct Doc {
    pub parts: Vec<PartDoc>,
}

pub struct PartDoc {
    pub id: String,
    pub name: String,
    /// From `<midi-instrument>`; `None` = the default (Piano).
    pub instrument: Option<Instrument>,
    pub measures: Vec<Measure>,
}

#[derive(Default)]
pub struct Measure {
    pub number: String,
    /// The furthest position reached in the measure.
    pub len: Time,
    pub notes: Vec<MNote>,
    /// Sorted by time.
    pub events: Vec<(Time, Event)>,
    /// `|:` at the start of this measure.
    pub forward_repeat: bool,
    /// `:|` at the end of this measure: total number of plays (usually 2).
    pub backward_repeat: Option<u32>,
    /// Volta numbers this measure belongs to (empty: not in an ending).
    pub endings: Vec<u32>,
}

pub struct MNote {
    /// Onset, relative to the measure start.
    pub at: Time,
    pub dur: Time,
    pub voice: String,
    pub staff: u32,
    /// Sounding pitch (transposition applied).
    pub pitch: Pitch,
    pub tie_start: bool,
    pub tie_stop: bool,
    /// Velocity (accents raise it from the default).
    pub vel: u8,
    /// Articulation: the note sounds for this fraction of its written length
    /// (staccato 1/2).
    pub len: Option<Time>,
    pub ornament: Option<Ornament>,
    /// `<arpeggiate>`: `Some(true)` rolls top down.
    pub arpeggio: Option<bool>,
    /// A grace note given time by its main note.
    pub grace: bool,
}

/// An ornament, turned into notes by `build` (it needs the key signature to
/// spell the neighbour notes). Accidentals come from `<accidental-mark>`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Ornament {
    Trill { upper: Option<i8> },
    /// `upper: true` is MusicXML's `inverted-mordent` (principal, upper, principal).
    Mordent { upper: bool, acc: Option<i8> },
    /// `inverted: false`: upper, principal, lower, principal.
    Turn { inverted: bool, upper: Option<i8>, lower: Option<i8> },
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Event {
    Tempo { unit: Time, bpm: u32 },
    Meter { num: u32, den: u32 },
    Key(Key),
    Dynamic(u8),
    Wedge(Wedge),
    Pedal(Pedal),
    /// A fermata on a note or rest lasting this long.
    Fermata(Time),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wedge {
    Crescendo,
    Diminuendo,
    Stop,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pedal {
    Start,
    Stop,
    Change,
}

/// `dyn` level of each dynamic mark. Chosen inside the LilyPond back end's
/// bands (`targets.md` §5.4) so the preview prints the same mark back.
pub const LEVELS: [(&str, u8); 8] =
    [("ppp", 20), ("pp", 28), ("p", 40), ("mp", 56), ("mf", 72), ("f", 88), ("ff", 104), ("fff", 120)];

pub fn read(text: &str, report: &mut Report) -> Result<Doc, Error> {
    let doc = roxmltree::Document::parse_with_options(
        text,
        roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() },
    )
    .map_err(|e| Error::Xml(e.to_string()))?;
    let root = doc.root_element();
    match root.tag_name().name() {
        "score-partwise" => {}
        "score-timewise" => return Err(Error::Unsupported("timewise scores (convert to partwise)".into())),
        other => return Err(Error::Unsupported(format!("root element <{other}> is not a MusicXML score"))),
    }

    // <part-list>: names and MIDI instruments.
    let mut parts = Vec::new();
    for sp in root.descendants().filter(|n| n.has_tag_name("score-part")) {
        let id = sp.attribute("id").unwrap_or_default().to_string();
        let name = text_of(sp, "part-name").unwrap_or_default().trim().to_string();
        let instrument = sp.children().find(|n| n.has_tag_name("midi-instrument")).and_then(|mi| {
            if num::<u32>(mi, "midi-channel") == Some(10) {
                Some(Instrument::Drums)
            } else {
                num::<u32>(mi, "midi-program").filter(|p| (1..=128).contains(p)).map(|p| Instrument::Gm((p - 1) as u8))
            }
        });
        parts.push(PartDoc { id, name, instrument, measures: Vec::new() });
    }

    for part in root.children().filter(|n| n.has_tag_name("part")) {
        let id = part.attribute("id").unwrap_or_default();
        let Some(pd) = parts.iter_mut().find(|p| p.id == id) else {
            return Err(Error::Unsupported(format!("<part id=\"{id}\"> is not in the part list")));
        };
        read_part(part, pd, report);
    }
    parts.retain(|p| !p.measures.is_empty());
    if parts.is_empty() {
        return Err(Error::Unsupported("the score has no parts with measures".into()));
    }
    Ok(Doc { parts })
}

/// State that carries from measure to measure within a part.
struct PartState {
    divisions: i64,
    /// `<transpose>`: written → sounding.
    chromatic: i32,
    diatonic: i32,
    octave_change: i32,
    ending: Option<Vec<u32>>,
}

fn read_part(part: Node, pd: &mut PartDoc, report: &mut Report) {
    let mut st = PartState { divisions: 1, chromatic: 0, diatonic: 0, octave_change: 0, ending: None };
    for m in part.children().filter(|n| n.has_tag_name("measure")) {
        let loc = Loc { part: pd.id.clone(), measure: m.attribute("number").unwrap_or("?").to_string() };
        let measure = read_measure(m, &mut st, &loc, report);
        pd.measures.push(measure);
    }
}

fn read_measure(m: Node, st: &mut PartState, loc: &Loc, report: &mut Report) -> Measure {
    let mut out = Measure { number: loc.measure.clone(), ..Measure::default() };
    let mut cursor = Pos::from_integer(0);
    let mut furthest = Pos::from_integer(0);
    let mut last_onset = Pos::from_integer(0);
    let mut events: Vec<(Pos, Event)> = Vec::new();
    let mut notes: Vec<(Pos, Pos, MNote)> = Vec::new();
    let mut ending_stops = false;
    let mut graces: HashMap<String, Vec<Grace>> = HashMap::new();
    // Time the current main note lent to its grace notes; its chord notes
    // start that much later too.
    let mut chord_shift = Pos::from_integer(0);

    for child in m.children().filter(Node::is_element) {
        match child.tag_name().name() {
            "attributes" => read_attributes(child, st, cursor, &mut events, loc, report),
            "note" => {
                let is_chord = child.children().any(|n| n.has_tag_name("chord"));
                let voice = text_of(child, "voice").unwrap_or("1").trim().to_string();
                if let Some(g) = child.children().find(|n| n.has_tag_name("grace")) {
                    // Kept until the next note of the voice, which lends it time.
                    if let Some(pitch) = read_pitch(child, st, loc, report) {
                        graces.entry(voice).or_default().push(Grace {
                            pitch,
                            chord: is_chord,
                            slash: g.attribute("slash") == Some("yes"),
                            steal: g.attribute("steal-time-following").and_then(|v| v.parse::<i64>().ok()),
                        });
                    }
                    continue;
                }
                let written = Pos::new(num::<i64>(child, "duration").unwrap_or(0), 4 * st.divisions);
                let marks = note_marks(child, loc, report);
                let is_rest = child.children().any(|n| n.has_tag_name("rest"));
                let is_cue = child.children().any(|n| n.has_tag_name("cue"));
                let base = if is_chord { last_onset } else { cursor };
                if !is_chord {
                    last_onset = cursor;
                    cursor += written;
                    furthest = furthest.max(cursor);
                }
                if marks.fermata && !is_cue && !is_chord {
                    events.push((base, Event::Fermata(to_time(written))));
                }
                if is_cue {
                    report.add(Kind::Skipped, "cue note (not played)", loc);
                    continue;
                }
                if is_rest {
                    continue;
                }
                if child.children().any(|n| n.has_tag_name("unpitched")) {
                    report.add(Kind::Skipped, "unpitched (percussion) note", loc);
                    continue;
                }
                let Some(pitch) = read_pitch(child, st, loc, report) else { continue };
                if written <= Pos::from_integer(0) {
                    report.add(Kind::Skipped, "note without a duration", loc);
                    continue;
                }
                // Grace notes before this note take time from its start.
                if !is_chord {
                    chord_shift = Pos::from_integer(0);
                    if let Some(gs) = graces.remove(&voice) {
                        chord_shift = place_graces(&gs, base, written, &voice, child, &mut notes, loc, report);
                    }
                }
                let (onset, dur) = (base + chord_shift, written - chord_shift);
                let tie = |kind: &str| {
                    child.children().any(|n| n.has_tag_name("tie") && n.attribute("type") == Some(kind))
                };
                let note = MNote {
                    at: Time::default(),
                    dur: Time::default(),
                    voice,
                    staff: num::<u32>(child, "staff").unwrap_or(1),
                    pitch,
                    tie_start: tie("start"),
                    tie_stop: tie("stop"),
                    vel: marks.vel.unwrap_or(DEFAULT_VEL),
                    len: marks.len,
                    ornament: marks.ornament,
                    arpeggio: marks.arpeggio,
                    grace: false,
                };
                notes.push((onset, dur, note));
            }
            "backup" => cursor -= Pos::new(num::<i64>(child, "duration").unwrap_or(0), 4 * st.divisions),
            "forward" => cursor += Pos::new(num::<i64>(child, "duration").unwrap_or(0), 4 * st.divisions),
            "direction" => {
                let offset = Pos::new(num::<i64>(child, "offset").unwrap_or(0), 4 * st.divisions);
                read_direction(child, cursor + offset, &mut events, loc, report);
            }
            "sound" => read_sound(child, cursor, &mut events, false, loc, report),
            "barline" => {
                for r in child.children().filter(|n| n.has_tag_name("repeat")) {
                    match r.attribute("direction") {
                        Some("forward") => out.forward_repeat = true,
                        Some("backward") => {
                            let times = r.attribute("times").and_then(|t| t.parse().ok()).unwrap_or(2);
                            out.backward_repeat = Some(times);
                        }
                        _ => {}
                    }
                }
                for e in child.children().filter(|n| n.has_tag_name("ending")) {
                    match e.attribute("type") {
                        Some("start") => {
                            let numbers: Vec<u32> = e
                                .attribute("number")
                                .unwrap_or("1")
                                .split([',', ' '])
                                .filter_map(|s| s.trim().parse().ok())
                                .collect();
                            st.ending = Some(numbers);
                        }
                        Some("stop" | "discontinue") => ending_stops = true,
                        _ => {}
                    }
                }
                for tag in ["segno", "coda", "fermata"] {
                    if child.children().any(|n| n.has_tag_name(tag)) {
                        report.add(Kind::Skipped, format!("barline {tag}"), loc);
                    }
                }
            }
            "print" | "harmony" | "figured-bass" | "bookmark" | "link" | "grouping" | "listening" => {
                if child.tag_name().name() == "harmony" {
                    report.add(Kind::Skipped, "chord symbol (<harmony>)", loc);
                }
            }
            other => report.add(Kind::Skipped, format!("<{other}> in a measure"), loc),
        }
        furthest = furthest.max(cursor);
    }

    out.endings = st.ending.clone().unwrap_or_default();
    if ending_stops {
        st.ending = None;
    }
    for _ in graces.values().flatten() {
        report.add(Kind::Skipped, "grace note with no note after it in the measure", loc);
    }

    out.len = to_time(furthest);
    share_chord_articulations(&mut notes);
    for (onset, dur, mut n) in notes {
        if onset < Pos::from_integer(0) {
            report.add(Kind::Approximated, "note before the measure start (moved to it)", loc);
        }
        n.at = to_time(onset);
        n.dur = to_time(dur);
        out.notes.push(n);
    }
    events.sort_by_key(|e| e.0);
    out.events = events.into_iter().map(|(p, e)| (to_time(p), e)).collect();
    out
}

fn read_attributes(a: Node, st: &mut PartState, at: Pos, events: &mut Vec<(Pos, Event)>, loc: &Loc, report: &mut Report) {
    if let Some(d) = num::<i64>(a, "divisions").filter(|&d| d > 0) {
        st.divisions = d;
    }
    for k in a.children().filter(|n| n.has_tag_name("key")) {
        let Some(fifths) = num::<i32>(k, "fifths") else {
            report.add(Kind::Skipped, "non-traditional key signature", loc);
            continue;
        };
        let mode = match text_of(k, "mode").map(str::trim) {
            None | Some("major") | Some("none") => Mode::Major,
            Some("minor") => Mode::Minor,
            Some(other) => {
                report.add(Kind::Approximated, format!("key mode `{other}` (read as major)"), loc);
                Mode::Major
            }
        };
        match key_of(fifths, mode) {
            Some(key) => events.push((at, Event::Key(key))),
            None => report.add(Kind::Skipped, format!("key with {fifths} fifths"), loc),
        }
    }
    for t in a.children().filter(|n| n.has_tag_name("time")) {
        if t.children().any(|n| n.has_tag_name("senza-misura")) {
            report.add(Kind::Skipped, "senza misura", loc);
            continue;
        }
        let beats = text_of(t, "beats").unwrap_or("4");
        let num: Option<u32> = beats.split('+').map(|b| b.trim().parse::<u32>().ok()).sum();
        if beats.contains('+') {
            report.add(Kind::Approximated, "composite meter (beats added up)", loc);
        }
        let den = text_of(t, "beat-type").and_then(|s| s.trim().parse::<u32>().ok());
        match (num, den) {
            (Some(num), Some(den)) if num > 0 && calliope::scoreir::METER_DENOMINATORS.contains(&den) => {
                events.push((at, Event::Meter { num, den }));
            }
            _ => report.add(Kind::Skipped, format!("time signature {beats}/?"), loc),
        }
    }
    for tr in a.children().filter(|n| n.has_tag_name("transpose")) {
        st.chromatic = num::<i32>(tr, "chromatic").unwrap_or(0);
        st.diatonic = num::<i32>(tr, "diatonic").unwrap_or(0);
        st.octave_change = num::<i32>(tr, "octave-change").unwrap_or(0);
    }
}

fn read_direction(d: Node, at: Pos, events: &mut Vec<(Pos, Event)>, loc: &Loc, report: &mut Report) {
    let mut has_metronome = false;
    for dt in d.children().filter(|n| n.has_tag_name("direction-type")) {
        for x in dt.children().filter(Node::is_element) {
            match x.tag_name().name() {
                "metronome" => match metronome(x) {
                    Some(e) => {
                        events.push((at, e));
                        has_metronome = true;
                    }
                    None => report.add(Kind::Skipped, "metronome mark without a number", loc),
                },
                "dynamics" => {
                    for mark in x.children().filter(Node::is_element) {
                        let name = mark.tag_name().name();
                        match dynamic_level(name) {
                            Some((level, exact)) => {
                                events.push((at, Event::Dynamic(level)));
                                if !exact {
                                    report.add(Kind::Approximated, format!("dynamic `{name}` (as a level)"), loc);
                                }
                            }
                            None => report.add(Kind::Skipped, format!("dynamic `{name}`"), loc),
                        }
                    }
                }
                "wedge" => {
                    let w = match x.attribute("type") {
                        Some("crescendo") => Some(Wedge::Crescendo),
                        Some("diminuendo") => Some(Wedge::Diminuendo),
                        Some("stop") => Some(Wedge::Stop),
                        _ => None,
                    };
                    if let Some(w) = w {
                        events.push((at, Event::Wedge(w)));
                    }
                }
                "pedal" => {
                    let p = match x.attribute("type") {
                        Some("start" | "resume") => Some(Pedal::Start),
                        Some("stop" | "discontinue") => Some(Pedal::Stop),
                        Some("change") => Some(Pedal::Change),
                        _ => None, // continue
                    };
                    if let Some(p) = p {
                        events.push((at, Event::Pedal(p)));
                    }
                }
                // Pitches under an 8va line are already the sounding pitches.
                "octave-shift" => report.add(Kind::Skipped, "8va line (notation only; pitches already sound)", loc),
                other => report.add(Kind::Skipped, format!("direction <{other}>"), loc),
            }
        }
    }
    for s in d.children().filter(|n| n.has_tag_name("sound")) {
        read_sound(s, at, events, has_metronome, loc, report);
    }
}

/// `<sound tempo="…">` (quarter notes per minute), unless a metronome mark
/// at the same place already gave the tempo with its own unit.
fn read_sound(s: Node, at: Pos, events: &mut Vec<(Pos, Event)>, has_metronome: bool, loc: &Loc, report: &mut Report) {
    for jump in ["dacapo", "dalsegno", "tocoda", "fine"] {
        if s.attribute(jump).is_some() {
            report.add(Kind::Skipped, format!("jump `{jump}` (not followed; only |: :| repeats are)"), loc);
        }
    }
    if has_metronome {
        return;
    }
    if let Some(bpm) = s.attribute("tempo").and_then(|t| t.parse::<f64>().ok()).filter(|b| *b > 0.0) {
        events.push((at, Event::Tempo { unit: Time::new(1, 4), bpm: bpm.round().max(1.0) as u32 }));
    }
}

fn metronome(x: Node) -> Option<Event> {
    let unit = match text_of(x, "beat-unit")?.trim() {
        "breve" => Time::new(2, 1),
        "whole" => Time::new(1, 1),
        "half" => Time::new(1, 2),
        "quarter" => Time::new(1, 4),
        "eighth" => Time::new(1, 8),
        "16th" => Time::new(1, 16),
        "32nd" => Time::new(1, 32),
        "64th" => Time::new(1, 64),
        _ => return None,
    };
    let dots = x.children().filter(|n| n.has_tag_name("beat-unit-dot")).count() as u32;
    let unit = unit * Time::new(2u64.pow(dots + 1) - 1, 2u64.pow(dots));
    // "120", "c. 120", "120-126": the first number.
    let text = text_of(x, "per-minute")?;
    let digits: String = text.chars().skip_while(|c| !c.is_ascii_digit()).take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    let bpm = digits.parse::<f64>().ok().filter(|b| *b > 0.0)?;
    Some(Event::Tempo { unit, bpm: bpm.round().max(1.0) as u32 })
}

/// Level of a dynamic mark, and whether that level is the mark's meaning
/// (`false` for accents like `sfz`, read as a level).
fn dynamic_level(name: &str) -> Option<(u8, bool)> {
    if let Some(&(_, l)) = LEVELS.iter().find(|(n, _)| *n == name) {
        return Some((l, true));
    }
    match name {
        "pppp" | "ppppp" | "pppppp" => Some((12, false)),
        "ffff" | "fffff" | "ffffff" => Some((127, false)),
        "sf" | "sfz" | "sffz" | "fz" | "rf" | "rfz" | "sfzp" => Some((88, false)),
        "fp" | "sfp" | "sfpp" => Some((40, false)),
        "pf" => Some((88, false)),
        "n" => Some((1, false)),
        _ => None,
    }
}

/// MusicXML usually marks a chord's staccato or accent on one of its notes;
/// it applies to the whole chord (same voice and onset, grace notes apart).
fn share_chord_articulations(notes: &mut [(Pos, Pos, MNote)]) {
    let mut chords: HashMap<(String, Pos), (Option<Time>, u8)> = HashMap::new();
    for (at, _, n) in notes.iter().filter(|x| !x.2.grace) {
        let e = chords.entry((n.voice.clone(), *at)).or_insert((None, DEFAULT_VEL));
        if let Some(l) = n.len {
            e.0 = Some(e.0.map_or(l, |o| o.min(l)));
        }
        e.1 = e.1.max(n.vel);
    }
    for (at, _, n) in notes.iter_mut().filter(|x| !x.2.grace) {
        let (len, vel) = chords[&(n.voice.clone(), *at)];
        n.len = len;
        n.vel = vel;
    }
}

fn to_time(p: Pos) -> Time {
    if *p.numer() <= 0 { Time::default() } else { Time::new(*p.numer() as u64, *p.denom() as u64) }
}

/// A grace note waiting for the note it belongs to.
struct Grace {
    pitch: Pitch,
    /// Sounds with the previous grace note.
    chord: bool,
    /// Slashed: an acciaccatura (quick); unslashed: an appoggiatura.
    slash: bool,
    /// `steal-time-following`, in percent of the main note.
    steal: Option<i64>,
}

/// Place grace notes at the start of a main note at `at` lasting `dur`;
/// returns the time they take from it.
///
/// - `steal-time-following` given: that share of the main note.
/// - one unslashed grace note (appoggiatura): half the main note, two thirds
///   if the main note is dotted.
/// - otherwise (acciaccaturas, groups): a 32nd each, at most half the main
///   note in total.
#[allow(clippy::too_many_arguments)]
fn place_graces(
    gs: &[Grace],
    at: Pos,
    dur: Pos,
    voice: &str,
    main: Node,
    notes: &mut Vec<(Pos, Pos, MNote)>,
    loc: &Loc,
    report: &mut Report,
) -> Pos {
    // Chorded grace notes sound together: one event each.
    let mut events: Vec<Vec<Pitch>> = Vec::new();
    for g in gs {
        match events.last_mut() {
            Some(e) if g.chord => e.push(g.pitch),
            _ => events.push(vec![g.pitch]),
        }
    }
    let k = events.len() as i64;
    let total = if let Some(pct) = gs[0].steal {
        dur * Pos::new(pct.clamp(1, 90), 100)
    } else if k == 1 && !gs[0].slash {
        report.add(Kind::Realized, "appoggiatura (takes half the main note)", loc);
        if *dur.numer() % 3 == 0 { dur * Pos::new(2, 3) } else { dur / 2 }
    } else {
        (Pos::new(1, 32) * k).min(dur / 2)
    };
    if k > 1 || gs[0].slash || gs[0].steal.is_some() {
        for _ in gs {
            report.add(Kind::Realized, "grace note (a 32nd taken from the next note)", loc);
        }
    }
    let each = total / k;
    let staff = num::<u32>(main, "staff").unwrap_or(1);
    for (i, ev) in events.iter().enumerate() {
        for &pitch in ev {
            let note = MNote {
                at: Time::default(),
                dur: Time::default(),
                voice: voice.to_string(),
                staff,
                pitch,
                tie_start: false,
                tie_stop: false,
                vel: DEFAULT_VEL,
                len: None,
                ornament: None,
                arpeggio: None,
                grace: true,
            };
            notes.push((at + each * i as i64, each, note));
        }
    }
    total
}

/// What a note's `<notations>` change about how it sounds.
#[derive(Default)]
struct Marks {
    len: Option<Time>,
    vel: Option<u8>,
    ornament: Option<Ornament>,
    arpeggio: Option<bool>,
    fermata: bool,
}

/// Read `<notations>`: articulations, ornaments, arpeggios and fermatas are
/// realized; everything else (slurs, fingering, …) is counted as skipped.
/// Ties and tuplets are handled elsewhere.
fn note_marks(note: Node, loc: &Loc, report: &mut Report) -> Marks {
    let mut m = Marks::default();
    for n in note.children().filter(|n| n.has_tag_name("notations")) {
        for x in n.children().filter(Node::is_element) {
            match x.tag_name().name() {
                "tied" | "tuplet" => {}
                "articulations" => {
                    for a in x.children().filter(Node::is_element) {
                        let name = a.tag_name().name();
                        let (len, vel, what) = match name {
                            "staccato" => (Some(Time::new(1, 2)), None, "staccato (half length)"),
                            "staccatissimo" | "spiccato" => (Some(Time::new(1, 4)), None, "staccatissimo (quarter length)"),
                            "detached-legato" => (Some(Time::new(3, 4)), None, "portato (three quarters length)"),
                            "tenuto" => (None, None, "tenuto (full length)"),
                            "accent" => (None, Some(100), "accent (velocity 100)"),
                            "strong-accent" => (None, Some(110), "strong accent (velocity 110)"),
                            _ => {
                                report.add(Kind::Skipped, format!("articulations `{name}`"), loc);
                                continue;
                            }
                        };
                        if let Some(l) = len {
                            m.len = Some(m.len.map_or(l, |old| old.min(l)));
                        }
                        if let Some(v) = vel {
                            m.vel = Some(m.vel.map_or(v, |old| old.max(v)));
                        }
                        report.add(Kind::Realized, what, loc);
                    }
                }
                "ornaments" => {
                    let mut above = None;
                    let mut below = None;
                    for a in x.children().filter(|c| c.has_tag_name("accidental-mark")) {
                        let acc = a.text().and_then(|t| accidental_value(t.trim()));
                        if a.attribute("placement") == Some("below") { below = acc } else { above = acc }
                    }
                    for o in x.children().filter(Node::is_element) {
                        let name = o.tag_name().name();
                        let (orn, what) = match name {
                            "accidental-mark" | "wavy-line" => continue,
                            "trill-mark" => (Ornament::Trill { upper: above }, "trill (32nds with the upper neighbour)"),
                            "mordent" => (Ornament::Mordent { upper: false, acc: below.or(above) }, "mordent"),
                            "inverted-mordent" => (Ornament::Mordent { upper: true, acc: above.or(below) }, "inverted mordent"),
                            "turn" | "delayed-turn" => {
                                (Ornament::Turn { inverted: false, upper: above, lower: below }, "turn (four equal notes)")
                            }
                            "inverted-turn" | "delayed-inverted-turn" => {
                                (Ornament::Turn { inverted: true, upper: above, lower: below }, "inverted turn")
                            }
                            _ => {
                                report.add(Kind::Skipped, format!("ornaments `{name}`"), loc);
                                continue;
                            }
                        };
                        m.ornament = Some(orn);
                        report.add(Kind::Realized, what, loc);
                    }
                }
                "arpeggiate" => {
                    m.arpeggio = Some(x.attribute("direction") == Some("down"));
                }
                "fermata" => {
                    m.fermata = true;
                    report.add(Kind::Realized, "fermata (tempo halved for the note)", loc);
                }
                "technical" => {
                    for a in x.children().filter(Node::is_element) {
                        report.add(Kind::Skipped, format!("technical `{}`", a.tag_name().name()), loc);
                    }
                }
                other => report.add(Kind::Skipped, format!("notation `{other}`"), loc),
            }
        }
    }
    m
}

fn accidental_value(name: &str) -> Option<i8> {
    match name {
        "sharp" => Some(1),
        "natural" => Some(0),
        "flat" => Some(-1),
        "double-sharp" | "sharp-sharp" => Some(2),
        "flat-flat" | "double-flat" => Some(-2),
        _ => None,
    }
}

fn read_pitch(note: Node, st: &PartState, loc: &Loc, report: &mut Report) -> Option<Pitch> {
    let p = note.children().find(|n| n.has_tag_name("pitch"))?;
    let letter = text_of(p, "step").and_then(|s| Letter::from_char(s.trim().chars().next()?))?;
    let alter_f: f64 = text_of(p, "alter").and_then(|s| s.trim().parse().ok()).unwrap_or(0.0);
    if alter_f.fract() != 0.0 {
        report.add(Kind::Approximated, "microtonal alter (rounded)", loc);
    }
    let alter = alter_f.round() as i32;
    let octave: i32 = num(p, "octave")?;

    // Written → sounding: move `diatonic` letters and `chromatic` semitones.
    let (letter, alter, octave) = if st.chromatic != 0 || st.diatonic != 0 || st.octave_change != 0 {
        let step = octave * 7 + letter as i32 + st.diatonic + 7 * st.octave_change;
        let (o, l) = (step.div_euclid(7), Letter::ALL[step.rem_euclid(7) as usize]);
        let written = 12 * (octave + 1) + letter.semitone() + alter;
        let target = written + st.chromatic + 12 * st.octave_change;
        (l, target - (12 * (o + 1) + l.semitone()), o)
    } else {
        (letter, alter, octave)
    };
    match (i8::try_from(alter), i8::try_from(octave)) {
        (Ok(a), Ok(o)) if PitchClass::new(letter, a).is_some() => Pitch::new(letter, a, o),
        _ => {
            report.add(Kind::Skipped, "pitch with more than two accidentals", loc);
            None
        }
    }
}

/// Key signature from `<fifths>` and mode: `0` major = C, `-3` major = Eb,
/// `0` minor = A.
pub fn key_of(fifths: i32, mode: Mode) -> Option<Key> {
    if !(-7..=7).contains(&fifths) {
        return None;
    }
    // Tonic on the circle of fifths from F: F C G D A E B, then sharps/flats.
    const ORDER: [Letter; 7] = [Letter::F, Letter::C, Letter::G, Letter::D, Letter::A, Letter::E, Letter::B];
    let i = fifths + 1 + if mode == Mode::Minor { 3 } else { 0 };
    let letter = ORDER[i.rem_euclid(7) as usize];
    let acc = i8::try_from(i.div_euclid(7)).ok()?;
    Some(Key { tonic: PitchClass::new(letter, acc)?, mode })
}

fn text_of<'a>(n: Node<'a, '_>, tag: &str) -> Option<&'a str> {
    n.children().find(|c| c.has_tag_name(tag)).and_then(|c| c.text())
}

fn num<T: std::str::FromStr>(n: Node, tag: &str) -> Option<T> {
    text_of(n, tag).and_then(|s| s.trim().parse().ok())
}
