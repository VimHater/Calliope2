//! MusicXML → Score IR on small hand-written files, plus the optional corpus.

use calliope::scoreir::print;
use calliope_musicxml::{Error, Import, Kind, import};

/// A one-part score: `<part-list>` and the measures' XML.
fn score(attrs: &str, measures: &[&str]) -> String {
    let body: String = measures
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let a = if i == 0 { format!("<attributes><divisions>4</divisions>{attrs}</attributes>") } else { String::new() };
            format!("<measure number=\"{}\">{a}{m}</measure>", i + 1)
        })
        .collect();
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1">{body}</part>
</score-partwise>"#
    )
}

const COMMON: &str = "<key><fifths>0</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time>";

/// `<note>`: step+octave like `C4`, `Bb3`, `F#5`, duration in divisions
/// (4 = quarter), then extra XML.
fn n(pitch: &str, dur: u32, extra: &str) -> String {
    let (step, rest) = pitch.split_at(1);
    let (alter, octave) = match rest.chars().next() {
        Some('#') => (1, &rest[1..]),
        Some('b') => (-1, &rest[1..]),
        _ => (0, rest),
    };
    format!(
        "<note><pitch><step>{step}</step><alter>{alter}</alter><octave>{octave}</octave></pitch><duration>{dur}</duration>{extra}</note>"
    )
}

fn rest(dur: u32) -> String {
    format!("<note><rest/><duration>{dur}</duration></note>")
}

fn run(xml: &str) -> Import {
    import(xml.as_bytes()).unwrap_or_else(|e| panic!("{e}"))
}

/// The note and control lines (after the header) as printed.
fn body(i: &Import) -> Vec<String> {
    print(&i.score).lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect()
}

fn count(i: &Import, kind: Kind, what: &str) -> usize {
    i.report.items.get(&(kind, what.to_string())).map_or(0, |t| t.count)
}

#[test]
fn notes_chords_rests_and_header() {
    let m = format!("{}{}{}{}", n("C4", 4, ""), n("E4", 4, "<chord/>"), rest(4), n("Bb3", 8, ""));
    let i = run(&score(COMMON, &[&m]));
    assert_eq!(
        body(&i),
        [
            "@0 tempo 1/4 = 120",
            "@0 meter 4/4",
            "@0 key C major",
            "@0 part 1 \"Piano\"",
            "@0 voice 1 1",
            "@0 1/4 1 C4",
            "@0 1/4 1 E4",
            "@1/2 1/2 1 Bb3",
        ]
    );
    assert_eq!(count(&i, Kind::Approximated, "no tempo at the start (quarter = 120 assumed)"), 1);
    assert_eq!((i.report.parts, i.report.voices, i.report.notes), (1, 1, 3));
}

#[test]
fn two_voices_on_two_staves() {
    let m = format!(
        "{}<backup><duration>16</duration></backup>{}",
        n("E5", 16, "<voice>1</voice><staff>1</staff>"),
        n("C3", 16, "<voice>5</voice><staff>2</staff>")
    );
    let i = run(&score(&format!("{COMMON}<staves>2</staves>"), &[&m]));
    let b = body(&i);
    assert!(b.contains(&"@0 voice 1 1 \"staff1\"".to_string()), "{b:?}");
    assert!(b.contains(&"@0 voice 2 1 \"staff2\"".to_string()), "{b:?}");
    assert!(b.contains(&"@0 1 2 C3".to_string()), "{b:?}");
}

#[test]
fn ties_merge_across_the_barline_and_tuplets_are_exact() {
    let m1 = format!("{}{}", rest(12), n("G4", 4, "<tie type=\"start\"/>"));
    // Triplet eighths with divisions 4: no exact division count, so use 6.
    let m2 = format!(
        "<attributes><divisions>6</divisions></attributes>{}{}{}{}{}",
        n("G4", 6, "<tie type=\"stop\"/>"),
        n("A4", 2, "<time-modification><actual-notes>3</actual-notes><normal-notes>2</normal-notes></time-modification>"),
        n("B4", 2, ""),
        n("C5", 2, ""),
        rest(12)
    );
    let i = run(&score(COMMON, &[&m1, &m2]));
    let b = body(&i);
    assert!(b.contains(&"@3/4 1/2 1 G4".to_string()), "tie merged: {b:?}");
    assert!(b.contains(&"@5/4 1/12 1 A4".to_string()), "{b:?}");
    assert!(b.contains(&"@4/3 1/12 1 B4".to_string()), "{b:?}");
    assert!(b.contains(&"@17/12 1/12 1 C5".to_string()), "{b:?}");
}

