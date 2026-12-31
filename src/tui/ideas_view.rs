//! The ideas list, with the picked one laid out to read beside it, and starting one as a project
//! or part of one.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitStatus;

use ansi_to_tui::IntoText;
use anyhow::{Context, Result};
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Stylize;
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, List, ListState, Paragraph};

use super::edit_loop::Action;
use super::field::Field;
use super::ui::{dialog, draw_prompt};
use super::{App, Modal, Screen};
use crate::edit;
use crate::history;
use crate::ideas::{self, Becomes, Idea};
use crate::init;
use crate::project::Project;
use crate::settings;
use crate::write::WriteOutcome;

/// Below this width there's only the list.
const SIDE_BY_SIDE: u16 = 80;
/// The widest the list gets beside the text.
const LIST: u16 = 44;
/// The widest a line of prose gets.
const COLUMN: u16 = 80;

#[derive(Debug, Default)]
pub(crate) struct IdeasView {
    ideas: Vec<Idea>,
    state: ListState,
    show_retired: bool,
    /// How far down the text is scrolled, and the rows it had on screen. Set by drawing.
    scroll: usize,
    page: usize,
}

impl IdeasView {
    fn picked(&self) -> Option<&Idea> {
        self.ideas.get(self.state.selected()?)
    }

    fn select(&mut self, index: usize) {
        let last = self.ideas.len().checked_sub(1);
        let index = last.map(|last| index.min(last));
        if index != self.state.selected() {
            self.scroll = 0;
        }
        self.state.select(index);
    }

    /// Reads the folder again, staying on `keep` if it's still listed.
    fn load(&mut self, keep: Option<&Path>) -> Result<()> {
        self.ideas = ideas::list(self.show_retired)?;
        let found = keep.and_then(|path| self.ideas.iter().position(|i| i.path == path));
        let at = found.or(self.state.selected()).unwrap_or(0);
        self.select(at);
        Ok(())
    }
}

/// Where a started idea can go.
#[derive(Debug, Clone)]
pub(crate) struct Choice {
    label: String,
    /// The project's folder, or `None` for a new one.
    root: Option<PathBuf>,
}

/// A dialog of the ideas list.
pub(crate) enum IdeaModal {
    /// The title of a new one.
    New(Field),
    /// A paragraph to add.
    Append(Field),
    /// Which project to start it in.
    Where { choices: Vec<Choice>, picked: usize },
    /// The folder of a new project.
    Folder(Field),
    /// Whether it becomes a piece or a sketch in the project at `root`, which is made first if
    /// it's `new`.
    Becomes { root: PathBuf, new: bool },
}

impl App {
    pub(super) fn open_ideas(&mut self) {
        let mut view = IdeasView::default();
        match view.load(None) {
            Ok(()) => self.screen = Some(Screen::Ideas(view)),
            Err(e) => self.warn(format!("{e:#}")),
        }
    }

    fn ideas_view(&mut self) -> Option<&mut IdeasView> {
        match self.screen.as_mut() {
            Some(Screen::Ideas(view)) => Some(view),
            _ => None,
        }
    }

    fn reload_ideas(&mut self, keep: Option<&Path>) {
        if let Some(view) = self.ideas_view()
            && let Err(e) = view.load(keep)
        {
            self.warn(format!("{e:#}"));
        }
    }

