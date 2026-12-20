//! Command-line interface.

use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use clap::{Parser, Subcommand};
use serde::Serialize;

use crate::edit;
use crate::format::MetaKey;
use crate::init;
use crate::manifest::MANIFEST_NAME;
use crate::project::{Project, Rollup};
use crate::report::{self, ProjectSummary, TreeRow};
use crate::workspace::{self, Location};
use crate::write::WriteOutcome;

#[derive(Debug, Parser)]
#[command(name = "bart", version, about = "Keep track of long-form writing projects kept in plain text.")]
#[command(after_help = "Run with no command to open the TUI.")]
pub struct Cli {
    /// Run as if bart were started in DIR
    #[arg(short = 'C', long = "dir", global = true, value_name = "DIR")]
    pub dir: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Debug, Subcommand)]
pub enum Command {
    /// Make the current folder a project, listing its AsciiDoc files
    Init,
    /// Show the workspace overview, or a summary of the current project
    Status {
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// List the pieces in the current project
    List {
        /// Print machine-readable JSON
        #[arg(long)]
        json: bool,
    },
    /// Set a piece's status, description or target
    Set {
        /// The piece: its manifest entry, a path to it, or its file name
        piece: String,
        /// drafting, revision or done
        #[arg(short, long)]
        status: Option<String>,
        /// One-line description
        #[arg(short, long)]
        description: Option<String>,
        /// Word target
        #[arg(short, long)]
        target: Option<String>,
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
        Ok(std::path::absolute(&dir)?)
    }
}

pub fn run(cli: &Cli, command: &Command) -> Result<()> {
    let start = cli.start_dir()?;
    let location = workspace::locate(&start);
    let mut out = std::io::stdout().lock();
    match command {
        Command::Init => initialize(&mut out, &start),
        Command::Status { json } => match &location {
            Location::Workspace(root) => workspace_status(&mut out, root, *json),
            Location::Project(root) => project_status(&mut out, &load(root)?, *json),
        },
        Command::List { json } => list(&mut out, &load(&project_root(&location)?)?, *json),
        Command::Set {
            piece,
            status,
            description,
            target,
        } => {
            let mut project = load(&project_root(&location)?)?;
            set(&mut out, &mut project, &start, piece, status, description, target)
        }
    }
}

fn initialize(out: &mut impl Write, dir: &Path) -> Result<()> {
    let done = init::init(dir)?;
    let n = done.pieces.len();
    writeln!(
        out,
        "Created {MANIFEST_NAME} with {n} piece{}.",
        if n == 1 { "" } else { "s" }
    )?;
    for piece in &done.pieces {
        writeln!(out, "  {piece}")?;
    }
    if done.created_notes {
        writeln!(out, "Created {}.", init::NOTES_NAME)?;
    }
    Ok(())
}

fn project_root(location: &Location) -> Result<PathBuf> {
    match location {
        Location::Project(root) => Ok(root.clone()),
        Location::Workspace(dir) => bail!(
            "{} is not inside a project (no _project.toml here or above)",
            dir.display()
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

/// Prints rows as left-aligned columns separated by two spaces.
fn print_table(out: &mut impl Write, rows: &[Vec<String>]) -> Result<()> {
    let cols = rows.iter().map(|r| r.len()).max().unwrap_or(0);
    let widths: Vec<usize> = (0..cols)
        .map(|c| rows.iter().filter_map(|r| r.get(c)).map(|s| s.chars().count()).max().unwrap_or(0))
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

fn rollup_cells(r: &Rollup, target: Option<u64>) -> Vec<String> {
    vec![
        report::piece_count(r),
        report::status_breakdown(r),
        report::count_against(r.words, target),
    ]
}

fn workspace_status(out: &mut impl Write, root: &Path, json: bool) -> Result<()> {
    let ws = report::workspace_report(root);
    if json {
        return print_json(out, &ws);
    }
    if ws.projects.is_empty() {
        writeln!(out, "No projects found under {}.", root.display())?;
        writeln!(out, "A project is a folder with a _project.toml manifest.")?;
        return Ok(());
    }
    writeln!(
        out,
        "{}: {} project{}, {} words",
        root.display(),
        ws.projects.len(),
        if ws.projects.len() == 1 { "" } else { "s" },
        report::thousands(ws.words)
    )?;
    writeln!(out)?;
    let mut rows = Vec::new();
    for row in report::tree_rows(&ws.projects) {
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
                        cells.push(p.kind.clone().unwrap_or_else(|| "-".into()));
                        cells.extend(rollup_cells(&p.rollup, p.target));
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
    writeln!(out, "{}", project.title)?;
    if let Some(kind) = &project.kind {
        writeln!(out, "type:    {kind}")?;
    }
    writeln!(out, "pieces:  {}", report::piece_count(r))?;
    writeln!(out, "status:  {}", report::status_breakdown(r))?;
    writeln!(out, "words:   {}", report::count_against(r.words, project.target))?;
    let words_by = r
        .words_by_status
        .iter()
        .map(|(s, w)| format!("{s} {}", report::thousands(*w)))
        .collect::<Vec<_>>()
        .join(" · ");
    writeln!(out, "         {words_by}")?;
    print_problems(out, project)
}

fn print_problems(out: &mut impl Write, project: &Project) -> Result<()> {
    let with_problems: Vec<_> = project.pieces.iter().filter(|p| !p.problems.is_empty()).collect();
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
    rollup: Rollup,
}

fn list(out: &mut impl Write, project: &Project, json: bool) -> Result<()> {
    if json {
        return print_json(
            out,
            &ListReport {
                project,
                rollup: project.rollup(),
            },
        );
    }
    let mut rows = vec![vec![
        "#".to_string(),
        "file".into(),
        "title".into(),
        "status".into(),
        "words".into(),
        "description".into(),
    ]];
    for (i, p) in project.pieces.iter().enumerate() {
        let num = if p.excluded {
            "x".to_string()
        } else {
            (i + 1).to_string()
        };
        let status = match &p.unknown_status {
            Some(raw) => format!("{raw}?"),
            None => p.status.to_string(),
        };
        let words = match p.words {
            Some(w) => report::count_against(w, p.target),
            None => "!".into(),
        };
        rows.push(vec![
            num,
            p.file.clone(),
            p.title.clone(),
            status,
            words,
            p.description.clone().unwrap_or_default(),
        ]);
    }
    print_table(out, &rows)?;
    let r = project.rollup();
    writeln!(out)?;
    writeln!(
        out,
        "{} · {} · {}",
        report::piece_count(&r),
        report::status_breakdown(&r),
        report::count_against(r.words, project.target)
    )?;
    print_problems(out, project)
}

fn set(
    out: &mut impl Write,
    project: &mut Project,
    cwd: &Path,
    piece: &str,
    status: &Option<String>,
    description: &Option<String>,
    target: &Option<String>,
) -> Result<()> {
    let changes: Vec<(MetaKey, &str)> = [
        (MetaKey::Status, status.as_deref()),
        (MetaKey::Description, description.as_deref()),
        (MetaKey::Target, target.as_deref()),
    ]
    .into_iter()
    .filter_map(|(k, v)| v.map(|v| (k, v)))
    .collect();
    if changes.is_empty() {
        bail!("nothing to set: pass --status, --description or --target");
    }
    let index = project.find_piece(piece, cwd).map_err(anyhow::Error::msg)?;
    let what = changes.iter().map(|(k, _)| k.name()).collect::<Vec<_>>().join(", ");
    let outcome = edit::set_meta(project, index, &changes)?;
    if matches!(outcome, WriteOutcome::SideFile { .. }) {
        // Not an error, but scripts should know the piece itself didn't change.
        eprintln!("{}", edit::describe(&outcome, &what));
        std::process::exit(3);
    }
    writeln!(out, "{}", edit::describe(&outcome, &what))?;
    Ok(())
}