#[test]
fn repeats_and_voltas_are_written_out() {
    // |: m1 | m2 [1. m3 :| [2. m4 | m5
    let bar = |s: &str| format!("<barline>{s}</barline>");
    let ms = [
        format!("{}{}", bar("<repeat direction=\"forward\"/>"), n("C4", 16, "")),
        n("D4", 16, ""),
        format!(
            "{}{}{}",
            bar("<ending number=\"1\" type=\"start\"/>"),
            n("E4", 16, ""),
            bar("<repeat direction=\"backward\"/><ending number=\"1\" type=\"stop\"/>")
        ),
        format!("{}{}{}", bar("<ending number=\"2\" type=\"start\"/>"), n("F4", 16, ""), bar("<ending number=\"2\" type=\"discontinue\"/>")),
        n("G4", 16, ""),
    ];
    let refs: Vec<&str> = ms.iter().map(String::as_str).collect();
    let i = run(&score(COMMON, &refs));
    let pitches: Vec<String> = i.score.notes().map(|n| n.pitch.to_string()).collect();
    assert_eq!(pitches, ["C4", "D4", "E4", "C4", "D4", "F4", "G4"]);
    assert_eq!((i.report.measures_written, i.report.measures_played), (5, 7));
}

#[test]
fn dynamics_hairpins_and_pedal() {
    let dir = |x: &str| format!("<direction><direction-type>{x}</direction-type></direction>");
    let m1 = format!(
        "{}{}{}{}",
        dir("<dynamics><p/></dynamics>"),
        dir("<pedal type=\"start\"/>"),
        dir("<wedge type=\"crescendo\"/>"),
        n("C4", 16, "")
    );
    let m2 = format!(
        "{}{}{}{}{}",
        dir("<wedge type=\"stop\"/>"),
        dir("<dynamics><f/></dynamics>"),
        dir("<pedal type=\"change\"/>"),
        n("D4", 16, ""),
        dir("<pedal type=\"stop\"/>")
    );
    let i = run(&score(COMMON, &[&m1, &m2]));
    let b = body(&i);
    // p (40) ramps up in sixteenths to f (88) at the hairpin's end.
    assert!(b.contains(&"@0 dyn 1 40".to_string()), "{b:?}");
    assert!(b.contains(&"@1/2 dyn 1 64".to_string()), "halfway: {b:?}");
    assert!(b.contains(&"@1 dyn 1 88".to_string()), "{b:?}");
    let pedal: Vec<&String> = b.iter().filter(|l| l.contains("pedal")).collect();
    assert_eq!(pedal, ["@0 pedal 1 down", "@1 pedal 1 down", "@2 pedal 1 up"]);
}

#[test]
fn a_held_chord_note_moves_to_an_extra_voice() {
    // A chord whose E4 is held for the whole bar while the voice moves on to D4.
    let m = format!("{}{}{}", n("C4", 8, ""), n("E4", 16, "<chord/>"), n("D4", 8, ""));
    let i = run(&score(COMMON, &[&m]));
    assert_eq!(i.report.voices, 2);
    assert_eq!(count(&i, Kind::Split, "chord note of a different length (written)"), 1);
    let b = body(&i);
    assert!(b.contains(&"@0 1 2 E4".to_string()), "{b:?}");
    assert!(b.contains(&"@1/2 1/2 1 D4".to_string()), "{b:?}");
}

#[test]
fn transposing_instrument_sounds_concert_pitch() {
    // B-flat clarinet: written D5 sounds C5.
    let attrs = format!("{COMMON}<transpose><diatonic>-1</diatonic><chromatic>-2</chromatic></transpose>");
    let i = run(&score(&attrs, &[&n("D5", 16, "")]));
    assert_eq!(i.score.notes().next().unwrap().pitch.to_string(), "C5");
}

#[test]
fn notation_only_content_is_reported() {
    let m = format!(
        "{}{}",
        n("C4", 8, "<notations><slur type=\"start\"/><technical><fingering>1</fingering></technical></notations>"),
        n("E4", 8, "<notations><slur type=\"stop\"/></notations>")
    );
    let i = run(&score(COMMON, &[&m]));
    assert_eq!(count(&i, Kind::Skipped, "notation `slur`"), 2);
    assert_eq!(count(&i, Kind::Skipped, "technical `fingering`"), 1);
    assert_eq!(i.report.notes, 2);
}

