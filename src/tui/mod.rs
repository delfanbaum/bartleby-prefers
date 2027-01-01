//! The TUI: a workspace overview and a project view.

mod board;
mod cards;
mod detail;
mod edit_loop;
mod field;
mod ideas_view;
mod keys;
mod notes_view;
mod pieces;
mod preview;
mod projects;
mod status_picker;
mod ui;

#[cfg(test)]
mod tests;

use std::ops::Range;
use std::path::PathBuf;

use anyhow::Result;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::widgets::TableState;

use self::edit_loop::{Action, Review};
use self::field::Field;
use self::ideas_view::{IdeaModal, IdeasView};
use self::notes_view::NotesView;
use self::preview::Preview;
use self::status_picker::StatusPicker;

use crate::edit::{self, Cleared};
use crate::format::MetaKey;
use crate::manifest::{Part, Place};
use crate::project::Project;
use crate::report::{self, ProjectSummary, TreeRow, WorkspaceReport};
use crate::settings::{self, ProjectsView, View};
use crate::word::Word;
use crate::workspace::Location;

pub fn run(location: Location) -> Result<()> {
    let mut app = App::new(location)?;
    ratatui::run(|terminal| app.run(terminal))
}

pub(crate) struct WorkspaceView {
    pub root: PathBuf,
    pub report: WorkspaceReport,
    /// Whether the dead letters are shown with the rest.
    pub dead_letters: bool,
    pub rows: Vec<TreeRow>,
    pub state: TableState,
    /// How many cards fit across, and the first strip of the grid on screen. Set by drawing.
    pub columns: usize,
    pub top_band: usize,
    pub board: board::Scroll,
}

pub(crate) struct ProjectView {
    pub project: Project,
    /// What's selected, as an index into the project's pieces. Always one that's visible.
    pub state: TableState,
    /// Whether the front and back matter are shown with the pieces.
    pub matter: bool,
    /// How many cards fit across, and the first row of them on screen. Set by drawing.
    pub columns: usize,
    pub top_row: usize,
    pub board: board::Scroll,
}

/// What a dialog is asking for.
#[derive(Clone, Copy)]
pub(crate) enum Asking {
    /// One of a piece's values.
    Piece(usize, MetaKey),
    /// About the project selected in the workspace.
    ProjectDescription,
    ProjectNote,
}

pub(crate) struct Input {
    pub asking: Asking,
    pub field: Field,
}

impl Input {
    fn new(asking: Asking, text: String) -> Input {
        Input {
            asking,
            field: Field::new(text),
        }
    }
}

/// What has the keyboard, besides the view itself.
pub(crate) enum Modal {
    /// Editing a description or target, or adding a note about a project.
    Input(Input),
    /// Choosing a status for a piece or a project.
    Status(StatusPicker),
    /// Asking how an editing session went.
    Review(Review),
    /// Asking for the name of a piece to add.
    Add(Field),
    /// Asking whether to bring back a dead letter that was just worked on.
    Redeliver,
    /// Typing a new to-do, or a new note.
    Jot { todo: bool, field: Field },
    /// A dialog of the ideas list.
    Idea(IdeaModal),
    /// The list of keys. Any key closes it.
    Help,
}

/// A view that takes the whole screen, over the project view.
pub(crate) enum Screen {
    Preview(Preview),
    Notes(NotesView),
    Ideas(IdeasView),
}

pub(crate) struct Message {
    pub text: String,
    pub warn: bool,
}

pub(crate) struct App {
    /// `None` when bart was started inside a project.
    pub workspace: Option<WorkspaceView>,
    pub project: Option<ProjectView>,
    /// How projects show their pieces.
    pub view: View,
    /// How a workspace shows its projects.
    pub projects_view: ProjectsView,
    pub modal: Option<Modal>,
    pub screen: Option<Screen>,
    /// Something that needs the terminal, for the run loop to do.
    action: Option<Action>,
    pub message: Option<Message>,
    quit: bool,
}

impl App {
    fn new(location: Location) -> Result<App> {
        let mut app = App {
            workspace: None,
            project: None,
            view: settings::get().view.unwrap_or_default(),
            projects_view: settings::get().projects_view.unwrap_or_default(),
            modal: None,
            screen: None,
            action: None,
            message: None,
            quit: false,
        };
        match location {
            Location::Workspace(root) => app.workspace = Some(WorkspaceView::load(root, false)),
            Location::Project(root) => {
                app.project = Some(ProjectView::new(Project::load(&root)?));
            }
        }
        if let Some(warning) = settings::get().warnings.first() {
            app.warn(warning.clone());
        }
        Ok(app)
    }

