//! `.sir` text → [`Score`]. Grammar: `docs/scoreir.md` §5.
//!
//! Line-oriented and hand-written: each line is a few whitespace-separated
//! tokens. The parser checks *syntax* only (plus ranges that the types cannot
//! hold, values that would make time meaningless, and the power-of-two meter
//! rule). It keeps lines in file order and does not check the invariants of §4;
//! that is [`validate()`](super::validate()). So an unsorted file, a zero
//! duration or `vel=200` parse fine.
//!
//! Strings are double-quoted; inside them `\"`, `\\` and `\n` are escapes and
//! `;` does not start a comment.

use super::{
    DEFAULT_VEL, Instrument, Key, Letter, Line, METER_DENOMINATORS, Mode, Note, Pitch, PitchClass,
    Score, Time, Voice,
Part, };
use std::fmt;

/// Position of the first syntax error. `line` and `col` are 1-based; `col`
/// counts characters (not bytes).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct ParseError {
    pub line: u32,
    pub col: u32,
    pub kind: ParseErrorKind,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum ParseErrorKind {
    /// A non-comment line that does not start with `@`.
    ExpectedTime,
    /// Wanted one thing, got another (or end of line: `found` is empty).
    Expected { expected: &'static str, found: String },
    /// Not `nat` or `nat/nat`.
    BadRational(String),
    ZeroDenominator,
    /// Not `[A-G]` + accidentals + octave.
    BadPitch(String),
    /// More than two `#` or two `b`.
    AccidentalOutOfRange(String),
    /// Word after the time is neither a duration nor a known control.
    UnknownControl(String),
    /// `meter n/d` with `d` not a power of two in `1..=64`.
    MeterDenominator(u32),
    /// Number too large for its field (`vel=300`, `gm 999`, overflowing
    /// `u64`), or zero where zero is meaningless (voice, bpm, tempo unit,
    /// meter numerator).
    NumberOutOfRange { what: &'static str, value: String },
    UnterminatedString,
    /// `name=value` field other than `vel=` on a note line.
    UnknownAttribute(String),
    /// Tokens left over after a complete line.
    TrailingInput(String),
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}: error: {}", self.line, self.col, self.kind)
    }
}

impl fmt::Display for ParseErrorKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        use ParseErrorKind::*;
        match self {
            ExpectedTime => write!(f, "expected a time like `@0` or `@1/4` at the start of the line"),
            Expected { expected, found } if found.is_empty() => {
                write!(f, "expected {expected}, found end of line")
            }
            Expected { expected, found } => write!(f, "expected {expected}, found `{found}`"),
            BadRational(s) => write!(f, "`{s}` is not a number or fraction like `3` or `1/4`"),
            ZeroDenominator => write!(f, "fraction has denominator 0"),
            BadPitch(s) => write!(f, "`{s}` is not a pitch like `C4`, `Eb4` or `F#3`"),
            AccidentalOutOfRange(s) => write!(f, "`{s}`: at most two sharps or two flats"),
            UnknownControl(s) => write!(
                f,
                "unknown control `{s}` (expected a duration or one of \
                 tempo, meter, key, part, voice, instr, pedal, dyn)"
            ),
            MeterDenominator(d) => write!(
                f,
                "meter denominator must be a power of two (1, 2, 4, 8, 16, 32, 64), got {d}"
            ),
            NumberOutOfRange { what, value } => write!(f, "{what} `{value}` is out of range"),
            UnterminatedString => write!(f, "unterminated string"),
            UnknownAttribute(s) => write!(f, "unknown field `{s}` (only `vel=` is allowed)"),
            TrailingInput(s) => write!(f, "unexpected `{s}` at end of line"),
        }
    }
}

impl std::error::Error for ParseError {}

/// Parse a whole `.sir` file.
pub fn parse(src: &str) -> Result<Score, ParseError> {
    parse_with_lines(src).map(|(score, _)| score)
}

/// Like [`parse`], also returning the 1-based source line of each
/// `score.lines[i]`, so validator violations can point back into the file.
pub fn parse_with_lines(src: &str) -> Result<(Score, Vec<u32>), ParseError> {
    let mut score = Score::new();
    let mut line_of = Vec::new();
    for (i, text) in src.lines().enumerate() {
        let line = u32::try_from(i + 1).unwrap_or(u32::MAX);
        let toks = lex(text, line)?;
        if toks.is_empty() {
            continue;
        }
        let end_col = col_of(text.chars().count() + 1);
        let mut p = LineParser {
            toks: &toks,
            pos: 0,
            line,
            end_col,
        };
        score.push(p.line()?);
        line_of.push(line);
    }
    Ok((score, line_of))
}

// ---------------------------------------------------------------------------
// Lexer
// ---------------------------------------------------------------------------

