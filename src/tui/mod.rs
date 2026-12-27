//! The TUI: a workspace overview and a project view.

mod cards;
mod detail;
mod edit_loop;
mod field;
mod notes_view;
mod pieces;
mod preview;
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
use self::notes_view::NotesView;
use self::preview::Preview;

use crate::edit;
use crate::format::MetaKey;
use crate::manifest::{Part, Place};
use crate::project::Project;
use crate::report::{self, TreeRow, WorkspaceReport};
use crate::settings::{self, View};
use crate::workspace::Location;

pub fn run(location: Location) -> Result<()> {
    let mut app = App::new(location)?;
    ratatui::run(|terminal| app.run(terminal))
}

pub(crate) struct WorkspaceView {
    pub root: PathBuf,
    pub report: WorkspaceReport,
    pub rows: Vec<TreeRow>,
    pub state: TableState,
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
}

pub(crate) struct Input {
    pub key: MetaKey,
    pub piece: usize,
    pub field: Field,
}

/// What has the keyboard, besides the view itself.
pub(crate) enum Modal {
    /// Editing a description or target.
    Input(Input),
    /// Asking how an editing session went.
    Review(Review),
    /// Asking for the name of a piece to add.
    Add(Field),
    /// Typing a new to-do, or a new note.
    Jot { todo: bool, field: Field },
    /// The list of keys. Any key closes it.
    Help,
}

/// A view that takes the whole screen, over the project view.
pub(crate) enum Screen {
    Preview(Preview),
    Notes(NotesView),
}

pub(crate) struct Message {
    pub text: String,
    pub warn: bool,
}

pub(crate) struct App {
    /// `None` when bart was started inside a project.
    pub workspace: Option<WorkspaceView>,
    pub project: Option<ProjectView>,
    /// Whether projects show their pieces as cards instead of a table.
    pub cards: bool,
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
            cards: settings::get().view.unwrap_or_default() == View::Cards,
            modal: None,
            screen: None,
            action: None,
            message: None,
            quit: false,
        };
        match location {
            Location::Workspace(root) => app.workspace = Some(WorkspaceView::load(root)),
            Location::Project(root) => {
                app.project = Some(ProjectView::new(Project::load(&root)?));
            }
        }
        if let Some(warning) = settings::get().warnings.first() {
            app.warn(warning.clone());
        }
        Ok(app)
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
            Some(Modal::Add(_)) => return self.handle_add_key(key),
            Some(Modal::Jot { .. }) => return self.handle_jot_key(key),
            Some(Modal::Help) => {
                self.modal = None;
                return;
            }
            None => {}
        }
        self.message = None;
        if self.screen.is_some() {
            self.handle_screen_key(key);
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
            None => {}
        }
    }

    fn handle_workspace_key(&mut self, key: KeyEvent) {
        let Some(ws) = self.workspace.as_mut() else {
            return;
        };
        match key.code {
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
        let cards = self.cards;
        let Some(pv) = self.project.as_mut() else {
            return;
        };
        // In the grid, left and right move between cards, so only esc and backspace go back.
        if cards {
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
            KeyCode::Char('v') => self.cards = !cards,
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
            KeyCode::Char('s') => {
                if let Some(i) = pv.state.selected() {
                    let statuses = &pv.project.manifest.statuses;
                    let next = statuses.next(&pv.project.pieces[i].status).to_string();
                    self.set(i, MetaKey::Status, &next);
                }
            }
            KeyCode::Char(c @ '1'..='9') => {
                let index = (c as u8 - b'1') as usize;
                if let Some(i) = pv.state.selected()
                    && let Some(status) = pv.project.manifest.statuses.get(index)
                {
                    let status = status.to_string();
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
            KeyCode::Char('?') => self.modal = Some(Modal::Help),
            KeyCode::Char('a') => self.modal = Some(Modal::Add(Field::default())),
            KeyCode::Char('x') => self.toggle_excluded(),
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
        self.modal = Some(Modal::Input(Input {
            key,
            piece: i,
            field: Field::new(text),
        }));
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
                self.set(input.piece, input.key, input.field.text());
            }
            _ => input.field.handle_key(key),
        }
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
                self.info(format!("{title}: {} set.", key.name()));
            }
            Err(e) => self.warn(e.to_string()),
        }
    }
}

impl WorkspaceView {
    fn load(root: PathBuf) -> WorkspaceView {
        let report = report::workspace_report(&root);
        let rows = report::tree_rows(&report.projects);
        let mut ws = WorkspaceView {
            root,
            report,
            rows,
            state: TableState::default(),
        };
        ws.select_first();
        ws
    }

    fn reload(&mut self) {
        let selected = self.selected_root();
        *self = WorkspaceView::load(std::mem::take(&mut self.root));
        if let Some(root) = selected
            && let Some(row) = self.rows.iter().position(|r| {
                matches!(r, TreeRow::Project { index, .. } if self.report.projects[*index].root == root)
            })
        {
            self.state.select(Some(row));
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

    fn selected_root(&self) -> Option<PathBuf> {
        match self.rows.get(self.state.selected()?)? {
            TreeRow::Project { index, .. } => Some(self.report.projects[*index].root.clone()),
            TreeRow::Folder { .. } => None,
        }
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
