//! Editing from the TUI: hand the terminal to the editor, then ask how it went.

use std::path::Path;
use std::process::ExitStatus;

use anyhow::Result;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, KeyCode, KeyEvent};
use ratatui::crossterm::execute;
use ratatui::crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};

use super::field::Field;
use super::{App, Modal, ProjectView};
use crate::edit;
use crate::editor;
use crate::project::Project;
use crate::session::{self, Session};
use crate::write::WriteOutcome;

pub(crate) enum Action {
    EditPiece(usize),
    EditNotes,
    EditIdea(std::path::PathBuf),
    /// Open the file a to-do is in, at its line.
    OpenItem {
        file: String,
        line: usize,
    },
}

/// The panel shown after editing a piece.
pub(crate) struct Review {
    pub piece: usize,
    pub title: String,
    /// Words added in the session, if they could be counted.
    pub change: Option<i64>,
    /// The status picked, by position. It starts as the piece's own.
    pub status: usize,
    initial: usize,
    pub note: Field,
}

impl App {
    pub(super) fn perform(&mut self, action: Action, terminal: &mut DefaultTerminal) -> Result<()> {
        let editor = match editor::configured() {
            Ok(editor) => editor,
            Err(e) => {
                self.warn(e.to_string());
                return Ok(());
            }
        };
        let mut screen = Ok(());
        let line = match &action {
            Action::OpenItem { line, .. } => Some(*line),
            _ => None,
        };
        let open = |path: &Path| {
            let (status, restored) =
                with_terminal_released(terminal, || editor::open_at(&editor, path, line));
            screen = restored;
            status
        };
        match action {
            Action::EditPiece(index) => self.edit_piece(index, open),
            Action::EditNotes => self.edit_notes(open),
            Action::EditIdea(path) => self.edit_idea(&path, open),
            Action::OpenItem { file, .. } => self.open_item(&file, open),
        }
        self.refresh_notes();
        screen
    }

    /// Runs one editing session of a piece, with `open` as the editor.
    pub(super) fn edit_piece(
        &mut self,
        index: usize,
        open: impl FnOnce(&Path) -> Result<ExitStatus>,
    ) {
        let Some(pv) = self.project.as_mut() else {
            return;
        };
        let (session, before_warning) = Session::begin(&pv.project, index);
        let status = open(&session.path());
        let finished = match session.finish() {
            Ok(finished) => finished,
            Err(e) => return self.warn(e.to_string()),
        };
        let index = finished.index;
        // The piece may have moved, or be gone: stay on it, or near where it was.
        pv.replace(finished.project, index.or(pv.state.selected()));
        let Some(index) = index else {
            let word = pv.project.manifest.piece_word.a();
            return self.warn(format!("{} is no longer {word}.", session.file()));
        };
        match status {
            Err(e) => return self.warn(format!("{e:#}")),
            // An editor made to fail (`:cq` in vim) is a way of saying "stop here".
            Ok(status) if !status.success() => {
                return self.warn("The editor quit with an error, so nothing was asked.");
            }
            Ok(_) => {}
        }
        let piece = &pv.project.pieces[index];
        if !piece.path.is_file() {
            let missing = format!("{} is missing.", piece.file);
            return self.warn(missing);
        }
        let current = pv
            .project
            .manifest
            .statuses
            .position(&piece.status)
            .unwrap_or(0);
        self.modal = Some(Modal::Review(Review {
            piece: index,
            title: piece.title.clone(),
            change: finished.change,
            status: current,
            initial: current,
            note: Field::default(),
        }));
        if let Some(warning) = before_warning.or(finished.warning) {
            self.warn(warning);
        }
    }

    pub(super) fn edit_notes(&mut self, open: impl FnOnce(&Path) -> Result<ExitStatus>) {
        let Some(pv) = self.project.as_ref() else {
            return;
        };
        let notes = pv.project.manifest.notes_file().to_string();
        self.edit_file(&notes, open);
    }

    /// Opens the file a to-do is written in. A piece gets a full editing session.
    pub(super) fn open_item(&mut self, file: &str, open: impl FnOnce(&Path) -> Result<ExitStatus>) {
        let Some(pv) = self.project.as_mut() else {
            return;
        };
        match pv.project.pieces.iter().position(|p| p.file == file) {
            Some(index) => {
                pv.reveal(index);
                self.edit_piece(index, open);
            }
            None => self.edit_file(file, open),
        }
    }

