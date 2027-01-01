//! Command-line interface.

use std::io::{IsTerminal, Write};
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use jiff::civil::Date;
use serde::Serialize;

use crate::add;
use crate::build;
use crate::check::{self, ProjectCheck, Severity};
use crate::config::{self, BuildConfig, OutputFormat, ResolvedBuild};
use crate::diff::{self, State};
use crate::edit::{self, Cleared};
use crate::editor;
use crate::format::MetaKey;
use crate::history::{self, History};
use crate::ideas::{self, Becomes};
use crate::init;
use crate::manifest::{Manifest, Part, Place, manifest_names, manifest_path};
use crate::notes::{self, Note};
use crate::preview;
use crate::progress;
use crate::project::{Project, Rollup};
use crate::rename;
use crate::report::{self, ProjectSummary, TreeRow};
use crate::session::{self, Session};
use crate::settings;
use crate::volksbuch::{self, Flip};
use crate::warn_line;
use crate::word::Word;
use crate::workspace::{self, Location};
use crate::write::WriteOutcome;

#[derive(Debug, Parser)]
#[command(
    name = "bart",
    version,
    about = "Keep track of long-form writing projects kept in plain text."
)]
#[cfg_attr(
    feature = "tui",
    command(after_help = "Run with no command to open the TUI.")
)]
#[cfg_attr(
    not(feature = "tui"),
    command(after_help = "Run with no command to show the status.")
)]
pub struct Cli {
    /// Run as if bart were started in DIR
    #[arg(short = 'C', long = "dir", global = true, value_name = "DIR")]
    pub dir: Option<PathBuf>,

