//! Command-line interface (`docs/targets.md` §8). The binary
//! (`src/bin/calliope.rs`) only parses arguments and calls [`run`].
//!
//! ```text
//! calliope check FILE...                 check each file against the §4 rules
//! calliope fmt [--check] FILE...         rewrite each file in canonical form
//! calliope build FILE -o OUT [options]   convert; target picked by OUT's extension
//! calliope play FILE [options]           render and play through the default device
//! ```
//!
//! `FILE` and `OUT` may be `-` for stdin / stdout. Exit codes: [`SUCCESS`],
//! [`BAD_INPUT`] (parse error, rule violation, target error), [`USAGE`]
//! (bad arguments, I/O, unsupported format).

use crate::scoreir::{ParseError, Score, Violation, parse_with_lines, print, validate};
use crate::targets::TargetError;
use crate::targets::audio::{self, Device, Pcm};
use crate::targets::lilypond::{self, LyFormat, LyOptions};
use crate::targets::midi::{self, MidiOptions};
use clap::{Parser, Subcommand, ValueEnum};
use std::fmt;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

pub const SUCCESS: u8 = 0;
pub const BAD_INPUT: u8 = 1;
/// Also clap's exit code for bad arguments.
pub const USAGE: u8 = 2;

#[derive(Parser, Debug)]
#[command(name = "calliope", version, about = "Score IR (.sir) tools: check, format, convert")]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Check each file against the Score IR rules; print every violation.
    Check {
        /// `.sir` files (`-` for stdin).
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// Rewrite each file in canonical form (sorted, aligned, no comments).
    Fmt {
        /// Write nothing; list files that are not canonical and exit 1 if any.
        #[arg(long)]
        check: bool,
        /// `.sir` files (`-`: read stdin, write stdout).
        #[arg(required = true)]
        files: Vec<PathBuf>,
    },
    /// Convert a score; the target is picked by the output's extension.
    Build {
        /// `.sir` file (`-` for stdin).
        input: PathBuf,
        /// Output file (`-` for stdout, then `--format` is required).
        #[arg(short, long)]
        output: PathBuf,
        /// Output format, overriding the extension.
        #[arg(long, value_enum)]
        format: Option<Format>,
        #[command(flatten)]
        midi: MidiArgs,
        #[command(flatten)]
        ly: LyArgs,
        #[command(flatten)]
        audio: AudioArgs,
    },
    /// Render a score and play it through the default audio device.
    Play {
        /// `.sir` file (`-` for stdin).
        input: PathBuf,
        /// Start at this score time, e.g. `@3/2` or `2`.
        #[arg(long, value_name = "TIME")]
        from: Option<String>,
        #[command(flatten)]
        audio: AudioArgs,
    },
}

#[derive(clap::Args, Debug)]
pub struct MidiArgs {
    /// MIDI ticks per quarter note.
    #[arg(long, value_name = "N", default_value_t = 480,
          value_parser = clap::value_parser!(u16).range(1..=32767))]
    pub tpq: u16,
}

#[derive(clap::Args, Debug)]
pub struct LyArgs {
    /// Title printed above the score (LilyPond outputs).
    #[arg(long, value_name = "TEXT")]
    pub title: Option<String>,
}

#[derive(clap::Args, Debug)]
pub struct AudioArgs {
    /// SoundFont 2 file to play with instead of the built-in GeneralUser GS.
    #[arg(long, value_name = "FILE")]
    pub sf2: Option<PathBuf>,
    /// Sample rate in Hz.
    #[arg(long, value_name = "HZ", default_value_t = 48000,
          value_parser = clap::value_parser!(u32).range(16000..=192000))]
    pub rate: u32,
}

/// Output formats of `build`.
#[derive(Clone, Copy, PartialEq, Eq, Debug, ValueEnum)]
pub enum Format {
    Sir,
    Mid,
    Ly,
    Pdf,
    Svg,
    Png,
    Wav,
}

impl Format {
    /// From an output path's extension (`.midi` counts as `mid`).
    pub fn from_path(path: &Path) -> Option<Format> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "sir" => Format::Sir,
            "mid" | "midi" => Format::Mid,
            "ly" => Format::Ly,
            "pdf" => Format::Pdf,
            "svg" => Format::Svg,
            "png" => Format::Png,
            "wav" => Format::Wav,
            _ => return None,
        })
    }
}

/// Run a parsed command line; returns the process exit code.
pub fn run(cli: Cli) -> u8 {
    let result = match cli.command {
        Command::Check { files } => check(&files),
        Command::Fmt { check, files } => fmt(&files, check),
        Command::Build { input, output, format, midi, ly, audio } => build(&input, &output, format, &midi, &ly, &audio),
        Command::Play { input, from, audio } => play(&input, from.as_deref(), &audio),
    };
    match result {
        Ok(code) => code,
        Err(Failure::Input) => BAD_INPUT,
        Err(Failure::Usage(msg)) => {
            eprintln!("calliope: {msg}");
            USAGE
        }
    }
}

