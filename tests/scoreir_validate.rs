//! `validate` over the examples and small hand-written cases.

use calliope::scoreir::{Rule, Violation, parse, parse_with_lines, validate};
use std::path::PathBuf;

fn example(name: &str) -> String {
    let path: PathBuf = [env!("CARGO_MANIFEST_DIR"), "docs/examples/scoreir", name]
        .iter()
        .collect();
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// Minimal valid header, prepended to snippets: parts 1 and 2, voice 1 in
/// part 1, voice 2 in part 2.
const HEADER: &str = concat!(
    "@0 tempo 1/4 = 120\n@0 meter 4/4\n@0 key C major\n",
    "@0 part 1 \"P\"\n@0 part 2 \"Q\"\n@0 voice 1 1\n@0 voice 2 2\n",
);

fn check(body: &str) -> Vec<Violation> {
    validate(&parse(&format!("{HEADER}{body}")).unwrap())
}

fn rules(body: &str) -> Vec<u8> {
    check(body).iter().map(|v| v.rule.number()).collect()
}

#[test]
fn valid_examples_have_no_violations() {
    for name in [
        "01_scale.sir",
        "02_development.sir",
        "03_chords.sir",
        "04_piano_split.sir",
        "05_ensemble.sir",
        "06_counterpoint.sir",
        "07_drums.sir",
    ] {
        let v = validate(&parse(&example(name)).unwrap());
        assert!(v.is_empty(), "{name}: {v:#?}");
    }
}

/// Every `ERROR [n]` comment in 90_invalid.sir is reported on that line, and
/// nothing else is.
#[test]
fn invalid_example_matches_error_comments() {
    let src = example("90_invalid.sir");
    let mut expected: Vec<(u32, u8)> = src
        .lines()
        .enumerate()
        .filter(|(_, l)| l.starts_with('@'))
        .filter_map(|(i, l)| {
            let n = l.split_once("ERROR [")?.1.split_once(']')?.0.parse().ok()?;
            Some((i as u32 + 1, n))
        })
        .collect();
    expected.sort();

    let (score, line_of) = parse_with_lines(&src).unwrap();
    let first_line = line_of[0];
    let mut got: Vec<(u32, u8)> = validate(&score)
        .iter()
        .map(|v| (v.index.map_or(first_line, |i| line_of[i]), v.rule.number()))
        .collect();
    got.sort();

    assert_eq!(got, expected);
}

#[test]
fn invalid_example_messages() {
    let v = validate(&parse(&example("90_invalid.sir")).unwrap());
    let messages: Vec<String> = v.iter().map(Violation::to_string).collect();
    for m in [
        "[4] no `tempo` at @0",
        "[5] chord at @0 in voice 1 has different durations: C4 1/4, E4 1/2",
        "[1] not sorted: @1/4 comes after @1/2",
        "[5] overlap in voice 1: D4 sounds until @5/4",
        "[3] F4 in voice 1 at @5/4 has zero duration",
        "[6] velocity 200 at @3/2 is above 127",
        "[5] chord at @3/2 in voice 1 has G4 twice",
        "[4] `voice` only allowed at @0, found at @7/4",
        "[7] pedal released in part 1 at @0 while not down",
        "[8] part name \"Piano\" is already used by part 1",
        "[8] voice 3 is not declared (no `voice` line)",
        "[6] dyn level 200 at @0 is above 127",
    ] {
        assert!(messages.iter().any(|x| x == m), "missing {m:?} in {messages:#?}");
    }
}

#[test]
fn rule_1_sorted() {
    assert_eq!(rules("@1/4 1/4 1 D4\n@0 1/4 1 C4\n"), [1]);
}

#[test]
fn rule_2_canonical_order() {
    // note before control, voice 2 before voice 1, high pitch before low
    assert_eq!(rules("@0 1/4 1 C4\n@0 instr 1 Piano\n"), [2]);
    assert_eq!(rules("@0 1/4 2 C4\n@0 1/4 1 C4\n"), [2]);
    assert_eq!(rules("@0 1/4 1 E4\n@0 1/4 1 C4\n"), [2]);
    let v = check("@0 dyn 1 60\n@0 pedal 1 down\n");
    assert_eq!(v[0].message, "at @0: `pedal 1 down` must come before `dyn 1 60`");
}

#[test]
fn rule_4_missing_and_duplicate_controls() {
    let v = validate(&parse("@0 meter 4/4\n").unwrap());
    let m: Vec<_> = v.iter().map(|x| (x.index, x.message.as_str())).collect();
    assert_eq!(m, [(None, "no `tempo` at @0"), (None, "no `key` at @0")]);

    // a global at a later onset is fine, two at one onset are not
    assert_eq!(rules("@1 tempo 1/4 = 90\n"), Vec::<u8>::new());
    assert_eq!(rules("@1 tempo 1/4 = 90\n@1 tempo 1/4 = 80\n"), [4]);
    // per-voice: one per voice per onset
    assert_eq!(rules("@0 instr 1 Piano\n@0 instr 2 Violin\n"), Vec::<u8>::new());
    assert_eq!(rules("@0 instr 1 Piano\n@0 instr 1 Violin\n"), [4]);
    assert_eq!(rules("@0 dyn 1 60\n@1 dyn 1 70\n"), Vec::<u8>::new());
    assert_eq!(rules("@1 voice 1 1 \"x\"\n"), [4]);
    assert_eq!(rules("@1 part 1 \"x\"\n"), [4]);
    // the owner is the part for instr/pedal, the voice for dyn
    assert_eq!(rules("@0 pedal 1 down\n@0 pedal 2 down\n"), Vec::<u8>::new());
    assert_eq!(check("@0 instr 1 Piano\n@0 instr 1 Harp\n")[0].message, "second `instr` for part 1 at @0");
}

#[test]
fn rule_5_chords_and_overlap() {
    // chord, then the next chord exactly at its end: fine
    assert_eq!(rules("@0 1/4 1 C4\n@0 1/4 1 E4\n@1/4 1/4 1 D4\n"), Vec::<u8>::new());
    // other voices may overlap freely
    assert_eq!(rules("@0 1 1 C4\n@1/4 1/4 2 D4\n"), Vec::<u8>::new());
    // overlap within a voice
    assert_eq!(rules("@0 1/2 1 C4\n@1/4 1/4 1 D4\n"), [5]);
    // B#3 and C4 are different pitches (same sound, different spelling)
    assert_eq!(rules("@0 1/4 1 C4\n@0 1/4 1 B#3\n"), [2]);
    assert_eq!(rules("@0 1/4 1 B#3\n@0 1/4 1 C4\n"), Vec::<u8>::new());
}

#[test]
fn rule_5_ignores_file_order() {
    // unsorted (rule 1) but no overlap once a voice is read in onset order
    assert_eq!(rules("@1/4 1/4 1 D4\n@0 1/4 1 C4\n"), [1]);
}

#[test]
fn rule_6_levels() {
    assert_eq!(rules("@0 instr 1 gm 127\n@0 dyn 1 127\n@0 1/4 1 C4 vel=127\n"), Vec::<u8>::new());
    assert_eq!(rules("@0 instr 1 gm 128\n"), [6]);
    assert_eq!(rules("@0 dyn 1 128\n"), [6]);
    assert_eq!(rules("@0 1/4 1 C4 vel=128\n"), [6]);
}

#[test]
fn rule_7_pedal() {
    // down, re-pedal, up: fine
    assert_eq!(
        rules("@0 pedal 1 down\n@1/2 pedal 1 down\n@1 pedal 1 up\n"),
        Vec::<u8>::new()
    );
    assert_eq!(rules("@0 pedal 1 up\n"), [7]);
    assert_eq!(rules("@0 pedal 1 down\n@1/2 pedal 1 up\n@1 pedal 1 up\n"), [7]);
    // pedal state is per part
    assert_eq!(rules("@0 pedal 1 down\n@1 pedal 2 up\n"), [7]);
}

#[test]
fn rule_8_declarations() {
    // Undeclared voice: reported once, at its first line.
    let v = check("@0 dyn 3 50\n@0 1/4 3 C4\n@1/4 1/4 3 D4\n");
    let m: Vec<(Option<usize>, &str)> = v.iter().map(|x| (x.index, x.message.as_str())).collect();
    assert_eq!(m, [(Some(7), "voice 3 is not declared (no `voice` line)")]);
    // Undeclared part, from a voice, instr or pedal line.
    assert_eq!(rules("@0 voice 3 9\n"), [8]);
    assert_eq!(rules("@0 instr 9 Piano\n"), [8]);
    assert_eq!(rules("@0 pedal 9 down\n"), [8]);
    // Part names are distinct; a part without voices is fine.
    assert_eq!(rules("@0 part 3 \"P\"\n"), [2, 8]);
    assert_eq!(rules("@0 part 3 \"R\"\n"), [2]);
    let ok = "@0 tempo 1/4 = 120\n@0 meter 4/4\n@0 key C major\n@0 part 1 \"P\"\n@0 part 3 \"R\"\n@0 voice 1 1\n";
    assert!(validate(&parse(ok).unwrap()).is_empty());
}

#[test]
fn violations_are_ordered_by_line() {
    let v = check("@1/2 1/4 1 E4 vel=200\n@0 1/4 1 C4\n");
    let order: Vec<(Option<usize>, Rule)> = v.iter().map(|x| (x.index, x.rule)).collect();
    assert_eq!(order, [(Some(7), Rule::Levels), (Some(8), Rule::Sorted)]);
}
