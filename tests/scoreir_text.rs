//! Parser + printer tests over `docs/examples/scoreir/` and hand-written cases.

use calliope::scoreir::{
    Instrument, Key, Letter, Line, Mode, Note, ParseErrorKind, Pitch, PitchClass, Score, Time,
    parse, parse_with_lines, print,
};
use std::path::PathBuf;

fn example(name: &str) -> String {
    let path: PathBuf = [env!("CARGO_MANIFEST_DIR"), "docs/examples/scoreir", name]
        .iter()
        .collect();
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

const VALID: [&str; 7] = [
    "01_scale.sir",
    "02_development.sir",
    "03_chords.sir",
    "04_piano_split.sir",
    "05_ensemble.sir",
    "06_counterpoint.sir",
    "07_drums.sir",
];

fn t(n: u64, d: u64) -> Time {
    Time::new(n, d)
}

fn pitch(letter: Letter, acc: i8, octave: i8) -> Pitch {
    Pitch::new(letter, acc, octave).unwrap()
}

// ---------------------------------------------------------------------------
// Examples
// ---------------------------------------------------------------------------

#[test]
fn examples_round_trip() {
    for name in VALID {
        let score = parse(&example(name)).unwrap_or_else(|e| panic!("{name}:{e}"));
        let text = print(&score);
        let again = parse(&text).unwrap_or_else(|e| panic!("{name} reprinted:{e}\n{text}"));
        assert_eq!(again, score, "{name}: parse(print(s)) != s");
        assert_eq!(print(&again), text, "{name}: printing is not idempotent");
    }
}

#[test]
fn examples_are_in_canonical_order() {
    for name in VALID {
        let score = parse(&example(name)).unwrap();
        let mut sorted = score.clone();
        sorted.sort_canonical();
        assert_eq!(sorted, score, "{name} is not in canonical line order");
    }
}

#[test]
fn example_line_counts() {
    // Lines starting with `@` in each file (`grep -c '^@'`).
    let expected = [14, 17, 28, 15, 24, 20, 19];
    for (name, n) in VALID.iter().zip(expected) {
        assert_eq!(parse(&example(name)).unwrap().lines.len(), n, "{name}");
    }
}

#[test]
fn invalid_example_still_parses() {
    // Breaks the §4 invariants, but is syntactically fine.
    let (score, lines) = parse_with_lines(&example("90_invalid.sir")).unwrap();
    assert_eq!(score.lines.len(), 19);
    assert_eq!(lines.len(), score.lines.len());
    assert_eq!(lines[0], 5, "first line is `@0 meter 4/4` on source line 5");
    // `@5/4 0 1 F4`: a zero duration parses.
    let zero = score.notes().find(|n| n.at == t(5, 4)).unwrap();
    assert_eq!((zero.pitch, zero.dur), (pitch(Letter::F, 0, 4), t(0, 1)));
}

#[test]
fn parse_error_example() {
    let err = parse(&example("91_parse_error.sir")).unwrap_err();
    assert_eq!(err.kind, ParseErrorKind::MeterDenominator(5));
    assert_eq!(
        err.to_string(),
        "8:16: error: meter denominator must be a power of two (1, 2, 4, 8, 16, 32, 64), got 5"
    );
}

// ---------------------------------------------------------------------------
// Exact canonical text
// ---------------------------------------------------------------------------

const CANONICAL: &str = r#"@0     tempo 1/4 = 120
@0     meter 6/8
@0     key Eb major
@0     part 1 "right; hand"
@0     part 2 "Strings"
@0     voice 1 1 "upper"
@0     voice 12 2
@0     instr 1 Piano
@0     instr 2 gm 40
@0     instr 3 sfz "dir/a \"b\" \\ c.sfz"
@0     instr 4 drums
@0     pedal 1 down
@0     dyn 1 60
@0     1/4   1  C4
@1/12  1/12  1  F#5  vel=96
@3/2   1     12 Bbb-1
@3/2   pedal 1 up
@7/4   key A minor
"#;

#[test]
fn canonical_text_round_trips_exactly() {
    let score = parse(CANONICAL).unwrap();
    assert_eq!(print(&score), CANONICAL);
}

#[test]
fn canonical_text_parses_to_expected_lines() {
    let score = parse(CANONICAL).unwrap();
    let l = &score.lines;
    assert_eq!(l[0], Line::Tempo { at: t(0, 1), unit: t(1, 4), bpm: 120 });
    assert_eq!(l[1], Line::Meter { at: t(0, 1), num: 6, den: 8 });
    assert_eq!(
        l[2],
        Line::Key {
            at: t(0, 1),
            key: Key { tonic: PitchClass::new(Letter::E, -1).unwrap(), mode: Mode::Major }
        }
    );
    assert_eq!(l[3], Line::Part { at: t(0, 1), part: 1, name: "right; hand".into() });
    assert_eq!(l[5], Line::Voice { at: t(0, 1), voice: 1, part: 1, staff: Some("upper".into()) });
    assert_eq!(l[6], Line::Voice { at: t(0, 1), voice: 12, part: 2, staff: None });
    assert_eq!(
        l[9],
        Line::Instr { at: t(0, 1), part: 3, instrument: Instrument::Sfz(r#"dir/a "b" \ c.sfz"#.into()) }
    );
    assert_eq!(l[10], Line::Instr { at: t(0, 1), part: 4, instrument: Instrument::Drums });
    assert_eq!(l[11], Line::Pedal { at: t(0, 1), part: 1, down: true });
    assert_eq!(l[12], Line::Dyn { at: t(0, 1), voice: 1, level: 60 });
    assert_eq!(
        l[14],
        Line::Note(Note { at: t(1, 12), dur: t(1, 12), voice: 1, pitch: pitch(Letter::F, 1, 5), vel: 96 })
    );
    assert_eq!(
        l[15],
        Line::Note(Note { at: t(3, 2), dur: t(1, 1), voice: 12, pitch: pitch(Letter::B, -2, -1), vel: 80 })
    );
}

#[test]
fn non_canonical_input_prints_canonically() {
    let score = parse("@2/4\t2/8 1 C4 vel=80 ; comment\n\n  ; only a comment\n").unwrap();
    assert_eq!(print(&score), "@1/2   1/4   1  C4\n");
}

#[test]
fn newline_in_string_round_trips() {
    let mut score = Score::new();
    score.push(Line::Part { at: t(0, 1), part: 1, name: "two\nlines".into() });
    let text = print(&score);
    assert_eq!(text, "@0     part 1 \"two\\nlines\"\n");
    assert_eq!(parse(&text).unwrap(), score);
}

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Parse one line, expecting an error at `col`.
fn error(line: &str, col: u32) -> ParseErrorKind {
    let err = parse(line).unwrap_err();
    assert_eq!((err.line, err.col), (1, col), "{line:?}: {err}");
    err.kind
}

#[test]
fn errors() {
    use ParseErrorKind::*;
    assert_eq!(error("0 1/4 1 C4", 1), ExpectedTime);
    assert_eq!(error("@x 1/4 1 C4", 2), BadRational("x".into()));
    assert_eq!(error("@1/0 1/4 1 C4", 4), ZeroDenominator);
    assert_eq!(error("@0 1/4 1 H4", 10), BadPitch("H4".into()));
    assert_eq!(error("@0 1/4 1 c4", 10), BadPitch("c4".into()));
    assert_eq!(error("@0 1/4 1 C#b4", 10), BadPitch("C#b4".into()));
    assert_eq!(error("@0 1/4 1 C", 10), BadPitch("C".into()));
    assert_eq!(error("@0 1/4 1 C###4", 10), AccidentalOutOfRange("C###4".into()));
    assert_eq!(error("@0 tempi 1", 4), UnknownControl("tempi".into()));
    assert_eq!(
        error("@0 1/4 1 C4 vel=300", 17),
        NumberOutOfRange { what: "velocity", value: "300".into() }
    );
    assert_eq!(
        error("@0 1/4 0 C4", 8),
        NumberOutOfRange { what: "voice number", value: "0".into() }
    );
    assert_eq!(
        error("@0 tempo 1/4 = 0", 16),
        NumberOutOfRange { what: "bpm", value: "0".into() }
    );
    assert_eq!(error("@0 1/4 1 C4 art=staccato", 13), UnknownAttribute("art".into()));
    assert_eq!(error("@0 1/4 1 C4 extra", 13), TrailingInput("extra".into()));
    assert_eq!(error("@0 part 1 \"open", 11), UnterminatedString);
    assert_eq!(
        error("@0 part 1 name", 11),
        Expected { expected: "a quoted part name", found: "name".into() }
    );
    assert_eq!(
        error("@0 voice 1", 11),
        Expected { expected: "a part number", found: String::new() }
    );
    assert_eq!(error("@0 voice 1 2 upper", 14), TrailingInput("upper".into()));
    assert_eq!(
        error("@0 instr 0 Piano", 10),
        NumberOutOfRange { what: "part number", value: "0".into() }
    );
    assert_eq!(
        error("@0 pedal 1", 11),
        Expected { expected: "`down` or `up`", found: String::new() }
    );
    assert_eq!(
        error("@0 key C4 major", 8),
        Expected { expected: "a key tonic like `C` or `Eb` (no octave)", found: "C4".into() }
    );
    assert_eq!(
        error("@0 instr 1 gm", 14),
        Expected { expected: "a General MIDI program 0..127", found: String::new() }
    );
    assert_eq!(
        error("@0 1/4 1 C4 vel=", 17),
        Expected { expected: "velocity", found: String::new() }
    );
}

#[test]
fn error_reports_line_number() {
    let err = parse("@0 meter 4/4\n\n; c\n@0 1/4 1 Q4\n").unwrap_err();
    assert_eq!((err.line, err.col), (4, 10));
    assert_eq!(err.to_string(), "4:10: error: `Q4` is not a pitch like `C4`, `Eb4` or `F#3`");
}

// ---------------------------------------------------------------------------
// Pitch helpers used by the printer / back ends
// ---------------------------------------------------------------------------

#[test]
fn pitch_midi_and_order() {
    assert_eq!(pitch(Letter::C, 0, 4).midi(), 60);
    assert_eq!(pitch(Letter::C, 0, -1).midi(), 0);
    assert_eq!(pitch(Letter::B, 1, 3).midi(), 60);
    assert!(pitch(Letter::B, 1, 3) < pitch(Letter::C, 0, 4));
    assert!(pitch(Letter::E, -1, 4) > pitch(Letter::D, 0, 4));
    assert_eq!(Pitch::from_midi_sharp(61), pitch(Letter::C, 1, 4));
    assert_eq!(Pitch::from_midi_sharp(42), pitch(Letter::F, 1, 2));
}

#[test]
fn key_fifths() {
    let key = |l, acc, mode| Key { tonic: PitchClass::new(l, acc).unwrap(), mode }.fifths();
    assert_eq!(key(Letter::C, 0, Mode::Major), Some(0));
    assert_eq!(key(Letter::G, 0, Mode::Major), Some(1));
    assert_eq!(key(Letter::F, 0, Mode::Major), Some(-1));
    assert_eq!(key(Letter::E, -1, Mode::Major), Some(-3));
    assert_eq!(key(Letter::A, 0, Mode::Minor), Some(0));
    assert_eq!(key(Letter::E, 0, Mode::Minor), Some(1));
    assert_eq!(key(Letter::C, 1, Mode::Major), Some(7));
    assert_eq!(key(Letter::G, 1, Mode::Major), None);
}

#[test]
fn voices_groups_and_orders_notes() {
    let score = parse("@1/4 1/4 2 D4\n@0 1/4 1 C4\n@0 1/4 2 E4\n@0 1/4 2 C4\n").unwrap();
    let v = score.voices();
    let got: Vec<(u32, Vec<String>)> = v
        .iter()
        .map(|(k, ns)| (*k, ns.iter().map(|n| n.pitch.to_string()).collect()))
        .collect();
    assert_eq!(got, [(1, vec!["C4".into()]), (2, vec!["E4".into(), "C4".into(), "D4".into()])]);
}
