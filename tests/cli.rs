//! The `calliope` binary, run as a process.

use calliope::scoreir::parse;
use calliope::targets::audio;
use calliope::targets::midi::{MidiOptions, write};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn example(name: &str) -> PathBuf {
    [env!("CARGO_MANIFEST_DIR"), "docs/examples/scoreir", name].iter().collect()
}

/// A fresh scratch directory for one test.
fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("cli").join(test);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn calliope(args: &[&str], stdin: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_calliope"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(stdin.as_bytes()).unwrap();
    child.wait_with_output().unwrap()
}

fn run(args: &[&str]) -> Output {
    calliope(args, "")
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8(o.stderr.clone()).unwrap()
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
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

// ---- check ----------------------------------------------------------------

#[test]
fn check_valid_examples() {
    let paths: Vec<PathBuf> = VALID.iter().map(|n| example(n)).collect();
    let args: Vec<&str> = std::iter::once("check").chain(paths.iter().map(|p| s(p))).collect();
    let o = run(&args);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert!(o.stdout.is_empty() && o.stderr.is_empty());
}

#[test]
fn check_reports_every_error_comment_line() {
    let path = example("90_invalid.sir");
    let o = run(&["check", s(&path)]);
    assert_eq!(code(&o), 1);
    let err = stderr(&o);
    let src = std::fs::read_to_string(&path).unwrap();
    for (i, line) in src.lines().enumerate() {
        if line.starts_with('@')
            && let Some((_, rest)) = line.split_once("ERROR [")
        {
            let rule = &rest[..rest.find(']').unwrap()];
            let want = format!("{}:{}: error[{rule}]: ", s(&path), i + 1);
            // The whole-file `no tempo` is reported without a line number.
            let whole = format!("{}: error[{rule}]: ", s(&path));
            assert!(err.contains(&want) || err.contains(&whole), "missing {want:?} in\n{err}");
        }
    }
    assert!(err.contains(": error[5]: overlap in voice 1: D4 sounds until @5/4\n"));
}

#[test]
fn check_parse_error_and_missing_file() {
    let o = run(&["check", s(&example("91_parse_error.sir"))]);
    assert_eq!(code(&o), 1);
    assert!(stderr(&o).ends_with(
        "91_parse_error.sir:8:16: error: meter denominator must be a power of two (1, 2, 4, 8, 16, 32, 64), got 5\n"
    ));

    // I/O errors are exit 2, and later files are still checked.
    let o = run(&["check", "no/such.sir", s(&example("90_invalid.sir"))]);
    assert_eq!(code(&o), 2);
    let err = stderr(&o);
    assert!(err.starts_with("calliope: no/such.sir: "), "{err}");
    assert!(err.contains("error[5]"));
}

#[test]
fn check_stdin() {
    let o = calliope(&["check", "-"], "@0 meter 4/4\n@0 key C major\n");
    assert_eq!(code(&o), 1);
    assert_eq!(stderr(&o), "<stdin>: error[4]: no `tempo` at @0\n");
}

// ---- fmt ------------------------------------------------------------------

const MESSY: &str = "; a comment\n@0 key C major\n@0   tempo 1/4 = 120\n@0 meter 2/4\n@0 2/8 1 C4 vel=80\n";
const CANONICAL: &str = "@0     tempo 1/4 = 120\n@0     meter 2/4\n@0     key C major\n@0     1/4   1  C4\n";

#[test]
fn fmt_rewrites_in_place() {
    let dir = scratch("fmt_rewrites_in_place");
    let file = dir.join("a.sir");
    std::fs::write(&file, MESSY).unwrap();

    let o = run(&["fmt", "--check", s(&file)]);
    assert_eq!(code(&o), 1);
    assert_eq!(String::from_utf8(o.stdout).unwrap(), format!("{}\n", s(&file)));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), MESSY, "--check writes nothing");

    let o = run(&["fmt", s(&file)]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), CANONICAL);
    assert!(!dir.join("a.sir.tmp").exists());

    let o = run(&["fmt", "--check", s(&file)]);
    assert_eq!(code(&o), 0);
    assert!(o.stdout.is_empty());
}

#[test]
fn fmt_stdin_to_stdout() {
    let o = calliope(&["fmt", "-"], MESSY);
    assert_eq!(code(&o), 0);
    assert_eq!(String::from_utf8(o.stdout).unwrap(), CANONICAL);
}