/// The notes of the score as `(at, dur, pitch, vel)` strings.
fn notes(i: &Import) -> Vec<String> {
    i.score.notes().map(|n| format!("{} {} {} {}", n.at, n.dur, n.pitch, n.vel)).collect()
}

fn notations(x: &str) -> String {
    format!("<notations>{x}</notations>")
}

#[test]
fn articulations_change_length_and_velocity() {
    let m = format!(
        "{}{}{}",
        n("C4", 4, &notations("<articulations><staccato/></articulations>")),
        n("D4", 4, &notations("<articulations><accent/><staccatissimo/></articulations>")),
        n("E4", 8, &notations("<articulations><tenuto/></articulations>"))
    );
    let i = run(&score(COMMON, &[&m]));
    assert_eq!(notes(&i), ["0 1/8 C4 80", "1/4 1/16 D4 100", "1/2 1/2 E4 80"]);
    assert_eq!(count(&i, Kind::Realized, "staccato (half length)"), 1);
}

#[test]
fn a_chord_shares_the_articulation_of_one_note() {
    let m = format!(
        "{}{}{}",
        n("C4", 4, &notations("<articulations><staccato/><accent/></articulations>")),
        n("E4", 4, "<chord/>"),
        rest(12)
    );
    let i = run(&score(COMMON, &[&m]));
    assert_eq!(notes(&i), ["0 1/8 C4 100", "0 1/8 E4 100"]);
    assert_eq!(i.report.total(Kind::Split), 0);
}

#[test]
fn staccato_shortens_the_end_of_a_tied_note() {
    let m1 = format!("{}{}", rest(12), n("G4", 4, "<tie type=\"start\"/>"));
    let m2 = format!("{}{}", n("G4", 4, &format!("<tie type=\"stop\"/>{}", notations("<articulations><staccato/></articulations>"))), rest(12));
    let i = run(&score(COMMON, &[&m1, &m2]));
    assert_eq!(notes(&i), ["3/4 3/8 G4 80"]);
}

#[test]
fn grace_notes_take_time_from_the_next_note() {
    // Acciaccatura before a quarter: a 32nd, taken from the quarter's start.
    let accia = "<note><grace slash=\"yes\"/><pitch><step>D</step><octave>5</octave></pitch><voice>1</voice></note>";
    // Appoggiatura before a half: takes half of it.
    let appo = "<note><grace/><pitch><step>F</step><octave>5</octave></pitch><voice>1</voice></note>";
    let m = format!("{accia}{}{}{appo}{}", n("C5", 4, ""), n("E4", 4, "<chord/>"), n("E5", 8, ""));
    let i = run(&score(COMMON, &[&m]));
    assert_eq!(
        notes(&i),
        ["0 1/32 D5 80", "1/32 7/32 E4 80", "1/32 7/32 C5 80", "1/4 1/4 F5 80", "1/2 1/4 E5 80"]
    );
    assert_eq!(i.report.total(Kind::Split), 0);
}

#[test]
fn ornaments_become_notes_spelled_in_the_key() {
    // G major: the F neighbour is F#, unless an accidental mark says
    // otherwise (the turn's lower note is marked natural).
    let g = "<key><fifths>1</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time>";
    let m = format!(
        "{}{}{}",
        n("E5", 4, &notations("<ornaments><inverted-mordent/></ornaments>")),
        n("G4", 4, &notations("<ornaments><turn/><accidental-mark placement=\"below\">natural</accidental-mark></ornaments>")),
        n("A4", 8, &notations("<ornaments><trill-mark/></ornaments>"))
    );
    let i = run(&score(g, &[&m]));
    let ns = notes(&i);
    assert_eq!(&ns[..3], ["0 1/32 E5 80", "1/32 1/32 F#5 80", "1/16 3/16 E5 80"]);
    assert_eq!(&ns[3..7], ["1/4 1/16 A4 80", "5/16 1/16 G4 80", "3/8 1/16 F4 80", "7/16 1/16 G4 80"]);
    // Trill on a half note: 16 alternating 32nds, A4 B4 …
    assert_eq!(ns.len(), 7 + 16);
    assert_eq!(&ns[7..9], ["1/2 1/32 A4 80", "17/32 1/32 B4 80"]);
}

