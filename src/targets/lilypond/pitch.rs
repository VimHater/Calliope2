//! Spelled pitch → LilyPond name (`docs/targets.md` §5.2): absolute mode,
//! Dutch names (LilyPond's default). Spelling comes from the IR, so there is
//! no enharmonic guessing.

use crate::scoreir::{Pitch, PitchClass};

/// `C → c`, `Eb → ees`, `F## → fisis`.
pub fn class_name(c: PitchClass) -> String {
    let mut s = c.letter.to_char().to_ascii_lowercase().to_string();
    let acc = if c.acc >= 0 { "is" } else { "es" };
    s.push_str(&acc.repeat(usize::from(c.acc.unsigned_abs())));
    s
}

/// `C4 → c'`, `Eb4 → ees'`, `F#3 → fis`, `Bbb2 → beses,` (LilyPond's `c` is C3).
pub fn note_name(p: Pitch) -> String {
    let marks = i32::from(p.octave) - 3;
    let mark = if marks >= 0 { "'" } else { "," };
    format!("{}{}", class_name(p.class), mark.repeat(marks.unsigned_abs() as usize))
}

/// LilyPond `drummode` name of a General MIDI drum key (35..=81).
pub fn drum_name(key: i32) -> Option<&'static str> {
    const NAMES: [&str; 47] = [
        "acousticbassdrum", // 35
        "bassdrum",
        "sidestick",
        "acousticsnare",
        "handclap",
        "electricsnare", // 40
        "lowfloortom",
        "closedhihat",
        "highfloortom",
        "pedalhihat",
        "lowtom", // 45
        "openhihat",
        "lowmidtom",
        "himidtom",
        "crashcymbala",
        "hightom", // 50
        "ridecymbala",
        "chinesecymbal",
        "ridebell",
        "tambourine",
        "splashcymbal", // 55
        "cowbell",
        "crashcymbalb",
        "vibraslap",
        "ridecymbalb",
        "hibongo", // 60
        "lobongo",
        "mutehiconga",
        "openhiconga",
        "loconga",
        "hitimbale", // 65
        "lotimbale",
        "hiagogo",
        "loagogo",
        "cabasa",
        "maracas", // 70
        "shortwhistle",
        "longwhistle",
        "shortguiro",
        "longguiro",
        "claves", // 75
        "hiwoodblock",
        "lowoodblock",
        "mutecuica",
        "opencuica",
        "mutetriangle", // 80
        "opentriangle",
    ];
    usize::try_from(key - 35).ok().and_then(|i| NAMES.get(i).copied())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scoreir::Letter;

    fn p(letter: Letter, acc: i8, octave: i8) -> Pitch {
        Pitch::new(letter, acc, octave).unwrap()
    }

    #[test]
    fn names() {
        assert_eq!(note_name(p(Letter::C, 0, 4)), "c'");
        assert_eq!(note_name(p(Letter::E, -1, 4)), "ees'");
        assert_eq!(note_name(p(Letter::F, 1, 3)), "fis");
        assert_eq!(note_name(p(Letter::B, -2, 2)), "beses,");
        assert_eq!(note_name(p(Letter::G, 2, 6)), "gisis'''");
        assert_eq!(note_name(p(Letter::A, 0, 0)), "a,,,");
    }

    #[test]
    fn drums() {
        assert_eq!(drum_name(35), Some("acousticbassdrum"));
        assert_eq!(drum_name(36), Some("bassdrum"));
        assert_eq!(drum_name(38), Some("acousticsnare"));
        assert_eq!(drum_name(42), Some("closedhihat"));
        assert_eq!(drum_name(81), Some("opentriangle"));
        assert_eq!(drum_name(34), None);
        assert_eq!(drum_name(82), None);
    }
}