#[test]
fn fmt_leaves_unparsable_file_alone() {
    let dir = scratch("fmt_leaves_unparsable_file_alone");
    let file = dir.join("bad.sir");
    std::fs::write(&file, "@0 1/4 1 H4\n").unwrap();
    let o = run(&["fmt", s(&file)]);
    assert_eq!(code(&o), 1);
    assert!(stderr(&o).contains("bad.sir:1:10: error: "));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "@0 1/4 1 H4\n");
}

#[test]
fn fmt_keeps_examples_except_comments() {
    // Examples are canonical apart from comments and blank lines.
    for name in VALID {
        let o = calliope(&["fmt", "-"], &std::fs::read_to_string(example(name)).unwrap());
        assert_eq!(code(&o), 0, "{name}");
        let text = String::from_utf8(o.stdout).unwrap();
        let score = parse(&std::fs::read_to_string(example(name)).unwrap()).unwrap();
        assert_eq!(parse(&text).unwrap(), score, "{name}");
    }
}

// ---- build ----------------------------------------------------------------

#[test]
fn build_midi_matches_library() {
    let dir = scratch("build_midi_matches_library");
    for name in VALID {
        let out = dir.join(name.replace(".sir", ".mid"));
        let o = run(&["build", s(&example(name)), "-o", s(&out)]);
        assert_eq!(code(&o), 0, "{name}: {}", stderr(&o));
        let score = parse(&std::fs::read_to_string(example(name)).unwrap()).unwrap();
        assert_eq!(std::fs::read(&out).unwrap(), write(&score, &MidiOptions::default()).unwrap(), "{name}");
    }
}

