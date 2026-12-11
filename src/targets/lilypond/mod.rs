//! Score IR → LilyPond text, and running `lilypond` (`docs/targets.md` §5).
//!
//! Layout of the output:
//!
//! ```text
//! \version "2.24.0"
//! global = { \tempo 4 = 96 \time 3/4 \key e \minor  s1*3/2 \tempo 4 = 72 }
//! \score {
//!   <<
//!     \new Staff = "melody" \with { instrumentName = "Violin" } <<
//!       \global
//!       \new Voice = "v1" { \clef treble \tuplet 3/2 { e''8\mp\< fis''8 g''8 } r4 … }
//!     >>
//!   >>
//!   \layout { }
//! }
//! ```
//!
//! `global` holds tempo, meter and key changes (between skips `s1*n/d`) and is
//! included in every staff. Durations are written on every note.

pub mod dynamics;
pub mod pitch;
pub mod rhythm;

use super::TargetError;
use super::notation::{self, Event};
use super::perform::{self, pedal_spans};
use crate::scoreir::print::fmt_time;
use crate::scoreir::{Instrument, Line, Mode, Part, Score, Time, Voice, validate};
use rhythm::{Piece, Sym, Tok};
use std::cell::RefCell;
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

/// LilyPond version the output is written for.
pub const LY_VERSION: &str = "2.24.0";

#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct LyOptions {
    /// `\header { title = … }`; none if `None`.
    pub title: Option<String>,
}

/// The whole score as `.ly` text. See [`write_with_warnings`].
pub fn write(score: &Score, opts: &LyOptions) -> Result<String, TargetError> {
    write_with_warnings(score, opts).map(|(text, _)| text)
}

/// The whole score as `.ly` text, plus a warning for every bar whose rhythm
/// had to be approximated. A bar that cannot be written exactly (any length
/// is valid in the Score IR) is rounded to 64ths
/// ([`rhythm::quantize_bar`]); only a bar that still cannot be written is an
/// error.
pub fn write_with_warnings(score: &Score, opts: &LyOptions) -> Result<(String, Vec<String>), TargetError> {
    let violations = validate(score);
    if !violations.is_empty() {
        return Err(TargetError::Invalid(violations));
    }
    let bars = notation::bars(score);
    let total = bars.last().map_or(Time::default(), |b| b.end());
    let parts = notation::parts(score);
    let warnings = RefCell::new(Vec::new());

    let mut out = String::new();
    writeln!(out, "\\version \"{LY_VERSION}\"\n").unwrap();
    if let Some(title) = &opts.title {
        writeln!(out, "\\header {{\n  title = {}\n}}\n", quote(title)).unwrap();
    }
    writeln!(out, "global = {{\n{}}}\n", global(score, &bars, total)).unwrap();

    out.push_str("\\score {\n  <<\n");
    for part in &parts {
        let drums = is_drums(score, part.part);
        // Pedal marks once per part, on the first voice of its lowest staff.
        let pedal_voice = (!pedal_spans(score, part.part).is_empty())
            .then(|| part.staves.last().map(|s| s.voices[0]))
            .flatten();
        let ctx = StaffCtx { score, bars: &bars, total, drums, part: part.part, pedal_voice, warnings: &warnings };
        if part.staves.len() > 1 {
            out.push_str(&format!(
                "    \\new PianoStaff \\with {{ instrumentName = {} }} <<\n",
                quote(&part.name)
            ));
            for staff in &part.staves {
                ctx.write_staff(&mut out, staff, None, "      ")?;
            }
            out.push_str("    >>\n");
        } else {
            ctx.write_staff(&mut out, &part.staves[0], Some(&part.name), "    ")?;
        }
    }
    out.push_str("  >>\n  \\layout { }\n}\n");
    Ok((out, warnings.into_inner()))
}

/// What writing one staff needs.
struct StaffCtx<'a> {
    score: &'a Score,
    bars: &'a [notation::Bar],
    total: Time,
    drums: bool,
    part: Part,
    /// The voice that carries the part's pedal marks, if any.
    pedal_voice: Option<Voice>,
    warnings: &'a RefCell<Vec<String>>,
}

