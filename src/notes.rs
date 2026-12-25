//! Project notes and to-dos: the notes file, plus the `// TODO:` comments in the pieces.

use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result, bail};
use serde::Serialize;

use crate::diff::normalize;
use crate::init::{NOTES_NAME, NOTES_TEMPLATE};
use crate::project::Project;
use crate::write::{WriteOutcome, update_file};

/// A to-do from either place.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Item {
    /// What `todo done` takes. Inline comments have none: they're cleared by editing the file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<usize>,
    pub done: bool,
    /// The piece it's about, or `None` for the project as a whole.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub piece: Option<String>,
    pub text: String,
    /// Where it's written, relative to the project root.
    pub file: String,
    pub line: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct Report {
    /// The text of the Notes section.
    pub notes: String,
    /// The notes file's items in order, then inline comments in manifest order.
    pub todos: Vec<Item>,
}

/// Splits a `piece.adoc: text` to-do. A name no piece has still counts as one if it looks like
/// a source file, so a stale reference stays visible.
fn split_piece(project: &Project, text: &str) -> (Option<String>, String) {
    if let Some((name, rest)) = text.split_once(": ") {
        if let Some(file) = entry_named(&project.manifest.pieces, name) {
            return (Some(file.to_string()), rest.trim().to_string());
        }
        let is_source = Path::new(name)
            .extension()
            .is_some_and(|e| project.format().extensions().iter().any(|k| e == *k));
        if is_source && !name.contains(char::is_whitespace) {
            return (Some(name.to_string()), rest.trim().to_string());
        }
    }
    (None, text.to_string())
}

/// The manifest entry `name` refers to: the entry itself, or the only one with that file name.
fn entry_named<'a>(pieces: &'a [String], name: &str) -> Option<&'a str> {
    if let Some(entry) = pieces.iter().find(|p| *p == name) {
        return Some(entry);
    }
    let mut named = pieces
        .iter()
        .filter(|p| Path::new(p).file_name().is_some_and(|f| f == name));
    match (named.next(), named.next()) {
        (Some(only), None) => Some(only),
        _ => None,
    }
}

/// Returns the notes file's text with to-dos naming `old` naming `new` instead.
pub fn retarget_todos(project: &Project, text: &str, old: &str, new: &str) -> String {
    let lines: HashSet<usize> = project
        .format()
        .project_notes(text)
        .todos
        .iter()
        .map(|t| t.line)
        .collect();
    text.split_inclusive('\n')
        .enumerate()
        .map(|(i, line)| {
            if !lines.contains(&(i + 1)) {
                return line.to_string();
            }
            // The name follows the box.
            let Some((head, tail)) = line.split_once("] ") else {
                return line.to_string();
            };
            match tail.trim_start().split_once(": ") {
                Some((name, rest))
                    if entry_named(&project.manifest.pieces, name) == Some(old) =>
                {
                    format!("{head}] {new}: {rest}")
                }
                _ => line.to_string(),
            }
        })
        .collect()
}

fn read_notes_file(project: &Project) -> Result<String> {
    match fs::read_to_string(project.root.join(NOTES_NAME)) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e).with_context(|| format!("cannot read {NOTES_NAME}")),
    }
}

/// Everything noted about the project.
pub fn report(project: &Project) -> Result<Report> {
    let format = project.format();
    let parsed = format.project_notes(&read_notes_file(project)?);
    let mut todos: Vec<Item> = parsed
        .todos
        .into_iter()
        .enumerate()
        .map(|(i, todo)| {
            let (piece, text) = split_piece(project, &todo.text);
            Item {
                number: Some(i + 1),
                done: todo.done,
                piece,
                text,
                file: NOTES_NAME.to_string(),
                line: todo.line,
            }
        })
        .collect();

    let root = normalize(&project.root).context("bad project path")?;
    for piece in &project.pieces {
        // A piece and whatever it includes, each file once.
        let mut queue = vec![root.join(&piece.file)];
        let mut seen = HashSet::new();
        while let Some(path) = queue.pop() {
            let Some(path) = normalize(&path) else {
                continue;
            };
            if !seen.insert(path.clone()) {
                continue;
            }
            // Missing and unreadable files are for `check` to report.
            let Ok(source) = fs::read_to_string(&path) else {
                continue;
            };
            let file = path
                .strip_prefix(&root)
                .unwrap_or(&path)
                .to_string_lossy()
                .into_owned();
            todos.extend(format.todo_markers(&source).into_iter().map(|m| Item {
                number: None,
                done: false,
                piece: Some(piece.file.clone()),
                text: m.text,
                file: file.clone(),
                line: m.line,
            }));
            let folder = path.parent().unwrap_or(&root);
            let included: Vec<_> = source
                .lines()
                .filter_map(|l| l.strip_prefix("include::")?.split_once('['))
                .map(|(target, _)| folder.join(target))
                .collect();
            queue.extend(included.into_iter().rev());
        }
    }
    Ok(Report {
        notes: parsed.notes,
        todos,
    })
}

/// Changes the notes file in one safe write, creating it first if the project has none.
fn change(
    project: &Project,
    transform: impl FnOnce(&str) -> Result<String, String>,
) -> Result<WriteOutcome> {
    let path = project.root.join(NOTES_NAME);
    match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(mut file) => file.write_all(NOTES_TEMPLATE.as_bytes())?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e).with_context(|| format!("cannot create {NOTES_NAME}")),
    }
    Ok(update_file(&project.root, &path, transform)?)
}

pub fn add_note(project: &Project, note: &str) -> Result<WriteOutcome> {
    if note.trim().is_empty() {
        bail!("the note is empty");
    }
    change(project, |src| project.format().add_project_note(src, note))
}

/// Adds an open to-do, about `piece` (a manifest entry) if given.
pub fn add_todo(project: &Project, text: &str, piece: Option<&str>) -> Result<WriteOutcome> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        bail!("the to-do is empty");
    }
    let text = match piece {
        Some(file) => format!("{file}: {text}"),
        None => text,
    };
    change(project, |src| project.format().add_todo(src, &text))
}

/// Checks off to-do `number` of the notes file. Returns its text.
pub fn complete(project: &Project, number: usize) -> Result<(WriteOutcome, String)> {
    let format = project.format();
    let mut text = String::new();
    let outcome = change(project, |src| {
        let todos = format.project_notes(src).todos;
        let todo = number
            .checked_sub(1)
            .and_then(|i| todos.get(i))
            .ok_or_else(|| format!("there is no to-do {number} in {NOTES_NAME}"))?;
        text.clone_from(&todo.text);
        Ok(format.complete_todo(src, todo.line))
    })?;
    Ok((outcome, text))
}
