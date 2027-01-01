//! The project's notes and to-dos, side by side.

use std::path::Path;

use ansi_to_tui::IntoText;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

use super::edit_loop::Action;
use super::field::Field;
use super::{App, Modal, ProjectView, Screen};
use crate::edit;
use crate::notes::{self, Item, Note, Report};
use crate::word::Word;
use crate::write::WriteOutcome;

/// Below this width the to-dos go under the notes.
const SIDE_BY_SIDE: u16 = 80;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Pane {
    Notes,
    #[default]
    Todos,
}

#[derive(Debug, Default)]
pub(crate) struct NotesView {
    /// Read again after every key, as the files may have changed.
    report: Report,
    focus: Pane,
    /// The to-do picked, among those shown.
    selected: usize,
    scroll: usize,
    list_scroll: usize,
    page: usize,
    /// The piece that was selected when the view opened, which `f` narrows to.
    about: Option<String>,
    narrowed: bool,
    show_done: bool,
}

impl NotesView {
    pub(super) fn new(about: Option<String>) -> Self {
        NotesView {
            about,
            ..Self::default()
        }
    }

    fn only(&self) -> Option<&str> {
        self.about.as_deref().filter(|_| self.narrowed)
    }

    fn shown(&self) -> Vec<&Item> {
        let only = self.only();
        self.report
            .todos
            .iter()
            .filter(|t| self.show_done || !t.done)
            .filter(|t| only.is_none() || t.piece.as_deref() == only)
            .collect()
    }

    /// Reads the notes again, keeping the same to-do picked if it's still shown.
    pub(super) fn load(&mut self, pv: &ProjectView) -> anyhow::Result<()> {
        let picked = self
            .shown()
            .get(self.selected)
            .map(|t| (t.file.clone(), t.text.clone()));
        self.report = notes::report(&pv.project)?;
        let shown = self.shown();
        let found = picked
            .and_then(|(file, text)| shown.iter().position(|t| t.file == file && t.text == text));
        let last = shown.len().saturating_sub(1);
        self.selected = found.unwrap_or(self.selected).min(last);
        Ok(())
    }
}

impl App {
    pub(super) fn open_notes(&mut self) {
        let Some(pv) = self.project.as_ref() else {
            return;
        };
        let about = pv
            .state
            .selected()
            .and_then(|i| pv.project.pieces.get(i))
            .map(|p| p.file.clone());
        self.screen = Some(Screen::Notes(NotesView::new(about)));
    }

    /// Brings the notes view up to date, if it's the one on screen.
    pub(super) fn refresh_notes(&mut self) {
        let (Some(Screen::Notes(view)), Some(pv)) = (self.screen.as_mut(), self.project.as_ref())
        else {
            return;
        };
        if let Err(e) = view.load(pv) {
            self.warn(format!("{e:#}"));
        }
    }

