//! Score IR: the low-level, flat, time-sorted representation every back end
//! reads. Design and invariants: `docs/scoreir.md`.
//!
//! A [`Score`] is a list of [`Line`]s. Times are exact rationals in whole notes
//! from the start of the piece ([`Time`]); pitches keep their spelling
//! ([`Pitch`]). Anything a back end can derive (rests, bars, ties, tuplets,
//! seconds) is not stored; back ends compute it (`crate::targets`).
//!
//! Text form (`.sir`): [`parse()`] reads it, [`print()`] writes the canonical form.
//! [`validate()`] checks the invariants of `docs/scoreir.md` §4.

use num_rational::Ratio;
use std::cmp::Ordering;
use std::collections::BTreeMap;

pub mod parse;
pub mod print;
pub mod validate;

pub use parse::{ParseError, ParseErrorKind, parse, parse_with_lines};
pub use print::print;
pub use validate::{Rule, Violation, is_well_formed, validate};

/// Score time in whole notes from the start (`1/4` = one quarter note).
/// Always reduced. Unsigned: `a - b` with `b > a` panics (overflow checks are
/// on in every profile, see `Cargo.toml`), so compare before subtracting.
pub type Time = Ratio<u64>;

/// Voice number (positive). One voice = one melodic line of notes/chords.
pub type Voice = u32;

/// Part number (positive). One part = the music of one player; it owns the
/// instrument and the sustain pedal. Separate from voice numbers.
pub type Part = u32;

/// `vel` when a note line has no `vel=` field.
pub const DEFAULT_VEL: u8 = 80;
/// Level of a voice before its first `dyn` line.
pub const DEFAULT_DYN: u8 = 127;
/// Largest valid `vel`, `dyn` level and `gm` program.
pub const MAX_LEVEL: u8 = 127;
/// Allowed meter denominators (powers of two).
pub const METER_DENOMINATORS: [u32; 7] = [1, 2, 4, 8, 16, 32, 64];

// ---------------------------------------------------------------------------
// Pitch
// ---------------------------------------------------------------------------

/// Diatonic letter. Declaration order = staff order within an octave.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Letter {
    C,
    D,
    E,
    F,
    G,
    A,
    B,
}

impl Letter {
    pub const ALL: [Letter; 7] = [
        Letter::C,
        Letter::D,
        Letter::E,
        Letter::F,
        Letter::G,
        Letter::A,
        Letter::B,
    ];

    /// Semitones above C of the natural note (`C` = 0 … `B` = 11).
    pub fn semitone(self) -> i32 {
        [0, 2, 4, 5, 7, 9, 11][self as usize]
    }

    /// `'A'..='G'` (uppercase only) to a letter.
    pub fn from_char(c: char) -> Option<Letter> {
        match c {
            'C' => Some(Letter::C),
            'D' => Some(Letter::D),
            'E' => Some(Letter::E),
            'F' => Some(Letter::F),
            'G' => Some(Letter::G),
            'A' => Some(Letter::A),
            'B' => Some(Letter::B),
            _ => None,
        }
    }

    pub fn to_char(self) -> char {
        ['C', 'D', 'E', 'F', 'G', 'A', 'B'][self as usize]
    }
}

/// A spelled pitch class: letter plus accidental (`Eb`, `F#`), no octave.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct PitchClass {
    pub letter: Letter,
    /// Accidental in semitones, `-2..=2` (`bb`, `b`, natural, `#`, `##`).
    pub acc: i8,
}

impl PitchClass {
    pub const MIN_ACC: i8 = -2;
    pub const MAX_ACC: i8 = 2;

    /// `None` when `acc` is outside `-2..=2`.
    pub fn new(letter: Letter, acc: i8) -> Option<PitchClass> {
        (Self::MIN_ACC..=Self::MAX_ACC)
            .contains(&acc)
            .then_some(PitchClass { letter, acc })
    }
}

/// A spelled pitch in scientific notation: `C4` is middle C (MIDI 60).
///
/// Ordering (used for canonical line order) is by sounding pitch
/// ([`Pitch::midi`]), then by staff position, so `B#3 < C4` although both are
/// MIDI 60.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Pitch {
    pub class: PitchClass,
    pub octave: i8,
}

impl Pitch {
    /// `None` when the accidental is out of range.
    pub fn new(letter: Letter, acc: i8, octave: i8) -> Option<Pitch> {
        PitchClass::new(letter, acc).map(|class| Pitch { class, octave })
    }

    /// MIDI key number: `C4` = 60, `C-1` = 0. May fall outside `0..=127`;
    /// back ends that need a valid key must check.
    pub fn midi(self) -> i32 {
        12 * (self.octave as i32 + 1) + self.class.letter.semitone() + self.class.acc as i32
    }

