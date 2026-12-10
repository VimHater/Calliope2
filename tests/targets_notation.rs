//! `targets::notation`: staves, events (chords + rests), bars.

use calliope::scoreir::{Score, Time, parse};
use calliope::targets::notation::{Bar, Event, PartLayout, Staff, bars, events, parts};
use std::path::PathBuf;

fn example(name: &str) -> Score {
    let path: PathBuf = [env!("CARGO_MANIFEST_DIR"), "docs/examples/scoreir", name].iter().collect();
    parse(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

const HEADER: &str = "@0 tempo 1/4 = 120\n@0 meter 4/4\n@0 key C major\n";

fn score(body: &str) -> Score {
    parse(&format!("{HEADER}{body}")).unwrap()
}

fn t(n: u64, d: u64) -> Time {
    Time::new(n, d)
}

/// Events as `"C4.E4 1/4"` / `"r 1/2"` strings, for compact assertions.
fn show(evs: &[Event]) -> Vec<String> {
    evs.iter()
        .map(|e| {
            let dur = calliope::scoreir::print::fmt_time(e.dur());
            match e {
                Event::Chord { notes, .. } => {
                    let names: Vec<String> = notes.iter().map(|n| n.pitch.to_string()).collect();
                    format!("{} {dur}", names.join("."))
                }
                Event::Rest { .. } => format!("r {dur}"),
            }
        })
        .collect()
}

fn staff(name: Option<&str>, voices: &[u32]) -> Staff {
    Staff { name: name.map(str::to_string), voices: voices.to_vec() }
}

fn part(part: u32, name: &str, staves: Vec<Staff>) -> PartLayout {
    PartLayout { part, name: name.to_string(), staves }
}

// ---- parts ----------------------------------------------------------------

#[test]
fn parts_piano_split() {
    // Voices 1 and 3 share "rightHand": one part, two staves.
    assert_eq!(
        parts(&example("04_piano_split.sir")),
        [part(1, "Piano", vec![staff(Some("rightHand"), &[1, 3]), staff(Some("leftHand"), &[2])])]
    );
}

#[test]
fn parts_drums_share_one_staff() {
    assert_eq!(parts(&example("07_drums.sir")), [part(1, "Drums", vec![staff(Some("kit"), &[1, 2])])]);
}

#[test]
fn parts_one_staff_each() {
    assert_eq!(parts(&example("01_scale.sir")), [part(1, "Piano", vec![staff(None, &[1])])]);
    assert_eq!(
        parts(&example("05_ensemble.sir")),
        [part(1, "Violin", vec![staff(None, &[1])]), part(2, "Bass", vec![staff(None, &[2])])]
    );
}

#[test]
fn parts_order_and_local_staff_names() {
    // Parts in part-number order; staves by lowest voice; unnamed voices get
    // their own staff; the same staff name in two parts is two staves; a part
    // without voices is not printed.
    let s = score(concat!(
        "@0 part 1 \"B\"\n@0 part 2 \"A\"\n@0 part 3 \"Empty\"\n",
        "@0 voice 1 2 \"up\"\n@0 voice 2 1 \"up\"\n@0 voice 3 2\n@0 voice 4 2 \"up\"\n@0 voice 5 1\n",
    ));
    assert_eq!(
        parts(&s),
        [
            part(1, "B", vec![staff(Some("up"), &[2]), staff(None, &[5])]),
            part(2, "A", vec![staff(Some("up"), &[1, 4]), staff(None, &[3])]),
        ]
    );
}

// ---- events ---------------------------------------------------------------

#[test]
fn events_fill_gaps_with_rests() {
    let s = example("05_ensemble.sir");
    // Violin: triplet, rest on beat 2, ...
    assert_eq!(
        show(&events(&s, 1)),
        ["E5 1/12", "F#5 1/12", "G5 1/12", "r 1/4", "B4 1/4", "A4 1/2", "D#4 1/4", "E4 3/4"]
    );
    // Bass: rest where the violin has its leading tone.
    assert_eq!(show(&events(&s, 2)), ["E2 3/4", "B1 1/2", "r 1/4", "E2 3/4"]);
}

#[test]
fn events_leading_rest_and_chords() {
    let s = score("@1/4 1/4 1 E4\n@1/4 1/4 1 C4\n@1/4 1/4 1 G4\n@1 1/2 1 D4\n");
    let evs = events(&s, 1);
    assert_eq!(show(&evs), ["r 1/4", "C4.E4.G4 1/4", "r 1/2", "D4 1/2"]);
    // gap-free: each event starts where the previous ended
    for w in evs.windows(2) {
        assert_eq!(w[0].end(), w[1].at());
    }
    assert_eq!(evs[0].at(), t(0, 1));
    assert_eq!(evs.last().unwrap().end(), t(3, 2));
    assert!(events(&s, 2).is_empty());
}

#[test]
fn events_chord_order_by_pitch_not_spelling() {
    // B#3 sounds as C4 but is the lower spelled pitch.
    let s = score("@0 1/4 1 B#3\n@0 1/4 1 C4\n");
    assert_eq!(show(&events(&s, 1)), ["B#3.C4 1/4"]);
}

// ---- bars -----------------------------------------------------------------

fn bar(number: u32, start: Time, len: Time, meter: (u32, u32)) -> Bar {
    Bar { number, start, len, meter }
}

#[test]
fn bars_cover_the_end() {
    // 3/4, music ends at @9/4: exactly 3 bars.
    let b = bars(&example("05_ensemble.sir"));
    assert_eq!(
        b,
        [
            bar(1, t(0, 1), t(3, 4), (3, 4)),
            bar(2, t(3, 4), t(3, 4), (3, 4)),
            bar(3, t(3, 2), t(3, 4), (3, 4)),
        ]
    );
    // Ends mid-bar: last bar keeps its full length.
    let b = bars(&score("@0 5/4 1 C4\n"));
    assert_eq!(b, [bar(1, t(0, 1), t(1, 1), (4, 4)), bar(2, t(1, 1), t(1, 1), (4, 4))]);
    assert!(bars(&score("")).is_empty());
}

#[test]
fn bars_meter_change() {
    // On a barline: clean switch.
    let b = bars(&score("@0 2 1 C4\n@1 meter 3/8\n"));
    assert_eq!(
        b,
        [
            bar(1, t(0, 1), t(1, 1), (4, 4)),
            bar(2, t(1, 1), t(3, 8), (3, 8)),
            bar(3, t(11, 8), t(3, 8), (3, 8)),
            bar(4, t(7, 4), t(3, 8), (3, 8)),
        ]
    );
    // Mid-bar: the bar in progress is cut short.
    let b = bars(&score("@0 3/2 1 C4\n@1/2 meter 2/4\n"));
    assert_eq!(
        b,
        [
            bar(1, t(0, 1), t(1, 2), (4, 4)),
            bar(2, t(1, 2), t(1, 2), (2, 4)),
            bar(3, t(1, 1), t(1, 2), (2, 4)),
        ]
    );
    assert_eq!(b[0].full_len(), t(1, 1));
    assert_eq!(b[0].end(), b[1].start);
}