    pub(super) fn handle_notes_key(&mut self, key: KeyEvent) {
        let Some(Screen::Notes(view)) = self.screen.as_mut() else {
            return;
        };
        let page = view.page.saturating_sub(1).max(1);
        let last = view.shown().len().saturating_sub(1);
        let on_notes = view.focus == Pane::Notes;
        // Vim's paging keys, in whichever pane has the focus. No other key does anything with
        // `ctrl` held.
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            let half = (view.page / 2).max(1);
            let (by, down) = match key.code {
                KeyCode::Char('f') => (page, true),
                KeyCode::Char('b') => (page, false),
                KeyCode::Char('d') => (half, true),
                KeyCode::Char('u') => (half, false),
                _ => return,
            };
            match (on_notes, down) {
                (true, true) => view.scroll = view.scroll.saturating_add(by),
                (true, false) => view.scroll = view.scroll.saturating_sub(by),
                (false, true) => view.selected = view.selected.saturating_add(by).min(last),
                (false, false) => view.selected = view.selected.saturating_sub(by),
            }
            return;
        }
        match key.code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('n') => self.screen = None,
            KeyCode::Tab | KeyCode::BackTab => {
                view.focus = if on_notes { Pane::Todos } else { Pane::Notes };
            }
            KeyCode::Down | KeyCode::Char('j') if on_notes => {
                view.scroll = view.scroll.saturating_add(1)
            }
            KeyCode::Up | KeyCode::Char('k') if on_notes => {
                view.scroll = view.scroll.saturating_sub(1)
            }
            KeyCode::PageDown | KeyCode::Char(' ') if on_notes => {
                view.scroll = view.scroll.saturating_add(page)
            }
            KeyCode::PageUp if on_notes => view.scroll = view.scroll.saturating_sub(page),
            KeyCode::Down | KeyCode::Char('j') => view.selected = (view.selected + 1).min(last),
            KeyCode::Up | KeyCode::Char('k') => view.selected = view.selected.saturating_sub(1),
            KeyCode::Home | KeyCode::Char('g') if on_notes => view.scroll = 0,
            KeyCode::End | KeyCode::Char('G') if on_notes => view.scroll = usize::MAX,
            KeyCode::Home | KeyCode::Char('g') => view.selected = 0,
            KeyCode::End | KeyCode::Char('G') => view.selected = last,
            KeyCode::Char(' ') => self.tick(),
            KeyCode::Char('f') => {
                view.narrowed = !view.narrowed && view.about.is_some();
                view.selected = 0;
                view.scroll = 0;
            }
            KeyCode::Char('d') => view.show_done = !view.show_done,
            KeyCode::Char(c @ ('a' | 'o')) => {
                self.modal = Some(Modal::Jot {
                    todo: c == 'a',
                    field: Field::default(),
                })
            }
            KeyCode::Char('E') => self.action = Some(Action::EditNotes),
            KeyCode::Enter if on_notes => self.action = Some(Action::EditNotes),
            KeyCode::Enter => {
                if let Some(item) = view.shown().get(view.selected) {
                    self.action = Some(Action::OpenItem {
                        file: item.file.clone(),
                        line: item.line,
                    });
                }
            }
            _ => {}
        }
    }

    /// Checks off the picked to-do.
    fn tick(&mut self) {
        let Some(Screen::Notes(view)) = self.screen.as_ref() else {
            return;
        };
        let Some(item) = view.shown().get(view.selected).map(|t| (*t).clone()) else {
            return;
        };
        self.tick_item(item);
    }

    pub(super) fn tick_item(&mut self, item: Item) {
        let Some(pv) = self.project.as_ref() else {
            return;
        };
        if item.number.is_none() {
            let word = self.piece_word().one;
            return self.info(format!(
                "This one is a comment: remove it from the {word} to clear it."
            ));
        }
        if item.done {
            return self.info("Already done. To reopen it, edit the notes file.");
        }
        // Find it again, in case the file has changed since it was shown.
        let number = notes::report(&pv.project).map(|report| {
            let same = |t: &&Item| !t.done && t.piece == item.piece && t.text == item.text;
            let mut matches = report.todos.iter().filter(same);
            let first = matches.clone().next();
            matches
                .find(|t| t.line == item.line)
                .or(first)
                .and_then(|t| t.number)
        });
        let done = match number {
            Ok(Some(number)) => notes::complete(&pv.project, number),
            Ok(None) => return self.warn("That to-do has changed; nothing was ticked."),
            Err(e) => Err(e),
        };
        match done {
            Ok((outcome, _)) => self.saved(&outcome, "to-do", "Done."),
            Err(e) => self.warn(format!("{e:#}")),
        }
    }

    pub(super) fn handle_jot_key(&mut self, key: KeyEvent) {
        let Some(Modal::Jot { todo, field }) = self.modal.as_mut() else {
            return;
        };
        match key.code {
            KeyCode::Esc => self.modal = None,
            KeyCode::Enter => {
                let (todo, text) = (*todo, field.text().trim().to_string());
                self.modal = None;
                if !text.is_empty() {
                    self.jot(todo, &text);
                }
            }
            _ => field.handle_key(key),
        }
    }

    fn jot(&mut self, todo: bool, text: &str) {
        let (Some(Screen::Notes(view)), Some(pv)) = (self.screen.as_ref(), self.project.as_ref())
        else {
            return;
        };
        let (result, what) = if todo {
            (notes::add_todo(&pv.project, text, view.only()), "to-do")
        } else {
            (notes::add_note(&pv.project, text), "note")
        };
        match result {
            Ok(outcome) => {
                self.saved(&outcome, what, "Added.");
                if todo {
                    self.pick_newest_todo();
                }
            }
            Err(e) => self.warn(format!("{e:#}")),
        }
    }

    /// Picks the last to-do in the notes file, which is where a new one goes.
    fn pick_newest_todo(&mut self) {
        self.refresh_notes();
        let Some(Screen::Notes(view)) = self.screen.as_mut() else {
            return;
        };
        if let Some(i) = view.shown().iter().rposition(|t| t.number.is_some()) {
            view.selected = i;
            view.focus = Pane::Todos;
        }
    }

    fn saved(&mut self, outcome: &WriteOutcome, what: &str, said: &str) {
        if matches!(outcome, WriteOutcome::SideFile { .. }) {
            self.warn(edit::describe_short(outcome, what));
        } else {
            self.info(said);
        }
    }
}