    /// What the project on screen calls its pieces.
    fn piece_word(&self) -> Word {
        let pv = self.project.as_ref();
        pv.map(|pv| pv.project.manifest.piece_word.clone())
            .unwrap_or_default()
    }

    fn run(&mut self, terminal: &mut DefaultTerminal) -> Result<()> {
        while !self.quit {
            terminal.draw(|frame| ui::draw(frame, self))?;
            if let Event::Key(key) = event::read()?
                && key.kind == KeyEventKind::Press
            {
                self.handle_key(key);
            }
            if let Some(action) = self.action.take() {
                self.perform(action, terminal)?;
            }
        }
        Ok(())
    }

    fn info(&mut self, text: impl Into<String>) {
        self.message = Some(Message {
            text: text.into(),
            warn: false,
        });
    }

    fn warn(&mut self, text: impl Into<String>) {
        self.message = Some(Message {
            text: text.into(),
            warn: true,
        });
    }

    fn handle_key(&mut self, key: KeyEvent) {
        self.dispatch_key(key);
        self.refresh_notes();
    }

    fn dispatch_key(&mut self, key: KeyEvent) {
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.quit = true;
            return;
        }
        match self.modal {
            Some(Modal::Input(_)) => return self.handle_input_key(key),
            Some(Modal::Review(_)) => return self.handle_review_key(key),
            Some(Modal::Status(_)) => return self.handle_status_key(key),
            Some(Modal::Add(_)) => return self.handle_add_key(key),
            Some(Modal::Jot { .. }) => return self.handle_jot_key(key),
            Some(Modal::Redeliver) => return self.handle_redeliver_key(key),
            Some(Modal::Idea(_)) => return self.handle_idea_modal_key(key),
            Some(Modal::Help) => {
                self.modal = None;
                return;
            }
            None => {}
        }
        self.message = None;
        if self.screen.is_some() {
            self.handle_screen_key(key);
        } else if self.handle_board_key(key.code) {
            // It was a key that works differently there.
        } else if self.project.is_some() {
            self.handle_project_key(key);
        } else {
            self.handle_workspace_key(key);
        }
    }

    fn handle_screen_key(&mut self, key: KeyEvent) {
        match self.screen {
            Some(Screen::Preview(_)) => self.handle_preview_key(key),
            Some(Screen::Notes(_)) => self.handle_notes_key(key),
            Some(Screen::Ideas(_)) => self.handle_ideas_key(key),
            None => {}
        }
    }

    fn handle_workspace_key(&mut self, key: KeyEvent) {
        let Some(ws) = self.workspace.as_mut() else {
            return;
        };
        // In the grid, left and right move between cards, so only enter opens one.
        if self.projects_view == ProjectsView::Cards {
            match key.code {
                KeyCode::Left | KeyCode::Char('h') => return ws.step(-1),
                KeyCode::Right | KeyCode::Char('l') => return ws.step(1),
                KeyCode::Up | KeyCode::Char('k') => return ws.step_band(-1),
                KeyCode::Down | KeyCode::Char('j') => return ws.step_band(1),
                _ => {}
            }
        }
        match key.code {
            KeyCode::Char('v') => self.projects_view = self.projects_view.next(),
            KeyCode::Char('s') => self.pick_status(),
            KeyCode::Char('1'..='9') => self.set_project_status(key.code),
            KeyCode::Char('x') => self.toggle_dead_letter(),
            KeyCode::Char('D') => {
                if ws.report.dead_letters() == 0 {
                    return self.info("There are no dead letters here. x makes one.");
                }
                ws.show_dead_letters(!ws.dead_letters);
            }
            KeyCode::Char('?') => self.modal = Some(Modal::Help),
            KeyCode::Char('I') => self.open_ideas(),
            KeyCode::Char('d') => self.ask_about_project(Asking::ProjectDescription),
            KeyCode::Char('o') => self.ask_about_project(Asking::ProjectNote),
            KeyCode::Char('c') => self.clear_project_note(),
            KeyCode::Char('q') | KeyCode::Esc => self.quit = true,
            KeyCode::Down | KeyCode::Char('j') => ws.step(1),
            KeyCode::Up | KeyCode::Char('k') => ws.step(-1),
            KeyCode::Home | KeyCode::Char('g') => ws.select_first(),
            KeyCode::End | KeyCode::Char('G') => ws.select_last(),
            KeyCode::Char('r') => {
                ws.reload();
                self.info("Reloaded.");
            }
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => {
                let Some(root) = ws.selected_root() else {
                    return;
                };
                match Project::load(&root) {
                    Ok(p) => self.project = Some(ProjectView::new(p)),
                    Err(e) => self.warn(e.to_string()),
                }
            }
            _ => {}
        }
    }

    fn handle_project_key(&mut self, key: KeyEvent) {
        let Some(pv) = self.project.as_mut() else {
            return;
        };
        // In the grid, left and right move between cards, so only esc and backspace go back.
        if self.view == View::Cards {
            let across = pv.columns.max(1) as isize;
            let step = match key.code {
                KeyCode::Left | KeyCode::Char('h') => Some(-1),
                KeyCode::Right | KeyCode::Char('l') => Some(1),
                KeyCode::Up | KeyCode::Char('k') => Some(-across),
                KeyCode::Down | KeyCode::Char('j') => Some(across),
                _ => None,
            };
            if let Some(step) = step {
                return pv.step_card(step);
            }
        }
        match key.code {
            KeyCode::Char('v') => self.view = self.view.next(),
            KeyCode::Char('m') => {
                let r = pv.project.rollup();
                if r.front + r.back == 0 {
                    return self.info("This project has no front or back matter.");
                }
                pv.show_matter(!pv.matter);
            }
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Esc | KeyCode::Left | KeyCode::Char('h') | KeyCode::Backspace => {
                if let Some(ws) = self.workspace.as_mut() {
                    self.project = None;
                    // Counts may have changed while we were in the project.
                    ws.reload();
                } else if key.code == KeyCode::Esc {
                    self.quit = true;
                }
            }
            KeyCode::Down | KeyCode::Char('j') => pv.step(1),
            KeyCode::Up | KeyCode::Char('k') => pv.step(-1),
            KeyCode::Home | KeyCode::Char('g') => pv.select_near(0),
            KeyCode::End | KeyCode::Char('G') => pv.select_near(usize::MAX),
            KeyCode::Char('r') => match Project::load(&pv.project.root) {
                Ok(p) => {
                    pv.replace(p, pv.state.selected());
                    self.info("Reloaded.");
                }
                Err(e) => self.warn(e.to_string()),
            },
            KeyCode::Char('s') => self.pick_status(),
            KeyCode::Char('1'..='9') => {
                let statuses = &pv.project.manifest.statuses;
                if let Some(i) = pv.state.selected()
                    && let Some(status) = keys::picked_status(key.code, statuses)
                {
                    self.set(i, MetaKey::Status, &status);
                }
            }
            KeyCode::Char('e') => {
                if let Some(i) = pv.state.selected() {
                    self.action = Some(Action::EditPiece(i));
                }
            }
            KeyCode::Char('p') => {
                if pv.state.selected().is_some() {
                    self.screen = Some(Screen::Preview(Preview::default()));
                }
            }
            KeyCode::Enter => {
                if pv.state.selected().is_some() {
                    self.screen = Some(Screen::Preview(Preview::with_panel()));
                }
            }
            KeyCode::Char('E') => self.action = Some(Action::EditNotes),
            KeyCode::Char('n') => self.open_notes(),
            KeyCode::Char('I') => self.open_ideas(),
            KeyCode::Char('?') => self.modal = Some(Modal::Help),
            KeyCode::Char('a') => self.modal = Some(Modal::Add(Field::default())),
            KeyCode::Char('x') => self.toggle_excluded(),
            KeyCode::Char('c') => {
                if let Some(i) = pv.state.selected() {
                    self.clear_note(i);
                }
            }
            KeyCode::Char('J') => self.shift(1),
            KeyCode::Char('K') => self.shift(-1),
            KeyCode::Char('d') => self.start_input(MetaKey::Description),
            KeyCode::Char('t') => self.start_input(MetaKey::Target),
            _ => {}
        }
    }

    /// Moves the selected piece up or down its list, keeping it selected.
    fn shift(&mut self, dir: isize) {
        let Some(pv) = self.project.as_mut() else {
            return;
        };
        let Some(i) = pv.state.selected() else {
            return;
        };
        let range = pv.project.range(pv.project.pieces[i].part);
        let Some(to) = i.checked_add_signed(dir).filter(|to| range.contains(to)) else {
            return;
        };
        match edit::reorder(&mut pv.project, i, Place::At(to - range.start)) {
            Ok(outcome @ crate::write::WriteOutcome::SideFile { .. }) => {
                self.warn(edit::describe_short(&outcome, "order"))
            }
            Ok(_) => pv.state.select(Some(to)),
            Err(e) => self.warn(e.to_string()),
        }
    }

    fn start_input(&mut self, key: MetaKey) {
        let Some(pv) = self.project.as_ref() else {
            return;
        };
        let Some(i) = pv.state.selected() else {
            return;
        };
        let piece = &pv.project.pieces[i];
        let text = match key {
            MetaKey::Description => piece.description.clone().unwrap_or_default(),
            MetaKey::Target => piece.target.map(|t| t.to_string()).unwrap_or_default(),
            MetaKey::Status => piece.status.clone(),
        };
        self.modal = Some(Modal::Input(Input::new(Asking::Piece(i, key), text)));
    }

    fn handle_input_key(&mut self, key: KeyEvent) {
        let Some(Modal::Input(input)) = self.modal.as_mut() else {
            return;
        };
        match key.code {
            KeyCode::Esc => self.modal = None,
            KeyCode::Enter => {
                let Some(Modal::Input(input)) = self.modal.take() else {
                    return;
                };
                let text = input.field.text();
                match input.asking {
                    Asking::Piece(piece, key) => self.set(piece, key, text),
                    Asking::ProjectDescription => self.set_project(MetaKey::Description, text),
                    Asking::ProjectNote => self.add_project_note(text),
                }
            }
            _ => input.field.handle_key(key),
        }
    }

    /// Clears the current note about a piece. The earlier ones are kept. Says whether it did.
    fn clear_note(&mut self, index: usize) -> bool {
        let Some(pv) = self.project.as_mut() else {
            return false;
        };
        let title = pv.project.pieces[index].title.clone();
        match edit::clear_note(&mut pv.project, index) {
            Ok(Cleared::Written(outcome @ crate::write::WriteOutcome::SideFile { .. })) => {
                self.warn(edit::describe_short(&outcome, "note"))
            }
            Ok(Cleared::Written(_)) => {
                self.info(format!("{title}: note cleared."));
                return true;
            }
            Ok(Cleared::Nothing) => self.info(format!("{title} has no current note.")),
            Ok(Cleared::Changed) => self.warn(format!("{title}: the note had changed. Kept it.")),
            Err(e) => self.warn(format!("{e:#}")),
        }
        false
    }

    fn set(&mut self, index: usize, key: MetaKey, value: &str) {
        let Some(pv) = self.project.as_mut() else {
            return;
        };
        match edit::set_meta(&mut pv.project, index, &[(key, value)]) {
            Ok(outcome @ crate::write::WriteOutcome::SideFile { .. }) => {
                self.warn(edit::describe_short(&outcome, key.name()))
            }
            Ok(_) => {
                let title = pv.project.pieces[index].title.clone();
                self.info(format!("{title}: {}.", keys::set_message(key, value)));
            }
            Err(e) => self.warn(e.to_string()),
        }
    }
}