    /// Canonical spelling of a MIDI key using naturals and sharps
    /// (`61` → `C#4`). Used for `drums` voices, where spelling carries no meaning.
    ///
    /// # Panics
    /// If the octave does not fit in `i8` (|key| beyond about 1500).
    pub fn from_midi_sharp(key: i32) -> Pitch {
        const SPELLING: [(Letter, i8); 12] = [
            (Letter::C, 0),
            (Letter::C, 1),
            (Letter::D, 0),
            (Letter::D, 1),
            (Letter::E, 0),
            (Letter::F, 0),
            (Letter::F, 1),
            (Letter::G, 0),
            (Letter::G, 1),
            (Letter::A, 0),
            (Letter::A, 1),
            (Letter::B, 0),
        ];
        let (letter, acc) = SPELLING[key.rem_euclid(12) as usize];
        let octave = i8::try_from(key.div_euclid(12) - 1).expect("MIDI key out of range");
        Pitch {
            class: PitchClass { letter, acc },
            octave,
        }
    }
}

impl Ord for Pitch {
    fn cmp(&self, other: &Self) -> Ordering {
        self.midi()
            .cmp(&other.midi())
            .then(self.diatonic_step().cmp(&other.diatonic_step()))
    }
}

impl Pitch {
    /// Staff position: `octave · 7 + letter`. Equal MIDI keys are ordered by
    /// this, so `B#3` (step 27) sorts before `C4` (step 28).
    fn diatonic_step(self) -> i32 {
        self.octave as i32 * 7 + self.class.letter as i32
    }
}

impl PartialOrd for Pitch {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

// ---------------------------------------------------------------------------
// Control payloads
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Mode {
    Major,
    Minor,
}

/// Key signature, e.g. `Eb major`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Key {
    pub tonic: PitchClass,
    pub mode: Mode,
}

impl Key {
    /// Sharps (positive) or flats (negative) in the signature, as MIDI and
    /// LilyPond want it: `G major` → 1, `F major` → -1, `A minor` → 0.
    /// `None` for keys needing more than 7 (e.g. `G# major`).
    pub fn fifths(self) -> Option<i8> {
        // Position of each natural major key on the circle of fifths.
        let natural = match self.tonic.letter {
            Letter::F => -1,
            Letter::C => 0,
            Letter::G => 1,
            Letter::D => 2,
            Letter::A => 3,
            Letter::E => 4,
            Letter::B => 5,
        };
        // A sharp moves 7 fifths up; a minor key has 3 fewer than its major.
        let major = natural + 7 * self.tonic.acc as i32;
        let fifths = match self.mode {
            Mode::Major => major,
            Mode::Minor => major - 3,
        };
        (-7..=7).contains(&fifths).then_some(fifths as i8)
    }
}

/// Which instrument a part plays (`instr` line).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Instrument {
    /// Name from the instrument table (`Piano`, `Violin`). Not checked here:
    /// the table belongs to the back ends.
    Named(String),
    /// Raw General MIDI program number (0-based).
    Gm(u8),
    /// Path to a custom SFZ file.
    Sfz(String),
    /// General MIDI percussion; note pitch = drum key.
    Drums,
}

// ---------------------------------------------------------------------------
// Lines
// ---------------------------------------------------------------------------

/// One sounding note (or chord member).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Note {
    pub at: Time,
    pub dur: Time,
    pub voice: Voice,
    pub pitch: Pitch,
    pub vel: u8,
}

impl Note {
    /// `at + dur`.
    pub fn end(&self) -> Time {
        self.at + self.dur
    }
}

/// One line of a `.sir` file. See `docs/scoreir.md` §2.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Line {
    Note(Note),
    /// `bpm` beats of length `unit` per minute.
    Tempo { at: Time, unit: Time, bpm: u32 },
    /// Time signature; `den` is one of [`METER_DENOMINATORS`].
    Meter { at: Time, num: u32, den: u32 },
    Key { at: Time, key: Key },
    /// Declares a part and its printed name. Only at `@0`.
    Part { at: Time, part: Part, name: String },
    /// Declares a voice: its part, and the staff (local to the part) it is
    /// printed on; `None` = a staff of its own. Only at `@0`.
    Voice { at: Time, voice: Voice, part: Part, staff: Option<String> },
    /// Instrument of a part from `at` on.
    Instr { at: Time, part: Part, instrument: Instrument },
    /// `down: true` = `pedal p down` (re-pedal if already down). Per part.
    Pedal { at: Time, part: Part, down: bool },
    Dyn { at: Time, voice: Voice, level: u8 },
}

/// Kind of a line, in canonical order at equal onset (§4 rule 2):
/// global controls, declarations, per-part and per-voice controls, notes.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum LineKind {
    Tempo,
    Meter,
    Key,
    Part,
    Voice,
    Instr,
    Pedal,
    Dyn,
    Note,
}