#[test]
fn arpeggio_rolls_and_splits_the_voice() {
    let arp = notations("<arpeggiate/>");
    let m = format!("{}{}{}{}", n("C4", 8, &arp), n("E4", 8, &format!("<chord/>{arp}")), n("G4", 8, &format!("<chord/>{arp}")), rest(8));
    let i = run(&score(COMMON, &[&m]));
    assert_eq!(notes(&i), ["0 1/2 C4 80", "1/64 31/64 E4 80", "1/32 15/32 G4 80"]);
    // Staggered notes overlap inside one voice: two extra voices.
    assert_eq!(count(&i, Kind::Split, "overlaps the previous note of its voice (arpeggio)"), 2);
    assert_eq!(i.report.voices, 3);
}

#[test]
fn fermata_halves_the_tempo_while_it_lasts() {
    let tempo = "<direction><direction-type><metronome><beat-unit>quarter</beat-unit><per-minute>100</per-minute></metronome></direction-type></direction>";
    let m = format!("{tempo}{}{}{}", n("C4", 8, ""), n("D4", 4, &notations("<fermata/>")), n("E4", 4, ""));
    let i = run(&score(COMMON, &[&m]));
    let b = body(&i);
    let tempos: Vec<&String> = b.iter().filter(|l| l.contains("tempo")).collect();
    assert_eq!(tempos, ["@0 tempo 1/4 = 100", "@1/2 tempo 1/4 = 50", "@3/4 tempo 1/4 = 100"]);
}

/// A ZIP archive with stored (uncompressed) entries.
fn stored_zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let offset = out.len() as u32;
        let header = |sig: u32| -> Vec<u8> {
            let mut h = sig.to_le_bytes().to_vec();
            h.extend_from_slice(&[20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]); // version, flags, method 0, time, date, crc
            h.extend_from_slice(&(data.len() as u32).to_le_bytes());
            h.extend_from_slice(&(data.len() as u32).to_le_bytes());
            h.extend_from_slice(&(name.len() as u16).to_le_bytes());
            h.extend_from_slice(&0u16.to_le_bytes());
            h
        };
        out.extend(header(0x0403_4b50));
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
        let mut c = 0x0201_4b50u32.to_le_bytes().to_vec();
        c.extend_from_slice(&[20, 0]); // version made by
        c.extend(header(0).split_off(4)); // version needed .. extra length
        c.extend_from_slice(&[0; 6]); // comment length, disk, internal attrs
        c.extend_from_slice(&[0; 4]); // external attrs
        c.extend_from_slice(&offset.to_le_bytes());
        c.extend_from_slice(name.as_bytes());
        central.extend(c);
    }
    let cd_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&[0, 0, 0, 0]);
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&[0, 0]);
    out
}

#[test]
fn mxl_archive_uses_the_container() {
    let xml = score(COMMON, &[&n("A4", 16, "")]);
    let container = br#"<container><rootfiles><rootfile full-path="music/score.xml"/></rootfiles></container>"#;
    let zip = stored_zip(&[("META-INF/container.xml", container), ("music/score.xml", xml.as_bytes())]);
    let i = import(&zip).unwrap();
    assert_eq!(i.score.notes().next().unwrap().pitch.to_string(), "A4");

    let broken = stored_zip(&[("META-INF/container.xml", br#"<container><rootfiles><rootfile full-path="x.xml"/></rootfiles></container>"#)]);
    assert!(matches!(import(&broken), Err(Error::Zip(_))));
}

#[test]
fn errors() {
    assert!(matches!(import(b"<score-timewise/>"), Err(Error::Unsupported(_))));
    assert!(matches!(import(b"<html/>"), Err(Error::Unsupported(_))));
    assert!(matches!(import(b"not xml <"), Err(Error::Xml(_))));
}

/// Every `.mxl` / `.musicxml` in the corpus imports into a valid Score IR (the
/// importer validates before returning). The corpus is `$CALLIOPE_MXL_CORPUS`,
/// else `corpus/musicxml/` at the workspace root (git-ignored: third-party
/// scores stay local). Skipped when neither exists.
#[test]
fn corpus() {
    let default = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .expect("crates/musicxml is two levels below the workspace root")
        .join("corpus")
        .join("musicxml");
    let dir = match std::env::var_os("CALLIOPE_MXL_CORPUS") {
        Some(d) => std::path::PathBuf::from(d),
        None if default.is_dir() => default,
        None => return,
    };
    let mut seen = 0;
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        if !matches!(path.extension().and_then(|e| e.to_str()), Some("mxl" | "musicxml" | "xml")) {
            continue;
        }
        let i = import(&std::fs::read(&path).unwrap()).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(i.report.notes > 0, "{}", path.display());
        seen += 1;
    }
    assert!(seen > 0, "no MusicXML files in {}", dir.to_string_lossy());
}