// ---------------------------------------------------------------------------

/// Why a command stopped. Diagnostics for `Input` are already printed.
enum Failure {
    Input,
    Usage(String),
}

fn io_failure(path: &Path, e: io::Error) -> Failure {
    Failure::Usage(format!("{}: {e}", display_name(path)))
}

fn is_stdio(path: &Path) -> bool {
    path.as_os_str() == "-"
}

/// How diagnostics name a file: the path, or `<stdin>` for `-`.
fn display_name(path: &Path) -> String {
    if is_stdio(path) { "<stdin>".into() } else { path.display().to_string() }
}

fn read_input(path: &Path) -> Result<String, Failure> {
    let mut text = String::new();
    if is_stdio(path) {
        io::stdin().read_to_string(&mut text).map_err(|e| io_failure(path, e))?;
    } else {
        text = std::fs::read_to_string(path).map_err(|e| io_failure(path, e))?;
    }
    Ok(text)
}

/// Write `bytes` to `path` via `path.tmp` + rename, so a failure never
/// leaves a partial file; `-` writes to stdout.
fn write_output(path: &Path, bytes: &[u8]) -> Result<(), Failure> {
    let fail = |e| Failure::Usage(format!("{}: {e}", path.display()));
    if is_stdio(path) {
        let mut out = io::stdout().lock();
        return out.write_all(bytes).and_then(|()| out.flush()).map_err(fail);
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, bytes).map_err(fail)?;
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        fail(e)
    })
}

/// `file:line:col: error: …`
struct ParseDiag<'a>(&'a str, &'a ParseError);

impl fmt::Display for ParseDiag<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.0, self.1)
    }
}

/// `file:line: error[n]: …`, or `file: error[n]: …` for a whole-file problem.
fn print_violations(name: &str, violations: &[Violation], line_of: &[u32]) {
    for v in violations {
        let at = v.index.map_or(String::new(), |i| format!(":{}", line_of[i]));
        eprintln!("{name}{at}: error[{}]: {}", v.rule.number(), v.message);
    }
}

/// Parse and validate, printing diagnostics on failure.
fn load(path: &Path) -> Result<Score, Failure> {
    let name = display_name(path);
    let text = read_input(path)?;
    let (score, line_of) = parse_with_lines(&text).map_err(|e| {
        eprintln!("{}", ParseDiag(&name, &e));
        Failure::Input
    })?;
    let violations = validate(&score);
    if !violations.is_empty() {
        print_violations(&name, &violations, &line_of);
        return Err(Failure::Input);
    }
    Ok(score)
}

// ---------------------------------------------------------------------------

fn check(files: &[PathBuf]) -> Result<u8, Failure> {
    let mut code = SUCCESS;
    for path in files {
        match load(path) {
            Ok(_) => {}
            Err(Failure::Input) => code = code.max(BAD_INPUT),
            Err(Failure::Usage(msg)) => {
                eprintln!("calliope: {msg}");
                code = USAGE;
            }
        }
    }
    Ok(code)
}

fn fmt(files: &[PathBuf], check_only: bool) -> Result<u8, Failure> {
    let mut code = SUCCESS;
    for path in files {
        let name = display_name(path);
        let result = (|| {
            let text = read_input(path)?;
            let mut score = crate::scoreir::parse(&text).map_err(|e| {
                eprintln!("{}", ParseDiag(&name, &e));
                Failure::Input
            })?;
            score.sort_canonical();
            let canonical = print(&score);
            if check_only {
                if canonical != text {
                    println!("{name}");
                    return Err(Failure::Input);
                }
            } else if is_stdio(path) || canonical != text {
                write_output(path, canonical.as_bytes())?;
            }
            Ok(())
        })();
        match result {
            Ok(()) => {}
            Err(Failure::Input) => code = code.max(BAD_INPUT),
            Err(Failure::Usage(msg)) => {
                eprintln!("calliope: {msg}");
                code = USAGE;
            }
        }
    }
    Ok(code)
}

