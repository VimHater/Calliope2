//! `targets::perform`: tempo map, pedal spans, levels, and the event list.

use calliope::scoreir::{Instrument, Time, parse};
use calliope::targets::TargetError;
use calliope::targets::perform::{
    PedalSpan, PerfKind, Performance, Seconds, StepFn, TempoMap, levels, pedal_spans, perform,
};

/// Part 1 "Piano" with voices 1 and 2.
const HEADER: &str = concat!(
    "@0 tempo 1/4 = 120\n@0 meter 4/4\n@0 key C major\n",
    "@0 part 1 \"Piano\"\n@0 voice 1 1\n@0 voice 2 1\n",
);

const GLOBALS: &str = "@0 tempo 1/4 = 120\n@0 meter 4/4\n@0 key C major\n";

fn t(n: u64, d: u64) -> Time {
    Time::new(n, d)
}

fn perf(body: &str) -> Performance {
    perform(&parse(&format!("{HEADER}{body}")).unwrap()).unwrap()
}

/// Events of group `g` without the `Instrument` at @0, as `(at, kind)`.
fn events(p: &Performance, g: usize) -> Vec<(Time, PerfKind)> {
    p.events
        .iter()
        .filter(|e| e.group == g && !(e.kind == PerfKind::Instrument && e.at == t(0, 1)))
        .map(|e| (e.at, e.kind))
        .collect()
}

use PerfKind::{NoteOff, NoteOn, Pedal};

#[test]
fn tempo_map() {
    let s = parse("@0 tempo 1/4 = 120\n@0 meter 4/4\n@0 key C major\n@1 tempo 1/8 = 60\n").unwrap();
    let m = TempoMap::new(&s);
    // quarter = 120: whole note = 2 s
    assert_eq!(m.seconds(t(0, 1)), Seconds::from_integer(0));
    assert_eq!(m.seconds(t(1, 4)), Seconds::new(1, 2));
    assert_eq!(m.seconds(t(1, 1)), Seconds::from_integer(2));
    // eighth = 60: whole note = 8 s
    assert_eq!(m.seconds(t(5, 4)), Seconds::from_integer(4));
    assert_eq!(m.seconds(t(1, 12) + t(1, 1)), Seconds::new(8, 3));
}

#[test]
fn pedal_spans_with_repedal_and_open_end() {
    let s = parse(&format!(
        "{HEADER}@0 pedal 1 down\n@0 2 1 C4\n@1/2 pedal 1 down\n@1 pedal 1 up\n@3/2 pedal 1 down\n"
    ))
    .unwrap();
    assert_eq!(
        pedal_spans(&s, 1),
        [
            PedalSpan { down: t(0, 1), up: t(1, 2) },
            PedalSpan { down: t(1, 2), up: t(1, 1) },
            PedalSpan { down: t(3, 2), up: t(2, 1) },
        ]
    );
    assert_eq!(pedal_spans(&s, 2), []);
}

#[test]
fn levels_are_normalized() {
    let s = parse(&format!("{HEADER}@0 dyn 1 60\n@1/2 dyn 1 60\n@1 dyn 1 90\n@0 dyn 2 127\n")).unwrap();
    assert_eq!(levels(&s, 1), StepFn { initial: 60, steps: vec![(t(1, 1), 90)] });
    assert_eq!(levels(&s, 1).at(t(1, 2)), 60);
    assert_eq!(levels(&s, 1).at(t(1, 1)), 90);
    // explicit default level = no dyn line at all
    assert_eq!(levels(&s, 2), levels(&s, 3));
}

#[test]
fn repeated_note_restrikes() {
    let p = perf("@0 1/4 1 C4\n@1/4 1/4 1 C4\n");
    assert_eq!(
        events(&p, 0),
        [
            (t(0, 1), NoteOn { key: 60, vel: 80 }),
            (t(1, 4), NoteOff { key: 60 }),
            (t(1, 4), NoteOn { key: 60, vel: 80 }),
            (t(1, 2), NoteOff { key: 60 }),
        ]
    );
}

#[test]
fn overlapping_voices_share_a_key() {
    // Voice 1 holds C4 for a whole note; voice 2 strikes C4 in the middle.
    let p = perf("@0 1 1 C4\n@1/4 1/4 2 C4 vel=100\n");
    assert_eq!(p.groups.len(), 1);
    assert_eq!(
        events(&p, 0),
        [
            (t(0, 1), NoteOn { key: 60, vel: 80 }),
            (t(1, 4), NoteOff { key: 60 }),
            (t(1, 4), NoteOn { key: 60, vel: 100 }),
            // voice 2 ends at 1/2 but voice 1 still holds: no off
            (t(1, 1), NoteOff { key: 60 }),
        ]
    );
}

