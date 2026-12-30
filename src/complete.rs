//! Shell completions.
//!
//! The shell runs `bart` to ask what can come next, so the answers include the pieces of the
//! project being worked on. Only the manifest is read, to keep a `tab` quick.

use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

use clap::{Arg, Command, CommandFactory, ValueHint};
use clap_complete::engine::ValueCompleter;
use clap_complete::env::CompleteEnv;
use clap_complete::{ArgValueCandidates, ArgValueCompleter, CompletionCandidate, PathCompleter};

use crate::cli::Cli;
use crate::init;
use crate::manifest::{Manifest, manifest_path};
use crate::settings;
use crate::status::Statuses;
use crate::workspace::{self, Location};

/// Set to a shell's name, this asks for that shell's completions. The name is `bart`'s own, so
/// that nothing else in the environment sets it off.
const VARIABLE: &str = "BART_COMPLETE";

/// Answers the shell and exits, if it is the shell asking. Has to come before anything is
/// printed.
pub fn run() {
    CompleteEnv::with_factory(command).var(VARIABLE).complete();
}

/// Which pieces an argument takes.
#[derive(Clone, Copy)]
enum Which {
    All,
    Included,
    Excluded,
}

/// The command line, with what each argument can be filled with. Arguments are changed in
/// place: `mut_arg` would move them to the end, and positional ones are told apart by order.
fn command() -> Command {
    Cli::command()
        .mut_args(|a| match a.get_id().as_str() {
            "dir" => a.value_hint(ValueHint::DirPath),
            _ => a,
        })
        .mut_subcommands(fill)
}

fn fill(command: Command) -> Command {
    let name = command.get_name().to_string();
    command
        .mut_args(|a| argument(&name, a))
        .mut_subcommands(fill)
}

/// `arg` of the subcommand `command`, told what can go in it.
fn argument(command: &str, arg: Arg) -> Arg {
    let pieces = |which| ArgValueCandidates::new(move || pieces(which));
    match (command, arg.get_id().as_str()) {
        ("exclude", "piece") => arg.add(pieces(Which::Included)),
        ("include", "piece") => arg.add(pieces(Which::Excluded)),
        (_, "piece" | "pieces" | "before" | "after") => arg.add(pieces(Which::All)),
        ("edit", "file") => arg.add(ArgValueCompleter::new(piece_or_path)),
        ("add", "files") | ("init", "exclude") => arg.value_hint(ValueHint::FilePath),
        ("new", "folder") => arg.value_hint(ValueHint::DirPath),
        ("set", "status") => arg.add(ArgValueCandidates::new(statuses)),
        ("new" | "init", "kind") => arg.add(ArgValueCandidates::new(|| candidates(init::TYPES))),
        ("new" | "init", "format") => arg.add(ArgValueCandidates::new(|| {
            candidates(["asciidoc", "markdown"])
        })),
        _ => arg,
    }
}

/// Any file can be edited, so pieces are offered and then whatever else matches.
fn piece_or_path(typed: &OsStr) -> Vec<CompletionCandidate> {
    let text = typed.to_string_lossy();
    let mut found = pieces(Which::All);
    found.retain(|c| c.get_value().to_string_lossy().starts_with(&*text));
    let listed: Vec<OsString> = found.iter().map(|c| c.get_value().to_owned()).collect();
    let paths = PathCompleter::any().complete(typed);
    found.extend(
        paths
            .into_iter()
            .filter(|p| !listed.iter().any(|l| l == p.get_value())),
    );
    found
}

fn candidates<'a>(values: impl IntoIterator<Item = &'a str>) -> Vec<CompletionCandidate> {
    values.into_iter().map(CompletionCandidate::new).collect()
}

/// The manifest of the project the command line is about: the one around `-C`'s folder, or the
/// current one.
fn manifest() -> Option<Manifest> {
    // What is being completed follows `--`.
    let mut words = std::env::args_os().skip_while(|a| a != "--").skip(1);
    let mut dir = None;
    let mut name = None;
    while let Some(word) = words.next() {
        match word.to_str() {
            Some("-C" | "--dir") => dir = words.next().map(PathBuf::from),
            Some("--manifest") => name = words.next().and_then(|n| n.into_string().ok()),
            _ => {}
        }
    }
    if let Ok(mut loaded) = settings::load() {
        if let Some(name) = name
            && let Ok(names) = settings::check_manifests(vec![name])
        {
            loaded.manifests = Some(names);
        }
        settings::install(loaded);
    }
    let here = std::env::current_dir().ok()?;
    let start = dir.map_or_else(|| here.clone(), |d| here.join(d));
    let Location::Project(root) = workspace::locate(&start) else {
        return None;
    };
    Manifest::load(&manifest_path(&root)).ok()
}

fn pieces(which: Which) -> Vec<CompletionCandidate> {
    let Some(manifest) = manifest() else {
        return Vec::new();
    };
    let wanted = manifest.files().filter(|p| match which {
        Which::All => true,
        Which::Included => !manifest.is_excluded(p),
        Which::Excluded => manifest.is_excluded(p),
    });
    candidates(wanted.map(String::as_str))
}

fn statuses() -> Vec<CompletionCandidate> {
    if std::env::args_os().any(|a| a == "--project") {
        return candidates(Statuses::of_projects().iter());
    }
    let statuses = manifest().map_or_else(Statuses::default, |m| m.statuses);
    candidates(statuses.iter())
}