#[derive(Debug)]
struct Tok {
    text: String,
    col: u32,
    quoted: bool,
}

fn col_of(chars: usize) -> u32 {
    u32::try_from(chars).unwrap_or(u32::MAX)
}

/// Split one line into words and quoted strings, dropping the `;` comment.
fn lex(text: &str, line: u32) -> Result<Vec<Tok>, ParseError> {
    let chars: Vec<char> = text.chars().collect();
    let mut toks = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == ';' {
            break;
        } else if c == '"' {
            let start = i;
            let mut s = String::new();
            i += 1;
            loop {
                match chars.get(i) {
                    None => {
                        return Err(ParseError {
                            line,
                            col: col_of(start + 1),
                            kind: ParseErrorKind::UnterminatedString,
                        });
                    }
                    Some('"') => {
                        i += 1;
                        break;
                    }
                    Some('\\') if i + 1 < chars.len() => {
                        s.push(match chars[i + 1] {
                            'n' => '\n',
                            other => other,
                        });
                        i += 2;
                    }
                    Some(&other) => {
                        s.push(other);
                        i += 1;
                    }
                }
            }
            toks.push(Tok {
                text: s,
                col: col_of(start + 1),
                quoted: true,
            });
        } else {
            let start = i;
            while i < chars.len() && !chars[i].is_whitespace() && chars[i] != ';' && chars[i] != '"'
            {
                i += 1;
            }
            toks.push(Tok {
                text: chars[start..i].iter().collect(),
                col: col_of(start + 1),
                quoted: false,
            });
        }
    }
    Ok(toks)
}

// ---------------------------------------------------------------------------
// Line parser
// ---------------------------------------------------------------------------

struct LineParser<'a> {
    toks: &'a [Tok],
    pos: usize,
    line: u32,
    /// Column just past the last character, for "found end of line".
    end_col: u32,
}

type PResult<T> = Result<T, ParseError>;

impl<'a> LineParser<'a> {
    fn err<T>(&self, col: u32, kind: ParseErrorKind) -> PResult<T> {
        Err(ParseError {
            line: self.line,
            col,
            kind,
        })
    }

