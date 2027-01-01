//! Project notes, to-dos and "next time" notes: the notes file, plus the `// TODO:` comments in
//! the pieces.

use std::collections::{HashMap, HashSet};
use std::fmt;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result, bail};
use jiff::civil::Date;
use serde::Serialize;

use crate::diff::normalize;
use crate::history;
use crate::manifest::Manifest;
use crate::progress::as_optional_text;
use crate::project::{Piece, Project, relative};
use crate::write::{WriteOutcome, update_file};

/// A "next time" note, about a piece or the whole project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Note {
    /// The day it was written, unless it was written by hand without one.
    #[serde(
        serialize_with = "as_optional_text",
        skip_serializing_if = "Option::is_none"
    )]
    pub date: Option<Date>,
    pub text: String,
}

impl Note {
    /// The text of an entry that clears the notes before it, as `bart note --done` writes it.
    pub const DONE: &str = "(done)";

    /// The note to act on, of `notes` oldest first: the newest, unless that cleared them.
    pub fn current(notes: &[Note]) -> Option<&Note> {
        notes.last().filter(|n| n.text != Note::DONE)
    }

    /// Reads `[2026-12-27] text`. Brackets holding anything but a date are part of the text.
    fn parse(entry: &str) -> Note {
        let dated = entry
            .strip_prefix('[')
            .and_then(|rest| rest.split_once(']'))
            .and_then(|(date, text)| Some((date.parse().ok()?, text)));
        match dated {
            Some((date, text)) => Note {
                date: Some(date),
                text: text.trim().to_string(),
            },
            None => Note::undated(entry.to_string()),
        }
    }

    pub(crate) fn undated(text: String) -> Note {
        Note { date: None, text }
    }
}

/// As it is written in the notes file, after the piece's name if it's about one.
impl fmt::Display for Note {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if let Some(date) = self.date {
            write!(f, "[{date}] ")?;
        }
        f.write_str(&self.text)
    }
}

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
        if let Some(file) = entry_named(&project.manifest, name) {
            return (Some(file.to_string()), rest.trim().to_string());
        }
        let is_source = Path::new(name)
            .extension()
            .is_some_and(|e| project.format().extensions().iter().any(|k| e == *k));
        // A name with spaces looks like prose, unless a date follows it as in a "next time"
        // entry. One about the whole project starts with its date.
        let entry = !name.starts_with('[') && Note::parse(rest).date.is_some();
        if is_source && (entry || !name.contains(char::is_whitespace)) {
            return (Some(name.to_string()), rest.trim().to_string());
        }
    }
    (None, text.to_string())
}

/// The manifest entry `name` refers to: the entry itself, or the only one with that file name.
fn entry_named<'a>(manifest: &'a Manifest, name: &str) -> Option<&'a str> {
    if let Some(entry) = manifest.files().find(|p| *p == name) {
        return Some(entry);
    }
    let mut named = manifest
        .files()
        .filter(|p| Path::new(p).file_name().is_some_and(|f| f == name));
    match (named.next(), named.next()) {
        (Some(only), None) => Some(only),
        _ => None,
    }
}

/// Returns the notes file's text with to-dos and next time entries naming `old` naming `new` instead.
pub fn retarget_todos(project: &Project, text: &str, old: &str, new: &str) -> String {
    let parsed = project.format().project_notes(text);
    // Each entry's line, and what comes before the name on it: the box, or the bullet.
    let lines: HashMap<usize, &str> = parsed
        .todos
        .iter()
        .map(|t| (t.line, "] "))
        .chain(parsed.next.iter().map(|n| (n.line, " ")))
        .collect();
    text.split_inclusive('\n')
        .enumerate()
        .map(|(i, line)| {
            let Some(before) = lines.get(&(i + 1)) else {
                return line.to_string();
            };
            let indent = line.len() - line.trim_start().len();
            let Some(at) = line[indent..].find(before) else {
                return line.to_string();
            };
            let (head, tail) = line.split_at(indent + at + before.len());
            match tail.trim_start().split_once(": ") {
                Some((name, rest)) if entry_named(&project.manifest, name) == Some(old) => {
                    format!("{head}{new}: {rest}")
                }
                _ => line.to_string(),
            }
        })
        .collect()
}