    /// The project file's name, in place of the configured ones
    #[arg(long, global = true, value_name = "NAME")]
    pub manifest: Option<String>,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Show your settings, or create your global config (not a project file)
    ///
    /// The global config holds your own settings, for every project, in
    /// ~/.config/bart/config.toml. To set up a project, use `bart init`.
    ///
    /// With no flags, shows each setting and where it comes from, including
    /// what the current project overrides.
    Config {
        /// Create the global config, a commented file in ~/.config/bart/
        #[arg(long)]
        init: bool,
    },
    /// Create a new project in its own folder
    ///
    /// Makes the folder with a project file, a notes file and folders for sketches and
    /// reference. To adopt a folder you already have, use `bart init`.
    New {
        /// The folder to create, as in novels/the-salt-year
        folder: PathBuf,
        /// Title for the manifest's [front] table
        #[arg(long)]
        title: Option<String>,
        /// Author for the manifest's [front] table
        #[arg(long)]
        author: Option<String>,
        /// Project type: novel, story collection, essay collection, chapbook or generic
        #[arg(long = "type", value_name = "TYPE")]
        kind: Option<String>,
        /// Project word target
        #[arg(long)]
        target: Option<String>,
        /// Source format: asciidoc or markdown
        #[arg(long)]
        format: Option<String>,
        /// Don't ask questions; use only what the flags give
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// Make the current folder a project, listing its AsciiDoc or Markdown files
    Init {
        /// Title for the manifest's [front] table
        #[arg(long)]
        title: Option<String>,
        /// Author for the manifest's [front] table
        #[arg(long)]
        author: Option<String>,
        /// Project type: novel, story collection, essay collection, chapbook or generic
        #[arg(long = "type", value_name = "TYPE")]
        kind: Option<String>,
        /// Project word target
        #[arg(long)]
        target: Option<String>,
        /// Pieces to leave out of counts and builds (they stay listed)
        #[arg(long, value_name = "FILES", num_args = 1..)]
        exclude: Vec<String>,
        /// Source format: asciidoc or markdown
        #[arg(long)]
        format: Option<String>,
        /// Don't ask questions; use only what the flags give
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// Report what is wrong with a project, or with every project below this folder
    Check {
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
        /// Don't ask whether to remove missing excluded pieces from the manifest
        #[arg(long)]
        no_input: bool,
        /// Check the dead letters below this folder too
        #[arg(long)]
        with_dead_letters: bool,
    },
    /// Show the workspace overview, or a summary of the current project
    #[command(visible_alias = "st")]
    Status {
        /// Print machine-readable JSON (always with the dead letters)
        #[arg(long)]
        json: bool,
        /// Show the workspace's dead letters too
        #[arg(long)]
        with_dead_letters: bool,
    },
    /// List the pieces in the current project
    List {
        /// List the front and back matter too (--json always does)
        #[arg(short, long)]
        all: bool,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Show how word counts have changed since the last git commit
    Diff {
        /// Pieces to compare (default: every piece that changed)
        pieces: Vec<String>,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Open a file in your editor. For a piece, then count it and ask how it went
    #[command(visible_alias = "e")]
    Edit {
        /// A piece, or any other file
        file: String,
        /// Don't ask about status or a note afterwards
        #[arg(long)]
        no_prompt: bool,
    },
    /// Record today's word counts and show how much has been written
    #[command(visible_alias = "p")]
    Progress {
        /// Also count from this day (YYYY-MM-DD)
        #[arg(long, value_name = "DATE")]
        since: Option<Date>,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Show the project's notes and to-dos, or add a note
    Notes {
        /// The note to add (default: show the notes and to-dos)
        text: Vec<String>,
        /// Only the to-dos about this piece
        #[arg(long, conflicts_with = "text")]
        piece: Option<String>,
        /// Show finished to-dos too
        #[arg(long, conflicts_with = "text")]
        all: bool,
        /// Print machine-readable JSON
        #[arg(long, conflicts_with = "text")]
        json: bool,
    },
    /// Jot down an idea, or list, grow, start and retire them
    ///
    /// Ideas are kept one to a file in the folder named by `ideas` in your config, and work from
    /// anywhere. `bart idea "Tide tables" "who printed them?"` makes one.
    #[command(args_conflicts_with_subcommands = true)]
    Idea {
        #[command(subcommand)]
        action: Option<IdeaCommand>,
        /// The title of a new idea
        title: Option<String>,
        /// Its first words
        text: Vec<String>,
        /// Print where it went as machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// List the project's to-dos, add one or check one off
    #[command(args_conflicts_with_subcommands = true)]
    Todo {
        #[command(subcommand)]
        action: Option<TodoCommand>,
        /// Only the to-dos about this piece
        #[arg(long)]
        piece: Option<String>,
        /// Show finished to-dos too
        #[arg(long)]
        all: bool,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Leave yourself a note on where to pick a piece up, or read the notes it has
    ///
    /// With --project, the note is about the project as a whole, and the newest shows in the
    /// workspace overview. --done clears the current note and keeps the earlier ones.
    Note {
        /// The piece: its manifest entry, a path to it, or its file name
        #[arg(required_unless_present = "project")]
        piece: Option<String>,
        /// The note to add (default: show the notes, oldest first)
        text: Vec<String>,
        /// Note something about the project instead of a piece
        #[arg(long)]
        project: bool,
        /// Print the notes as machine-readable JSON
        #[arg(long, conflicts_with = "text")]
        json: bool,
        /// Clear the current note, without removing it from the history
        #[arg(long, conflicts_with_all = ["text", "json"])]
        done: bool,
    },
    /// Add pieces: create them, or list files that are already there
    #[command(group(clap::ArgGroup::new("at").args(["to", "before", "after"])))]
    Add {
        /// The files, new or existing, in order. Without an extension they get the project's
        /// (.adoc or .md). The options apply to all of them
        #[arg(required = true, value_name = "FILE")]
        files: Vec<String>,
        /// The title of a new piece (default: made from the file name)
        #[arg(long)]
        title: Option<String>,
        /// The number of the first, as `list` counts them (default: last)
        #[arg(long, value_name = "N")]
        to: Option<usize>,
        /// Put them before this piece
        #[arg(long, value_name = "PIECE")]
        before: Option<String>,
        /// Put them after this piece
        #[arg(long, value_name = "PIECE")]
        after: Option<String>,
        /// List them as front matter
        #[arg(long, conflicts_with_all = ["before", "after", "back"])]
        front: bool,
        /// List them as back matter
        #[arg(long, conflicts_with_all = ["before", "after"])]
        back: bool,
    },
    /// Move a piece to another place in the project's order
    #[command(group(clap::ArgGroup::new("place").required(true).args(["to", "before", "after"])))]
    Reorder {
        /// The piece: its manifest entry, a path to it, or its file name
        piece: String,
        /// Its new number, as `list` counts them (from 1)
        #[arg(long, value_name = "N")]
        to: Option<usize>,
        /// Put it before this piece
        #[arg(long, value_name = "PIECE")]
        before: Option<String>,
        /// Put it after this piece
        #[arg(long, value_name = "PIECE")]
        after: Option<String>,
    },
    /// Take a piece out of the project. Its file is never deleted
    Remove {
        /// The piece: its manifest entry, a path to it, or its file name
        piece: String,
        /// Also move the file into the sketches folder
        #[arg(long, conflicts_with = "keep")]
        sketch: bool,
        /// Leave the file where it is, without asking
        #[arg(long)]
        keep: bool,
    },
    /// Rename or move a piece, updating the manifest and `include::` lines
    Rename {
        /// The piece: its manifest entry, a path to it, or its file name
        piece: String,
        /// The new name or path. A folder keeps the file name; no extension keeps the old one
        new: String,
    },
    /// Leave a piece out of counts and builds (it stays listed)
    Exclude {
        /// The piece: its manifest entry, a path to it, or its file name
        piece: String,
    },
    /// Put an excluded piece back into counts and builds
    Include {
        /// The piece: its manifest entry, a path to it, or its file name
        piece: String,
    },
    /// Put the project out of sight in its workspace. No file moves or is deleted
    ///
    /// The workspace overview and `bart check` leave it out, unless asked for
    /// --with-dead-letters. Its status stays as it was, and every command still works in it.
    DeadLetter,
    /// Bring a dead letter back into its workspace
    Redeliver,
    /// Build the project (or chosen pieces) into one document
    Build {
        /// Pieces to build (default: every piece that isn't excluded). Output keeps manifest order
        pieces: Vec<String>,
        /// Output format (default: the manifest's [build] format, else html)
        #[arg(short, long, value_enum)]
        format: Option<OutputFormat>,
        /// Output folder (default: the manifest's [build] output, else build/)
        #[arg(short, long, value_name = "DIR")]
        output: Option<PathBuf>,
        /// Leave out the title, author and front matter (document attributes still apply)
        #[arg(long)]
        no_front: bool,
        /// Leave out the back matter
        #[arg(long)]
        no_back: bool,
        /// Build excluded pieces too
        #[arg(long)]
        include_excluded: bool,
        /// The edge your printer flips on, for --format print (default: the [volksbuch] flip, else long)
        #[arg(long, value_enum)]
        flip: Option<Flip>,
        /// List the open to-dos about what was built (default: the [build] todos setting, else don't)
        #[arg(long, overrides_with = "no_todos")]
        todos: bool,
        /// Don't list them, whatever the [build] todos setting says
        #[arg(long, overrides_with = "todos")]
        no_todos: bool,
    },
    /// Show the book in a browser as it will be printed, updating as you write (needs volksbuch)
    Preview {
        /// Port to serve it on; 0 picks a free one (default: volksbuch's own)
        #[arg(long)]
        port: Option<u16>,
        /// Don't open a browser
        #[arg(long)]
        no_open: bool,
    },
    /// Write a document listing each piece's title, description, status and word count
    Outline {
        /// Output format (default: the manifest's [build] format, else html)
        #[arg(short, long, value_enum)]
        format: Option<OutputFormat>,
        /// Output folder (default: the manifest's [build] output, else build/)
        #[arg(short, long, value_name = "DIR")]
        output: Option<PathBuf>,
        /// Print the outline as machine-readable JSON instead of writing a document
        #[arg(long, conflicts_with_all = ["format", "output"])]
        json: bool,
        /// Take in the front and back matter
        #[arg(short, long)]
        all: bool,
    },
    /// Set a piece's status, description or target, or the project's own
    Set {
        /// The piece: its manifest entry, a path to it, or its file name
        #[arg(required_unless_present = "project")]
        piece: Option<String>,
        /// Set the project's own instead, in its manifest
        #[arg(long, conflicts_with_all = ["piece", "scaffold", "stdin"])]
        project: bool,
        /// One of the project's statuses (by default drafting, revision or done). The project's
        /// own is active, hold, review or done
        #[arg(short, long)]
        status: Option<String>,
        /// One-line description
        #[arg(short, long)]
        description: Option<String>,
        /// Word target
        #[arg(short, long)]
        target: Option<String>,
        /// Add whichever of status, description and target the piece lacks, with no value
        #[arg(long)]
        scaffold: bool,
        /// Read the piece's text from stdin and print it changed, writing no files (for editors)
        #[arg(long)]
        stdin: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum IdeaCommand {
    /// Add a paragraph to an idea
    Add {
        /// Its file name, with or without the extension, or its title
        idea: String,
        #[arg(required = true)]
        text: Vec<String>,
    },
    /// List your ideas, the most recently updated first
    List {
        /// List the retired ones too
        #[arg(long)]
        with_dead_letters: bool,
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Open an idea in your editor
    Edit {
        /// Its file name, with or without the extension, or its title
        idea: String,
    },
    /// Move an idea into a project, as a piece or a sketch
    ///
    /// Into the project you're in, or the one --into names, or a new one made by --new.
    Start {
        /// Its file name, with or without the extension, or its title
        idea: String,
        /// The project to move it into
        #[arg(long, value_name = "PROJECT", conflicts_with = "new")]
        into: Option<PathBuf>,
        /// Make a new project in this folder for it
        #[arg(long, value_name = "FOLDER")]
        new: Option<PathBuf>,
        /// Make it a piece
        #[arg(long, conflicts_with = "sketch")]
        piece: bool,
        /// Put it in the sketches folder
        #[arg(long)]
        sketch: bool,
        /// With --new, don't ask about the project
        #[arg(short = 'y', long)]
        yes: bool,
    },
    /// Put an idea out of sight, in the dead-letters folder among them
    Retire {
        /// Its file name, with or without the extension, or its title
        idea: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum TodoCommand {
    /// Add a to-do to the notes file
    Add {
        #[arg(required = true)]
        text: Vec<String>,
        /// The piece it's about
        #[arg(long)]
        piece: Option<String>,
    },
    /// Check off a to-do
    Done {
        /// Its number in the list
        number: usize,
    },
}

impl Cli {
    /// The directory to act from, as an absolute path.
    pub fn start_dir(&self) -> Result<PathBuf> {
        let dir = match &self.dir {
            Some(d) => d.clone(),
            None => std::env::current_dir().context("cannot read the current directory")?,
        };
        if !dir.is_dir() {
            bail!("{} is not a directory", dir.display());
        }
        // The folders above it are looked at by name, so a `..` has to go.
        if dir.components().any(|c| c == Component::ParentDir)
            && let Ok(resolved) = dir.canonicalize()
        {
            return Ok(resolved);
        }
        Ok(std::path::absolute(&dir)?)
    }
}

pub fn run(cli: &Cli, command: &Command) -> Result<()> {
    let start = cli.start_dir()?;
    let location = workspace::locate(&start);
    let mut out = report::Cleaned(std::io::stdout().lock());
    match command {
        Command::Config { init } => show_config(&mut out, &location, *init),
        Command::New {
            folder,
            title,
            author,
            kind,
            target,
            format,
            yes,
        } => {
            let setup = setup(title, author, kind, target, format, &[])?;
            new_project(&mut out, &start.join(folder), folder, setup, *yes)
        }
        Command::Init {
            title,
            author,
            kind,
            target,
            exclude,
            format,
            yes,
        } => {
            let setup = setup(title, author, kind, target, format, exclude)?;
            initialize(&mut out, &start, setup, *yes)
        }
        Command::Check {
            json,
            no_input,
            with_dead_letters,
        } => run_check(&mut out, &location, *json, *no_input, *with_dead_letters),
        Command::Status {
            json,
            with_dead_letters,
        } => match &location {
            Location::Workspace(root) => {
                workspace_status(&mut out, root, *json, *with_dead_letters)
            }
            Location::Project(root) => project_status(&mut out, &load(root)?, *json),
        },
        Command::List { all, json } => {
            list(&mut out, &load(&project_root(&location)?)?, *all, *json)
        }
        Command::Diff { pieces, json } => {
            let project = load(&project_root(&location)?)?;
            let selected = pieces
                .iter()
                .map(|p| project.find_piece(p, &start))
                .collect::<Result<Vec<_>, _>>()
                .map_err(anyhow::Error::msg)?;
            word_diff(&mut out, &project, &selected, *json)
        }
        Command::Edit { file, no_prompt } => {
            edit_file(&mut out, &location, &start, file, *no_prompt)
        }
        Command::Progress { since, json } => {
            let project = load(&project_root(&location)?)?;
            show_progress(&mut out, &project, *since, *json)
        }
        Command::Notes {
            text,
            piece,
            all,
            json,
        } => {
            let project = load(&project_root(&location)?)?;
            if text.is_empty() {
                let filter = piece_entry(&project, &start, piece)?;
                show_notes(&mut out, &project, filter.as_deref(), *all, *json, true)
            } else {
                let outcome = notes::add_note(&project, &text.join(" "))?;
                report_notes_write(&mut out, &outcome, "Added a note to")
            }
        }
        Command::Idea {
            action,
            title,
            text,
            json,
        } => match action {
            None => {
                let Some(title) = title else {
                    bail!("give the idea a title, or see `bart help idea`");
                };
                let path = ideas::create(title, &text.join(" "), history::today())?;
                if *json {
                    let made = serde_json::json!({ "path": path });
                    writeln!(out, "{made}")?;
                } else {
                    writeln!(out, "Created {}", path.display())?;
                }
                Ok(())
            }
            Some(action) => run_idea(&mut out, &location, &start, action),
        },
        Command::Todo {
            action,
            piece,
            all,
            json,
        } => {
            let project = load(&project_root(&location)?)?;
            match action {
                None => {
                    let filter = piece_entry(&project, &start, piece)?;
                    show_notes(&mut out, &project, filter.as_deref(), *all, *json, false)
                }
                Some(TodoCommand::Add { text, piece }) => {
                    let about = piece_entry(&project, &start, piece)?;
                    let outcome = notes::add_todo(&project, &text.join(" "), about.as_deref())?;
                    report_notes_write(&mut out, &outcome, "Added a to-do to")
                }
                Some(TodoCommand::Done { number }) => {
                    let (outcome, text) = notes::complete(&project, *number)?;
                    if matches!(outcome, WriteOutcome::Unchanged(_)) {
                        writeln!(out, "Already done: {text}")?;
                        return Ok(());
                    }
                    report_notes_write(&mut out, &outcome, &format!("Done: {text}. Updated"))
                }
            }
        }
        Command::Note {
            piece,
            text,
            project: whole,
            json,
            done,
        } => {
            let mut project = load(&project_root(&location)?)?;
            match piece {
                Some(piece) if !whole && *done => clear_note(&mut out, &mut project, &start, piece),
                Some(piece) if !whole => note(&mut out, &mut project, &start, piece, text, *json),
                None if *done => clear_project_note(&mut out, &mut project),
                // With no piece to name, the first word is part of the note.
                _ => {
                    // clap only sees the words after the first as the note.
                    if *done {
                        bail!("--done clears the current note, so it takes no text");
                    }
                    let words: Vec<&str> = piece.iter().chain(text).map(String::as_str).collect();
                    project_note(&mut out, &mut project, &words.join(" "), *json)
                }
            }
        }
        Command::Add {
            files,
            title,
            to,
            before,
            after,
            front,
            back,
        } => {
            let mut project = load(&project_root(&location)?)?;
            let part = match (front, back) {
                (true, _) => Part::Front,
                (_, true) => Part::Back,
                _ => Part::Body,
            };
            // Adding one past the end is the same as not saying where.
            let count = project.range(part).len() + 1;
            let other = neighbor(&project, &start, before, after)?;
            let place =
                place(*to, &other, before.is_some(), count)?.unwrap_or(Place::At(count - 1));
            let done = add::add(&mut project, files, title.as_deref(), place, part, &start)?;
            if let Some(warning) = &done.warning {
                warn_line!("warning: progress not recorded: {warning}");
            }
            if matches!(done.outcome, WriteOutcome::SideFile { .. }) {
                for piece in &done.pieces {
                    let verb = if piece.created { "Created" } else { "Found" };
                    warn_line!("{verb} {}.", piece.file);
                }
                warn_line!(
                    "{}",
                    edit::describe(
                        &done.outcome,
                        &format!("list of {}", project.manifest.piece_word.many)
                    )
                );
                std::process::exit(3);
            }
            for piece in &done.pieces {
                let verb = if piece.created { "Created" } else { "Added" };
                let position = position(&project, &piece.file);
                writeln!(out, "{verb} {}: {position}", piece.file)?;
            }
            Ok(())
        }
        Command::Reorder {
            piece,
            to,
            before,
            after,
        } => {
            let mut project = load(&project_root(&location)?)?;
            reorder(&mut out, &mut project, &start, piece, *to, before, after)
        }
        Command::Remove {
            piece,
            sketch,
            keep,
        } => {
            let mut project = load(&project_root(&location)?)?;
            remove(&mut out, &mut project, &start, piece, *sketch, *keep)
        }
        Command::Rename { piece, new } => {
            let mut project = load(&project_root(&location)?)?;
            let index = project
                .find_piece(piece, &start)
                .map_err(anyhow::Error::msg)?;
            let done = rename::rename(&mut project, index, new, &start)?;
            for warning in &done.warnings {
                warn_line!("warning: {warning}");
            }
            writeln!(out, "Renamed {} to {}", done.old, done.new)?;
            if !done.updated.is_empty() {
                writeln!(out, "Updated references in {}", done.updated.join(", "))?;
            }
            Ok(())
        }
        Command::Exclude { piece } | Command::Include { piece } => {
            let excluded = matches!(command, Command::Exclude { .. });
            let mut project = load(&project_root(&location)?)?;
            exclude(&mut out, &mut project, &start, piece, excluded)
        }
        Command::DeadLetter | Command::Redeliver => {
            let dead = matches!(command, Command::DeadLetter);
            let mut project = load(&project_root(&location)?)?;
            set_dead_letter(&mut out, &mut project, dead)
        }
        Command::Build {
            pieces,
            format,
            output,
            no_front,
            no_back,
            include_excluded,
            flip,
            todos,
            no_todos,
        } => {
            let project = load(&project_root(&location)?)?;
            let mut config = resolve_config(&project, *format, output);
            if *todos || *no_todos {
                config.todos = *todos;
            }
            let list_todos = config.todos;
            if flip.is_some() && config.format != OutputFormat::Print {
                bail!("--flip is only for --format print");
            }
            let request = build::BuildRequest {
                pieces,
                cwd: &start,
                no_front: *no_front,
                no_back: *no_back,
                include_excluded: *include_excluded,
                config,
                flip: *flip,
            };
            let done = build::build(&project, &request)?;
            report_build(&mut out, &project, &done)?;
            if list_todos {
                report_todos(&mut out, &project, &done.pieces, pieces.is_empty())?;
            }
            Ok(())
        }
        Command::Preview { port, no_open } => {
            let project = load(&project_root(&location)?)?;
            let output = resolve_config(&project, None, &None).output;
            let options = preview::Options {
                port: *port,
                no_open: *no_open,
            };
            preview::run(project, &output, options)
        }
        Command::Outline {
            format,
            output,
            json,
            all,
        } => {
            let project = load(&project_root(&location)?)?;
            if *json {
                return print_report(&mut out, &project, &build::outline_report(&project, *all));
            }
            if let Some(format) = format.filter(|f| f.is_pdf()) {
                bail!("an outline can't be built as {}", format.name());
            }
            let mut config = resolve_config(&project, *format, output);
            // That one was chosen for the book.
            if config.format.is_pdf() {
                config.format = config::DEFAULT_FORMAT;
            }
            report_build(
                &mut out,
                &project,
                &build::outline(&project, &config, *all)?,
            )
        }
        Command::Set {
            piece,
            project: _,
            status,
            description,
            target,
            scaffold,
            stdin,
        } => {
            let mut project = load(&project_root(&location)?)?;
            let changes = changes(status, description, target);
            if changes.is_empty() && !scaffold {
                bail!("nothing to set: pass --status, --description, --target or --scaffold");
            }
            let Some(piece) = piece else {
                let outcome = edit::set_project_meta(&mut project, &changes)?;
                return report_set(&mut out, &outcome, &changes);
            };
            let index = project
                .find_piece(piece, &start)
                .map_err(anyhow::Error::msg)?;
            if *stdin {
                // Not `out`, which would drop some of the text.
                drop(out);
                return set_in_stdin(&project, &changes, *scaffold);
            }
            set(&mut out, &mut project, index, &changes, *scaffold)
        }
    }
}

fn run_idea(
    out: &mut impl Write,
    location: &Location,
    cwd: &Path,
    action: &IdeaCommand,
) -> Result<()> {
    match action {
        IdeaCommand::Add { idea, text } => {
            let idea = ideas::find(idea)?;
            let outcome = ideas::append(&idea, &text.join(" "), history::today())?;
            report_notes_write(out, &outcome, "Added to")
        }
        IdeaCommand::List {
            with_dead_letters,
            json,
        } => {
            let ideas = ideas::list(*with_dead_letters)?;
            if *json {
                let report = serde_json::json!({ "root": ideas::folder()?, "ideas": ideas });
                writeln!(out, "{}", serde_json::to_string_pretty(&report)?)?;
                return Ok(());
            }
            if ideas.is_empty() {
                writeln!(out, "No ideas yet.")?;
                return Ok(());
            }
            let rows: Vec<Vec<String>> = ideas
                .iter()
                .map(|idea| {
                    let updated = idea.updated.map_or("-".to_string(), |d| d.to_string());
                    vec![updated, idea.title.clone(), idea.file.clone()]
                })
                .collect();
            print_table(out, &rows)
        }
        IdeaCommand::Edit { idea } => {
            let idea = ideas::find(idea)?;
            open_idea(&editor::configured()?, &idea.path)
        }
        IdeaCommand::Retire { idea } => {
            let idea = ideas::find(idea)?;
            let to = ideas::retire(&idea)?;
            writeln!(out, "Retired {} to {}", idea.file, to.display())?;
            Ok(())
        }
        IdeaCommand::Start {
            idea,
            into,
            new,
            piece,
            sketch,
            yes,
        } => {
            let idea = ideas::find(idea)?;
            ideas::check_closed(&idea)?;
            let into = match (into, new, location) {
                (Some(dir), _, _) => Some(project_root(&workspace::locate(&std::path::absolute(
                    cwd.join(dir),
                )?))?),
                (None, None, Location::Project(root)) => Some(root.clone()),
                (None, None, Location::Workspace(_)) => {
                    bail!("say where it goes: --into <project> or --new <folder>")
                }
                (None, Some(_), _) => None,
            };
            let becomes = match (piece, sketch) {
                (true, _) => Becomes::Piece,
                (_, true) => Becomes::Sketch,
                _ if std::io::stdin().is_terminal() => ask(
                    out,
                    "Make it a piece, or keep it in the sketches? (p or s, Enter to stop)",
                    |answer| match answer {
                        "p" | "piece" => Ok(Becomes::Piece),
                        "s" | "sketch" | "sketches" => Ok(Becomes::Sketch),
                        _ => Err("Type p or s.".to_string()),
                    },
                )?
                .context("left where it was")?,
                _ => bail!("say what it becomes: --piece or --sketch"),
            };
            let root = match into {
                Some(root) => root,
                None => {
                    let folder = new.as_deref().context("no folder")?;
                    let dir = cwd.join(folder);
                    let format = ideas::format_of(&idea.path).map(|f| f.name().to_string());
                    let title = Some(idea.title.clone());
                    let setup = setup(&title, &None, &None, &None, &format, &[])?;
                    new_project(out, &dir, folder, setup, *yes)?;
                    std::path::absolute(&dir)?
                }
            };
            let mut project = load(&root)?;
            let started = ideas::start(&mut project, &idea, becomes)?;
            writeln!(
                out,
                "Moved {} to {}",
                idea.file,
                root.join(&started.file).display()
            )?;
            if let Some(outcome @ WriteOutcome::SideFile { .. }) = &started.manifest {
                warn_line!("{}", edit::describe(outcome, "list of pieces"));
                std::process::exit(3);
            }
            Ok(())
        }
    }
}

/// Opens an idea, and dates it if it was changed.
fn open_idea(editor: &str, path: &Path) -> Result<()> {
    let before = std::fs::read(path).ok();
    let status = editor::open(editor, path)?;
    if std::fs::read(path).ok() != before {
        ideas::touch(path, history::today())?;
    }
    if !status.success() {
        bail!("the editor exited with {status}");
    }
    Ok(())
}

fn show_config(out: &mut impl Write, location: &Location, create: bool) -> Result<()> {
    let global = settings::get();
    let path = global.path.as_deref();
    if create {
        let path = path.context("there's no home folder to put a config in")?;
        if global.found {
            bail!("{} is already there", path.display());
        }
        settings::create(path)?;
        writeln!(out, "Created {}.", path.display())?;
        return Ok(());
    }
    match path {
        Some(path) if global.found => writeln!(out, "config: {}", path.display())?,
        Some(path) => writeln!(
            out,
            "config: {} (not there; `bart config --init` makes it)",
            path.display()
        )?,
        None => writeln!(out, "config: none")?,
    }
    writeln!(out)?;

    let project = match location {
        Location::Project(root) => Some(load(root)?),
        Location::Workspace(_) => None,
    };
    let mut rows = Vec::new();
    let mut row = |name: &str, value: String, from: &str| {
        rows.push(vec![name.to_string(), value, from.to_string()]);
    };
    let source = |set: bool| if set { "config" } else { "default" };

    let env = ["VISUAL", "EDITOR"]
        .into_iter()
        .find(|name| std::env::var(name).is_ok_and(|v| !v.trim().is_empty()));
    match editor::configured() {
        Ok(editor) if global.editor.is_some() => row("editor", editor, "config"),
        Ok(editor) => row("editor", editor, &format!("${}", env.unwrap_or("EDITOR"))),
        Err(_) => row("editor", "(none)".into(), ""),
    }
    row(
        "view",
        global.view.unwrap_or_default().name().into(),
        source(global.view.is_some()),
    );
    row(
        "projects_view",
        global.projects_view.unwrap_or_default().name().into(),
        source(global.projects_view.is_some()),
    );
    row(
        "format",
        global.format.clone().unwrap_or_else(|| "asciidoc".into()),
        source(global.format.is_some()),
    );
    row(
        "author",
        global.author.clone().unwrap_or_else(|| "(none)".into()),
        source(global.author.is_some()),
    );
    row(
        "ideas",
        global
            .ideas
            .as_ref()
            .map_or("(none)".into(), |p| p.display().to_string()),
        source(global.ideas.is_some()),
    );

    // Inside a project, what it says wins.
    let own = project.as_ref().filter(|p| p.manifest.own_statuses);
    let statuses = match &project {
        Some(project) => project.manifest.statuses.clone(),
        None => global.statuses.clone().unwrap_or_default(),
    };
    row(
        "statuses",
        statuses.iter().collect::<Vec<_>>().join(", "),
        if own.is_some() {
            "project"
        } else {
            source(global.statuses.is_some())
        },
    );
    let own = project.as_ref().is_some_and(|p| p.manifest.own_piece_word);
    let word = match &project {
        Some(project) => project.manifest.piece_word.clone(),
        None => global.piece_word.clone().unwrap_or_default(),
    };
    row(
        "piece_word",
        format!("{}, {}", word.one, word.many),
        if own {
            "project"
        } else {
            source(global.piece_word.is_some())
        },
    );
    let mine = project
        .as_ref()
        .map(|p| p.manifest.build.clone())
        .unwrap_or_default();
    let from = |project: bool, config: bool| if project { "project" } else { source(config) };
    let build = config::resolve(BuildConfig::default(), mine.clone(), global.build.clone());
    row(
        "build.format",
        build.format.name().into(),
        from(mine.format.is_some(), global.build.format.is_some()),
    );
    row(
        "build.output",
        build.output.display().to_string(),
        from(mine.output.is_some(), global.build.output.is_some()),
    );
    row(
        "build.todos",
        build.todos.to_string(),
        from(mine.todos.is_some(), global.build.todos.is_some()),
    );
    let printing = project.as_ref().and_then(|p| p.manifest.volksbuch.as_ref());
    row(
        "volksbuch.command",
        volksbuch::command().into(),
        source(global.volksbuch.command.is_some()),
    );
    row(
        "volksbuch.flip",
        volksbuch::name(volksbuch::flip(None, printing)),
        from(
            printing.is_some_and(|v| v.flip.is_some()),
            global.volksbuch.flip.is_some(),
        ),
    );
    let names = [
        (
            "notes_file",
            project
                .as_ref()
                .map(|p| p.manifest.names.notes_file.is_some()),
            global.notes_file.is_some(),
        ),
        (
            "sketches_dir",
            project
                .as_ref()
                .map(|p| p.manifest.names.sketches_dir.is_some()),
            global.sketches_dir.is_some(),
        ),
        (
            "reference_dir",
            project
                .as_ref()
                .map(|p| p.manifest.names.reference_dir.is_some()),
            global.reference_dir.is_some(),
        ),
        (
            "todo_marker",
            project
                .as_ref()
                .map(|p| p.manifest.names.todo_marker.is_some()),
            global.todo_marker.is_some(),
        ),
    ];
    let here = project
        .as_ref()
        .map(|p| p.manifest.clone())
        .unwrap_or_default();
    for (name, own, set) in names {
        let value = match name {
            "notes_file" => here.notes_file(),
            "sketches_dir" => here.sketches_dir(),
            "reference_dir" => here.reference_dir(),
            _ => here.todo_marker(),
        };
        rows.push(vec![
            name.to_string(),
            value.to_string(),
            from(own == Some(true), set).to_string(),
        ]);
    }
    rows.push(vec![
        "manifests".to_string(),
        manifest_names().join(", "),
        source(global.manifests.is_some()).to_string(),
    ]);
    print_table(out, &rows)
}

/// The command line over the project's `[build]` table over the global config.
fn resolve_config(
    project: &Project,
    format: Option<OutputFormat>,
    output: &Option<PathBuf>,
) -> ResolvedBuild {
    let cli = BuildConfig {
        format,
        output: output.clone(),
        todos: None,
    };
    let mut global = settings::get().build.clone();
    // A format set for all projects doesn't apply to one that can't be built that way.
    let outputs = project.format().outputs();
    global.format = global.format.filter(|f| outputs.contains(f));
    config::resolve(cli, project.manifest.build.clone(), global)
}

fn report_build(out: &mut impl Write, project: &Project, done: &build::BuildOutput) -> Result<()> {
    for warning in &done.warnings {
        warn_line!("warning: {warning}");
    }
    let shown = done.path.strip_prefix(&project.root).unwrap_or(&done.path);
    writeln!(
        out,
        "Wrote {} ({}).",
        shown.display(),
        project.manifest.piece_word.count(done.pieces.len())
    )?;
    Ok(())
}

/// Says what is still to do in the pieces `built`, which are the whole project if `whole`.
fn report_todos(
    out: &mut impl Write,
    project: &Project,
    built: &[String],
    whole: bool,
) -> Result<()> {
    let todos = match notes::open_in_build(project, built, whole) {
        Ok(todos) => todos,
        // The build itself went fine.
        Err(e) => {
            warn_line!("warning: can't list the to-dos: {e:#}");
            return Ok(());
        }
    };
    if todos.is_empty() {
        writeln!(out, "No open to-dos.")?;
        return Ok(());
    }
    writeln!(out, "\n{}:\n", plural(todos.len(), "open to-do"))?;
    print_todos(out, &todos)
}

/// Asks a question on the terminal until the answer parses. An empty answer (or the end of
/// input) skips it.
fn ask<T>(
    out: &mut impl Write,
    question: &str,
    parse: impl Fn(&str) -> Result<T, String>,
) -> Result<Option<T>> {
    loop {
        write!(out, "{question}: ")?;
        out.flush()?;
        let mut line = String::new();
        std::io::stdin().read_line(&mut line)?;
        let answer = line.trim();
        if answer.is_empty() {
            return Ok(None);
        }
        match parse(answer) {
            Ok(v) => return Ok(Some(v)),
            Err(message) => writeln!(out, "{message}")?,
        }
    }
}

/// What the flags of `init` and `new` say.
fn setup(
    title: &Option<String>,
    author: &Option<String>,
    kind: &Option<String>,
    target: &Option<String>,
    format: &Option<String>,
    exclude: &[String],
) -> Result<init::Setup> {
    // Checked now, so that a mistake is reported before any questions.
    let format = format
        .as_deref()
        .map(|name| crate::format::by_name(Some(name)).map(|f| f.name().to_string()))
        .transpose()
        .map_err(anyhow::Error::msg)?;
    Ok(init::Setup {
        format,
        kind: kind
            .as_deref()
            .map(init::parse_type)
            .transpose()
            .map_err(anyhow::Error::msg)?,
        target: target
            .as_deref()
            .map(init::parse_target)
            .transpose()
            .map_err(anyhow::Error::msg)?,
        front: init::Front {
            title: title.clone(),
            author: author.clone(),
        },
        exclude: exclude.to_vec(),
    })
}

/// Asks for whatever the flags didn't give, in a terminal.
fn ask_setup(out: &mut impl Write, setup: &mut init::Setup, yes: bool) -> Result<()> {
    if !yes && std::io::stdin().is_terminal() {
        let text = |s: &str| Ok(s.to_string());
        if setup.front.title.is_none() {
            setup.front.title = ask(out, "Title (Enter to use the folder name)", text)?;
        }
        if setup.front.author.is_none() {
            let question = match &settings::get().author {
                Some(author) => format!("Author (Enter for {author})"),
                None => "Author (Enter to skip)".to_string(),
            };
            setup.front.author = ask(out, &question, text)?;
        }
        if setup.kind.is_none() {
            writeln!(out, "Project type:")?;
            for (i, t) in init::TYPES.iter().enumerate() {
                writeln!(out, "  {}) {t}", i + 1)?;
            }
            setup.kind = ask(out, "Number or name (Enter for generic)", init::parse_type)?;
        }
        if setup.target.is_none() {
            setup.target = ask(
                out,
                "Word target for the whole project (Enter to skip)",
                init::parse_target,
            )?;
        }
    }
    setup.front.author = setup.front.author.take().or(settings::get().author.clone());
    Ok(())
}

fn new_project(
    out: &mut impl Write,
    dir: &Path,
    shown: &Path,
    mut setup: init::Setup,
    yes: bool,
) -> Result<()> {
    // Fail before asking anything if there can't be a project there.
    init::check_new(dir)?;
    ask_setup(out, &mut setup, yes)?;
    let done = init::create_project(dir, &setup)?;
    let defaults = Manifest::default();
    let manifest = manifest_path(dir);
    writeln!(
        out,
        "Created {} with {}, {}, {}/ and {}/.",
        shown.display(),
        manifest.file_name().unwrap_or_default().to_string_lossy(),
        done.notes_file,
        defaults.sketches_dir(),
        defaults.reference_dir()
    )?;
    let word = settings::get().piece_word.clone().unwrap_or_default();
    writeln!(
        out,
        "To add a first {}, run `bart add <name>` in that folder, or press a in the TUI.",
        word.one
    )?;
    Ok(())
}

fn initialize(out: &mut impl Write, dir: &Path, mut setup: init::Setup, yes: bool) -> Result<()> {
    // Fail before asking anything if the folder can't become a project.
    init::check(dir, &setup)?;
    ask_setup(out, &mut setup, yes)?;
    let done = init::init(dir, &setup)?;
    let word = settings::get().piece_word.clone().unwrap_or_default();
    write!(
        out,
        "Created {} with {}",
        manifest_path(dir)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy(),
        word.count(done.pieces.len())
    )?;
    if done.excluded > 0 {
        write!(out, " ({} excluded)", done.excluded)?;
    }
    writeln!(out, ".")?;
    for piece in &done.pieces {
        writeln!(out, "  {piece}")?;
    }
    if done.created_notes {
        writeln!(out, "Created {}.", done.notes_file)?;
    }
    let added = done
        .scaffolded
        .iter()
        .filter(|o| matches!(o, WriteOutcome::Written(_)))
        .count();
    if added > 0 {
        writeln!(
            out,
            "Added status, description and target entries to {}.",
            word.count(added)
        )?;
    }
    let mut side_files = false;
    for reason in &done.skipped {
        warn_line!("warning: {reason}");
    }
    for outcome in &done.scaffolded {
        if matches!(outcome, WriteOutcome::SideFile { .. }) {
            // Not an error, but the piece itself didn't change.
            warn_line!("{}", edit::describe(outcome, "metadata entries"));
            side_files = true;
        }
    }
    if side_files {
        std::process::exit(3);
    }
    Ok(())
}

#[derive(Serialize)]
struct CheckReport<'a> {
    projects: &'a [ProjectCheck],
    errors: usize,
    notes: usize,
    /// How many dead letters weren't checked.
    dead_letters_skipped: usize,
}

fn plural(n: usize, word: &str) -> String {
    format!("{n} {word}{}", if n == 1 { "" } else { "s" })
}

fn run_check(
    out: &mut impl Write,
    location: &Location,
    json: bool,
    no_input: bool,
    with_dead_letters: bool,
) -> Result<()> {
    let mut skipped = 0;
    let (targets, grouped): (Vec<(PathBuf, String)>, bool) = match location {
        Location::Project(root) => (vec![(root.clone(), ".".to_string())], false),
        Location::Workspace(root) => {
            let projects = workspace::discover(root)
                .into_iter()
                .filter(|dir| {
                    let skip = !with_dead_letters && workspace::is_dead_letter(root, dir);
                    skipped += usize::from(skip);
                    !skip
                })
                .map(|dir| {
                    let rel = dir
                        .strip_prefix(root)
                        .map(|p| p.to_string_lossy().into_owned())
                        .unwrap_or_else(|_| dir.display().to_string());
                    (dir, rel)
                })
                .collect();
            (projects, true)
        }
    };
    let interactive =
        !json && !no_input && std::io::stdin().is_terminal() && std::io::stdout().is_terminal();

    let mut checks = Vec::new();
    for (root, rel) in targets {
        let mut result = check::check_project(&root, rel);
        if interactive {
            check::resolve_missing_excluded(&root, &mut result, |finding| {
                let file = finding.piece.as_deref().unwrap_or_default();
                ask_yes(&format!(
                    "{file} is excluded and its file is missing. Remove it from the manifest?"
                ))
            })?;
        }
        checks.push(result);
    }
    let errors: usize = checks.iter().map(ProjectCheck::errors).sum();
    let notes: usize = checks.iter().map(ProjectCheck::notes).sum();

    if json {
        print_json(
            out,
            &CheckReport {
                projects: &checks,
                errors,
                notes,
                dead_letters_skipped: skipped,
            },
        )?;
    } else {
        if grouped && checks.is_empty() && skipped == 0 {
            writeln!(out, "No projects found.")?;
        }
        for c in checks.iter().filter(|c| !c.findings.is_empty()) {
            if grouped {
                writeln!(out, "{}", c.path)?;
            }
            for f in &c.findings {
                let label = match (f.severity, f.removed) {
                    (_, true) => "fixed",
                    (Severity::Error, _) => "error",
                    (Severity::Note, _) => "note",
                };
                let place = f
                    .piece
                    .as_deref()
                    .map(|p| format!("{p}: "))
                    .unwrap_or_default();
                let tail = if f.removed {
                    " (removed from the manifest)"
                } else {
                    ""
                };
                writeln!(out, "  {label:<5}  {place}{}{tail}", f.message)?;
            }
        }
        if errors + notes == 0 && !checks.is_empty() {
            writeln!(out, "No problems found.")?;
        } else if errors + notes > 0 {
            writeln!(out)?;
            writeln!(
                out,
                "{}, {}.",
                plural(errors, "error"),
                plural(notes, "note")
            )?;
        }
        if skipped > 0 {
            let count = report::dead_letter_count(skipped);
            writeln!(out, "Skipped {count} (--with-dead-letters checks them).")?;
        }
    }
    if errors > 0 {
        out.flush()?;
        std::process::exit(1);
    }
    Ok(())
}

/// Asks a yes/no question on the terminal. Anything but yes is no.
fn ask_yes(question: &str) -> bool {
    print!("{} [y/N] ", report::clean(question));
    let _ = std::io::stdout().flush();
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).is_ok()
        && matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes")
}

fn project_root(location: &Location) -> Result<PathBuf> {
    match location {
        Location::Project(root) => Ok(root.clone()),
        Location::Workspace(dir) => bail!(
            "{} is not inside a project (no {} here or above)",
            dir.display(),
            manifest_names().join(" or ")
        ),
    }
}

fn load(root: &Path) -> Result<Project> {
    Project::load(root).with_context(|| format!("cannot load the project at {}", root.display()))
}

fn print_json(out: &mut impl Write, value: &impl Serialize) -> Result<()> {
    serde_json::to_writer_pretty(&mut *out, value)?;
    writeln!(out)?;
    Ok(())
}

/// A report on one project, with the full path that the files in it are relative to.
#[derive(Serialize)]
struct Rooted<'a, T> {
    root: String,
    #[serde(flatten)]
    report: &'a T,
}

fn print_report(out: &mut impl Write, project: &Project, report: &impl Serialize) -> Result<()> {
    let root = project.root.display().to_string();
    print_json(out, &Rooted { root, report })
}

/// Prints rows as left-aligned columns separated by two spaces.
fn print_table(out: &mut impl Write, rows: &[Vec<String>]) -> Result<()> {
    let cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let widths: Vec<usize> = (0..cols)
        .map(|c| {
            rows.iter()
                .filter_map(|r| r.get(c))
                .map(|s| s.chars().count())
                .max()
                .unwrap_or(0)
        })
        .collect();
    for row in rows {
        let mut line = String::new();
        for (c, cell) in row.iter().enumerate() {
            if c + 1 == row.len() {
                line.push_str(cell);
            } else {
                line.push_str(cell);
                line.push_str(&" ".repeat(widths[c] - cell.chars().count() + 2));
            }
        }
        writeln!(out, "{}", line.trim_end())?;
    }
    Ok(())
}

fn rollup_cells(r: &Rollup, word: &Word, target: Option<u64>) -> Vec<String> {
    vec![
        report::piece_count(r, word),
        report::status_breakdown(r),
        report::count_against(r.words, target),
    ]
}

fn workspace_status(
    out: &mut impl Write,
    root: &Path,
    json: bool,
    with_dead_letters: bool,
) -> Result<()> {
    let ws = report::workspace_report(root);
    if json {
        return print_json(out, &ws);
    }
    if ws.projects.is_empty() {
        writeln!(out, "No projects found under {}.", root.display())?;
        writeln!(
            out,
            "A project is a folder with a {} file.",
            manifest_names().join(" or ")
        )?;
        return Ok(());
    }
    writeln!(out, "{}: {}", root.display(), ws.summary().join(", "))?;
    let dead = ws.dead_letters();
    if dead > 0 && !with_dead_letters {
        let count = report::dead_letter_count(dead);
        writeln!(out, "{count} not shown (--with-dead-letters shows them)")?;
    }
    writeln!(out)?;
    let mut rows = Vec::new();
    for row in report::tree_rows(&ws.projects, with_dead_letters) {
        match row {
            TreeRow::Folder { name, depth } => {
                rows.push(vec![format!("{}{name}/", "  ".repeat(depth))]);
            }
            TreeRow::Project { index, name, depth } => {
                let p = &ws.projects[index];
                let mut cells = vec![format!("{}{name}", "  ".repeat(depth)), p.title.clone()];
                match &p.error {
                    Some(e) => cells.push(format!("error: {e}")),
                    None => {
                        let dead = if p.dead_letter { " (dead letter)" } else { "" };
                        cells.push(format!("{}{dead}", p.shown_status()));
                        cells.push(p.kind.clone().unwrap_or_else(|| "-".into()));
                        cells.extend(rollup_cells(&p.rollup, &p.piece_word, p.target));
                        if let Some(n) = p.words_this_week.filter(|n| *n != 0) {
                            cells.push(format!("{} this week", report::signed(n)));
                        }
                    }
                }
                rows.push(cells);
            }
        }
    }
    print_table(out, &rows)
}

fn project_status(out: &mut impl Write, project: &Project, json: bool) -> Result<()> {
    let summary = ProjectSummary::of(project, ".".into());
    if json {
        return print_json(out, &summary);
    }
    let r = &summary.rollup;
    let dead = if summary.dead_letter {
        "  dead letter"
    } else {
        ""
    };
    writeln!(out, "{} [{}]{dead}", project.title, summary.shown_status())?;
    if let Some(description) = &project.description {
        writeln!(out, "{description}")?;
    }
    if let Some(note) = &summary.note {
        writeln!(out, "note:    {note}")?;
    }
    if let Some(kind) = &project.kind {
        writeln!(out, "type:    {kind}")?;
    }
    let word = &project.manifest.piece_word;
    // The labels line up, unless the word is a long one.
    let label = format!("{}:", word.many);
    writeln!(out, "{label:<8} {}", report::piece_count(r, word))?;
    writeln!(out, "status:  {}", report::status_breakdown(r))?;
    writeln!(
        out,
        "words:   {}",
        report::count_against(r.words, project.target)
    )?;
    let words_by = r
        .words_by_status
        .iter()
        .map(|(s, w)| format!("{s} {}", report::thousands(w)))
        .collect::<Vec<_>>()
        .join(" · ");
    writeln!(out, "         {words_by}")?;
    if let Some(n) = summary.words_this_week {
        writeln!(out, "week:    {}", report::signed(n))?;
    }
    print_problems(out, project)
}

fn print_problems(out: &mut impl Write, project: &Project) -> Result<()> {
    let with_problems: Vec<_> = project
        .pieces
        .iter()
        .filter(|p| !p.problems.is_empty())
        .collect();
    if with_problems.is_empty() {
        return Ok(());
    }
    writeln!(out)?;
    writeln!(out, "Problems:")?;
    for p in with_problems {
        for problem in &p.problems {
            writeln!(out, "  {}: {problem}", p.file)?;
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct ListReport<'a> {
    #[serde(flatten)]
    project: &'a Project,
    piece_word: &'a Word,
    rollup: Rollup,
}

fn list(out: &mut impl Write, project: &Project, all: bool, json: bool) -> Result<()> {
    if json {
        return print_report(
            out,
            project,
            &ListReport {
                project,
                piece_word: &project.manifest.piece_word,
                rollup: project.rollup(),
            },
        );
    }
    // The notes column only appears once there is something to put in it.
    let shown = if all {
        0..project.pieces.len()
    } else {
        project.range(Part::Body)
    };
    let noted = project.pieces[shown.clone()]
        .iter()
        .any(|p| p.next_note.is_some());
    let mut rows = vec![vec![
        "#".to_string(),
        "file".into(),
        "title".into(),
        "status".into(),
        "words".into(),
        "description".into(),
    ]];
    if noted {
        rows[0].push("next".into());
    }
    for i in shown {
        let p = &project.pieces[i];
        let status = match &p.unknown_status {
            Some(raw) => format!("{raw}?"),
            None => p.status.clone(),
        };
        let words = match p.words {
            Some(w) => report::count_against(w, p.target),
            None => "!".into(),
        };
        rows.push(vec![
            project.number(i),
            p.file.clone(),
            p.title.clone(),
            status,
            words,
            p.description.clone().unwrap_or_default(),
        ]);
        if noted && let Some(row) = rows.last_mut() {
            row.push(p.next_note.clone().unwrap_or_default());
        }
        for file in &p.includes {
            rows.push(vec![String::new(), format!("  + {file}")]);
        }
    }
    print_table(out, &rows)?;
    let r = project.rollup();
    writeln!(out)?;
    writeln!(
        out,
        "{} · {} · {}",
        report::piece_count(&r, &project.manifest.piece_word),
        report::status_breakdown(&r),
        report::count_against(r.words, project.target)
    )?;
    print_problems(out, project)
}

fn word_diff(
    out: &mut impl Write,
    project: &Project,
    selected: &[usize],
    json: bool,
) -> Result<()> {
    let report = diff::diff(project, selected)?;
    for warning in &report.warnings {
        warn_line!("warning: {warning}");
    }
    if json {
        return print_report(out, project, &report);
    }
    if report.pieces.is_empty() {
        writeln!(out, "No word count changes since the last commit.")?;
        return Ok(());
    }
    let mut rows = vec![vec![
        "file".to_string(),
        "HEAD".into(),
        "now".into(),
        "change".into(),
    ]];
    for p in &report.pieces {
        // "-" for no piece on that side, "!" for one that couldn't be counted.
        let side = |words: Option<usize>, absent: bool| match words {
            Some(w) => report::thousands(w),
            None if absent => "-".into(),
            None => "!".into(),
        };
        let note = match p.state {
            State::Kept => "",
            State::New => "(new)",
            State::Removed => "(removed)",
            State::Excluded => "(excluded)",
            State::NewlyExcluded => "(newly excluded)",
            State::NewlyIncluded => "(newly included)",
            State::Matter => "(front or back matter)",
        };
        rows.push(vec![
            p.file.clone(),
            side(p.head, p.state == State::New),
            side(p.now, p.state == State::Removed),
            p.change.map_or_else(|| "!".into(), report::signed),
            note.into(),
        ]);
    }
    print_table(out, &rows)?;
    let unit = if report.change.unsigned_abs() == 1 {
        "word"
    } else {
        "words"
    };
    let caveat = if report.complete {
        ""
    } else {
        " (not counting those marked !)"
    };
    writeln!(out)?;
    writeln!(
        out,
        "total: {} {unit}{caveat}",
        report::signed(report.change)
    )?;
    Ok(())
}

/// `number 2 of 5`, or `number 1 of 2 in the front matter`.
fn position(project: &Project, file: &str) -> String {
    let Some(index) = project.pieces.iter().position(|p| p.file == file) else {
        return "not listed".to_string();
    };
    let part = project.pieces[index].part;
    let place = match part {
        Part::Front => " in the front matter",
        Part::Body => "",
        Part::Back => " in the back matter",
    };
    let count = project.range(part).len();
    format!("number {} of {count}{place}", project.place(index) + 1)
}

/// The piece `--before` or `--after` names.
fn neighbor(
    project: &Project,
    cwd: &Path,
    before: &Option<String>,
    after: &Option<String>,
) -> Result<Option<String>> {
    before
        .as_deref()
        .or(after.as_deref())
        .map(|query| {
            project
                .find_piece(query, cwd)
                .map(|i| project.pieces[i].file.clone())
                .map_err(anyhow::Error::msg)
        })
        .transpose()
}

/// Where `--to`, `--before` and `--after` point, if any of them was given. `count` is the
/// highest number `--to` takes.
fn place(
    to: Option<usize>,
    other: &Option<String>,
    before: bool,
    count: usize,
) -> Result<Option<Place<'_>>> {
    Ok(match (to, other) {
        (Some(n), _) if (1..=count).contains(&n) => Some(Place::At(n - 1)),
        (Some(n), _) => bail!("there is no place {n}: use 1 to {count}"),
        (None, Some(name)) if before => Some(Place::Before(name)),
        (None, Some(name)) => Some(Place::After(name)),
        (None, None) => None,
    })
}

fn reorder(
    out: &mut impl Write,
    project: &mut Project,
    cwd: &Path,
    piece: &str,
    to: Option<usize>,
    before: &Option<String>,
    after: &Option<String>,
) -> Result<()> {
    let index = project.find_piece(piece, cwd).map_err(anyhow::Error::msg)?;
    let file = project.pieces[index].file.clone();
    let other = neighbor(project, cwd, before, after)?;
    let count = project.range(project.pieces[index].part).len();
    let Some(place) = place(to, &other, before.is_some(), count)? else {
        bail!("say where: --to, --before or --after");
    };
    let outcome = edit::reorder(project, index, place)?;
    match outcome {
        WriteOutcome::SideFile { .. } => {
            warn_line!("{}", edit::describe(&outcome, "order"));
            std::process::exit(3);
        }
        WriteOutcome::Unchanged(_) => writeln!(out, "{file} is already there")?,
        WriteOutcome::Written(_) => writeln!(out, "{file} is now {}", position(project, &file))?,
    }
    Ok(())
}

fn remove(
    out: &mut impl Write,
    project: &mut Project,
    cwd: &Path,
    piece: &str,
    sketch: bool,
    keep: bool,
) -> Result<()> {
    let index = project.find_piece(piece, cwd).map_err(anyhow::Error::msg)?;
    let file = project.pieces[index].file.clone();
    let present = project.pieces[index].path.is_file();
    let sketches = project.manifest.sketches_dir().to_string();
    let sketched = file.starts_with(&format!("{sketches}/"));
    let sketch = sketch
        || (!keep
            && present
            && !sketched
            && std::io::stdin().is_terminal()
            && std::io::stdout().is_terminal()
            && ask_yes(&format!("Also move {file} into {sketches}/?")));

    if sketch {
        let done = rename::shelve(project, index)?;
        for warning in &done.warnings {
            warn_line!("warning: {warning}");
        }
        writeln!(
            out,
            "Removed {} from the project and moved it to {}",
            done.old, done.new
        )?;
        if !done.updated.is_empty() {
            writeln!(out, "Updated references in {}", done.updated.join(", "))?;
        }
        warn_included(project, &done.new);
        return Ok(());
    }

    let outcome = edit::remove_piece(project, index)?;
    if matches!(outcome, WriteOutcome::SideFile { .. }) {
        warn_line!(
            "{}",
            edit::describe(
                &outcome,
                &format!("list of {}", project.manifest.piece_word.many)
            )
        );
        std::process::exit(3);
    }
    let kept = if present {
        "; the file is still there"
    } else {
        ""
    };
    writeln!(out, "Removed {file} from the project{kept}")?;
    // `check` reports source files at the top of a project that aren't pieces.
    if present && !file.contains('/') {
        writeln!(
            out,
            "`bart check` will report it until it's moved out of the project folder."
        )?;
    }
    warn_included(project, &file);
    Ok(())
}

/// A removed file that a piece still includes is still counted and built as part of it.
fn warn_included(project: &Project, file: &str) {
    let by = rename::included_by(project, file);
    if !by.is_empty() {
        warn_line!(
            "warning: still included by {}, so its words are still counted and built there",
            by.join(", ")
        );
    }
}

/// `bart edit`: a piece gets the loop around it, and any other file just opens.
fn edit_file(
    out: &mut impl Write,
    location: &Location,
    cwd: &Path,
    file: &str,
    no_prompt: bool,
) -> Result<()> {
    let editor = editor::configured()?;
    let path = cwd.join(file);
    if ideas::contains(&path) {
        return open_idea(&editor, &path);
    }
    // A project that can't be loaded must not stop its files being opened and fixed.
    if let Location::Project(root) = location
        && let Ok(project) = Project::load(root)
    {
        match project.find_piece(file, cwd) {
            Ok(index) => return edit_piece(out, project, index, &editor, no_prompt),
            Err(message) => {
                let namesakes = project
                    .pieces
                    .iter()
                    .filter(|p| Path::new(&p.file).file_name().is_some_and(|n| n == file))
                    .count();
                if namesakes > 1 && !path.exists() {
                    bail!(message);
                }
            }
        }
    }
    let status = editor::open(&editor, &path)?;
    if !status.success() {
        bail!("the editor exited with {status}");
    }
    Ok(())
}

fn warn(warning: Option<String>) {
    if let Some(warning) = warning {
        warn_line!("warning: {warning}");
    }
}

fn edit_piece(
    out: &mut impl Write,
    project: Project,
    index: usize,
    editor: &str,
    no_prompt: bool,
) -> Result<()> {
    let (session, warning) = Session::begin(&project, index);
    warn(warning);
    out.flush()?;
    let status = editor::open(editor, &session.path())?;

    let finished = session.finish()?;
    warn(finished.warning);
    let mut project = finished.project;
    let file = session.file();
    let Some(index) = finished.index else {
        writeln!(
            out,
            "{file} is no longer {}.",
            project.manifest.piece_word.a()
        )?;
        return Ok(());
    };
    let piece = &project.pieces[index];
    match finished.change.zip(piece.words) {
        Some((change, now)) => writeln!(
            out,
            "{file}: {} words ({})",
            report::signed(change),
            report::count_against(now, piece.target)
        )?,
        _ => {
            for problem in &piece.problems {
                warn_line!("{file}: {problem}");
            }
        }
    }
    // An editor made to fail (`:cq` in vim) is a way of saying "stop here".
    if !status.success() {
        bail!("the editor exited with {status}");
    }
    let asking = !no_prompt
        && std::io::stdin().is_terminal()
        && std::io::stdout().is_terminal()
        && project.pieces[index].path.is_file();
    if !asking {
        return Ok(());
    }

    let statuses = project.manifest.statuses.clone();
    let current = project.pieces[index].status.clone();
    let new_status = ask(
        out,
        &format!(
            "Status is {current}. Enter to keep it, or {}",
            statuses.choices()
        ),
        |answer| {
            statuses
                .parse(answer)
                .map(str::to_string)
                .ok_or_else(|| format!("`{answer}` is not a status"))
        },
    )?;
    let note = ask(out, "Note for next time (Enter to skip)", |answer| {
        Ok(answer.to_string())
    })?;

    let mut side_files = false;
    let written = session::wrap_up(&mut project, index, new_status.as_deref(), note.as_deref())?;
    for (outcome, what) in written {
        if matches!(outcome, WriteOutcome::SideFile { .. }) {
            warn_line!("{}", edit::describe(&outcome, what));
            side_files = true;
        }
    }
    out.flush()?;
    if edit::can_redeliver(&project)
        && ask_yes(&format!(
            "{} is a dead letter. Redeliver it, or would you prefer not to?",
            project.title
        ))
    {
        set_dead_letter(out, &mut project, false)?;
    }
    if side_files {
        out.flush()?;
        std::process::exit(3);
    }
    Ok(())
}

/// `bart dead-letter` and `bart redeliver`.
fn set_dead_letter(out: &mut impl Write, project: &mut Project, dead: bool) -> Result<()> {
    let in_folder = workspace::in_dead_letters(&project.root);
    if !dead && in_folder {
        bail!(edit::IN_DEAD_LETTERS);
    }
    let was = project.manifest.dead_letter;
    let outcome = edit::set_dead_letter(project, dead)?;
    if matches!(outcome, WriteOutcome::SideFile { .. }) {
        warn_line!("{}", edit::describe(&outcome, "dead letter"));
        std::process::exit(3);
    }
    let title = &project.title;
    match (dead, was == dead) {
        (true, true) => writeln!(out, "{title} is already a dead letter.")?,
        (true, false) => writeln!(
            out,
            "{title} is now a dead letter. `bart redeliver` brings it back."
        )?,
        (false, true) => writeln!(out, "{title} isn't a dead letter.")?,
        (false, false) => writeln!(out, "Redelivered {title}.")?,
    }
    Ok(())
}

fn show_progress(
    out: &mut impl Write,
    project: &Project,
    since: Option<Date>,
    json: bool,
) -> Result<()> {
    // Recording is how work done in another editor gets into the log.
    if let Err(e) = history::record(project) {
        warn_line!("warning: progress not recorded: {e}");
    }
    let history = History::load(&project.root);
    let progress = progress::progress(project, &history, history::today(), since);
    if json {
        return print_report(out, project, &progress);
    }
    writeln!(out, "{}", progress.title)?;
    writeln!(
        out,
        "words:     {}",
        report::count_against(progress.words, progress.target)
    )?;
    writeln!(out, "today:     {}", report::signed(progress.today.change))?;
    writeln!(out, "this week: {}", report::signed(progress.week.change))?;
    if let Some(period) = &progress.custom {
        writeln!(
            out,
            "since {}: {}",
            period.since,
            report::signed(period.change)
        )?;
    }
    if let Some(pace) = &progress.pace {
        let left = report::thousands(pace.words_left);
        match pace.words_per_day {
            Some(per_day) => writeln!(
                out,
                "pace:      {} words a day, to write {left} more by {} ({})",
                report::thousands(per_day),
                pace.deadline,
                plural(pace.days_left as usize, "day")
            )?,
            None if pace.words_left == 0 => writeln!(out, "pace:      target reached")?,
            None => writeln!(
                out,
                "pace:      {} has passed, {left} words short",
                pace.deadline
            )?,
        }
    }
    // A period that starts before the records do can only count from the first one.
    let start = since.unwrap_or(progress.week.since);
    if let Some(first) = progress.records_from.filter(|first| *first > start) {
        writeln!(out, "(records start on {first})")?;
    }
    if !progress.pieces.is_empty() {
        writeln!(out)?;
        let rows: Vec<_> = progress
            .pieces
            .iter()
            .map(|p| vec![p.file.clone(), report::signed(p.change)])
            .collect();
        print_table(out, &rows)?;
    }
    Ok(())
}

/// The manifest entry of the piece a `--piece` option names.
fn piece_entry(project: &Project, cwd: &Path, query: &Option<String>) -> Result<Option<String>> {
    query
        .as_deref()
        .map(|q| {
            project
                .find_piece(q, cwd)
                .map(|i| project.pieces[i].file.clone())
                .map_err(anyhow::Error::msg)
        })
        .transpose()
}

fn report_notes_write(out: &mut impl Write, outcome: &WriteOutcome, done: &str) -> Result<()> {
    if matches!(outcome, WriteOutcome::SideFile { .. }) {
        warn_line!("{}", edit::describe(outcome, "notes"));
        std::process::exit(3);
    }
    let (WriteOutcome::Written(path)
    | WriteOutcome::Unchanged(path)
    | WriteOutcome::SideFile { original: path, .. }) = outcome;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    writeln!(out, "{done} {name}")?;
    Ok(())
}

/// Prints the to-dos, and the notes with them if `with_notes` and no piece is asked for.
fn show_notes(
    out: &mut impl Write,
    project: &Project,
    piece: Option<&str>,
    all: bool,
    json: bool,
    with_notes: bool,
) -> Result<()> {
    let mut report = notes::report(project)?;
    report
        .todos
        .retain(|t| (all || !t.done) && piece.is_none_or(|p| t.piece.as_deref() == Some(p)));
    let with_notes = with_notes && piece.is_none();
    if !with_notes {
        report.notes.clear();
    }
    if json {
        return print_report(out, project, &report);
    }
    if with_notes && !report.notes.is_empty() {
        writeln!(out, "Notes:\n\n{}\n", report.notes)?;
        writeln!(out, "To-dos:\n")?;
    }
    if report.todos.is_empty() {
        writeln!(out, "No {}to-dos.", if all { "" } else { "open " })?;
        return Ok(());
    }
    print_todos(out, &report.todos)
}

fn print_todos(out: &mut impl Write, todos: &[notes::Item]) -> Result<()> {
    for item in todos {
        match item.number {
            Some(n) => {
                let mark = if item.done { "x" } else { " " };
                let about = item
                    .piece
                    .as_deref()
                    .map(|p| format!("{p}: "))
                    .unwrap_or_default();
                writeln!(out, "{n:>3}. [{mark}] {about}{}", item.text)?;
            }
            None => writeln!(out, "  -  [ ] {}:{}: {}", item.file, item.line, item.text)?,
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct NoteReport<'a> {
    file: &'a str,
    /// Oldest first.
    notes: &'a [Note],
}

fn note(
    out: &mut impl Write,
    project: &mut Project,
    cwd: &Path,
    piece: &str,
    text: &[String],
    json: bool,
) -> Result<()> {
    let index = project.find_piece(piece, cwd).map_err(anyhow::Error::msg)?;
    if !text.is_empty() {
        let outcome = edit::add_note(project, index, &text.join(" "))?;
        if matches!(outcome, WriteOutcome::SideFile { .. }) {
            warn_line!("{}", edit::describe(&outcome, "note"));
            std::process::exit(3);
        }
        writeln!(
            out,
            "Added a note about {} to {}",
            project.pieces[index].file,
            project.manifest.notes_file()
        )?;
        return Ok(());
    }
    let piece = &project.pieces[index];
    // A file that can't be read has no notes to show, which isn't the same as having none.
    if piece.words.is_none()
        && let Err(e) = std::fs::read_to_string(&piece.path)
    {
        bail!("cannot read {}: {e}", piece.file);
    }
    if json {
        return print_report(
            out,
            project,
            &NoteReport {
                file: &piece.file,
                notes: &piece.notes,
            },
        );
    }
    print_notes(out, &piece.file, &piece.notes)
}

fn clear_note(out: &mut impl Write, project: &mut Project, cwd: &Path, piece: &str) -> Result<()> {
    let index = project.find_piece(piece, cwd).map_err(anyhow::Error::msg)?;
    let file = project.pieces[index].file.clone();
    match edit::clear_note(project, index)? {
        Cleared::Written(outcome) => {
            report_notes_write(out, &outcome, &format!("Cleared the note about {file} in"))
        }
        Cleared::Nothing => Ok(writeln!(out, "{file} has no current note.")?),
        Cleared::Changed => bail!("the note about {file} has just changed, so it was kept"),
    }
}

fn clear_project_note(out: &mut impl Write, project: &mut Project) -> Result<()> {
    let seen = Note::current(&project.notes).cloned();
    match edit::clear_project_note(project, seen.as_ref())? {
        Cleared::Written(outcome) => {
            report_notes_write(out, &outcome, "Cleared the note about the project in")
        }
        Cleared::Nothing => Ok(writeln!(out, "The project has no current note.")?),
        Cleared::Changed => bail!("the project's note has just changed, so it was kept"),
    }
}

fn print_notes(out: &mut impl Write, file: &str, notes: &[Note]) -> Result<()> {
    if notes.is_empty() {
        writeln!(out, "No notes in {file}.")?;
    }
    for note in notes {
        writeln!(out, "- {note}")?;
    }
    Ok(())
}

/// Adds a note about the project as a whole, or shows them all if `text` is empty.
fn project_note(out: &mut impl Write, project: &mut Project, text: &str, json: bool) -> Result<()> {
    let file = project.manifest.notes_file().to_string();
    if text.is_empty() {
        let notes = &project.notes;
        return if json {
            print_report(out, project, &NoteReport { file: &file, notes })
        } else {
            print_notes(out, &file, notes)
        };
    }
    if json {
        bail!("--json is for showing the notes, not adding one");
    }
    let outcome = edit::add_project_note(project, text)?;
    report_notes_write(out, &outcome, "Added a note about the project to")
}

fn exclude(
    out: &mut impl Write,
    project: &mut Project,
    cwd: &Path,
    piece: &str,
    excluded: bool,
) -> Result<()> {
    let index = project.find_piece(piece, cwd).map_err(anyhow::Error::msg)?;
    let file = project.pieces[index].file.clone();
    let outcome = edit::set_excluded(project, index, excluded)?;
    let verb = if excluded { "excluded" } else { "included" };
    match outcome {
        WriteOutcome::Unchanged(_) => writeln!(out, "{file} is already {verb}")?,
        _ => {
            let r = project.rollup();
            writeln!(
                out,
                "{file} is now {verb}. {} · {}",
                report::piece_count(&r, &project.manifest.piece_word),
                report::count_against(r.words, project.target)
            )?;
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
/// The metadata that `bart set` was given values for.
fn changes<'a>(
    status: &'a Option<String>,
    description: &'a Option<String>,
    target: &'a Option<String>,
) -> Vec<(MetaKey, &'a str)> {
    [
        (MetaKey::Status, status.as_deref()),
        (MetaKey::Description, description.as_deref()),
        (MetaKey::Target, target.as_deref()),
    ]
    .into_iter()
    .filter_map(|(k, v)| v.map(|v| (k, v)))
    .collect()
}

/// Changes the text on stdin and prints it, every other byte as it was.
fn set_in_stdin(project: &Project, changes: &[(MetaKey, &str)], scaffold: bool) -> Result<()> {
    let change = edit::meta_change(project, scaffold, changes).map_err(anyhow::Error::msg)?;
    let source = std::io::read_to_string(std::io::stdin()).context("cannot read stdin")?;
    let changed = change(&source).map_err(anyhow::Error::msg)?;
    let mut out = std::io::stdout().lock();
    out.write_all(changed.as_bytes())?;
    out.flush()?;
    Ok(())
}

fn set(
    out: &mut impl Write,
    project: &mut Project,
    index: usize,
    changes: &[(MetaKey, &str)],
    scaffold: bool,
) -> Result<()> {
    let outcome = edit::set_meta_scaffolded(project, index, scaffold, changes)?;
    report_set(out, &outcome, changes)
}

/// Says what became of setting `changes`, which are empty when only scaffolding.
fn report_set(
    out: &mut impl Write,
    outcome: &WriteOutcome,
    changes: &[(MetaKey, &str)],
) -> Result<()> {
    let what = changes
        .iter()
        .map(|(k, _)| k.name())
        .collect::<Vec<_>>()
        .join(", ");
    if matches!(outcome, WriteOutcome::SideFile { .. }) {
        // Not an error, but scripts should know the file itself didn't change.
        warn_line!("{}", edit::describe(outcome, &what));
        std::process::exit(3);
    }
    let message = match outcome {
        WriteOutcome::Written(p) if what.is_empty() => {
            format!("Added the missing metadata entries to {}", p.display())
        }
        WriteOutcome::Unchanged(p) if what.is_empty() => {
            format!("{} already has every metadata entry", p.display())
        }
        _ => edit::describe(outcome, &what),
    };
    writeln!(out, "{message}")?;
    Ok(())
}