impl WorkspaceView {
    fn load(root: PathBuf, dead_letters: bool) -> WorkspaceView {
        let report = report::workspace_report(&root);
        let rows = report::tree_rows(&report.projects, dead_letters);
        let mut ws = WorkspaceView {
            root,
            report,
            dead_letters,
            rows,
            state: TableState::default(),
            columns: 1,
            top_band: 0,
            board: board::Scroll::default(),
        };
        ws.select_first();
        ws
    }

    fn reload(&mut self) {
        let selected = self.selected_root();
        *self = WorkspaceView::load(std::mem::take(&mut self.root), self.dead_letters);
        if let Some(root) = selected
            && let Some(row) = self.rows.iter().position(|r| {
                matches!(r, TreeRow::Project { index, .. } if self.report.projects[*index].root == root)
            })
        {
            self.state.select(Some(row));
        }
    }

    fn show_dead_letters(&mut self, show: bool) {
        self.dead_letters = show;
        self.update_rows();
    }

    /// Lays the rows out again, keeping the selection, or the next project if it's now hidden.
    pub(super) fn update_rows(&mut self) {
        let selected = self.selected_index().unwrap_or(0);
        self.rows = report::tree_rows(&self.report.projects, self.dead_letters);
        let next = self
            .rows
            .iter()
            .position(|r| matches!(r, TreeRow::Project { index, .. } if *index >= selected));
        match next {
            Some(row) => self.state.select(Some(row)),
            None => self.select_last(),
        }
    }