impl StaffCtx<'_> {
    /// `\new Staff [\with { instrumentName = … }] << \global voices… >>`.
    fn write_staff(
        &self,
        out: &mut String,
        staff: &notation::Staff,
        name: Option<&str>,
        ind: &str,
    ) -> Result<(), TargetError> {
        let (staff_ctx, voice_ctx) = if self.drums { ("DrumStaff", "DrumVoice") } else { ("Staff", "Voice") };
        out.push_str(&format!("{ind}\\new {staff_ctx}"));
        if let Some(name) = name {
            out.push_str(&format!(" \\with {{ instrumentName = {} }}", quote(name)));
        }
        out.push_str(&format!(" <<\n{ind}  \\global\n"));

        let clef = (!self.drums).then(|| clef(self.score, &staff.voices));
        // Dynamics already printed on this staff, so a second voice with the
        // same level at the same time does not print it again.
        let mut printed: BTreeSet<(Time, String)> = BTreeSet::new();
        for (k, &v) in staff.voices.iter().enumerate() {
            out.push_str(&format!("{ind}  \\new {voice_ctx} = \"v{v}\" {{\n"));
            let mut head = Vec::new();
            if staff.voices.len() > 1 && k < 4 {
                head.push(["\\voiceOne", "\\voiceTwo", "\\voiceThree", "\\voiceFour"][k].to_string());
            }
            if k == 0
                && let Some(c) = clef
            {
                head.push(format!("\\clef {c}"));
            }
            if self.drums {
                head.push("\\drummode {".into());
            }
            if !head.is_empty() {
                out.push_str(&format!("{ind}    {}\n", head.join(" ")));
            }
            let pedal = (self.pedal_voice == Some(v)).then_some(self.part);
            let style = VoiceStyle { pedal, spacer_bars: k > 0 };
            let body = voice_body(
                self.score,
                v,
                self.bars,
                self.total,
                self.drums,
                style,
                &mut printed,
                &mut self.warnings.borrow_mut(),
            )?;
            let body_ind = if self.drums { format!("{ind}      ") } else { format!("{ind}    ") };
            for line in body.lines() {
                out.push_str(&format!("{body_ind}{line}\n"));
            }
            if self.drums {
                out.push_str(&format!("{ind}    }}\n"));
            }
            out.push_str(&format!("{ind}  }}\n"));
        }
        out.push_str(&format!("{ind}>>\n"));
        Ok(())
    }
}

/// `"text"` with `\` and `"` escaped; newlines become spaces.
fn quote(s: &str) -> String {
    let mut out = String::from('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push(' '),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn is_drums(score: &Score, p: Part) -> bool {
    perform::instruments(score, p).values().all(|i| *i == Instrument::Drums)
}

/// `treble` if the median pitch of the staff's notes is `C4` or higher,
/// else `bass`.
fn clef(score: &Score, voices: &[Voice]) -> &'static str {
    let mut keys: Vec<i32> = score.notes().filter(|n| voices.contains(&n.voice)).map(|n| n.pitch.midi()).collect();
    keys.sort_unstable();
    match keys.get(keys.len().saturating_sub(1) / 2) {
        Some(&k) if k < 60 => "bass",
        _ => "treble",
    }
}

/// The `global` block body: tempo/meter/key changes between skips.
fn global(score: &Score, bars: &[notation::Bar], total: Time) -> String {
    let mut cmds: Vec<(Time, String)> = Vec::new();
    for line in &score.lines {
        let at = line.at();
        if at > Time::default() && at >= total {
            continue; // after the music: nothing to attach to
        }
        match *line {
            Line::Tempo { unit, bpm, .. } => cmds.push((at, tempo(unit, bpm))),
            Line::Meter { num, den, .. } => cmds.push((at, format!("\\time {num}/{den}"))),
            Line::Key { key, .. } => {
                let mode = match key.mode {
                    Mode::Major => "\\major",
                    Mode::Minor => "\\minor",
                };
                cmds.push((at, format!("\\key {} {mode}", pitch::class_name(key.tonic))));
            }
            _ => {}
        }
    }
    for bar in bars {
        if bar.len < bar.full_len() {
            cmds.push((
                bar.start,
                format!("\\set Timing.measureLength = #(ly:make-moment {})", fmt_time(bar.len)),
            ));
        }
    }
    cmds.sort_by_key(|c| c.0); // stable: lines keep tempo, meter, key order

    let mut out = String::new();
    let mut t = Time::default();
    for group in cmds.chunk_by(|a, b| a.0 == b.0) {
        let at = group[0].0;
        out.push_str("  ");
        if at > t {
            out.push_str(&format!("s1*{} ", fmt_time(at - t)));
            t = at;
        }
        let texts: Vec<&str> = group.iter().map(|c| c.1.as_str()).collect();
        out.push_str(&texts.join(" "));
        out.push('\n');
    }
    out
}

