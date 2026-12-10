//! `targets::midi`: golden bytes, and every example read back.

use calliope::analysis::erase;
use calliope::scoreir::{Score, Time, parse};
use calliope::targets::TargetError;
use calliope::targets::midi::{MidiOptions, write};
use std::collections::{BTreeSet, HashMap};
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

fn midi(src: &str) -> Vec<u8> {
    write(&parse(src).unwrap(), &MidiOptions::default()).unwrap()
}

// ---------------------------------------------------------------------------
// Golden bytes
// ---------------------------------------------------------------------------

#[test]
fn golden_two_notes() {
    let bytes = midi(
        "@0 tempo 1/4 = 120\n@0 meter 4/4\n@0 key G major\n@0 part 1 \"Piano\"\n@0 voice 1 1\n@0 1/4 1 C4\n@1/4 1/4 1 D4 vel=100\n",
    );
    #[rustfmt::skip]
    let expected: Vec<u8> = [
        &b"MThd"[..], &[0, 0, 0, 6, 0, 1, 0, 2, 0x01, 0xE0],
        b"MTrk", &[0, 0, 0, 25],
        &[0x00, 0xFF, 0x51, 0x03, 0x07, 0xA1, 0x20],        // 500000 µs / quarter
        &[0x00, 0xFF, 0x58, 0x04, 4, 2, 24, 8],             // 4/4
        &[0x00, 0xFF, 0x59, 0x02, 1, 0],                    // G major: 1 sharp
        &[0x00, 0xFF, 0x2F, 0x00],
        b"MTrk", &[0, 0, 0, 34],
        &[0x00, 0xFF, 0x03, 5], b"Piano",
        &[0x00, 0xC0, 0],                                   // program 0
        &[0x00, 0x90, 60, 80],
        &[0x83, 0x60, 0x80, 60, 64],                        // +480 ticks
        &[0x00, 0x90, 62, 100],
        &[0x83, 0x60, 0x80, 62, 64],
        &[0x00, 0xFF, 0x2F, 0x00],
    ]
    .concat();
    assert_eq!(bytes, expected);
}

#[test]
fn golden_drums_pedal_dyn() {
    let bytes = midi(concat!(
        "@0 tempo 3/8 = 40\n@0 meter 6/8\n@0 key D minor\n",
        "@0 part 1 \"Lead\"\n@0 part 2 \"kit\"\n@0 voice 1 1\n@0 voice 2 2\n",
        "@0 instr 1 gm 40\n@0 instr 2 drums\n",
        "@0 pedal 1 down\n@0 dyn 1 60\n@0 1/8 1 A4\n@0 1/8 2 C2\n@1/8 pedal 1 up\n",
    ));
    #[rustfmt::skip]
    let expected: Vec<u8> = [
        &b"MThd"[..], &[0, 0, 0, 6, 0, 1, 0, 3, 0x01, 0xE0],
        b"MTrk", &[0, 0, 0, 25],
        &[0x00, 0xFF, 0x51, 0x03, 0x0F, 0x42, 0x40],        // dotted quarter = 40: 1000000 µs
        &[0x00, 0xFF, 0x58, 0x04, 6, 3, 24, 8],
        &[0x00, 0xFF, 0x59, 0x02, 0xFF, 1],                 // D minor: 1 flat
        &[0x00, 0xFF, 0x2F, 0x00],
        b"MTrk", &[0, 0, 0, 36],
        &[0x00, 0xFF, 0x03, 4], b"Lead",
        &[0x00, 0xC0, 40],
        &[0x00, 0xB0, 64, 127],                             // pedal before level
        &[0x00, 0xB0, 11, 60],
        &[0x00, 0x90, 69, 80],
        &[0x81, 0x70, 0x80, 69, 64],                        // +240: off before pedal up
        &[0x00, 0xB0, 64, 0],
        &[0x00, 0xFF, 0x2F, 0x00],
        b"MTrk", &[0, 0, 0, 20],
        &[0x00, 0xFF, 0x03, 3], b"kit",
        &[0x00, 0x99, 36, 80],                              // channel 9, no program
        &[0x81, 0x70, 0x89, 36, 64],
        &[0x00, 0xFF, 0x2F, 0x00],
    ]
    .concat();
    assert_eq!(bytes, expected);
}

// ---------------------------------------------------------------------------
// Read-back
// ---------------------------------------------------------------------------

/// What the test reader extracts from an SMF.
#[derive(Default, Debug)]
struct Smf {
    format: u16,
    tpq: u16,
    tracks: usize,
    /// (on tick, key, duration in ticks), all channels.
    notes: BTreeSet<(u64, u8, u64)>,
    /// channel of every note.
    note_channels: BTreeSet<u8>,
    /// (tick, channel, controller, value)
    ccs: Vec<(u64, u8, u8, u8)>,
    /// (tick, meta type, data)
    metas: Vec<(u64, u8, Vec<u8>)>,
}

fn read_vlq(b: &[u8], i: &mut usize) -> u64 {
    let mut n = 0;
    loop {
        let x = b[*i];
        *i += 1;
        n = (n << 7) | u64::from(x & 0x7F);
        if x & 0x80 == 0 {
            return n;
        }
    }
}

