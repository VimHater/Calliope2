//! [`Score`] → canonical `.sir` text.
//!
//! Canonical form: one line per [`Line`], fixed-width columns, rationals
//! reduced (`1/2`, never `2/4`; `1`, never `1/1`), no comments, `vel=` only
//! when it differs from [`DEFAULT_VEL`]. Lines are printed in the order they
//! are stored; call [`Score::sort_canonical`] first for a canonical file.
//!
//! ```text
//! @0     tempo 1/4 = 120
//! @0     instr 1 Piano
//! @0     1/4   1  C4
//! @1/12  1/12  1  F#5  vel=96
//! ```
//!
//! Round trip: `parse(&print(&s)) == Ok(s)` for every `Score` the parser can
//! produce, and `print(&parse(t)?) == t` for every canonical text `t`.
//! (A `Score` built by hand can hold values the text cannot express, e.g.
//! `Instrument::Named("two words")` or voice 0.)

use super::{DEFAULT_VEL, Instrument, Key, Line, Mode, Pitch, PitchClass, Score, Time};
use std::fmt;

/// The whole score as `.sir` text, ending with a newline.
pub fn print(score: &Score) -> String {
    score.to_string()
}

/// A time or duration: `0`, `3`, `5/4`.
pub fn fmt_time(t: Time) -> String {
    if *t.denom() == 1 {
        t.numer().to_string()
    } else {
        format!("{}/{}", t.numer(), t.denom())
    }
}

/// A double-quoted string with `\"`, `\\` and `\n` escaped.
fn quoted(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `C`, `Eb`, `F##`.
impl fmt::Display for PitchClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let acc = if self.acc >= 0 { "#" } else { "b" };
        write!(
            f,
            "{}{}",
            self.letter.to_char(),
            acc.repeat(self.acc.unsigned_abs() as usize)
        )
    }
}

/// `C4`, `Eb4`, `C-1`.
impl fmt::Display for Pitch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", self.class, self.octave)
    }
}

/// `Eb major`.
impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mode = match self.mode {
            Mode::Major => "major",
            Mode::Minor => "minor",
        };
        write!(f, "{} {mode}", self.tonic)
    }
}

/// `Piano`, `gm 40`, `sfz "strings.sfz"`, `drums`.
impl fmt::Display for Instrument {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Instrument::Named(name) => f.write_str(name),
            Instrument::Gm(n) => write!(f, "gm {n}"),
            Instrument::Sfz(path) => write!(f, "sfz {}", quoted(path)),
            Instrument::Drums => f.write_str("drums"),
        }
    }
}

/// One line, without the trailing newline.
impl fmt::Display for Line {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Time column: `@t` padded to 6, then a space.
        write!(f, "{:<6} ", format!("@{}", fmt_time(self.at())))?;
        match self {
            Line::Note(n) => {
                write!(f, "{:<5} {:<2} {}", fmt_time(n.dur), n.voice, n.pitch)?;
                if n.vel != DEFAULT_VEL {
                    write!(f, "  vel={}", n.vel)?;
                }
                Ok(())
            }
            Line::Tempo { unit, bpm, .. } => write!(f, "tempo {} = {bpm}", fmt_time(*unit)),
            Line::Meter { num, den, .. } => write!(f, "meter {num}/{den}"),
            Line::Key { key, .. } => write!(f, "key {key}"),
            Line::Part { part, name, .. } => write!(f, "part {part} {}", quoted(name)),
            Line::Voice { voice, part, staff, .. } => {
                write!(f, "voice {voice} {part}")?;
                match staff {
                    Some(name) => write!(f, " {}", quoted(name)),
                    None => Ok(()),
                }
            }
            Line::Instr { part, instrument, .. } => write!(f, "instr {part} {instrument}"),
            Line::Pedal { part, down, .. } => {
                write!(f, "pedal {part} {}", if *down { "down" } else { "up" })
            }
            Line::Dyn { voice, level, .. } => write!(f, "dyn {voice} {level}"),
        }
    }
}

/// All lines, each followed by a newline.
impl fmt::Display for Score {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for line in &self.lines {
            writeln!(f, "{line}")?;
        }
        Ok(())
    }
}