/// `\tempo 4. = 60`; a unit with no single symbol is converted to quarters.
fn tempo(unit: Time, bpm: u32) -> String {
    match Sym::exact(unit) {
        Some(sym) => format!("\\tempo {} = {bpm}", sym.to_ly()),
        None => {
            let quarter = unit * Time::from_integer(u64::from(bpm) * 4);
            format!("\\tempo 4 = {}", quarter.round().to_integer().max(1))
        }
    }
}

/// How a voice is printed within its staff.
#[derive(Clone, Copy)]
struct VoiceStyle {
    /// Print this part's pedal marks in this voice.
    pedal: Option<Part>,
    /// An empty bar is a spacer (`s`), not a bar rest: for every voice but a
    /// staff's first, so a voice that plays only now and then (for example
    /// one split off for an arpeggio) does not fill the staff with rests.
    spacer_bars: bool,
}

/// One voice's music, one bar per line. `printed` holds the dynamics
/// already printed on the staff; this voice skips those and adds its own.
#[allow(clippy::too_many_arguments)]
fn voice_body(
    score: &Score,
    v: Voice,
    bars: &[notation::Bar],
    total: Time,
    drums: bool,
    style: VoiceStyle,
    printed: &mut BTreeSet<(Time, String)>,
    warnings: &mut Vec<String>,
) -> Result<String, TargetError> {
    let pedal = style.pedal;
    let events = notation::events(score, v);
    let mut pieces: Vec<Piece> = events
        .iter()
        .enumerate()
        .map(|(i, e)| Piece { at: e.at(), dur: e.dur(), what: matches!(e, Event::Chord { .. }).then_some(i) })
        .collect();
    // Post-events: dynamics, then pedal, each attached to the first symbol
    // starting at or after its time. Rests are cut at mark times so a mark
    // inside a rest gets its own symbol.
    let mut marks: Vec<(Time, String)> = Vec::new();
    let has_dyn = score.lines.iter().any(|l| matches!(l, Line::Dyn { voice, .. } if *voice == v));
    if has_dyn {
        for m in dynamics::level_marks(&perform::levels(score, v), bars) {
            if printed.insert(m.clone()) {
                marks.push(m);
            }
        }
    }
    if let Some(p) = pedal {
        marks.extend(dynamics::pedal_marks(&pedal_spans(score, p)));
    }
    marks.sort_by_key(|m| m.0);
    let mut cuts: Vec<Time> = marks.iter().map(|m| m.0).collect();
    // A bar that cannot be written exactly is rounded to 64ths, once.
    let mut rounded: Vec<usize> = Vec::new();
    let toks = loop {
        match rhythm::layout(&pieces, bars, &cuts) {
            Ok(toks) => break toks,
            Err(e) => {
                let b = bars.partition_point(|bar| bar.end() <= e.at);
                if b >= bars.len() || rounded.contains(&b) {
                    return Err(TargetError::Unnotatable { at: e.at, voice: v, reason: e.reason });
                }
                rhythm::quantize_bar(&mut pieces, &mut cuts, &bars[b], Time::new(1, 64));
                rounded.push(b);
                warnings.push(format!(
                    "voice {v}, bar {}: rhythm rounded to 64ths for notation ({})",
                    bars[b].number, e.reason
                ));
            }
        }
    };

    // Chord text per event.
    let mut chord_text: Vec<String> = Vec::with_capacity(events.len());
    for e in &events {
        let Event::Chord { notes, at, .. } = e else {
            chord_text.push(String::new());
            continue;
        };
        let mut names = Vec::new();
        for n in notes {
            names.push(if drums {
                pitch::drum_name(n.pitch.midi()).map(str::to_string).ok_or_else(|| TargetError::Unnotatable {
                    at: *at,
                    voice: v,
                    reason: format!("no LilyPond drum name for key {} (GM drum keys are 35..81)", n.pitch.midi()),
                })?
            } else {
                pitch::note_name(n.pitch)
            });
        }
        chord_text.push(if names.len() == 1 { names.remove(0) } else { format!("<{}>", names.join(" ")) });
    }

    let mut pending = marks.into_iter().peekable();

    let mut words: Vec<String> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    for tok in toks {
        match tok {
            Tok::Sym { what, sym, at, tie } => {
                let mut w = match what {
                    Some(i) => chord_text[i].clone(),
                    None => "r".to_string(),
                };
                w.push_str(&sym.to_ly());
                while let Some((_, m)) = pending.next_if(|m| m.0 <= at) {
                    w.push_str(&m);
                }
                if tie {
                    w.push('~');
                }
                words.push(w);
            }
            Tok::BarRest { len, at } => {
                let rest = if style.spacer_bars { "s" } else { "R" };
                let mut w = match Sym::exact(len) {
                    Some(sym) => format!("{rest}{}", sym.to_ly()),
                    None => format!("{rest}1*{}/{}", len.numer(), len.denom()),
                };
                while let Some((_, m)) = pending.next_if(|m| m.0 <= at) {
                    w.push_str(&m);
                }
                words.push(w);
            }
            Tok::TupletOpen { q, p } => words.push(format!("\\tuplet {q}/{p} {{")),
            Tok::TupletClose => words.push("}".into()),
            Tok::Bar => {
                words.push("|".into());
                lines.push(words.join(" "));
                words.clear();
            }
        }
    }
    let rest: Vec<String> = pending.filter(|m| m.0 <= total).map(|m| m.1).collect();
    if !rest.is_empty() {
        words.push(format!("<>{}", rest.concat()));
    }
    if !words.is_empty() {
        lines.push(words.join(" "));
    }
    Ok(lines.join("\n"))
}