    fn is_project_row(&self, row: usize) -> bool {
        matches!(self.rows.get(row), Some(TreeRow::Project { .. }))
    }

    fn select_first(&mut self) {
        self.state
            .select((0..self.rows.len()).find(|&r| self.is_project_row(r)));
    }

    fn select_last(&mut self) {
        self.state
            .select((0..self.rows.len()).rev().find(|&r| self.is_project_row(r)));
    }

    /// Moves to the next project row in `dir`, skipping folder rows.
    fn step(&mut self, dir: isize) {
        let Some(cur) = self.state.selected() else {
            return;
        };
        let mut r = cur as isize;
        loop {
            r += dir;
            if r < 0 || r as usize >= self.rows.len() {
                return;
            }
            if self.is_project_row(r as usize) {
                self.state.select(Some(r as usize));
                return;
            }
        }
    }

    /// Moves to the nearest strip of cards in `dir`, staying in the same column if it can.
    fn step_band(&mut self, dir: isize) {
        let cards: Vec<Vec<usize>> = projects::bands(self, self.columns)
            .into_iter()
            .filter_map(|band| match band {
                projects::Band::Cards(rows) => Some(rows),
                projects::Band::Folder(_) => None,
            })
            .collect();
        let selected = self.state.selected();
        let find = |(at, rows): (usize, &Vec<usize>)| {
            let slot = rows.iter().position(|r| Some(*r) == selected)?;
            Some((at, slot))
        };
        if let Some((at, slot)) = cards.iter().enumerate().find_map(find)
            && let Some(rows) = at.checked_add_signed(dir).and_then(|at| cards.get(at))
        {
            self.state.select(Some(rows[slot.min(rows.len() - 1)]));
        }
    }

