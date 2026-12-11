//! `calliope-mxl`: MusicXML → `.sir`, with a report of what was approximated.
//!
//! ```text
//! calliope-mxl IN.mxl -o OUT.sir     import; report to stderr
//! calliope-mxl IN.mxl --report       report only
//! ```
//!
//! Exit codes: 0 success, 1 the file could not be imported, 2 usage or I/O.

use clap::Parser;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(name = "calliope-mxl", version, about = "Import MusicXML (.musicxml, .mxl) as Score IR (.sir)")]
struct Cli {
    /// MusicXML file (`.musicxml`, `.xml` or compressed `.mxl`).
    input: PathBuf,
    /// Output `.sir` file (`-` for stdout).
    #[arg(short, long, required_unless_present = "report")]
    output: Option<PathBuf>,
    /// Print the import report only; write nothing.
    #[arg(long)]
    report: bool,
    /// Do not print the report.
    #[arg(short, long, conflicts_with = "report")]
    quiet: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let bytes = match std::fs::read(&cli.input) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("calliope-mxl: {}: {e}", cli.input.display());
            return ExitCode::from(2);
        }
    };
    let import = match calliope_musicxml::import(&bytes) {
        Ok(i) => i,
        Err(e) => {
            eprintln!("{}: error: {e}", cli.input.display());
            return ExitCode::from(1);
        }
    };
    if cli.report {
        print!("{}", import.report);
        return ExitCode::SUCCESS;
    }
    let text = calliope::scoreir::print(&import.score);
    let output = cli.output.expect("required by clap");
    let written = if output.as_os_str() == "-" {
        use std::io::Write;
        std::io::stdout().write_all(text.as_bytes())
    } else {
        std::fs::write(&output, text)
    };
    if let Err(e) = written {
        eprintln!("calliope-mxl: {}: {e}", output.display());
        return ExitCode::from(2);
    }
    if !cli.quiet {
        eprint!("{}", import.report);
    }
    ExitCode::SUCCESS
}