/// `text` broken into lines of at most `width` columns, at spaces where it can be.
pub(super) fn wrap(text: &str, width: usize) -> Vec<String> {
    let width = width.max(2);
    let fits = |s: &str| Line::from(s).width() <= width;
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut().expect("there is always a line");
        let joined = if line.is_empty() {
            word.to_string()
        } else {
            format!("{line} {word}")
        };
        if fits(&joined) {
            *line = joined;
            continue;
        }
        if !line.is_empty() {
            lines.push(String::new());
        }
        for c in word.chars() {
            let line = lines.last_mut().expect("there is always a line");
            line.push(c);
            if !fits(line) {
                line.pop();
                lines.push(c.to_string());
            }
        }
    }
    lines
}

/// The Notes section laid out, then the newest "next time" note of the project and each piece.
fn notes_lines(pv: &ProjectView, view: &NotesView, width: u16) -> Vec<Line<'static>> {
    let mut lines: Vec<Line> = Vec::new();
    if view.report.notes.trim().is_empty() {
        lines.push(Line::from("No notes yet. o adds one.").dim());
    } else {
        let path = pv.project.root.join(pv.project.manifest.notes_file());
        let format = pv.project.format();
        let text = format
            .preview(
                Path::new(&path),
                &view.report.notes,
                &[],
                width.into(),
                false,
            )
            .and_then(|t| t.into_text().map_err(|e| e.to_string()));
        match text {
            Ok(text) => lines.extend(text.lines),
            // Without a preview, the notes are shown as written.
            Err(_) => {
                let written = view.report.notes.lines();
                lines.extend(written.flat_map(|l| wrap(l, width.into())).map(Line::from));
            }
        }
    }
    let pieces = pv.project.pieces.iter();
    let pieces = pieces
        .filter(|p| view.only().is_none_or(|file| p.file == file))
        .filter_map(|p| Some((&p.title, p.next_note.as_ref()?)));
    // The project's own comes first.
    let whole = Note::current(&pv.project.notes).filter(|_| view.only().is_none());
    let whole = whole.map(|note| (&pv.project.title, &note.text));
    let next: Vec<_> = whole.into_iter().chain(pieces).collect();
    if !next.is_empty() {
        lines.push(Line::default());
        lines.push(Line::from("Next time").green().bold());
        for (title, note) in next {
            lines.push(Line::default());
            lines.extend(
                wrap(title, width.into())
                    .into_iter()
                    .map(|l| Line::from(l).bold()),
            );
            let indented = wrap(note, usize::from(width).saturating_sub(2));
            lines.extend(indented.into_iter().map(|l| Line::from(format!("  {l}"))));
        }
    }
    lines
}

/// The to-dos as lines, and the lines the picked one takes.
fn todo_lines(view: &NotesView, width: u16) -> (Vec<Line<'static>>, (usize, usize)) {
    let mut lines = Vec::new();
    let mut picked = (0, 0);
    for (i, item) in view.shown().into_iter().enumerate() {
        let on = i == view.selected && view.focus == Pane::Todos;
        let start = lines.len();
        let mark = match (item.number, item.done) {
            (None, _) => "··· ",
            (Some(_), true) => "[x] ",
            (Some(_), false) => "[ ] ",
        };
        let bar = if on { "▌" } else { " " };
        let room = usize::from(width).saturating_sub(5);
        for (n, part) in wrap(&item.text, room).into_iter().enumerate() {
            let lead = if n == 0 { mark } else { "    " };
            let mut text = Span::from(part);
            if on {
                text = text.bold();
            }
            if item.done {
                text = text.dim();
            }
            lines.push(Line::from(vec![bar.cyan(), Span::from(lead), text]));
        }
        let place = if item.number.is_none() {
            Some(format!("{}:{}", item.file, item.line))
        } else {
            item.piece.clone()
        };
        if let Some(place) = place {
            for part in wrap(&place, room) {
                lines.push(Line::from(vec![
                    bar.cyan(),
                    Span::from(format!("    {part}")).dim(),
                ]));
            }
        }
        if i == view.selected {
            picked = (start, lines.len());
        }
    }
    if lines.is_empty() {
        lines.push(Line::from(" Nothing to do. a adds one.").dim());
    }
    (lines, picked)
}

