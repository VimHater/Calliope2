//! `targets::audio`: renders with the built-in SoundFont. No golden audio:
//! checks lengths, silence before onsets, levels and determinism.

use calliope::scoreir::{Score, parse};
use calliope::targets::audio::{GENERAL_USER_GS, MAX_TAIL_SECONDS, Pcm, load_soundfont, render};
use calliope::targets::perform::seconds;
use rustysynth::SoundFont;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};

const RATE: u32 = 48000;

fn font() -> &'static Arc<SoundFont> {
    static FONT: OnceLock<Arc<SoundFont>> = OnceLock::new();
    FONT.get_or_init(|| load_soundfont(GENERAL_USER_GS).unwrap())
}

fn example(name: &str) -> Score {
    let path: PathBuf = [env!("CARGO_MANIFEST_DIR"), "docs/examples/scoreir", name].iter().collect();
    parse(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

const HEADER: &str = "@0 tempo 1/4 = 120\n@0 meter 4/4\n@0 key C major\n@0 part 1 \"P\"\n@0 voice 1 1\n";

fn score(body: &str) -> Score {
    parse(&format!("{HEADER}{body}")).unwrap()
}

fn pcm(s: &Score) -> Pcm {
    let r = render(s, font(), RATE).unwrap();
    assert!(r.warnings.is_empty(), "{:?}", r.warnings);
    r.pcm
}

fn peak(frames: &[[f32; 2]]) -> f32 {
    frames.iter().flatten().fold(0f32, |m, x| m.max(x.abs()))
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

#[test]
fn examples_render() {
    for name in VALID {
        let s = example(name);
        let p = pcm(&s);
        let end = p.frame(seconds(&s, s.end()));
        assert!(p.frames.len() >= end, "{name}: shorter than the score");
        assert!(p.frames.len() <= end + (MAX_TAIL_SECONDS * RATE) as usize + RATE as usize, "{name}: tail too long");
        assert!(p.frames.iter().flatten().all(|x| x.is_finite()), "{name}: NaN or inf");
        let pk = peak(&p.frames);
        assert!(pk > 0.01 && pk <= 1.0, "{name}: peak {pk}");
    }
}

#[test]
fn silence_until_the_first_onset() {
    // Quarter = 120: @1/2 is 1 s.
    let p = pcm(&score("@1/2 1/4 1 C4\n"));
    let onset = RATE as usize;
    assert_eq!(peak(&p.frames[..onset]), 0.0);
    // Sound within 20 ms (synth block + attack).
    assert!(peak(&p.frames[onset..onset + RATE as usize / 50]) > 1e-3);
}

#[test]
fn tail_ends_in_silence() {
    let p = pcm(&score("@0 1/4 1 C4\n"));
    let last = &p.frames[p.frames.len() - RATE as usize / 10..];
    assert!(peak(last) < 1e-4);
    // The note (0.5 s) plus release, well under the cap.
    assert!(p.frames.len() < 5 * RATE as usize, "{}", p.frames.len());
}

#[test]
fn dyn_makes_it_quieter() {
    let loud = pcm(&score("@0 1/2 1 C4\n"));
    let soft = pcm(&score("@0 dyn 1 30\n@0 1/2 1 C4\n"));
    let (l, s) = (peak(&loud.frames), peak(&soft.frames));
    assert!(s < l / 4.0, "dyn 30: {s} vs {l}");
}

#[test]
fn drums_and_programs_sound() {
    let drums = pcm(&example("07_drums.sir"));
    assert!(peak(&drums.frames) > 0.05);
    // Different GM programs give different audio.
    let piano = pcm(&score("@0 1/2 1 C4\n"));
    let organ = pcm(&score("@0 instr 1 gm 19\n@0 1/2 1 C4\n"));
    assert_ne!(piano.frames, organ.frames);
}

#[test]
fn deterministic() {
    let s = example("03_chords.sir");
    assert_eq!(pcm(&s), pcm(&s));
}

#[test]
fn sfz_falls_back_to_piano_with_a_warning() {
    let s = score("@0 instr 1 sfz \"x.sfz\"\n@0 1/4 1 C4\n");
    let r = render(&s, font(), RATE).unwrap();
    assert_eq!(r.warnings.len(), 1);
    assert!(r.warnings[0].contains("sfz \"x.sfz\"` is not supported"), "{:?}", r.warnings);
    assert_eq!(r.pcm, pcm(&score("@0 1/4 1 C4\n")));
}

#[test]
fn errors() {
    use calliope::targets::TargetError;
    assert!(matches!(load_soundfont(b"RIFF not a soundfont"), Err(TargetError::Audio(_))));
    assert!(matches!(render(&score(""), font(), 8000), Err(TargetError::Audio(_))));
}
