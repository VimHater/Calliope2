//! `targets::lilypond`: golden `.ly` per example, error cases, and (when
//! `lilypond` is installed) engraving every golden file.
//!
//! Regenerate the golden files after an intended change with
//! `CALLIOPE_BLESS=1 cargo test --test targets_lilypond`, then review the diff.

use calliope::scoreir::{Time, parse};
use calliope::targets::TargetError;
use calliope::targets::lilypond::{LyOptions, write};
use std::path::{Path, PathBuf};
use std::process::Command;

const VALID: [&str; 7] = [
    "01_scale",
    "02_development",
    "03_chords",
    "04_piano_split",
    "05_ensemble",
    "06_counterpoint",
    "07_drums",
];

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
}

fn golden_path(name: &str) -> PathBuf {
    root().join("tests/golden/lilypond").join(format!("{name}.ly"))
}

fn ly(name: &str) -> String {
    let src = std::fs::read_to_string(root().join("docs/examples/scoreir").join(format!("{name}.sir"))).unwrap();
    write(&parse(&src).unwrap(), &LyOptions::default()).unwrap()
}

#[test]
fn golden_files() {
    let bless = std::env::var_os("CALLIOPE_BLESS").is_some();
    for name in VALID {
        let got = ly(name);
        let path = golden_path(name);
        if bless {
            std::fs::write(&path, &got).unwrap();
            continue;
        }
        let want = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{}: {e} (run with CALLIOPE_BLESS=1)", path.display()));
        assert_eq!(got, want, "{name}.ly differs from the golden file");
    }
}

const HEADER: &str = "@0 tempo 1/4 = 120\n@0 meter 4/4\n@0 key C major\n@0 part 1 \"Piano\"\n@0 voice 1 1\n";

fn ly_of(body: &str) -> Result<String, TargetError> {
    write(&parse(&format!("{HEADER}{body}")).unwrap(), &LyOptions::default())
}

#[test]
fn title_and_escaping() {
    let src = "@0 tempo 1/4 = 120\n@0 meter 4/4\n@0 key C major\n@0 part 1 \"a \\\"b\\\"\"\n@0 voice 1 1\n@0 1 1 C4\n";
    let out = write(&parse(src).unwrap(), &LyOptions { title: Some("Fugue \\ 1".into()) }).unwrap();
    assert!(out.contains("title = \"Fugue \\\\ 1\""), "{out}");
    assert!(out.contains("instrumentName = \"a \\\"b\\\"\""), "{out}");
}

#[test]
fn worked_example_voice() {
    // docs/targets.md §5.3, as written by the whole writer.
    let out = ly_of("@0 1/12 1 E5\n@1/12 1/12 1 F#5\n@1/6 1/12 1 G5\n@1/4 3/8 1 A5\n@3/4 1/2 1 B5\n").unwrap();
    assert!(out.contains("\\tuplet 3/2 { e''8 fis''8 g''8 } a''4. r8 b''4~ |\n        b''4 r4 r2\n"), "{out}");
}

#[test]
fn meter_change_mid_bar_and_tempo_units() {
    let out = ly_of("@0 3/2 1 C4\n@1/2 meter 2/4\n@1 tempo 3/8 = 60\n").unwrap();
    assert!(out.contains("\\set Timing.measureLength = #(ly:make-moment 1/2)"), "{out}");
    assert!(out.contains("s1*1/2 \\time 2/4"), "{out}");
    assert!(out.contains("\\tempo 4. = 60"), "{out}");
    // A unit with no single symbol: converted to quarters (1/12 · 90 · 4 = 30).
    let out = ly_of("@0 1 1 C4\n@1/2 tempo 1/12 = 90\n").unwrap();
    assert!(out.contains("\\tempo 4 = 30"), "{out}");
}

#[test]
fn clef_from_median_pitch() {
    assert!(ly_of("@0 1 1 C4\n").unwrap().contains("\\clef treble"));
    assert!(ly_of("@0 1 1 B3\n").unwrap().contains("\\clef bass"));
}

#[test]
fn unwritable_bar_is_rounded_with_a_warning() {
    // A triplet and a quintuplet in one beat: no bracket fits, so the bar is
    // rounded to 64ths and a warning names it; other bars stay exact.
    let src = format!("{HEADER}@0 1/12 1 C4\n@1/12 1/20 1 D4\n@2/15 7/60 1 E4\n@1 1/12 1 F4\n@13/12 1/12 1 G4\n@7/6 1/12 1 A4\n");
    let (out, warnings) = calliope::targets::lilypond::write_with_warnings(&parse(&src).unwrap(), &LyOptions::default()).unwrap();
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].starts_with("voice 1, bar 1: rhythm rounded to 64ths"), "{warnings:?}");
    assert!(out.contains("\\tuplet 3/2 { f'8 g'8 a'8 }"), "bar 2 exact: {out}");
}

#[test]
fn errors() {
    let err = ly_of("@0 instr 1 drums\n@0 1/4 1 C9\n").unwrap_err();
    match err {
        TargetError::Unnotatable { at, voice: 1, reason } => {
            assert_eq!(at, Time::default());
            assert!(reason.contains("drum"), "{reason}");
        }
        e => panic!("{e:?}"),
    }
    assert!(matches!(ly_of("@0 1/4 1 C4\n@0 1/4 1 C4\n"), Err(TargetError::Invalid(_))));
}

/// Engrave every golden file. Skipped (with a note) without `lilypond`.
#[test]
fn golden_files_engrave() {
    let exe = std::env::var_os("CALLIOPE_LILYPOND").unwrap_or_else(|| "lilypond".into());
    if Command::new(&exe).arg("--version").output().is_err() {
        eprintln!("skipped: `lilypond` not installed");
        return;
    }
    let out_dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("lilypond");
    std::fs::create_dir_all(&out_dir).unwrap();
    for name in VALID {
        let run = Command::new(&exe)
            .args(["-dno-point-and-click", "-o"])
            .arg(out_dir.join(name))
            .arg(golden_path(name))
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&run.stderr);
        assert!(run.status.success(), "{name}: lilypond failed:\n{stderr}");
        // Bar-check and other warnings mean the rhythm or layout is off.
        assert!(!stderr.contains("warning:"), "{name}: lilypond warnings:\n{stderr}");
    }
}

#[test]
fn shared_staff_prints_dynamics_once_and_spaces_empty_bars() {
    // Voices 1 and 2 on one staff with the same dynamics; voice 2 plays only
    // in bar 2 (like a voice split off for an arpeggio).
    let src = concat!(
        "@0 tempo 1/4 = 120\n@0 meter 4/4\n@0 key C major\n@0 part 1 \"Piano\"\n",
        "@0 voice 1 1 \"rh\"\n@0 voice 2 1 \"rh\"\n@0 dyn 1 40\n@0 dyn 2 40\n",
        "@0 2 1 E5\n@1 1/4 2 C5\n",
    );
    let out = write(&parse(src).unwrap(), &LyOptions::default()).unwrap();
    assert_eq!(out.matches("\\p").count(), 1, "{out}");
    let v2 = &out[out.find("\"v2\"").unwrap()..];
    assert!(v2.contains("s1 |"), "empty bar 1 of voice 2 is a spacer: {v2}");
    assert!(!v2.contains("R1"), "{v2}");
}