    fn peek(&self) -> Option<&'a Tok> {
        self.toks.get(self.pos)
    }

    /// Next token, which must be an unquoted word.
    fn word(&mut self, expected: &'static str) -> PResult<&'a Tok> {
        match self.peek() {
            None => self.err(
                self.end_col,
                ParseErrorKind::Expected {
                    expected,
                    found: String::new(),
                },
            ),
            Some(t) if t.quoted => self.err(
                t.col,
                ParseErrorKind::Expected {
                    expected,
                    found: format!("\"{}\"", t.text),
                },
            ),
            Some(t) => {
                self.pos += 1;
                Ok(t)
            }
        }
    }

    /// Next token, which must be a quoted string.
    fn string(&mut self, expected: &'static str) -> PResult<String> {
        match self.peek() {
            Some(t) if t.quoted => {
                self.pos += 1;
                Ok(t.text.clone())
            }
            other => self.err(
                other.map_or(self.end_col, |t| t.col),
                ParseErrorKind::Expected {
                    expected,
                    found: other.map_or_else(String::new, |t| t.text.clone()),
                },
            ),
        }
    }

    /// Next word, which must be exactly `keyword`.
    fn keyword(&mut self, keyword: &'static str, expected: &'static str) -> PResult<()> {
        let t = self.word(expected)?;
        if t.text == keyword {
            Ok(())
        } else {
            self.err(
                t.col,
                ParseErrorKind::Expected {
                    expected,
                    found: t.text.clone(),
                },
            )
        }
    }

    /// No tokens may remain.
    fn finish(&self) -> PResult<()> {
        match self.peek() {
            None => Ok(()),
            Some(t) => self.err(t.col, ParseErrorKind::TrailingInput(t.text.clone())),
        }
    }

    fn line(&mut self) -> PResult<Line> {
        let t = self.word("a time like `@0`")?;
        let Some(rest) = t.text.strip_prefix('@') else {
            return self.err(t.col, ParseErrorKind::ExpectedTime);
        };
        let at = self.rational(rest, t.col + 1)?;

        let head = self.word("a duration or a control")?;
        let line = if head.text.starts_with(|c: char| c.is_ascii_digit()) {
            let dur = self.rational(&head.text, head.col)?;
            self.note(at, dur)?
        } else {
            match head.text.as_str() {
                "tempo" => self.tempo(at)?,
                "meter" => self.meter(at)?,
                "key" => self.key(at)?,
                "part" => Line::Part {
                    at,
                    part: self.part()?,
                    name: self.string("a quoted part name")?,
                },
                "voice" => {
                    let voice = self.voice()?;
                    let part = self.part()?;
                    let staff = match self.peek() {
                        Some(t) if t.quoted => Some(self.string("a quoted staff name")?),
                        _ => None,
                    };
                    Line::Voice { at, voice, part, staff }
                }
                "instr" => self.instr(at)?,
                "pedal" => {
                    let part = self.part()?;
                    let t = self.word("`down` or `up`")?;
                    let down = match t.text.as_str() {
                        "down" => true,
                        "up" => false,
                        _ => {
                            return self.err(
                                t.col,
                                ParseErrorKind::Expected {
                                    expected: "`down` or `up`",
                                    found: t.text.clone(),
                                },
                            );
                        }
                    };
                    Line::Pedal { at, part, down }
                }
                "dyn" => {
                    let voice = self.voice()?;
                    let t = self.word("a dyn level 0..127")?;
                    let level = self.nat(&t.text, t.col, "dyn level")?;
                    Line::Dyn { at, voice, level }
                }
                other => return self.err(head.col, ParseErrorKind::UnknownControl(other.to_owned())),
            }
        };
        self.finish()?;
        Ok(line)
    }

    fn note(&mut self, at: Time, dur: Time) -> PResult<Line> {
        let voice = self.voice()?;
        let t = self.word("a pitch like `C4`")?;
        let pitch = self.pitch(&t.text, t.col)?;
        let mut vel = DEFAULT_VEL;
        if let Some(t) = self.peek().filter(|t| !t.quoted) {
            if let Some(v) = t.text.strip_prefix("vel=") {
                vel = self.nat(v, t.col + 4, "velocity")?;
                self.pos += 1;
            } else if let Some((name, _)) = t.text.split_once('=') {
                return self.err(t.col, ParseErrorKind::UnknownAttribute(name.to_owned()));
            }
        }
        Ok(Line::Note(Note {
            at,
            dur,
            voice,
            pitch,
            vel,
        }))
    }

    fn tempo(&mut self, at: Time) -> PResult<Line> {
        let t = self.word("a beat unit like `1/4`")?;
        let unit = self.rational(&t.text, t.col)?;
        if unit == Time::default() {
            return self.err(
                t.col,
                ParseErrorKind::NumberOutOfRange {
                    what: "beat unit",
                    value: t.text.clone(),
                },
            );
        }
        self.keyword("=", "`=`")?;
        let t = self.word("beats per minute")?;
        let bpm = self.positive(&t.text, t.col, "bpm")?;
        Ok(Line::Tempo { at, unit, bpm })
    }

    fn meter(&mut self, at: Time) -> PResult<Line> {
        let t = self.word("a meter like `4/4`")?;
        let Some((n, d)) = t.text.split_once('/') else {
            return self.err(
                t.col,
                ParseErrorKind::Expected {
                    expected: "a meter like `4/4`",
                    found: t.text.clone(),
                },
            );
        };
        let num = self.positive(n, t.col, "meter numerator")?;
        let den_col = t.col + col_of(n.chars().count() + 1);
        let den: u32 = self.nat(d, den_col, "meter denominator")?;
        if !METER_DENOMINATORS.contains(&den) {
            return self.err(den_col, ParseErrorKind::MeterDenominator(den));
        }
        Ok(Line::Meter { at, num, den })
    }

    fn key(&mut self, at: Time) -> PResult<Line> {
        let t = self.word("a key tonic like `C` or `Eb`")?;
        let (tonic, rest) = self.pitch_class(&t.text, t.col)?;
        if !rest.is_empty() {
            return self.err(
                t.col,
                ParseErrorKind::Expected {
                    expected: "a key tonic like `C` or `Eb` (no octave)",
                    found: t.text.clone(),
                },
            );
        }
        let t = self.word("`major` or `minor`")?;
        let mode = match t.text.as_str() {
            "major" => Mode::Major,
            "minor" => Mode::Minor,
            _ => {
                return self.err(
                    t.col,
                    ParseErrorKind::Expected {
                        expected: "`major` or `minor`",
                        found: t.text.clone(),
                    },
                );
            }
        };
        Ok(Line::Key {
            at,
            key: Key { tonic, mode },
        })
    }

    fn instr(&mut self, at: Time) -> PResult<Line> {
        const EXPECTED: &str = "an instrument name, `gm <n>`, `sfz \"<path>\"` or `drums`";
        let part = self.part()?;
        let t = self.word(EXPECTED)?;
        let instrument = match t.text.as_str() {
            "gm" => {
                let n = self.word("a General MIDI program 0..127")?;
                Instrument::Gm(self.nat(&n.text, n.col, "GM program")?)
            }
            "sfz" => Instrument::Sfz(self.string("a quoted .sfz path")?),
            "drums" => Instrument::Drums,
            name if is_ident(name) => Instrument::Named(name.to_owned()),
            _ => {
                return self.err(
                    t.col,
                    ParseErrorKind::Expected {
                        expected: EXPECTED,
                        found: t.text.clone(),
                    },
                );
            }
        };
        Ok(Line::Instr { at, part, instrument })
    }

    // ---- terminals -------------------------------------------------------

    fn voice(&mut self) -> PResult<Voice> {
        let t = self.word("a voice number")?;
        self.positive(&t.text, t.col, "voice number")
    }

    fn part(&mut self) -> PResult<Part> {
        let t = self.word("a part number")?;
        self.positive(&t.text, t.col, "part number")
    }

    /// Unsigned decimal that fits in `T`.
    fn nat<T: TryFrom<u64>>(&self, s: &str, col: u32, what: &'static str) -> PResult<T> {
        if s.is_empty() || !s.bytes().all(|b| b.is_ascii_digit()) {
            return self.err(
                col,
                ParseErrorKind::Expected {
                    expected: what,
                    found: s.to_owned(),
                },
            );
        }
        let out_of_range = || ParseErrorKind::NumberOutOfRange {
            what,
            value: s.to_owned(),
        };
        let n: u64 = match s.parse() {
            Ok(n) => n,
            Err(_) => return self.err(col, out_of_range()),
        };
        match T::try_from(n) {
            Ok(v) => Ok(v),
            Err(_) => self.err(col, out_of_range()),
        }
    }

    /// Like [`nat`](Self::nat), but zero is out of range.
    fn positive(&self, s: &str, col: u32, what: &'static str) -> PResult<u32> {
        let n: u32 = self.nat(s, col, what)?;
        if n == 0 {
            return self.err(
                col,
                ParseErrorKind::NumberOutOfRange {
                    what,
                    value: s.to_owned(),
                },
            );
        }
        Ok(n)
    }

    /// `nat` or `nat/nat`.
    fn rational(&self, s: &str, col: u32) -> PResult<Time> {
        let digits = |p: &str| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit());
        let (n, d) = match s.split_once('/') {
            Some((n, d)) => (n, Some(d)),
            None => (s, None),
        };
        if !digits(n) || !d.is_none_or(digits) {
            return self.err(col, ParseErrorKind::BadRational(s.to_owned()));
        }
        let parse = |p: &str| {
            p.parse::<u64>().map_err(|_| ParseError {
                line: self.line,
                col,
                kind: ParseErrorKind::NumberOutOfRange {
                    what: "number",
                    value: s.to_owned(),
                },
            })
        };
        let num = parse(n)?;
        let den = match d {
            Some(d) => parse(d)?,
            None => 1,
        };
        if den == 0 {
            let den_col = col + col_of(n.chars().count() + 1);
            return self.err(den_col, ParseErrorKind::ZeroDenominator);
        }
        Ok(Time::new(num, den))
    }

    /// Letter + accidentals at the start of `s`; returns the rest of `s`.
    fn pitch_class<'s>(&self, s: &'s str, col: u32) -> PResult<(PitchClass, &'s str)> {
        let bad = || ParseErrorKind::BadPitch(s.to_owned());
        let mut chars = s.chars();
        let Some(letter) = chars.next().and_then(Letter::from_char) else {
            return self.err(col, bad());
        };
        let rest = chars.as_str();
        let sharps = rest.bytes().take_while(|&b| b == b'#').count();
        let flats = rest.bytes().take_while(|&b| b == b'b').count();
        let (count, sign) = if sharps > 0 { (sharps, 1) } else { (flats, -1) };
        let rest = &rest[count..];
        if rest.starts_with(['#', 'b']) {
            return self.err(col, bad()); // mixed, e.g. `C#b4`
        }
        if count > PitchClass::MAX_ACC as usize {
            return self.err(col, ParseErrorKind::AccidentalOutOfRange(s.to_owned()));
        }
        let class = PitchClass {
            letter,
            acc: sign * count as i8,
        };
        Ok((class, rest))
    }

    /// `[A-G]`, accidentals, octave (`C4`, `Eb4`, `F#3`, `C-1`).
    fn pitch(&self, s: &str, col: u32) -> PResult<Pitch> {
        let (class, rest) = self.pitch_class(s, col)?;
        let digits = rest.strip_prefix('-').unwrap_or(rest);
        if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
            return self.err(col, ParseErrorKind::BadPitch(s.to_owned()));
        }
        let Ok(octave) = rest.parse::<i8>() else {
            return self.err(
                col,
                ParseErrorKind::NumberOutOfRange {
                    what: "octave",
                    value: rest.to_owned(),
                },
            );
        };
        Ok(Pitch { class, octave })
    }
}

/// Instrument names: `[A-Za-z_][A-Za-z0-9_]*`.
pub(crate) fn is_ident(s: &str) -> bool {
    let mut chars = s.chars();
    chars
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}
