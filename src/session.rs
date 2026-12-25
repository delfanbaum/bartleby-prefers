//! The loop around an editing session, shared by `bart edit` and the TUI: record the counts
//! before and after, then save what the writer says about it.

use std::path::{Path, PathBuf};

use crate::edit;
use crate::format::MetaKey;
use crate::history;
use crate::project::{Project, ProjectError};
use crate::write::{WriteError, WriteOutcome};

/// A piece that is about to be edited.
#[derive(Debug)]
pub struct Session {
    root: PathBuf,
    file: String,
    before: Option<usize>,
}

/// What an editing session left behind.
#[derive(Debug)]
pub struct Finished {
    /// The project as it is now.
    pub project: Project,
    /// Where the piece is now, or `None` if it's no longer one.
    pub index: Option<usize>,
    /// Words added, or `None` if the piece couldn't be counted before or after.
    pub change: Option<i64>,
    /// Why the progress log couldn't be written, if it couldn't.
    pub warning: Option<String>,
}

fn record(project: &Project) -> Option<String> {
    history::record(project)
        .err()
        .map(|e| format!("progress not recorded: {e}"))
}

impl Session {
    /// Records the counts before the editor opens, so that the log shows what this session
    /// added. Returns a warning if they couldn't be recorded.
    pub fn begin(project: &Project, index: usize) -> (Session, Option<String>) {
        let piece = &project.pieces[index];
        let session = Session {
            root: project.root.clone(),
            file: piece.file.clone(),
            before: piece.words,
        };
        (session, record(project))
    }

    pub fn file(&self) -> &str {
        &self.file
    }

    pub fn path(&self) -> PathBuf {
        self.root.join(Path::new(&self.file))
    }

    /// Reloads the project (anything may have changed, the manifest included) and records the
    /// new counts.
    pub fn finish(&self) -> Result<Finished, ProjectError> {
        let project = Project::load(&self.root)?;
        let warning = record(&project);
        let index = project.pieces.iter().position(|p| p.file == self.file);
        let now = index.and_then(|i| project.pieces[i].words);
        let change = self
            .before
            .zip(now)
            .map(|(before, now)| now as i64 - before as i64);
        Ok(Finished {
            project,
            index,
            change,
            warning,
        })
    }
}

/// Saves what the writer said after a session: a new status, a "next time" note, or both.
/// Returns each write made, with what it was.
pub fn wrap_up(
    project: &mut Project,
    index: usize,
    status: Option<&str>,
    note: Option<&str>,
) -> Result<Vec<(WriteOutcome, &'static str)>, WriteError> {
    let mut done = Vec::new();
    if let Some(status) = status.filter(|s| *s != project.pieces[index].status) {
        let outcome = edit::set_meta(project, index, &[(MetaKey::Status, status)])?;
        done.push((outcome, "status"));
    }
    if let Some(note) = note.filter(|n| !n.trim().is_empty()) {
        done.push((edit::add_note(project, index, note)?, "note"));
    }
    Ok(done)
}