// ---------------------------------------------------------------------------
// Running lilypond
// ---------------------------------------------------------------------------

/// Output formats of the `lilypond` program.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LyFormat {
    Pdf,
    Svg,
    Png,
}

impl LyFormat {
    pub fn extension(self) -> &'static str {
        match self {
            LyFormat::Pdf => "pdf",
            LyFormat::Svg => "svg",
            LyFormat::Png => "png",
        }
    }
}

/// Run `lilypond` (or `$CALLIOPE_LILYPOND`) on `ly`, writing `output`.
/// Returns the files written: `output` itself, or one file per page
/// (`out-1.svg`, `out-page1.png`, …) for multi-page SVG/PNG.
pub fn render(ly: &str, output: &Path, format: LyFormat) -> Result<Vec<PathBuf>, TargetError> {
    let io = |e: std::io::Error| TargetError::Io(e.to_string());
    let exe = std::env::var_os("CALLIOPE_LILYPOND").unwrap_or_else(|| "lilypond".into());

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.subsec_nanos());
    let dir = std::env::temp_dir().join(format!("calliope-ly-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).map_err(io)?;
    let input = dir.join("score.ly");
    let result = (|| {
        std::fs::write(&input, ly).map_err(io)?;
        let ext = format.extension();
        let stem = output.with_extension("");
        let mut cmd = Command::new(&exe);
        cmd.arg(match format {
            LyFormat::Pdf => "--pdf",
            LyFormat::Png => "--png",
            LyFormat::Svg => "-dbackend=svg",
        });
        cmd.arg("-o").arg(&stem).arg(&input);
        let run = cmd.output().map_err(|e| match e.kind() {
            std::io::ErrorKind::NotFound => TargetError::LilypondNotFound,
            _ => io(e),
        })?;
        let stderr = String::from_utf8_lossy(&run.stderr).into_owned();
        if !run.status.success() {
            return Err(TargetError::Lilypond { status: run.status.code(), stderr });
        }

        let single = stem.with_extension(ext);
        if single.exists() {
            if single != output {
                std::fs::rename(&single, output).map_err(io)?;
            }
            return Ok(vec![output.to_path_buf()]);
        }
        // Multi-page: stem-1.svg, stem-page1.png, …
        let parent = match stem.parent() {
            Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
            _ => PathBuf::from("."),
        };
        let prefix = format!("{}-", stem.file_name().map(|s| s.to_string_lossy()).unwrap_or_default());
        let mut pages: Vec<PathBuf> = std::fs::read_dir(&parent)
            .map_err(io)?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                let name = p.file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                name.starts_with(&prefix) && p.extension().is_some_and(|e| e == ext)
            })
            .collect();
        pages.sort();
        if pages.is_empty() {
            return Err(TargetError::Lilypond { status: run.status.code(), stderr: format!("no .{ext} file produced\n{stderr}") });
        }
        Ok(pages)
    })();
    let _ = std::fs::remove_dir_all(&dir);
    result
}