    fn selected_index(&self) -> Option<usize> {
        match self.rows.get(self.state.selected()?)? {
            TreeRow::Project { index, .. } => Some(*index),
            TreeRow::Folder { .. } => None,
        }
    }

    pub(super) fn selected(&self) -> Option<&ProjectSummary> {
        self.report.projects.get(self.selected_index()?)
    }

    pub(super) fn selected_mut(&mut self) -> Option<&mut ProjectSummary> {
        let index = self.selected_index()?;
        self.report.projects.get_mut(index)
    }

    fn selected_root(&self) -> Option<PathBuf> {
        self.selected().map(|p| p.root.clone())
    }
}

impl ProjectView {
    fn new(project: Project) -> ProjectView {
        let mut view = ProjectView {
            project,
            state: TableState::default(),
            matter: false,
            columns: 1,
            top_row: 0,
            board: board::Scroll::default(),
        };
        view.select_near(0);
        view
    }

    /// The pieces on show: all of them, or all but the front and back matter, which come first
    /// and last.
    pub(super) fn visible(&self) -> Range<usize> {
        if self.matter {
            0..self.project.pieces.len()
        } else {
            self.project.range(Part::Body)
        }
    }

    /// Selects piece `index`, or the nearest one on show.
    fn select_near(&mut self, index: usize) {
        let visible = self.visible();
        let last = visible.clone().next_back();
        self.state
            .select(last.map(|last| index.clamp(visible.start, last)));
    }

    /// Selects piece `index`, showing the front and back matter if it's there.
    pub(super) fn reveal(&mut self, index: usize) {
        self.matter |= !self.visible().contains(&index);
        self.select_near(index);
    }

    fn show_matter(&mut self, show: bool) {
        self.matter = show;
        let selected = self.state.selected();
        self.select_near(selected.unwrap_or(self.project.range(Part::Body).start));
    }

    /// Moves `by` cards. Going down into a short last row lands on its last card.
    fn step_card(&mut self, by: isize) {
        let Some(cur) = self.state.selected() else {
            return;
        };
        let visible = self.visible();
        let (cur, len) = (cur - visible.start, visible.len());
        let across = self.columns.max(1);
        let next = match cur.checked_add_signed(by) {
            Some(next) if next < len => next,
            _ if by > 1 && cur / across < (len - 1) / across => len - 1,
            _ => return,
        };
        self.state.select(Some(visible.start + next));
    }

    fn step(&mut self, dir: isize) {
        let current = self.state.selected().unwrap_or(0);
        self.select_near(current.saturating_add_signed(dir));
    }
}
