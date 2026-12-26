//! `bart init`: adopting an existing folder as a project.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result, bail};
use toml_edit::{Array, DocumentMut, Table, value};

use crate::edit;
use crate::history;
use crate::manifest::{Manifest, manifest_path};
use crate::project::Project;
use crate::settings;
use crate::status::Statuses;
use crate::workspace::{self, Location};
use crate::write::{SIDE_FILE_MARKER, WriteOutcome};

/// The default project-notes file. Not yet configurable (FR-J1).
pub const NOTES_NAME: &str = "_notes.adoc";

pub(crate) const NOTES_TEMPLATE: &str = "= Project notes\n\n== Notes\n\n== To-dos\n";

/// The project types `init` offers. The first is not special; `generic` is the default.
pub const TYPES: [&str; 5] = [
    "novel",
    "story collection",
    "essay collection",
    "chapbook",
    "generic",
];

/// Reads a project type: its number in `TYPES` (from 1) or its name, in any case.
pub fn parse_type(input: &str) -> Result<&'static str, String> {
    let v = input.trim();
    let by_number = v
        .parse::<usize>()
        .ok()
        .and_then(|n| n.checked_sub(1))
        .and_then(|i| TYPES.get(i));
    by_number
        .or_else(|| TYPES.iter().find(|t| t.eq_ignore_ascii_case(v)))
        .copied()
        .ok_or_else(|| {
            format!(
                "`{v}` is not a type (use a number from 1 to {}, or {})",
                TYPES.len(),
                TYPES.join(", ")
            )
        })
}

/// Reads a word target such as `90000` or `90,000`.
pub fn parse_target(input: &str) -> Result<u64, String> {
    let v = input.trim();
    v.replace([',', '_'], "")
        .parse::<u64>()
        .map_err(|_| format!("`{v}` is not a whole number of words"))
}

/// Everything `init` writes into the manifest besides the piece list.
#[derive(Debug, Clone, Default)]
pub struct Setup {
    /// One of `TYPES`; `generic` if not given.
    pub kind: Option<&'static str>,
    /// Project word target.
    pub target: Option<u64>,
    pub front: Front,
    /// Pieces to list under `exclude`: left out of counts and builds, but still listed.
    pub exclude: Vec<String>,
}

/// What goes in the manifest's `[front]` table. Empty values are left out.
#[derive(Debug, Clone, Default)]
pub struct Front {
    pub title: Option<String>,
    pub author: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_by_number_or_name() {
        assert_eq!(parse_type("1"), Ok("novel"));
        assert_eq!(parse_type(" Story Collection "), Ok("story collection"));
        assert_eq!(parse_type("5"), Ok("generic"));
        assert!(parse_type("0").is_err());
        assert!(parse_type("6").is_err());
        assert!(parse_type("memoir").is_err());
    }

    #[test]
    fn targets_allow_separators() {
        assert_eq!(parse_target("90,000"), Ok(90000));
        assert_eq!(parse_target("1_000"), Ok(1000));
        assert!(parse_target("lots").is_err());
        assert!(parse_target("-5").is_err());
    }
}

#[derive(Debug)]
pub struct Initialized {
    /// The pieces listed in the new manifest, in order.
    pub pieces: Vec<String>,
    /// Pieces listed under `exclude`.
    pub excluded: usize,
    /// False when a notes file was already there and was left alone.
    pub created_notes: bool,
    /// What happened to each piece when its metadata entries were scaffolded, in piece order.
    pub scaffolded: Vec<WriteOutcome>,
}

/// Fails if `dir` can't become a project. `init` does this itself; it is public so a caller can
/// check before asking questions.
pub fn check(dir: &Path, setup: &Setup) -> Result<()> {
    if let Location::Project(root) = workspace::locate(dir) {
        bail!("already in a project: {}", manifest_path(&root).display());
    }
    if let Some(inner) = workspace::discover(dir).first() {
        bail!(
            "{} already holds a project at {}; projects can't be nested",
            dir.display(),
            inner.display()
        );
    }
    excluded_pieces(&find_pieces(dir)?, setup)?;
    Ok(())
}

/// Fails if `bart new` can't make a project at `dir`: it must be a new or empty folder, outside
/// any project, somewhere the workspace view looks.
pub fn check_new(dir: &Path) -> Result<()> {
    let shown = dir.display();
    // The nearest folder that's there already says which project this would be inside.
    let existing = dir.ancestors().find(|d| d.is_dir());
    if let Some(Location::Project(root)) = existing.map(workspace::locate) {
        bail!(
            "{shown} is inside the project at {}; projects can't be nested",
            root.display()
        );
    }
    let skipped = dir
        .file_name()
        .is_none_or(|n| n == "build" || n.to_string_lossy().starts_with('.'));
    if skipped {
        bail!("{shown} is a name bart skips when it looks for projects");
    }
    if dir.is_dir() {
        let mut entries = fs::read_dir(dir).with_context(|| format!("cannot read {shown}"))?;
        // A folder manager's own files don't make it less empty.
        if entries.any(|e| e.is_ok_and(|e| !e.file_name().to_string_lossy().starts_with('.'))) {
            bail!("{shown} already has files in it; `bart init` there adopts them");
        }
    } else if dir.exists() {
        bail!("{shown} is a file");
    }
    Ok(())
}