/// Adds to each piece the notes file's next time entries about it. They are newer than any
/// comments in the piece, so the last of them is the piece's current note. Returns the entries
/// that name no piece, which are about the project as a whole.
pub(crate) fn attach_next_notes(project: &Project, pieces: &mut [Piece]) -> Vec<Note> {
    let mut whole = Vec::new();
    // A notes file that can't be read is for `check` to report.
    let Ok(text) = read_notes_file(project) else {
        return whole;
    };
    for entry in project.format().project_notes(&text).next {
        let (Some(file), note) = split_piece(project, &entry.text) else {
            whole.extend(Some(Note::parse(&entry.text)).filter(|n| !n.text.is_empty()));
            continue;
        };
        let note = Note::parse(&note);
        if let Some(piece) = pieces.iter_mut().find(|p| p.file == file) {
            piece.notes.push(note);
            piece.next_note = Note::current(&piece.notes).map(|n| n.text.clone());
        }
    }
    whole
}

/// Fails if there is a notes file that can't be read, whose notes would seem not to be there.
pub(crate) fn check_readable(project: &Project) -> Result<()> {
    read_notes_file(project).map(drop)
}

fn read_notes_file(project: &Project) -> Result<String> {
    let name = project.manifest.notes_file();
    match fs::read_to_string(project.root.join(name)) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
        Err(e) => Err(e).with_context(|| format!("cannot read {name}")),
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
                file: project.manifest.notes_file().to_string(),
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
            let file = relative(&root, &path);
            todos.extend(
                format
                    .todo_markers(&source, project.manifest.todo_marker())
                    .into_iter()
                    .map(|m| Item {
                        number: None,
                        done: false,
                        piece: Some(piece.file.clone()),
                        text: m.text,
                        file: file.clone(),
                        line: m.line,
                    }),
            );
            let folder = path.parent().unwrap_or(&root);
            let included: Vec<_> = format
                .includes(&source)
                .iter()
                .map(|target| folder.join(target))
                .collect();
            queue.extend(included.into_iter().rev());
        }
    }
    Ok(Report {
        notes: parsed.notes,
        todos,
    })
}

/// The open to-dos about the pieces `built`, each once. With `whole`, the ones about the project,
/// or about something that isn't one of its pieces, count too.
pub fn open_in_build(project: &Project, built: &[String], whole: bool) -> Result<Vec<Item>> {
    let listed = |file: &String| project.pieces.iter().any(|p| p.file == *file);
    let mut todos = report(project)?.todos;
    todos.retain(|t| {
        !t.done
            && match &t.piece {
                Some(piece) if listed(piece) => built.contains(piece),
                _ => whole,
            }
    });
    // A file that several pieces include is reported for each of them.
    let mut seen = HashSet::new();
    todos.retain(|t| seen.insert((t.file.clone(), t.line)));
    Ok(todos)
}

/// Changes the notes file in one safe write, creating it first if the project has none.
fn change(
    project: &Project,
    transform: impl FnOnce(&str) -> Result<String, String>,
) -> Result<WriteOutcome> {
    let name = project.manifest.notes_file();
    let path = project.root.join(name);
    match OpenOptions::new().write(true).create_new(true).open(&path) {
        Ok(mut file) => file.write_all(project.format().notes_template().as_bytes())?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e).with_context(|| format!("cannot create {name}")),
    }
    Ok(update_file(&project.root, &path, transform)?)
}

pub fn add_note(project: &Project, note: &str) -> Result<WriteOutcome> {
    if note.trim().is_empty() {
        bail!("the note is empty");
    }
    change(project, |src| project.format().add_project_note(src, note))
}

/// Adds a "next time" note with today's date, about `piece` (a manifest entry) or else the
/// project. Line breaks in `note` become spaces.
pub fn add_next_note(project: &Project, piece: Option<&str>, note: &str) -> Result<WriteOutcome> {
    let note = Note {
        date: Some(history::today()),
        text: note
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join(" "),
    };
    if note.text.is_empty() {
        bail!("the note is empty");
    }
    let entry = match piece {
        Some(piece) => format!("{piece}: {note}"),
        None => note.to_string(),
    };
    change(project, |src| project.format().add_next_note(src, &entry))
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
            .ok_or_else(|| {
                let name = project.manifest.notes_file();
                format!("there is no to-do {number} in {name}")
            })?;
        text.clone_from(&todo.text);
        Ok(format.complete_todo(src, todo.line))
    })?;
    Ok((outcome, text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_note_starts_with_its_date_if_it_has_one() {
        let dated = Note::parse("[2026-12-27] the [old] stairs");
        assert_eq!(dated.date, Some(jiff::civil::date(2026, 12, 27)));
        assert_eq!(dated.text, "the [old] stairs");
        assert_eq!(dated.to_string(), "[2026-12-27] the [old] stairs");
        for text in [
            "the stairs",
            "[maybe] the stairs",
            "[2026-13-40] x",
            "[2026-12-27",
        ] {
            assert_eq!(Note::parse(text), Note::undated(text.into()));
        }
    }
}