    pub(super) fn handle_ideas_key(&mut self, key: KeyEvent) {
        let Some(view) = self.ideas_view() else {
            return;
        };
        let at = view.state.selected().unwrap_or(0);
        // Vim's paging keys move the text.
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            let (page, half) = (view.page.saturating_sub(1).max(1), (view.page / 2).max(1));
            match key.code {
                KeyCode::Char('f') => view.scroll = view.scroll.saturating_add(page),
                KeyCode::Char('b') => view.scroll = view.scroll.saturating_sub(page),
                KeyCode::Char('d') => view.scroll = view.scroll.saturating_add(half),
                KeyCode::Char('u') => view.scroll = view.scroll.saturating_sub(half),
                _ => {}
            }
            return;
        }
        match key.code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('I') => {
                self.screen = None;
                // A project may have gained a piece.
                if let Some(ws) = self.workspace.as_mut() {
                    ws.reload();
                }
            }
            KeyCode::Down | KeyCode::Char('j') => view.select(at.saturating_add(1)),
            KeyCode::Up | KeyCode::Char('k') => view.select(at.saturating_sub(1)),
            KeyCode::Home | KeyCode::Char('g') => view.select(0),
            KeyCode::End | KeyCode::Char('G') => view.select(usize::MAX),
            KeyCode::PageDown | KeyCode::Char(' ') => {
                view.scroll = view.scroll.saturating_add(view.page.max(1))
            }
            KeyCode::PageUp => view.scroll = view.scroll.saturating_sub(view.page.max(1)),
            KeyCode::Char('D') => {
                view.show_retired = !view.show_retired;
                let keep = view.picked().map(|i| i.path.clone());
                self.reload_ideas(keep.as_deref());
            }
            KeyCode::Char('r') => {
                let keep = view.picked().map(|i| i.path.clone());
                self.reload_ideas(keep.as_deref());
                self.info("Reloaded.");
            }
            KeyCode::Char('e') | KeyCode::Enter => {
                if let Some(idea) = view.picked() {
                    self.action = Some(Action::EditIdea(idea.path.clone()));
                }
            }
            KeyCode::Char('a') => self.modal = Some(Modal::Idea(IdeaModal::New(Field::default()))),
            KeyCode::Char('o') => {
                if self.live_idea().is_some() {
                    self.modal = Some(Modal::Idea(IdeaModal::Append(Field::default())));
                }
            }
            KeyCode::Char('x') => self.toggle_retired(),
            KeyCode::Char('s') => self.ask_where(),
            KeyCode::Char('?') => self.modal = Some(Modal::Help),
            _ => {}
        }
    }

    /// The picked idea, if it isn't retired.
    fn live_idea(&mut self) -> Option<Idea> {
        let idea = self.ideas_view()?.picked()?.clone();
        if idea.retired {
            self.info("It's retired: x brings it back.");
            return None;
        }
        Some(idea)
    }

    fn toggle_retired(&mut self) {
        let Some(idea) = self.ideas_view().and_then(|v| v.picked().cloned()) else {
            return;
        };
        let (done, said) = if idea.retired {
            (ideas::revive(&idea), "brought back")
        } else {
            (ideas::retire(&idea), "retired (D shows or hides them)")
        };
        match done {
            Ok(to) => {
                // Stays on it if it's still listed, or else on its neighbor.
                self.reload_ideas(Some(&to));
                self.info(format!("{}: {said}.", idea.title));
            }
            Err(e) => self.warn(format!("{e:#}")),
        }
    }

    /// The projects an idea can go into: the one that's open, or else the workspace's.
    fn choices(&self) -> Vec<Choice> {
        let mut choices: Vec<Choice> = match (&self.project, &self.workspace) {
            (Some(pv), _) => vec![Choice {
                label: pv.project.title.clone(),
                root: Some(pv.project.root.clone()),
            }],
            (None, Some(ws)) => ws
                .report
                .projects
                .iter()
                .filter(|p| !p.dead_letter && p.error.is_none())
                .map(|p| Choice {
                    label: format!("{}  ({})", p.title, p.path),
                    root: Some(p.root.clone()),
                })
                .collect(),
            (None, None) => Vec::new(),
        };
        choices.insert(
            0,
            Choice {
                label: "A new project".to_string(),
                root: None,
            },
        );
        choices
    }

    fn ask_where(&mut self) {
        if self.live_idea().is_none() {
            return;
        }
        let choices = self.choices();
        // The open project is the likely one.
        let picked = usize::from(self.project.is_some());
        self.modal = Some(Modal::Idea(IdeaModal::Where { choices, picked }));
    }

    /// Where the folder of a new project is made from.
    fn new_project_base(&self) -> Option<PathBuf> {
        match (&self.workspace, &self.project) {
            (Some(ws), _) => Some(ws.root.clone()),
            // Beside the project bart was started in.
            (None, Some(pv)) => pv.project.root.parent().map(Path::to_path_buf),
            (None, None) => None,
        }
    }

    pub(super) fn handle_idea_modal_key(&mut self, key: KeyEvent) {
        if key.code == KeyCode::Esc {
            self.modal = None;
            return;
        }
        let Some(Modal::Idea(modal)) = self.modal.as_mut() else {
            return;
        };
        match modal {
            IdeaModal::New(field) if key.code == KeyCode::Enter => {
                let title = field.text().trim().to_string();
                self.modal = None;
                if !title.is_empty() {
                    match ideas::create(&title, "", history::today()) {
                        Ok(path) => {
                            self.reload_ideas(Some(&path));
                            self.info(format!("{title}: jotted down. e writes more."));
                        }
                        Err(e) => self.warn(format!("{e:#}")),
                    }
                }
            }
            IdeaModal::Append(field) if key.code == KeyCode::Enter => {
                let text = field.text().trim().to_string();
                self.modal = None;
                let Some(idea) = self.live_idea() else {
                    return;
                };
                if text.is_empty() {
                    return;
                }
                match ideas::append(&idea, &text, history::today()) {
                    Ok(outcome @ WriteOutcome::SideFile { .. }) => {
                        self.warn(edit::describe_short(&outcome, "text"))
                    }
                    Ok(_) => {
                        self.reload_ideas(Some(&idea.path));
                        self.info(format!("{}: added.", idea.title));
                    }
                    Err(e) => self.warn(format!("{e:#}")),
                }
            }
            IdeaModal::New(field) | IdeaModal::Append(field) => field.handle_key(key),
            IdeaModal::Where { choices, picked } => match key.code {
                KeyCode::Down | KeyCode::Char('j') => {
                    *picked = (*picked + 1).min(choices.len() - 1)
                }
                KeyCode::Up | KeyCode::Char('k') => *picked = picked.saturating_sub(1),
                KeyCode::Enter => {
                    let next = match choices[*picked].root.clone() {
                        Some(root) => IdeaModal::Becomes { root, new: false },
                        None => {
                            let name = self
                                .ideas_view()
                                .and_then(|v| v.picked())
                                .and_then(|i| i.path.file_stem())
                                .map(|s| s.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            IdeaModal::Folder(Field::new(name))
                        }
                    };
                    self.modal = Some(Modal::Idea(next));
                }
                _ => {}
            },
            IdeaModal::Folder(field) if key.code == KeyCode::Enter => {
                let folder = field.text().trim().to_string();
                if !folder.is_empty() {
                    self.choose_folder(&folder);
                }
            }
            IdeaModal::Folder(field) => field.handle_key(key),
            IdeaModal::Becomes { root, new } => {
                let becomes = match key.code {
                    KeyCode::Char('p') => Becomes::Piece,
                    KeyCode::Char('s') => Becomes::Sketch,
                    _ => return,
                };
                let (root, new) = (root.clone(), *new);
                self.modal = None;
                if new && let Err(e) = self.make_project(&root) {
                    return self.warn(format!("{e:#}"));
                }
                self.start_idea(&root, becomes);
            }
        }
    }

    /// Moves on if a project can be made in `folder`. If not, it stays in its dialog to be
    /// changed.
    fn choose_folder(&mut self, folder: &str) {
        let Some(base) = self.new_project_base() else {
            return;
        };
        let root = base.join(folder);
        match init::check_new(&root) {
            Ok(()) => {
                self.modal = Some(Modal::Idea(IdeaModal::Becomes { root, new: true }));
            }
            Err(e) => self.warn(format!("{e:#}")),
        }
    }

    /// Makes a project in `dir`, titled after the picked idea and in its format.
    fn make_project(&mut self, dir: &Path) -> Result<()> {
        let idea = self.live_idea().context("no idea is picked")?;
        ideas::check_closed(&idea)?;
        let format = ideas::format_of(&idea.path).context("that isn't an idea")?;
        let setup = init::Setup {
            format: Some(format.name().to_string()),
            kind: None,
            target: None,
            front: init::Front {
                title: Some(idea.title.clone()),
                author: settings::get().author.clone(),
            },
            exclude: Vec::new(),
        };
        init::create_project(dir, &setup)?;
        Ok(())
    }

    fn start_idea(&mut self, root: &Path, becomes: Becomes) {
        let Some(idea) = self.live_idea() else {
            return;
        };
        let done = Project::load(root)
            .map_err(anyhow::Error::from)
            .and_then(|mut project| {
                let started = ideas::start(&mut project, &idea, becomes)?;
                Ok((started, project.title.clone()))
            });
        match done {
            Ok((started, title)) => {
                self.reload_ideas(None);
                // The open project has changed, if that's where it went.
                if let Some(pv) = self.project.as_mut()
                    && pv.project.root == root
                    && let Ok(project) = Project::load(root)
                {
                    pv.replace(project, pv.state.selected());
                }
                if let Some(ws) = self.workspace.as_mut() {
                    ws.reload();
                }
                match &started.manifest {
                    Some(outcome @ WriteOutcome::SideFile { .. }) => {
                        self.warn(edit::describe_short(outcome, "list of pieces"))
                    }
                    _ => self.info(format!(
                        "Moved {} to {title}: {}.",
                        idea.title, started.file
                    )),
                }
            }
            Err(e) => self.warn(format!("{e:#}")),
        }
    }

    /// Opens an idea in the editor, and dates it if it was changed.
    pub(super) fn edit_idea(
        &mut self,
        path: &Path,
        open: impl FnOnce(&Path) -> Result<ExitStatus>,
    ) {
        let before = fs::read(path).ok();
        let status = open(path);
        if fs::read(path).ok() != before
            && let Err(e) = ideas::touch(path, history::today())
        {
            self.warn(format!("{e:#}"));
        }
        // It's the most recent now, and stays picked.
        self.reload_ideas(Some(path));
        if let Err(e) = status {
            self.warn(format!("{e:#}"));
        }
    }
}