fn build(
    input: &Path,
    output: &Path,
    format: Option<Format>,
    midi_args: &MidiArgs,
    ly_args: &LyArgs,
    audio_args: &AudioArgs,
) -> Result<u8, Failure> {
    let format = match format.or_else(|| Format::from_path(output)) {
        Some(f) => f,
        None if is_stdio(output) => {
            return Err(Failure::Usage("writing to stdout needs --format".into()));
        }
        None => {
            return Err(Failure::Usage(format!(
                "cannot tell the format of `{}` from its extension; use --format",
                output.display()
            )));
        }
    };
    let engraved = match format {
        Format::Pdf => Some(LyFormat::Pdf),
        Format::Svg => Some(LyFormat::Svg),
        Format::Png => Some(LyFormat::Png),
        Format::Sir | Format::Mid | Format::Ly | Format::Wav => None,
    };
    if engraved.is_some() && is_stdio(output) {
        return Err(Failure::Usage("PDF, SVG and PNG cannot be written to stdout".into()));
    }

    let score = load(input)?;
    let ly_opts = LyOptions { title: ly_args.title.clone() };
    let bytes = match format {
        Format::Sir => print(&score).into_bytes(),
        Format::Mid => midi::write(&score, &MidiOptions { ticks_per_quarter: midi_args.tpq })
            .map_err(|e| target_failure(input, e))?,
        Format::Ly => ly_text(input, &score, &ly_opts)?.into_bytes(),
        Format::Pdf | Format::Svg | Format::Png => {
            let ly = ly_text(input, &score, &ly_opts)?;
            let format = engraved.expect("set above");
            return match lilypond::render(&ly, output, format) {
                Ok(files) => {
                    if files != [output] {
                        let names: Vec<String> = files.iter().map(|f| f.display().to_string()).collect();
                        eprintln!("calliope: {} pages: {}", files.len(), names.join(", "));
                    }
                    Ok(SUCCESS)
                }
                Err(TargetError::LilypondNotFound) => {
                    let ly_path = output.with_extension("ly");
                    write_output(&ly_path, ly.as_bytes())?;
                    Err(Failure::Usage(format!(
                        "`lilypond` not found on PATH (or set CALLIOPE_LILYPOND); wrote {} instead",
                        ly_path.display()
                    )))
                }
                Err(e @ TargetError::Lilypond { .. }) => Err(target_failure(input, e)),
                Err(e) => Err(Failure::Usage(e.to_string())),
            };
        }
        Format::Wav => {
            let pcm = render(input, &score, audio_args)?;
            audio::wav(&pcm).map_err(|e| Failure::Usage(e.to_string()))?
        }
    };
    write_output(output, &bytes)?;
    Ok(SUCCESS)
}

/// LilyPond text; approximation warnings go to stderr.
fn ly_text(input: &Path, score: &Score, opts: &LyOptions) -> Result<String, Failure> {
    let (text, warnings) = lilypond::write_with_warnings(score, opts).map_err(|e| target_failure(input, e))?;
    for w in &warnings {
        eprintln!("{}: warning: {w}", display_name(input));
    }
    Ok(text)
}

/// Render with the built-in or `--sf2` SoundFont; warnings go to stderr.
fn render(input: &Path, score: &Score, args: &AudioArgs) -> Result<Pcm, Failure> {
    let custom;
    let bytes: &[u8] = match &args.sf2 {
        Some(path) => {
            custom = std::fs::read(path).map_err(|e| io_failure(path, e))?;
            &custom
        }
        None => audio::GENERAL_USER_GS,
    };
    let font = audio::load_soundfont(bytes).map_err(|e| match &args.sf2 {
        Some(path) => Failure::Usage(format!("{}: {e}", path.display())),
        None => Failure::Usage(e.to_string()),
    })?;
    let rendered = audio::render(score, &font, args.rate).map_err(|e| match e {
        TargetError::Audio(_) => Failure::Usage(e.to_string()),
        e => target_failure(input, e),
    })?;
    for w in &rendered.warnings {
        eprintln!("{}: warning: {w}", display_name(input));
    }
    Ok(rendered.pcm)
}

fn play(input: &Path, from: Option<&str>, args: &AudioArgs) -> Result<u8, Failure> {
    let from = from.map(parse_time).transpose()?;
    let score = load(input)?;
    if let Some(t) = from
        && t > score.end()
    {
        return Err(Failure::Usage(format!(
            "--from @{} is after the end of the piece (@{})",
            print::fmt_time(t),
            print::fmt_time(score.end())
        )));
    }
    let pcm = render(input, &score, args)?;
    let start = from.map_or(0, |t| pcm.frame(crate::targets::perform::seconds(&score, t)));
    // Hidden switch for tests: play on miniaudio's silent null device.
    let device = if std::env::var_os("CALLIOPE_NULL_AUDIO").is_some() { Device::Null } else { Device::Default };
    audio::play(&pcm, start, device).map_err(|e| Failure::Usage(e.to_string()))?;
    Ok(SUCCESS)
}

/// `--from` value: `@3/2`, `3/2` or `2` (whole notes).
fn parse_time(s: &str) -> Result<crate::scoreir::Time, Failure> {
    let bad = || Failure::Usage(format!("--from: `{s}` is not a time like @3/2 or 2"));
    let t = s.strip_prefix('@').unwrap_or(s);
    let (n, d) = t.split_once('/').unwrap_or((t, "1"));
    let n: u64 = n.parse().map_err(|_| bad())?;
    let d: u64 = d.parse().map_err(|_| bad())?;
    if d == 0 {
        return Err(bad());
    }
    Ok(crate::scoreir::Time::new(n, d))
}

fn target_failure(input: &Path, e: TargetError) -> Failure {
    eprintln!("{}: error: {e}", display_name(input));
    Failure::Input
}