fn read_smf(b: &[u8]) -> Smf {
    assert_eq!(&b[0..4], b"MThd");
    let be16 = |i: usize| u16::from_be_bytes([b[i], b[i + 1]]);
    let be32 = |i: usize| u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]) as usize;
    let mut smf = Smf { format: be16(8), tpq: be16(12), ..Smf::default() };
    let ntracks = be16(10) as usize;
    let mut pos = 14;
    for _ in 0..ntracks {
        assert_eq!(&b[pos..pos + 4], b"MTrk");
        let end = pos + 8 + be32(pos + 4);
        let mut i = pos + 8;
        let mut tick = 0;
        let mut on: HashMap<(u8, u8), u64> = HashMap::new();
        let mut ended = false;
        while i < end {
            assert!(!ended, "event after end-of-track");
            tick += read_vlq(b, &mut i);
            let status = b[i];
            i += 1;
            match status {
                0xFF => {
                    let kind = b[i];
                    i += 1;
                    let len = read_vlq(b, &mut i) as usize;
                    smf.metas.push((tick, kind, b[i..i + len].to_vec()));
                    ended = kind == 0x2F;
                    i += len;
                }
                s if s & 0xF0 == 0x90 => {
                    let (ch, key) = (s & 0x0F, b[i]);
                    assert!(b[i + 1] > 0, "note-on with velocity 0");
                    assert!(on.insert((ch, key), tick).is_none(), "key {key} struck twice");
                    smf.note_channels.insert(ch);
                    i += 2;
                }
                s if s & 0xF0 == 0x80 => {
                    let (ch, key) = (s & 0x0F, b[i]);
                    let start = on.remove(&(ch, key)).expect("note-off without note-on");
                    smf.notes.insert((start, key, tick - start));
                    i += 2;
                }
                s if s & 0xF0 == 0xB0 => {
                    smf.ccs.push((tick, s & 0x0F, b[i], b[i + 1]));
                    i += 2;
                }
                s if s & 0xF0 == 0xC0 => i += 1,
                s => panic!("unexpected status {s:#x}"),
            }
        }
        assert!(ended, "track without end-of-track");
        assert!(on.is_empty(), "notes left sounding: {on:?}");
        assert_eq!(i, end);
        pos = end;
        smf.tracks += 1;
    }
    assert_eq!(pos, b.len());
    smf
}

fn tick(t: Time) -> u64 {
    let n = u128::from(*t.numer()) * 1920;
    let d = u128::from(*t.denom());
    ((2 * n + d) / (2 * d)) as u64
}

/// `erase(score)` in ticks.
fn erased_ticks(score: &Score) -> BTreeSet<(u64, u8, u64)> {
    erase(score)
        .into_iter()
        .map(|(at, key, dur)| (tick(at), key as u8, tick(at + dur) - tick(at)))
        .collect()
}

#[test]
fn examples_read_back_as_erase() {
    for name in VALID {
        let score = parse(&example(name)).unwrap();
        let smf = read_smf(&write(&score, &MidiOptions::default()).unwrap());
        assert_eq!((smf.format, smf.tpq), (1, 480), "{name}");
        assert_eq!(smf.notes, erased_ticks(&score), "{name}");
    }
}

#[test]
fn drums_example_uses_channel_nine() {
    let smf = read_smf(&midi(&example("07_drums.sir")));
    assert_eq!(smf.note_channels, BTreeSet::from([9]));
    assert_eq!(smf.tracks, 2, "conductor + one drum group");
}

#[test]
fn chords_example_repedals() {
    let smf = read_smf(&midi(&example("03_chords.sir")));
    let pedal: Vec<(u64, u8)> =
        smf.ccs.iter().filter(|c| c.2 == 64).map(|c| (c.0, c.3)).collect();
    assert_eq!(
        pedal,
        [(0, 127), (960, 0), (960, 127), (1920, 0), (1920, 127), (2880, 0), (2880, 127), (3840, 0)]
    );
}

#[test]
fn ensemble_example_tempo_change_and_expression() {
    let smf = read_smf(&midi(&example("05_ensemble.sir")));
    let tempos: Vec<u64> = smf.metas.iter().filter(|m| m.1 == 0x51).map(|m| m.0).collect();
    assert!(tempos.len() >= 2, "tempo change written: {tempos:?}");
    assert!(smf.ccs.iter().any(|c| c.2 == 11), "dyn written as CC 11");
}

#[test]
fn errors() {
    let header = "@0 tempo 1/4 = 120\n@0 meter 4/4\n@0 key C major\n";
    // One part, 16 voices with 16 different levels: 16 channels.
    let mut body = String::from("@0 part 1 \"P\"\n");
    for v in 1..=16 {
        body.push_str(&format!("@0 voice {v} 1\n"));
    }
    for v in 1..=16 {
        body.push_str(&format!("@0 dyn {v} {v}\n"));
    }
    let score = parse(&format!("{header}{body}")).unwrap();
    assert_eq!(write(&score, &MidiOptions::default()), Err(TargetError::TooManyChannels(16)));

    let slow = parse("@0 tempo 1/64 = 1\n@0 meter 4/4\n@0 key C major\n").unwrap();
    assert!(matches!(write(&slow, &MidiOptions::default()), Err(TargetError::MidiLimit(_))));
}
