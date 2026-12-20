//! `bart init`: adopting an existing folder as a project.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result, bail};
use toml_edit::{Array, DocumentMut, value};

use crate::manifest::MANIFEST_NAME;
use crate::workspace::{self, Location};
use crate::write::SIDE_FILE_MARKER;

/// The default project-notes file. Not yet configurable (FR-J1).
pub const NOTES_NAME: &str = "_notes.adoc";

const NOTES_TEMPLATE: &str = "= Project notes\n\n== Notes\n\n== To-dos\n";

#[derive(Debug)]
pub struct Initialized {
    /// The pieces listed in the new manifest, in order.
    pub pieces: Vec<String>,
    /// False when a notes file was already there and was left alone.
    pub created_notes: bool,
}

/// Writes a manifest for the AsciiDoc files at the top of `dir`, and a notes file if there
/// isn't one. Never overwrites anything.
pub fn init(dir: &Path) -> Result<Initialized> {
    if let Location::Project(root) = workspace::locate(dir) {
        bail!("already in a project: {}", root.join(MANIFEST_NAME).display());
    }
    if let Some(inner) = workspace::discover(dir).first() {
        bail!(
            "{} already holds a project at {}; projects can't be nested",
            dir.display(),
            inner.display()
        );
    }

    let pieces = find_pieces(dir)?;

    let notes = dir.join(NOTES_NAME);
    let created_notes = !notes.exists();
    if created_notes {
        create(&notes, NOTES_TEMPLATE)?;
    }
    // Last, so that a failure above leaves no half-made project behind.
    create(&dir.join(MANIFEST_NAME), &manifest_text(&pieces))?;

    Ok(Initialized {
        pieces,
        created_notes,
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
        if name.starts_with(['_', '.']) || name.contains(&side_marker) {
            continue;
        }
        pieces.push(name.to_string());
    }
    pieces.sort();
    Ok(pieces)
}

fn manifest_text(pieces: &[String]) -> String {
    let mut list: Array = pieces.iter().map(String::as_str).collect();
    // One piece per line, so reordering by hand is easy.
    for item in list.iter_mut() {
        item.decor_mut().set_prefix("\n  ");
    }
    list.set_trailing("\n");
    list.set_trailing_comma(!pieces.is_empty());

    let mut doc = DocumentMut::new();
    doc["type"] = value("generic");
    doc["pieces"] = value(list);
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