    /// Opens a file of the project that isn't a piece, then reads the project again.
    fn edit_file(&mut self, file: &str, open: impl FnOnce(&Path) -> Result<ExitStatus>) {
        let Some(pv) = self.project.as_mut() else {
            return;
        };
        let status = open(&pv.project.root.join(file));
        match Project::load(&pv.project.root) {
            Ok(project) => pv.replace(project, pv.state.selected()),
            Err(e) => return self.warn(e.to_string()),
        }
        if let Err(e) = status {
            self.warn(format!("{e:#}"));
        }
    }

    pub(super) fn handle_review_key(&mut self, key: KeyEvent) {
        let Some(pv) = self.project.as_ref() else {
            return;
        };
        let count = pv.project.manifest.statuses.len();
        let Some(Modal::Review(review)) = self.modal.as_mut() else {
            return;
        };
        match key.code {
            KeyCode::Esc => {
                self.modal = None;
                self.ask_to_redeliver();
            }
            KeyCode::Enter => {
                self.save_review();
                self.ask_to_redeliver();
            }
            KeyCode::Tab => review.status = (review.status + 1) % count,
            KeyCode::BackTab => review.status = (review.status + count - 1) % count,
            // Until the note is started, a number picks a status.
            KeyCode::Char(c @ '1'..='9') if review.note.is_empty() => {
                let index = (c as u8 - b'1') as usize;
                if index < count {
                    review.status = index;
                }
            }
            _ => review.note.handle_key(key),
        }
    }

    /// After a session in a dead letter, asks whether it still is one.
    fn ask_to_redeliver(&mut self) {
        let pv = self.project.as_ref();
        if pv.is_some_and(|pv| edit::can_redeliver(&pv.project)) {
            self.modal = Some(Modal::Redeliver);
        }
    }

    /// Only a `y` redelivers it: an extra `enter` after the last dialog isn't an answer.
    pub(super) fn handle_redeliver_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('y') => {}
            KeyCode::Char('n') | KeyCode::Esc => {
                self.modal = None;
                return;
            }
            _ => return,
        }
        self.modal = None;
        let Some(pv) = self.project.as_mut() else {
            return;
        };
        match edit::set_dead_letter(&mut pv.project, false) {
            Err(e) => self.warn(format!("{e:#}")),
            Ok(outcome @ WriteOutcome::SideFile { .. }) => {
                self.warn(edit::describe_short(&outcome, "dead letter"))
            }
            Ok(_) => {
                let title = pv.project.title.clone();
                self.info(format!("{title}: redelivered."));
            }
        }
    }

    fn save_review(&mut self) {
        let Some(Modal::Review(review)) = self.modal.take() else {
            return;
        };
        let Some(pv) = self.project.as_mut() else {
            return;
        };
        let status = (review.status != review.initial)
            .then(|| pv.project.manifest.statuses.get(review.status))
            .flatten()
            .map(str::to_string);
        let written = session::wrap_up(
            &mut pv.project,
            review.piece,
            status.as_deref(),
            Some(review.note.text()),
        );
        match written {
            Err(e) => self.warn(e.to_string()),
            Ok(written) => {
                let side: Vec<String> = written
                    .iter()
                    .filter(|(o, _)| matches!(o, WriteOutcome::SideFile { .. }))
                    .map(|(o, what)| edit::describe_short(o, what))
                    .collect();
                if !side.is_empty() {
                    self.warn(side.join(" "));
                } else if !written.is_empty() {
                    let saved: Vec<&str> = written.iter().map(|(_, what)| *what).collect();
                    self.info(format!("{}: {} saved.", review.title, saved.join(" and ")));
                }
            }
        }
    }
}

impl ProjectView {
    /// Takes a freshly loaded project, keeping the selection at `index` or as near as it can.
    pub(super) fn replace(&mut self, project: Project, index: Option<usize>) {
        self.project = project;
        self.select_near(index.unwrap_or(0));
    }
}

/// Leaves the TUI's screen while `run` has the terminal, then takes it back. The second value
/// is whether taking it back worked.
fn with_terminal_released<T>(
    terminal: &mut DefaultTerminal,
    run: impl FnOnce() -> T,
) -> (T, Result<()>) {
    let left = (|| -> Result<()> {
        disable_raw_mode()?;
        execute!(std::io::stdout(), LeaveAlternateScreen)?;
        terminal.show_cursor()?;
        Ok(())
    })();
    let value = run();
    let back = (|| -> Result<()> {
        enable_raw_mode()?;
        execute!(std::io::stdout(), EnterAlternateScreen)?;
        // Keys typed at the editor on its way out aren't meant for us.
        while event::poll(std::time::Duration::ZERO)? {
            event::read()?;
        }
        terminal.clear()?;
        Ok(())
    })();
    (value, left.and(back))
}
