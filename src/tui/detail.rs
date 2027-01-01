//! The panel beside a preview: what the piece is, its sections, its notes and its to-dos.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Stylize;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::ProjectView;
use super::notes_view::wrap;
use super::preview::Preview;
use crate::notes::{self, Item, Note};
use crate::report;

/// Something in the panel that can be picked.
#[derive(Debug, Clone)]
pub(super) enum Target {
    /// A section, by the source that comes before it.
    Section(String),
    /// A file the piece includes, relative to the project root.
    Include(String),
    Note,
    /// The line that shows or hides the older notes.
    OlderNotes,
    Todo(Item),
}

struct Panel {
    width: usize,
    lines: Vec<Line<'static>>,
    targets: Vec<Target>,
    /// The lines the picked one takes.
    picked: (usize, usize),
    selected: usize,
    focused: bool,
}

impl Panel {
    fn heading(&mut self, text: String) {
        if !self.lines.is_empty() {
            self.lines.push(Line::default());
        }
        self.lines.push(Line::from(text).green().bold());
    }

    fn text(&mut self, text: &str) {
        let wrapped = wrap(text, self.width.saturating_sub(1));
        self.lines
            .extend(wrapped.into_iter().map(|l| Line::from(format!(" {l}"))));
    }

    fn note(&mut self, note: &Note) {
        let lines = wrap(&note.text, self.width.saturating_sub(3));
        let lines = lines.into_iter().enumerate();
        let lines = lines.map(|(n, l)| format!("{} {l}", if n == 0 { "-" } else { " " }));
        let date = note.date.map(|date| format!("  {date}"));
        self.item(Target::Note, lines.collect(), date.into_iter().collect());
    }

    /// Adds something to pick: `first` after the bar on its first line, and `rest` below,
    /// dimmed.
    fn item(&mut self, target: Target, first: Vec<String>, rest: Vec<String>) {
        let on = self.focused && self.targets.len() == self.selected;
        let start = self.lines.len();
        let bar = || Span::from(if on { "▌" } else { " " }).cyan();
        for part in first {
            let part = Span::from(part);
            let part = if on { part.bold() } else { part };
            self.lines.push(Line::from(vec![bar(), part]));
        }
        for part in rest {
            self.lines
                .push(Line::from(vec![bar(), Span::from(part).dim()]));
        }
        if self.targets.len() == self.selected {
            self.picked = (start, self.lines.len());
        }
        self.targets.push(target);
    }
}

fn build(pv: &ProjectView, index: usize, view: &Preview, width: usize) -> Panel {
    let piece = &pv.project.pieces[index];
    let mut panel = Panel {
        width,
        lines: Vec::new(),
        targets: Vec::new(),
        picked: (0, 0),
        selected: view.selected,
        focused: view.focus_panel,
    };
    if let Some(description) = &piece.description {
        panel.text(description);
    }
    let room = width.saturating_sub(1);

    let source = std::fs::read_to_string(&piece.path).unwrap_or_default();
    let sections =
        pv.project
            .format()
            .sections(&piece.path, &source, &pv.project.manifest.attributes);
    if !sections.is_empty() {
        panel.heading("Sections".to_string());
    }
    for (n, section) in sections.iter().enumerate() {
        let lead = format!("{:>2}  line {}", n + 1, section.line);
        let words = report::thousands(section.words);
        let gap = room.saturating_sub(lead.len() + words.len() + 1).max(1);
        let first = format!("{lead}{}{words}", " ".repeat(gap));
        // A heading names the section; without one, its first words do.
        let name = section.title.as_deref().unwrap_or(&section.opening);
        let name = cut(name, room.saturating_sub(4));
        let name = format!("    {name}");
        let rest = if section.title.is_some() {
            (vec![first, name], Vec::new())
        } else {
            (vec![first], vec![name])
        };
        let mut rest = rest;
        if let Some(file) = &section.file {
            rest.1
                .push(format!("    in {}", cut(file, room.saturating_sub(7))));
        }
        panel.item(Target::Section(section.before.clone()), rest.0, rest.1);
    }

    if !piece.includes.is_empty() {
        panel.heading("Includes".to_string());
    }
    for file in &piece.includes {
        let lines = wrap(file, room).into_iter().collect();
        panel.item(Target::Include(file.clone()), lines, Vec::new());
    }

    // Once cleared, every note is an older one. The entries that cleared them aren't notes.
    let current = Note::current(&piece.notes);
    let mut older: Vec<&Note> = piece
        .notes
        .iter()
        .filter(|n| n.text != Note::DONE)
        .collect();
    if current.is_some() {
        older.pop();
    }
    if current.is_some() || !older.is_empty() {
        panel.heading("Next time".to_string());
        if let Some(note) = current {
            panel.note(note);
        }
        if !older.is_empty() {
            let arrow = if view.older_notes { "▾" } else { "▸" };
            let line = format!("{arrow} {} older", older.len());
            panel.item(Target::OlderNotes, Vec::new(), vec![line]);
        }
        if view.older_notes {
            older.iter().rev().for_each(|note| panel.note(note));
        }
    }

    let todos: Vec<Item> = notes::report(&pv.project)
        .map(|r| r.todos)
        .unwrap_or_default()
        .into_iter()
        .filter(|t| !t.done && t.piece.as_deref() == Some(piece.file.as_str()))
        .collect();
    if !todos.is_empty() {
        panel.heading(format!("To-dos  {} open", todos.len()));
    }
    for item in todos {
        let mark = if item.number.is_some() {
            "[ ] "
        } else {
            "··· "
        };
        let lines = wrap(&item.text, room.saturating_sub(4));
        let lines = lines.into_iter().enumerate();
        let lines = lines.map(|(n, l)| format!("{}{l}", if n == 0 { mark } else { "    " }));
        let lines = lines.collect();
        panel.item(Target::Todo(item), lines, Vec::new());
    }
    if panel.lines.is_empty() {
        panel.text(&format!(
            "Nothing noted about this {} yet.",
            pv.project.manifest.piece_word.one
        ));
    }
    panel
}

/// The start of `text`, with an ellipsis if there's more than fits.
fn cut(text: &str, room: usize) -> String {
    let lines = wrap(text, room.saturating_sub(1).max(2));
    match lines.as_slice() {
        [only] => only.clone(),
        [first, ..] => format!("{first}…"),
        [] => String::new(),
    }
}

/// Draws the panel in `area`, and notes what can be picked in it.
pub(super) fn draw(
    frame: &mut Frame,
    area: Rect,
    pv: &ProjectView,
    index: usize,
    view: &mut Preview,
) {
    let width = usize::from(area.width);
    let mut panel = build(pv, index, view, width);
    // The piece may have changed so that there is less to pick than there was.
    let last = panel.targets.len().saturating_sub(1);
    if view.selected > last {
        view.selected = last;
        panel = build(pv, index, view, width);
    }
    let height = usize::from(area.height);
    let (start, end) = panel.picked;
    // Scroll only as far as it takes to show the picked one. The first one brings the top back.
    view.list_scroll = if view.selected == 0 {
        0
    } else {
        view.list_scroll
            .max(end.saturating_sub(height))
            .min(start)
            .min(panel.lines.len().saturating_sub(height))
    };
    let until = panel.lines.len().min(view.list_scroll + height);
    let shown: Vec<Line> = panel.lines.drain(view.list_scroll..until).collect();
    frame.render_widget(Paragraph::new(shown), area);
    view.targets = panel.targets;
}
