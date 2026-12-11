//! MusicXML → Score IR.
//!
//! Reads a partwise MusicXML score (`.musicxml`, or compressed `.mxl`) and
//! writes the music as it *sounds* in the Score IR (`docs/scoreir.md` §3):
//! repeats are written out, ties merged, tuplets become exact durations,
//! dynamics and hairpins become `dyn` levels, pedal marks become `pedal` lines.
//! Notation-only content (slurs, clefs, beams, text, …) is not imported.
//!
//! Every approximation is counted in a [`Report`], with the first place it
//! happened. In particular, notes that would break the Score IR's invariant 5
//! (no overlapping notes inside a voice) are moved to an extra voice of the same
//! part and staff, and reported as *splits*: that count is the measure of how
//! often real music needs overlap inside one line.

mod build;
mod read;
mod zip;

use calliope::scoreir::{Score, Violation};
use std::collections::BTreeMap;
use std::fmt;

/// The imported score and what could not be imported exactly.
#[derive(Debug)]
pub struct Import {
    pub score: Score,
    pub report: Report,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    /// A damaged or unsupported `.mxl` archive.
    Zip(String),
    /// Not well-formed XML.
    Xml(String),
    /// Valid XML that this importer cannot read (e.g. a timewise score).
    Unsupported(String),
    /// The importer produced a Score IR that breaks an invariant: a bug here.
    Invalid(Vec<Violation>),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Zip(m) => write!(f, "mxl: {m}"),
            Error::Xml(m) => write!(f, "xml: {m}"),
            Error::Unsupported(m) => write!(f, "unsupported: {m}"),
            Error::Invalid(v) => {
                write!(f, "internal error: the imported score breaks {} invariant(s)", v.len())?;
                for x in v.iter().take(10) {
                    write!(f, "\n  {x}")?;
                }
                Ok(())
            }
        }
    }
}

impl std::error::Error for Error {}

/// Import a `.musicxml` or `.mxl` file's bytes.
pub fn import(bytes: &[u8]) -> Result<Import, Error> {
    let xml = if zip::is_zip(bytes) { zip::score_xml(bytes)? } else { bytes.to_vec() };
    let text = String::from_utf8(xml).map_err(|e| Error::Xml(format!("not UTF-8: {e}")))?;
    let mut report = Report::default();
    let doc = read::read(&text, &mut report)?;
    let score = build::build(&doc, &mut report)?;
    Ok(Import { score, report })
}

// ---------------------------------------------------------------------------
// Report
// ---------------------------------------------------------------------------

/// What kind of approximation a report entry is.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Kind {
    /// A note moved to an extra voice to keep invariant 5.
    Split,
    /// MusicXML content not imported (notation-only, or not supported yet).
    Skipped,
    /// Imported, but not exactly (rounded, assumed, or simplified).
    Approximated,
    /// A notation turned into sound by a fixed interpretation (staccato as
    /// half length, a trill as 32nds, …).
    Realized,
}

/// How often something happened, and where first.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Tally {
    pub count: usize,
    /// `part P1, measure 12`.
    pub first: String,
}

#[derive(Default, Debug)]
pub struct Report {
    pub parts: usize,
    pub voices: usize,
    pub notes: usize,
    /// Measures in the file.
    pub measures_written: usize,
    /// Measures after writing out repeats.
    pub measures_played: usize,
    pub items: BTreeMap<(Kind, String), Tally>,
}

impl Report {
    pub(crate) fn add(&mut self, kind: Kind, what: impl Into<String>, at: &Loc) {
        self.items
            .entry((kind, what.into()))
            .and_modify(|t| t.count += 1)
            .or_insert_with(|| Tally { count: 1, first: at.to_string() });
    }

    /// Total count of one kind.
    pub fn total(&self, kind: Kind) -> usize {
        self.items.iter().filter(|((k, _), _)| *k == kind).map(|(_, t)| t.count).sum()
    }
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        writeln!(
            f,
            "{} parts, {} voices, {} notes; {} measures written, {} played",
            self.parts, self.voices, self.notes, self.measures_written, self.measures_played
        )?;
        for (kind, title) in [
            (Kind::Split, "moved to an extra voice (invariant 5)"),
            (Kind::Skipped, "not imported"),
            (Kind::Approximated, "approximated"),
            (Kind::Realized, "realized as sound"),
        ] {
            let rows: Vec<_> = self.items.iter().filter(|((k, _), _)| *k == kind).collect();
            if rows.is_empty() {
                continue;
            }
            writeln!(f, "{title}: {}", self.total(kind))?;
            for ((_, what), t) in rows {
                writeln!(f, "  {:>6}  {what} (first: {})", t.count, t.first)?;
            }
        }
        Ok(())
    }
}

/// A place in the file, for the report.
#[derive(Clone, Debug, Default)]
pub(crate) struct Loc {
    pub part: String,
    pub measure: String,
}

impl fmt::Display for Loc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.measure.is_empty() {
            write!(f, "part {}", self.part)
        } else {
            write!(f, "part {}, measure {}", self.part, self.measure)
        }
    }
}