/// Draws the list in `area`, leaving the line below it to the caller.
pub(super) fn draw(frame: &mut Frame, area: Rect, view: &mut IdeasView) {
    let [header, body] = Layout::vertical([Constraint::Length(2), Constraint::Min(0)]).areas(area);
    let live = view.ideas.iter().filter(|i| !i.retired).count();
    let mut title = vec![
        Span::from(" bart").bold(),
        format!("  ·  ideas  {live}").into(),
    ];
    if view.show_retired {
        let retired = view.ideas.len() - live;
        title.push(format!("  ·  {retired} retired shown").dim());
    }
    frame.render_widget(
        Paragraph::new(Line::from(title)).block(Block::new().borders(Borders::BOTTOM)),
        header,
    );

    if view.ideas.is_empty() {
        frame.render_widget(
            Paragraph::new(" No ideas yet. a jots one down.").dim(),
            body,
        );
        return;
    }
    let (list, text) = if body.width >= SIDE_BY_SIDE {
        let width = LIST.min(body.width * 2 / 5);
        let [list, text] =
            Layout::horizontal([Constraint::Length(width), Constraint::Min(0)]).areas(body);
        (list, Some(text))
    } else {
        (body, None)
    };

    let items = view.ideas.iter().map(|idea| {
        let day = match idea.updated {
            Some(d) if d.year() == history::today().year() => {
                format!("{:02}-{:02}", d.month(), d.day())
            }
            Some(d) => d.to_string(),
            None => String::new(),
        };
        let line = Line::from(vec![
            Span::from(format!("{day:<6}")).dim(),
            Span::from(idea.title.clone()),
        ]);
        if idea.retired { line.dim() } else { line }
    });
    let widget = List::new(items.collect::<Vec<_>>())
        .highlight_symbol("▌ ")
        .highlight_spacing(ratatui::widgets::HighlightSpacing::Always);
    frame.render_stateful_widget(widget, list, &mut view.state);

    let Some(area) = text else {
        return;
    };
    let border = Block::new().borders(Borders::LEFT);
    let inner = border.inner(area);
    frame.render_widget(border, area);
    let inner = Rect {
        x: inner.x + 1,
        width: inner.width.saturating_sub(2).min(COLUMN),
        ..inner
    };
    let text = view
        .picked()
        .map(|i| laid_out(&i.path, inner.width))
        .unwrap_or_default();
    view.page = inner.height.into();
    view.scroll = view.scroll.min(text.lines.len().saturating_sub(view.page));
    let shown: Vec<Line> = text
        .lines
        .into_iter()
        .skip(view.scroll)
        .take(view.page)
        .collect();
    frame.render_widget(Paragraph::new(shown), inner);
}

