//! The command line of the console program. The window is a program of its own.

mod connect;
mod forget;
mod json;
mod server;

use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use dimension_document::{Document, DraftError, Kit, paths};
use dimension_geom::project::{ExactHelper, hlr_worker};
use dimension_review::Summary;
use dimension_sheet::DataFolder;
use dimension_tools::TOOLS;

const USAGE: &str = "Command line.

dimension                     open the window
dimension drawing.dsd         open a drawing in the window (--review: ask the person to mark it up)
dimension mcp [--allow DIR]   run the MCP server on stdin/stdout (for an AI assistant)
dimension connect             list the AI assistants on this computer, and whether they are connected
dimension connect NAME        let this assistant start Dimension, in place of any other
dimension disconnect          take Dimension out of the settings of all of them
dimension check drawing.dsd   print rule violations
dimension export drawing.dsd out.pdf
dimension tools               list the tools
";

const SERVER_USAGE: &str = "usage: dimension mcp [-h] [--allow DIR]";
const SERVER_HELP: &str = "
options:
  -h, --help   show this help message and exit
  --allow DIR  a folder the server may write drawings and exports to (repeatable)";

/// The request cannot be carried out as it was given.
const UNUSABLE: u8 = 2;

type Outcome = Result<ExitCode, Box<dyn std::error::Error>>;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args_os().skip(1).map(|a| a.to_string_lossy().into_owned()).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args[..] {
        ["--version" | "-V" | "version", ..] => say(&format!("Dimension {}", env!("CARGO_PKG_VERSION"))),
        ["mcp" | "--mcp", ref rest @ ..] => mcp(rest),
        ["hlr", brep, out, spec] => hidden_lines(Path::new(brep), Path::new(out), spec),
        ["tools", ..] => list_tools(),
        ["connect", "--open"] => Ok(connect::open()),
        ["connect", "--now"] => Ok(connect::now()),
        ["connect", "--bits", bits] => Ok(connect::bits(bits)),
        ["connect"] => connect::list(),
        ["connect", name] => connect::choose(Some(name)),
        ["disconnect"] => connect::choose(None),
        ["connect" | "disconnect", ..] => refuse("One assistant at a time: `connect NAME`. `disconnect` takes no name."),
        // For the uninstaller.
        ["forget", ref too @ ..] if too.iter().all(|word| ["--standards", "--projects"].contains(word)) => {
            Ok(ExitCode::from(forget::run(too.contains(&"--standards"), too.contains(&"--projects"))))
        }
        ["check"] | ["export"] => say(USAGE).map(|_| ExitCode::from(UNUSABLE)),
        ["check", drawing, ..] => on_drawing(drawing, check),
        ["export", _] => refuse("Give the output file, for example out.pdf"),
        ["export", drawing, target, ..] => on_drawing(drawing, |doc| {
            // Told in the system's own way of writing paths, whichever way it was typed.
            export(doc, &Path::new(target).components().collect::<PathBuf>())
        }),
        ["-h" | "--help", ..] => say(USAGE),
        // Started with no command it is the server, so a client that leaves out `mcp` still connects.
        _ => mcp(&args),
    };
    done.unwrap_or_else(|why| {
        eprintln!("{why}");
        ExitCode::from(UNUSABLE)
    })
}

/// To standard output, in UTF-8 wherever that goes.
fn say(text: &str) -> Outcome {
    writeln!(io::stdout().lock(), "{text}")?;
    Ok(ExitCode::SUCCESS)
}

fn refuse(why: &str) -> Outcome {
    eprintln!("{why}");
    Ok(ExitCode::from(UNUSABLE))
}

/// The program's data. Exact views are worked out by this same program, started a second time with `hlr`: in a process of
/// its own a view that takes too long can be stopped.
fn kit() -> Result<Arc<Kit>, DraftError> {
    let helper = std::env::current_exe().ok().map(|own| ExactHelper::new(own, ["hlr"]));
    Kit::load(DataFolder::find()?, helper)
}

fn mcp(options: &[&str]) -> Outcome {
    let mut allowed = Vec::new();
    let mut rest = options.iter();
    while let Some(option) = rest.next() {
        let folder = match option.split_once('=') {
            _ if ["-h", "--help"].contains(option) => return say(&format!("{SERVER_USAGE}\n{SERVER_HELP}")),
            Some(("--allow", folder)) => folder,
            _ if *option != "--allow" => return refuse(&format!("{SERVER_USAGE}\ndimension mcp: error: unrecognized arguments: {option}")),
            _ => match rest.next().filter(|folder| !folder.starts_with("--")) {
                Some(folder) => folder,
                None => return refuse(&format!("{SERVER_USAGE}\ndimension mcp: error: argument --allow: expected one argument")),
            },
        };
        allowed.push(PathBuf::from(folder));
    }
    server::serve(kit()?, &allowed, io::stdin().lock(), BufWriter::new(io::stdout()))?;
    Ok(ExitCode::SUCCESS)
}

/// The helper process: see [`kit`]. It answers through a file; its exit code says whether there is one.
fn hidden_lines(brep: &Path, out: &Path, spec: &str) -> Outcome {
    hlr_worker(brep, out, spec)?;
    Ok(ExitCode::SUCCESS)
}

fn list_tools() -> Outcome {
    let rows: Vec<_> = TOOLS.iter().map(|t| format!("{:28} {}", t.name, t.description)).collect();
    say(&rows.join("\n"))
}

/// Opens a drawing and does something with it. Exit code 1 means rule errors; a file that cannot be used is 2.
fn on_drawing(drawing: &str, act: impl FnOnce(&mut Document) -> Result<Outcome, DraftError>) -> Outcome {
    let mut doc = Document::new(kit()?);
    let done = doc.open(Path::new(drawing)).and_then(|notes| {
        notes.iter().for_each(|note| eprintln!("{note}"));
        act(&mut doc)
    });
    done.unwrap_or_else(|why| refuse(&format!("{drawing}: {why}")))
}

fn check(doc: &mut Document) -> Result<Outcome, DraftError> {
    let report = Summary::of(dimension_review::check_finished(doc, None)?);
    Ok(say(&json::indented(&report)).map(|_| if report.clean { ExitCode::SUCCESS } else { ExitCode::FAILURE }))
}

fn export(doc: &mut Document, target: &Path) -> Result<Outcome, DraftError> {
    let written = doc.export(target, None, None, 200.0, false)?;
    Ok(say(&written.iter().map(|p| paths::shown(p)).collect::<Vec<_>>().join("\n")))
}
