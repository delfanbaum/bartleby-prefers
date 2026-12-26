//! The selected piece laid out to read.

use ansi_to_tui::IntoText;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Stylize;
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Paragraph};

use super::edit_loop::Action;
use super::{App, ProjectView, Screen};
use crate::report;

/// The widest a line of prose gets, however wide the terminal is.
const COLUMN: u16 = 80;

#[derive(Debug, Default)]
pub(crate) struct Preview {
    pub scroll: usize,
    pub line_numbers: bool,
    /// The rows the text had on screen last time. Set by drawing, and used to page.
    pub page: usize,
}

impl App {
    pub(super) fn handle_preview_key(&mut self, key: KeyEvent) {
        let (Some(Screen::Preview(view)), Some(pv)) = (self.screen.as_mut(), self.project.as_mut())
        else {
            return;
        };
        // Drawing stops the scroll at the end of the text.
        let page = view.page.saturating_sub(1).max(1);
        // Vim's paging keys. No other key does anything with `ctrl` held.
        if key.modifiers.contains(KeyModifiers::CONTROL) {
            let half = (view.page / 2).max(1);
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
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('p') => self.screen = None,
            KeyCode::Down | KeyCode::Char('j') => view.scroll = view.scroll.saturating_add(1),
            KeyCode::Up | KeyCode::Char('k') => view.scroll = view.scroll.saturating_sub(1),
            KeyCode::PageDown | KeyCode::Char(' ') => {
                view.scroll = view.scroll.saturating_add(page)
            }
            KeyCode::PageUp | KeyCode::Char('b') => view.scroll = view.scroll.saturating_sub(page),
            KeyCode::Home | KeyCode::Char('g') => view.scroll = 0,
            KeyCode::End | KeyCode::Char('G') => view.scroll = usize::MAX,
            KeyCode::Char('#') => view.line_numbers = !view.line_numbers,
            KeyCode::Right | KeyCode::Char('l') => {
                view.scroll = 0;
                pv.step(1);
            }
            KeyCode::Left | KeyCode::Char('h') => {
                view.scroll = 0;
                pv.step(-1);
            }
            KeyCode::Char('e') => {
                if let Some(i) = pv.state.selected() {
                    self.action = Some(Action::EditPiece(i));
                }
            }
            _ => {}
        }
    }
}

/// The piece's text, or why there is none to show.
fn rendered(pv: &ProjectView, index: usize, width: u16, line_numbers: bool) -> Text<'static> {
    let piece = &pv.project.pieces[index];
    let result = std::fs::read_to_string(&piece.path)
        .map_err(|e| format!("cannot read {}: {e}", piece.file))
        .and_then(|source| {
            let format = pv.project.format();
            format.preview(&piece.path, &source, width.into(), line_numbers)
        })
        .and_then(|text| text.into_text().map_err(|e| e.to_string()));
    result.unwrap_or_else(|e| Text::from(Line::from(e).red()))
}

/// Draws the preview in `area`, leaving the line below it to the caller.
pub(super) fn draw(frame: &mut Frame, area: Rect, pv: &ProjectView, view: &mut Preview) {
    let Some(index) = pv.state.selected() else {
        return;
    };
    let piece = &pv.project.pieces[index];
    let [header, body, status] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Min(0),
        Constraint::Length(1),
    ])
    .areas(area);

    let mut title = vec![
        Span::from(format!(" {}", piece.title)).bold(),
        format!("  ·  {}", piece.status).into(),
    ];
    if let Some(words) = piece.words {
        title.push(format!("  ·  {}", report::count_against(words, piece.target)).into());
    }
    frame.render_widget(
        Paragraph::new(Line::from(title)).block(Block::new().borders(Borders::BOTTOM)),
        header,
    );

    // A column in the middle, with a margin even on a narrow screen.
    let width = body.width.saturating_sub(4).clamp(1, COLUMN);
    let column = Rect {
        x: body.x + body.width.saturating_sub(width) / 2,
        width: width.min(body.width),
        ..body
    };
    let mut text = rendered(pv, index, column.width, view.line_numbers);
    view.page = column.height.into();
    let furthest = text.lines.len().saturating_sub(view.page);
    view.scroll = view.scroll.min(furthest);
    let end = text.lines.len().min(view.scroll + view.page);
    let shown: Vec<Line> = text.lines.drain(view.scroll..end).collect();
    frame.render_widget(Paragraph::new(shown), column);

    let place = match (view.scroll, furthest) {
        (_, 0) => "all".to_string(),
        (0, _) => "top".to_string(),
        (at, last) if at == last => "end".to_string(),
        (at, last) => format!("{}%", at * 100 / last),
    };
    frame.render_widget(
        Paragraph::new(Line::from(format!(" {}", piece.file)).dim()),
        status,
    );
    frame.render_widget(
        Paragraph::new(Line::from(format!("{place} ")).right_aligned().dim()),
        status,
    );
}

pub(super) const KEYS: &str =
    "j/k scroll · ctrl-f/b page · # line numbers · ←/→ piece · e edit · esc back";