/// The idea laid out to read, or why it can't be.
fn laid_out(path: &Path, width: u16) -> Text<'static> {
    let text = ideas::format_of(path)
        .context("that isn't an idea")
        .and_then(|format| {
            let source = fs::read_to_string(path)?;
            format
                .preview(path, &source, &[], width.into(), false)
                .and_then(|t| t.into_text().map_err(|e| e.to_string()))
                .map_err(anyhow::Error::msg)
        });
    text.unwrap_or_else(|e| Text::from(format!("{e:#}")))
}

pub(super) fn draw_modal(frame: &mut Frame, modal: &mut IdeaModal) {
    match modal {
        IdeaModal::New(field) => {
            let hint = "enter jot it down · esc cancel";
            draw_prompt(frame, "New idea: its title", field, 1, hint);
        }
        IdeaModal::Append(field) => {
            draw_prompt(
                frame,
                "Add to the idea",
                field,
                3,
                "enter save · esc cancel",
            );
        }
        IdeaModal::Folder(field) => {
            let hint = "enter make the project · esc cancel";
            draw_prompt(frame, "Folder for the new project", field, 1, hint);
        }
        IdeaModal::Where { choices, picked } => {
            let rows = (choices.len() as u16).min(12);
            let inner = dialog(frame, "Start it where?", 60, rows);
            let items = choices.iter().map(|c| c.label.clone());
            let widget = List::new(items).highlight_symbol("▌ ");
            let mut state = ListState::default().with_selected(Some(*picked));
            frame.render_stateful_widget(widget, inner, &mut state);
        }
        IdeaModal::Becomes { .. } => {
            let inner = dialog(frame, "What does it become?", 60, 3);
            let lines = vec![
                Line::from("p  a piece, listed last"),
                Line::from("s  raw material, in the sketches"),
                Line::from("esc cancel").dim(),
            ];
            frame.render_widget(Paragraph::new(lines), inner);
        }
    }
}

/// The keys, for the `?` list.
pub(super) const HELP: [(&str, &str); 13] = [
    ("j k", "move"),
    ("e enter", "edit the idea"),
    ("a", "jot down a new one"),
    ("o", "add a paragraph"),
    ("s", "start it: in a project, or a new one"),
    ("x", "retire it, or bring it back"),
    ("D", "show or hide the retired ones"),
    ("space", "page down the text"),
    ("ctrl-d u", "half a page down or up"),
    ("r", "reload"),
    ("esc I", "back"),
    ("?", "this list"),
    ("q", "quit"),
];

pub(super) fn footer() -> String {
    "e edit · a new · o add · s start · x retire · esc back · ? more".to_string()
}