#[test]
fn velocity_zero_is_dropped() {
    let p = perf("@0 1/4 1 C4 vel=0\n");
    assert_eq!(events(&p, 0), []);
}

#[test]
fn grouping() {
    // Part 1 Piano: voices 1, 2 (default level) and 4 (own dyn) → two groups.
    // Part 2 Violin: voice 3. Part 3 Drums: voices 5, 6.
    let src = format!(
        "{GLOBALS}{}",
        concat!(
            "@0 part 1 \"Piano\"\n@0 part 2 \"Violin\"\n@0 part 3 \"Kit\"\n",
            "@0 voice 1 1\n@0 voice 2 1\n@0 voice 3 2\n@0 voice 4 1\n@0 voice 5 3\n@0 voice 6 3\n",
            "@0 instr 2 Violin\n@0 instr 3 drums\n@0 dyn 4 60\n",
            "@0 1/4 1 C4\n@0 1/4 2 E4\n@0 1/4 3 C4\n@0 1/4 4 G4\n@0 1/4 5 C2\n@0 1/4 6 D2\n",
        )
    );
    let p = perform(&parse(&src).unwrap()).unwrap();
    let v: Vec<(u32, Vec<u32>, bool, &str)> =
        p.groups.iter().map(|g| (g.part, g.voices.clone(), g.drums, g.name.as_str())).collect();
    assert_eq!(
        v,
        [
            (1, vec![1, 2], false, "Piano"),
            (1, vec![4], false, "Piano"),
            (2, vec![3], false, "Violin"),
            (3, vec![5, 6], true, "Kit"),
        ]
    );
    assert_eq!(events(&p, 1)[0], (t(0, 1), PerfKind::Level { level: 60 }));
}

#[test]
fn two_parts_with_one_instrument_stay_apart() {
    let src = format!(
        "{GLOBALS}{}",
        "@0 part 1 \"Piano I\"\n@0 part 2 \"Piano II\"\n@0 voice 1 1\n@0 voice 2 2\n@0 1/4 1 C4\n@0 1/4 2 C4\n"
    );
    let p = perform(&parse(&src).unwrap()).unwrap();
    let names: Vec<&str> = p.groups.iter().map(|g| g.name.as_str()).collect();
    assert_eq!(names, ["Piano I", "Piano II"]);
}

#[test]
fn pedal_belongs_to_the_part() {
    // One pedal line set for part 1; both groups of the part get it.
    let p = perf("@0 pedal 1 down\n@0 dyn 2 50\n@0 1 1 C4\n@0 1 2 E3\n@1/2 pedal 1 down\n@1 pedal 1 up\n");
    assert_eq!(p.groups.len(), 2, "voice 2 has its own level");
    for g in 0..2 {
        let pedal: Vec<(Time, PerfKind)> =
            events(&p, g).into_iter().filter(|e| matches!(e.1, Pedal { .. })).collect();
        assert_eq!(
            pedal,
            [
                (t(0, 1), Pedal { down: true }),
                (t(1, 2), Pedal { down: false }),
                (t(1, 2), Pedal { down: true }),
                (t(1, 1), Pedal { down: false }),
            ],
            "group {g}"
        );
    }
}

#[test]
fn instrument_change_mid_piece() {
    let p = perf("@0 instr 1 Piano\n@0 1/4 1 C4\n@1 instr 1 Violin\n@1 1/4 1 C4\n");
    let g = &p.groups[0];
    assert_eq!(g.instruments.at_ref(t(1, 1)), &Instrument::Named("Violin".into()));
    assert!(events(&p, 0).contains(&(t(1, 1), PerfKind::Instrument)));
}

#[test]
fn errors() {
    let run = |body: &str| perform(&parse(&format!("{HEADER}{body}")).unwrap()).unwrap_err();
    assert!(matches!(run("@0 1/4 1 C4\n@0 1/4 1 C4\n"), TargetError::Invalid(_)));
    assert_eq!(run("@0 instr 1 Kazoo\n"), TargetError::UnknownInstrument("Kazoo".into()));
    assert!(matches!(run("@0 1/4 1 A9\n"), TargetError::PitchOutOfRange { voice: 1, .. }));
    assert!(matches!(run("@0 1/4 1 Cb-1\n"), TargetError::PitchOutOfRange { .. }));
    assert_eq!(run("@0 instr 1 drums\n@1 instr 1 Piano\n"), TargetError::MixedDrums { part: 1 });
}