fn heading(text: String, focused: bool) -> Line<'static> {
    let line = Line::from(text);
    if focused {
        line.bold().reversed()
    } else {
        line.dim()
    }
}

/// Draws the view in `area`, leaving the line below it to the caller.
pub(super) fn draw(frame: &mut Frame, area: Rect, pv: &ProjectView, view: &mut NotesView) {
    let [header, body] = Layout::vertical([Constraint::Length(2), Constraint::Min(0)]).areas(area);
    let mut title = vec![
        Span::from(format!(" {}", pv.project.title)).bold(),
        "  ·  notes".into(),
    ];
    if let Some(file) = view.only() {
        let piece = pv.project.pieces.iter().find(|p| p.file == file);
        let name = piece.map_or(file, |p| p.title.as_str());
        title.push(format!("  ·  only {name}").yellow());
    }
    frame.render_widget(
        Paragraph::new(Line::from(title)).block(Block::new().borders(Borders::BOTTOM)),
        header,
    );

    let (left, right, edge) = if body.width >= SIDE_BY_SIDE {
        let [left, right] =
            Layout::horizontal([Constraint::Percentage(55), Constraint::Min(0)]).areas(body);
        (left, right, Borders::LEFT)
    } else {
        let [top, bottom] =
            Layout::vertical([Constraint::Percentage(50), Constraint::Min(0)]).areas(body);
        (top, bottom, Borders::TOP)
    };
    let border = Block::new().borders(edge);
    let inner = border.inner(right);
    frame.render_widget(border, right);

    let pane = |area: Rect| {
        let [title, text] =
            Layout::vertical([Constraint::Length(2), Constraint::Min(0)]).areas(area);
        let title = Rect {
            x: title.x + 1,
            width: title.width.saturating_sub(2),
            height: title.height.min(1),
            ..title
        };
        let text = Rect {
            x: text.x + 1,
            width: text.width.saturating_sub(2),
            ..text
        };
        (title, text)
    };

    let (title, text) = pane(left);
    let name = heading(" Notes ".to_string(), view.focus == Pane::Notes);
    let width = name.width() as u16;
    frame.render_widget(
        Paragraph::new(name),
        Rect {
            width: width.min(title.width),
            ..title
        },
    );
    let mut lines = notes_lines(pv, view, text.width);
    view.page = text.height.into();
    view.scroll = view.scroll.min(lines.len().saturating_sub(view.page));
    let end = lines.len().min(view.scroll + view.page);
    let shown: Vec<Line> = lines.drain(view.scroll..end).collect();
    frame.render_widget(Paragraph::new(shown), text);

    let (title, text) = pane(inner);
    let open = view.shown().iter().filter(|t| !t.done).count();
    let name = heading(format!(" To-dos  {open} open "), view.focus == Pane::Todos);
    let width = name.width() as u16;
    frame.render_widget(
        Paragraph::new(name),
        Rect {
            width: width.min(title.width),
            ..title
        },
    );
    let (mut lines, (start, end)) = todo_lines(view, text.width);
    let height = usize::from(text.height);
    // Scroll only as far as it takes to show the picked one.
    view.list_scroll = view
        .list_scroll
        .max(end.saturating_sub(height))
        .min(start)
        .min(lines.len().saturating_sub(height));
    let last = lines.len().min(view.list_scroll + height);
    let shown: Vec<Line> = lines.drain(view.list_scroll..last).collect();
    frame.render_widget(Paragraph::new(shown), text);
}

pub(super) fn keys(word: &Word) -> String {
    format!(
        "tab pane · space tick · a to-do · o note · enter open · f this {} · d done · esc back",
        word.one
    )
}