impl LineKind {
    /// Keyword as written in `.sir` (`note` for notes).
    pub fn name(self) -> &'static str {
        match self {
            LineKind::Tempo => "tempo",
            LineKind::Meter => "meter",
            LineKind::Key => "key",
            LineKind::Part => "part",
            LineKind::Voice => "voice",
            LineKind::Instr => "instr",
            LineKind::Pedal => "pedal",
            LineKind::Dyn => "dyn",
            LineKind::Note => "note",
        }
    }
}

/// What a control line belongs to: the whole score, one part, or one voice.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Owner {
    Global,
    Part(Part),
    Voice(Voice),
}

impl Line {
    /// Onset.
    pub fn at(&self) -> Time {
        match self {
            Line::Note(n) => n.at,
            Line::Tempo { at, .. }
            | Line::Meter { at, .. }
            | Line::Key { at, .. }
            | Line::Part { at, .. }
            | Line::Voice { at, .. }
            | Line::Instr { at, .. }
            | Line::Pedal { at, .. }
            | Line::Dyn { at, .. } => *at,
        }
    }

    /// The voice a note, `voice` or `dyn` line is about.
    pub fn voice(&self) -> Option<Voice> {
        match self.owner() {
            Owner::Voice(v) => Some(v),
            _ => None,
        }
    }

    /// The part a `part`, `instr` or `pedal` line is about.
    pub fn part(&self) -> Option<Part> {
        match self.owner() {
            Owner::Part(p) => Some(p),
            _ => None,
        }
    }

    /// Whose setting the line is: global, a part's, or a voice's. Orders
    /// lines of one kind (§4 rule 2) and defines a control's slot (rule 4).
    pub fn owner(&self) -> Owner {
        match self {
            Line::Note(n) => Owner::Voice(n.voice),
            Line::Voice { voice, .. } | Line::Dyn { voice, .. } => Owner::Voice(*voice),
            Line::Part { part, .. } | Line::Instr { part, .. } | Line::Pedal { part, .. } => Owner::Part(*part),
            Line::Tempo { .. } | Line::Meter { .. } | Line::Key { .. } => Owner::Global,
        }
    }

    pub fn kind(&self) -> LineKind {
        match self {
            Line::Note(_) => LineKind::Note,
            Line::Tempo { .. } => LineKind::Tempo,
            Line::Meter { .. } => LineKind::Meter,
            Line::Key { .. } => LineKind::Key,
            Line::Part { .. } => LineKind::Part,
            Line::Voice { .. } => LineKind::Voice,
            Line::Instr { .. } => LineKind::Instr,
            Line::Pedal { .. } => LineKind::Pedal,
            Line::Dyn { .. } => LineKind::Dyn,
        }
    }

    pub fn as_note(&self) -> Option<&Note> {
        match self {
            Line::Note(n) => Some(n),
            _ => None,
        }
    }

    /// Total order of §4 rule 2: onset, kind, owner (part or voice number),
    /// pitch. Two lines that compare `Equal` occupy the same slot (a rule-4
    /// or rule-5 duplicate).
    pub fn canonical_cmp(&self, other: &Line) -> Ordering {
        let key = |l: &Line| (l.at(), l.kind(), l.owner(), l.as_note().map(|n| n.pitch));
        key(self).cmp(&key(other))
    }
}

// ---------------------------------------------------------------------------
// Score
// ---------------------------------------------------------------------------

/// A whole piece: lines in file order. [`parse()`] keeps the order it reads;
/// [`validate()`] reports when it is not canonical; [`Score::sort_canonical`]
/// fixes it.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Score {
    pub lines: Vec<Line>,
}

impl Score {
    pub fn new() -> Score {
        Score::default()
    }

    pub fn push(&mut self, line: Line) {
        self.lines.push(line);
    }

    /// All note lines, in file order.
    pub fn notes(&self) -> impl Iterator<Item = &Note> {
        self.lines.iter().filter_map(Line::as_note)
    }

    /// Notes of each voice in onset order (equal onsets keep file order).
    /// Voices with no notes are absent.
    pub fn voices(&self) -> BTreeMap<Voice, Vec<&Note>> {
        let mut out: BTreeMap<Voice, Vec<&Note>> = BTreeMap::new();
        for n in self.notes() {
            out.entry(n.voice).or_default().push(n);
        }
        for notes in out.values_mut() {
            notes.sort_by_key(|n| n.at);
        }
        out
    }

    /// End of the piece: the latest note end, or `0` with no notes.
    pub fn end(&self) -> Time {
        self.notes().map(Note::end).max().unwrap_or_default()
    }

    /// Sort into canonical order (§4 rule 2). Stable, so duplicates keep
    /// their relative order.
    pub fn sort_canonical(&mut self) {
        self.lines.sort_by(Line::canonical_cmp);
    }
}

#[cfg(test)]
mod tests {
    use super::Time;

    #[test]
    #[should_panic]
    fn time_cannot_go_negative() {
        let _ = Time::new(1, 4) - Time::new(1, 2);
    }
}