#[test]
fn build_options_and_stdio() {
    let dir = scratch("build_options_and_stdio");
    let src = std::fs::read_to_string(example("01_scale.sir")).unwrap();
    let score = parse(&src).unwrap();

    // --tpq, `.midi` extension
    let out = dir.join("x.midi");
    let o = run(&["build", s(&example("01_scale.sir")), "-o", s(&out), "--tpq", "96"]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    assert_eq!(std::fs::read(&out).unwrap(), write(&score, &MidiOptions { ticks_per_quarter: 96 }).unwrap());

    // stdin → stdout needs --format
    let o = calliope(&["build", "-", "-o", "-", "--format", "mid"], &src);
    assert_eq!(code(&o), 0);
    assert_eq!(o.stdout, write(&score, &MidiOptions::default()).unwrap());
    let o = calliope(&["build", "-", "-o", "-"], &src);
    assert_eq!(code(&o), 2);
    assert_eq!(stderr(&o), "calliope: writing to stdout needs --format\n");

    // .sir output is the canonical print
    let o = calliope(&["build", "-", "-o", "-", "--format", "sir"], &src);
    assert_eq!(String::from_utf8(o.stdout).unwrap(), calliope::scoreir::print(&score));
}

#[test]
fn build_errors() {
    let dir = scratch("build_errors");

    // Invalid score: violations printed, nothing written.
    let out = dir.join("bad.mid");
    let o = run(&["build", s(&example("90_invalid.sir")), "-o", s(&out)]);
    assert_eq!(code(&o), 1);
    assert!(stderr(&o).contains("error[5]"));
    assert!(!out.exists());

    // Target error.
    let o = calliope(
        &["build", "-", "-o", s(&out)],
        "@0 tempo 1/4 = 120\n@0 meter 4/4\n@0 key C major\n@0 part 1 \"K\"\n@0 instr 1 Kazoo\n",
    );
    assert_eq!(code(&o), 1);
    assert_eq!(stderr(&o), "<stdin>: error: unknown instrument `Kazoo`\n");
    assert!(!out.exists());

    // Unknown or unimplemented formats; bad --tpq (clap).
    let o = run(&["build", s(&example("01_scale.sir")), "-o", "x.foo"]);
    assert_eq!(code(&o), 2);
    assert!(stderr(&o).contains("cannot tell the format of `x.foo`"));
    let o = run(&["build", s(&example("01_scale.sir")), "-o", "x.wav", "--rate", "8000"]);
    assert_eq!(code(&o), 2);
    let o = run(&["build", s(&example("01_scale.sir")), "-o", "x.mid", "--tpq", "0"]);
    assert_eq!(code(&o), 2);
}

#[test]
fn build_lilypond() {
    let dir = scratch("build_lilypond");
    let src = example("05_ensemble.sir");
    let score = parse(&std::fs::read_to_string(&src).unwrap()).unwrap();

    // .ly equals the library output; --title goes into the header.
    let out = dir.join("a.ly");
    let o = run(&["build", s(&src), "-o", s(&out), "--title", "Ensemble"]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let opts = calliope::targets::lilypond::LyOptions { title: Some("Ensemble".into()) };
    assert_eq!(std::fs::read_to_string(&out).unwrap(), calliope::targets::lilypond::write(&score, &opts).unwrap());

    // .pdf without lilypond: the .ly is written next to it, exit 2.
    let pdf = dir.join("b.pdf");
    let o = Command::new(env!("CARGO_BIN_EXE_calliope"))
        .args(["build", s(&src), "-o", s(&pdf)])
        .env("CALLIOPE_LILYPOND", dir.join("no-such-lilypond"))
        .output()
        .unwrap();
    assert_eq!(code(&o), 2);
    assert!(stderr(&o).contains("not found"), "{}", stderr(&o));
    assert!(dir.join("b.ly").exists());
    assert!(!pdf.exists());

    // Engraved formats cannot go to stdout.
    let o = run(&["build", s(&src), "-o", "-", "--format", "pdf"]);
    assert_eq!(code(&o), 2);
}

#[test]
fn build_wav() {
    let dir = scratch("build_wav");
    let src = example("07_drums.sir");
    let score = parse(&std::fs::read_to_string(&src).unwrap()).unwrap();

    // Same bytes as the library, at the requested rate.
    let out = dir.join("a.wav");
    let o = run(&["build", s(&src), "-o", s(&out), "--rate", "22050"]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let font = audio::load_soundfont(audio::GENERAL_USER_GS).unwrap();
    let pcm = audio::render(&score, &font, 22050).unwrap().pcm;
    assert_eq!(std::fs::read(&out).unwrap(), audio::wav(&pcm).unwrap());

    // An sfz instrument: rendered with a warning.
    let o = calliope(
        &["build", "-", "-o", "-", "--format", "wav"],
        "@0 tempo 1/4 = 120\n@0 meter 4/4\n@0 key C major\n@0 part 1 \"P\"\n@0 voice 1 1\n@0 instr 1 sfz \"a.sfz\"\n@0 1/4 1 C4\n",
    );
    assert_eq!(code(&o), 0);
    assert!(o.stdout.starts_with(b"RIFF"));
    assert!(stderr(&o).starts_with("<stdin>: warning: part 1 (P): `sfz \"a.sfz\"`"), "{}", stderr(&o));

    // --sf2 that is not a SoundFont.
    let bad = dir.join("bad.sf2");
    std::fs::write(&bad, b"nope").unwrap();
    let o = run(&["build", s(&src), "-o", s(&dir.join("b.wav")), "--sf2", s(&bad)]);
    assert_eq!(code(&o), 2);
    assert!(stderr(&o).contains("bad.sf2: audio: cannot read the SoundFont"), "{}", stderr(&o));
    assert!(!dir.join("b.wav").exists());
}

/// Plays on miniaudio's null device (real time, silent).
fn play(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_calliope"))
        .arg("play")
        .args(args)
        .env("CALLIOPE_NULL_AUDIO", "1")
        .output()
        .unwrap()
}

#[test]
fn play_on_the_null_device() {
    let dir = scratch("play_on_the_null_device");
    let file = dir.join("short.sir");
    std::fs::write(
        &file,
        "@0 tempo 1/4 = 240\n@0 meter 4/4\n@0 key C major\n@0 part 1 \"P\"\n@0 voice 1 1\n@0 1/8 1 C4\n@1/8 1/8 1 E4\n",
    )
    .unwrap();
    let o = play(&[s(&file)]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));
    let o = play(&[s(&file), "--from", "@1/8"]);
    assert_eq!(code(&o), 0, "{}", stderr(&o));

    let o = play(&[s(&file), "--from", "@1"]);
    assert_eq!(code(&o), 2);
    assert_eq!(stderr(&o), "calliope: --from @1 is after the end of the piece (@1/4)\n");
    let o = play(&[s(&file), "--from", "soon"]);
    assert_eq!(code(&o), 2);
    let o = play(&[s(&example("90_invalid.sir"))]);
    assert_eq!(code(&o), 1);
}

#[test]
fn usage_errors_are_2() {
    assert_eq!(code(&run(&[])), 2);
    assert_eq!(code(&run(&["check"])), 2);
    assert_eq!(code(&run(&["--version"])), 0);
}