/// Makes a new project at `dir`: its manifest and notes file, and the folders for sketches and
/// reference.
pub fn create_project(dir: &Path, setup: &Setup) -> Result<Initialized> {
    check_new(dir)?;
    let folder = |name: &str| {
        let path = dir.join(name);
        fs::create_dir_all(&path).with_context(|| format!("cannot create {}", path.display()))
    };
    folder("")?;
    let defaults = Manifest::default();
    folder(defaults.sketches_dir())?;
    folder(defaults.reference_dir())?;
    init(dir, setup)
}

/// The `--exclude` names, checked against the pieces `init` found.
fn excluded_pieces(pieces: &[String], setup: &Setup) -> Result<Vec<String>> {
    let mut excluded = Vec::new();
    for name in &setup.exclude {
        let name = name.strip_prefix("./").unwrap_or(name);
        if !pieces.iter().any(|p| p == name) {
            bail!(
                "cannot exclude `{name}`: it is not one of the pieces init found ({})",
                if pieces.is_empty() {
                    "none".to_string()
                } else {
                    pieces.join(", ")
                }
            );
        }
        if !excluded.iter().any(|e| e == name) {
            excluded.push(name.to_string());
        }
    }
    Ok(excluded)
}

/// Writes a manifest for the AsciiDoc files at the top of `dir`, and a notes file if there
/// isn't one. Never overwrites anything.
pub fn init(dir: &Path, setup: &Setup) -> Result<Initialized> {
    check(dir, setup)?;
    let pieces = find_pieces(dir)?;
    let excluded = excluded_pieces(&pieces, setup)?;

    let notes_name = Manifest::default().notes_file().to_string();
    let notes = dir.join(&notes_name);
    let created_notes = !notes.exists();
    if created_notes {
        create(&notes, NOTES_TEMPLATE)?;
    }
    // Last, so that a failure above leaves no half-made project behind.
    create(
        &manifest_path(dir),
        &manifest_text(&pieces, &excluded, setup),
    )?;

    // Give every piece (excluded ones too) empty status, description and target entries to
    // fill in. This goes through the usual safe write, so a piece open in an editor gets a
    // side file instead.
    let mut project = Project::load(dir)?;
    let mut scaffolded = Vec::new();
    for index in 0..project.pieces.len() {
        scaffolded.push(edit::set_meta_scaffolded(&mut project, index, true, &[])?);
    }

    // Where the progress log starts.
    history::record(&project)?;

    Ok(Initialized {
        pieces,
        excluded: excluded.len(),
        created_notes,
        scaffolded,
    })
}

/// AsciiDoc files directly in `dir`, in filename order. Names starting with `_` or `.` and
/// `bart`'s own side files are not pieces.
fn find_pieces(dir: &Path) -> Result<Vec<String>> {
    let side_marker = format!(".{SIDE_FILE_MARKER}.");
    let mut pieces = Vec::new();
    for entry in fs::read_dir(dir).with_context(|| format!("cannot read {}", dir.display()))? {
        let path = entry?.path();
        let is_asciidoc = path
            .extension()
            .is_some_and(|e| e == "adoc" || e == "asciidoc");
        if !is_asciidoc || !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            bail!("{} has a name that is not valid UTF-8", path.display());
        };
        let notes = Manifest::default();
        if name.starts_with(['_', '.']) || name.contains(&side_marker) || name == notes.notes_file()
        {
            continue;
        }
        pieces.push(name.to_string());
    }
    pieces.sort();
    Ok(pieces)
}

fn manifest_text(pieces: &[String], excluded: &[String], setup: &Setup) -> String {
    let front = &setup.front;
    let mut list: Array = pieces.iter().map(String::as_str).collect();
    // One piece per line, so reordering by hand is easy.
    for item in list.iter_mut() {
        item.decor_mut().set_prefix("\n  ");
    }
    list.set_trailing("\n");
    list.set_trailing_comma(!pieces.is_empty());

    let mut doc = DocumentMut::new();
    doc["type"] = value(setup.kind.unwrap_or("generic"));
    if let Some(target) = setup.target {
        doc["target"] = value(i64::try_from(target).unwrap_or(i64::MAX));
    }
    doc["pieces"] = value(list);
    if !excluded.is_empty() {
        doc["exclude"] = value(excluded.iter().map(String::as_str).collect::<Array>());
    }
    // A list of your own goes in the file, so the project reads the same for everyone.
    if let Some(statuses) = &settings::get().statuses
        && *statuses != Statuses::default()
    {
        doc["statuses"] = value(statuses.iter().collect::<Array>());
    }
    let global = settings::get();
    for (key, mine) in [
        ("notes_file", &global.notes_file),
        ("sketches_dir", &global.sketches_dir),
        ("reference_dir", &global.reference_dir),
        ("todo_marker", &global.todo_marker),
    ] {
        if let Some(mine) = mine {
            doc[key] = value(mine.as_str());
        }
    }
    let mut table = Table::new();
    for (key, val) in [("title", &front.title), ("author", &front.author)] {
        if let Some(v) = val.as_deref().map(str::trim).filter(|v| !v.is_empty()) {
            table[key] = value(v);
        }
    }
    if !table.is_empty() {
        doc["front"] = toml_edit::Item::Table(table);
    }
    doc.to_string()
}

/// Creates `path`, failing if it exists.
fn create(path: &Path, contents: &str) -> Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut f| f.write_all(contents.as_bytes()))
        .with_context(|| format!("cannot create {}", path.display()))
}
