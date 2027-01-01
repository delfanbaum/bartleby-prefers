//! The selected piece laid out to read, with a panel of what is known about it beside it.

use ansi_to_tui::IntoText;
use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Stylize;
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Block, Borders, Paragraph};

use super::detail::{self, Target};
use super::edit_loop::Action;
use super::{App, ProjectView, Screen};
use crate::report;
use crate::word::Word;

/// The widest a line of prose gets, however wide the terminal is.
const COLUMN: u16 = 80;
/// The widest the panel gets.
const PANEL: u16 = 38;
/// Below this width the panel and the text take turns.
const SIDE_BY_SIDE: u16 = 80;

#[derive(Debug, Default)]
pub(crate) struct Preview {
    pub scroll: usize,
    pub line_numbers: bool,
    /// The rows the text had on screen last time. Set by drawing, and used to page.
    pub page: usize,
    /// Whether the panel is showing, and whether keys go to it.
    pub panel: bool,
    pub focus_panel: bool,
    /// What is picked in the panel, among what it showed last time.
    pub selected: usize,
    pub list_scroll: usize,
    /// Whether the panel shows every "next time" note, or only the newest.
    pub older_notes: bool,
    pub(super) targets: Vec<Target>,
    /// The source before the place to bring to the top the next time the text is drawn.
    pub jump: Option<String>,
}

impl Preview {
    /// A preview with the panel open and ready to pick from.
    pub(super) fn with_panel() -> Self {
        Preview {
            panel: true,
            focus_panel: true,
            ..Self::default()
        }
    }

    /// Back to the top of everything, as for another piece.
    fn rewind(&mut self) {
        self.scroll = 0;
        self.selected = 0;
        self.list_scroll = 0;
        self.older_notes = false;
        self.targets.clear();
    }
}

impl App {
    pub(super) fn handle_preview_key(&mut self, key: KeyEvent) {
        let (Some(Screen::Preview(view)), Some(pv)) = (self.screen.as_mut(), self.project.as_mut())
        else {
            return;
        };
        // Drawing stops the scroll at the end of the text.
        let page = view.page.saturating_sub(1).max(1);
        let half = (view.page / 2).max(1);
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        // Vim's paging keys. No other key does anything with `ctrl` held.
        let paging = match key.code {
            KeyCode::Char('f') if ctrl => Some((page, true)),
            KeyCode::Char('b') if ctrl => Some((page, false)),
            KeyCode::Char('d') if ctrl => Some((half, true)),
            KeyCode::Char('u') if ctrl => Some((half, false)),
            _ if ctrl => return,
            KeyCode::PageDown => Some((page, true)),
            KeyCode::PageUp => Some((page, false)),
            _ => None,
        };
        // How far to move, down or up, in whatever has the keys.
        let moving = paging.or(match key.code {
            KeyCode::Down | KeyCode::Char('j') => Some((1, true)),
            KeyCode::Up | KeyCode::Char('k') => Some((1, false)),
            KeyCode::Home | KeyCode::Char('g') => Some((usize::MAX, false)),
            KeyCode::End | KeyCode::Char('G') => Some((usize::MAX, true)),
            KeyCode::Char(' ') if !view.focus_panel => Some((page, true)),
            KeyCode::Char('b') if !view.focus_panel => Some((page, false)),
            _ => None,
        });
        if let Some((by, down)) = moving {
            let at = if view.focus_panel {
                &mut view.selected
            } else {
                &mut view.scroll
            };
            *at = if down {
                at.saturating_add(by)
            } else {
                at.saturating_sub(by)
            };
            if view.focus_panel {
                view.selected = view.selected.min(view.targets.len().saturating_sub(1));
            }
            return;
        }
        match key.code {
            KeyCode::Char('q') => self.quit = true,
            KeyCode::Esc | KeyCode::Backspace | KeyCode::Char('p') => self.screen = None,
            KeyCode::Char('#') => view.line_numbers = !view.line_numbers,
            KeyCode::Char('i') => {
                view.panel = !view.panel;
                view.focus_panel = view.panel;
            }
            KeyCode::Tab | KeyCode::BackTab => view.focus_panel = view.panel && !view.focus_panel,
            KeyCode::Right | KeyCode::Char('l') => {
                view.rewind();
                pv.step(1);
            }
            KeyCode::Left | KeyCode::Char('h') => {
                view.rewind();
                pv.step(-1);
            }
            KeyCode::Char('c') => {
                if let Some(i) = pv.state.selected() {
                    // The note's line goes, so what's picked may not be there any more.
                    if self.clear_note(i)
                        && let Some(Screen::Preview(view)) = &mut self.screen
                    {
                        view.selected = 0;
                    }
                }
            }
            KeyCode::Char('e') => {
                if let Some(i) = pv.state.selected() {
                    self.action = Some(Action::EditPiece(i));
                }
            }
            KeyCode::Enter if view.focus_panel => match view.targets.get(view.selected) {
                Some(Target::Section(before)) => view.jump = Some(before.clone()),
                Some(Target::Include(file)) => {
                    self.action = Some(Action::OpenItem {
                        file: file.clone(),
                        line: 1,
                    });
                }
                Some(Target::Todo(item)) => {
                    self.action = Some(Action::OpenItem {
                        file: item.file.clone(),
                        line: item.line,
                    });
                }
                Some(Target::OlderNotes) => view.older_notes = !view.older_notes,
                Some(Target::Note) | None => {}
            },
            KeyCode::Char(' ') if view.focus_panel => {
                if let Some(Target::Todo(item)) = view.targets.get(view.selected) {
                    let item = item.clone();
                    self.tick_item(item);
                }
            }
            _ => {}
        }
    }
}

/// The piece's text from `source`, or why there is none to show.
fn rendered(
    pv: &ProjectView,
    index: usize,
    source: &str,
    width: u16,
    line_numbers: bool,
) -> Result<Text<'static>, String> {
    let piece = &pv.project.pieces[index];
    pv.project
        .format()
        .preview(
            &piece.path,
            source,
            &pv.project.manifest.attributes,
            width.into(),
            line_numbers,
        )?
        .into_text()
        .map_err(|e| e.to_string())
}

/// The row of `text` where what follows `before` in the source starts showing: how far `text`
/// agrees with what `before` renders as.
fn row_of(
    pv: &ProjectView,
    index: usize,
    before: &str,
    text: &Text,
    width: u16,
    line_numbers: bool,
) -> usize {
    let Ok(before) = rendered(pv, index, before, width, line_numbers) else {
        return 0;
    };
    let same = text.lines.iter().zip(&before.lines);
    let mut row = same.take_while(|(a, b)| a == b).count();
    while text.lines.get(row).is_some_and(|l| l.width() == 0) {
        row += 1;
    }
    row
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

    let narrow = area.width < SIDE_BY_SIDE;
    // On a narrow screen, a jump has to show the text it goes to.
    if narrow && view.jump.is_some() {
        view.focus_panel = false;
    }
    let body = if !view.panel || (narrow && !view.focus_panel) {
        body
    } else if narrow {
        detail::draw(frame, body, pv, index, view);
        view.page = body.height.into();
        draw_status(frame, status, &piece.file, "");
        return;
    } else {
        let [left, right] = Layout::horizontal([
            Constraint::Length(PANEL.min(body.width * 2 / 5)),
            Constraint::Min(0),
        ])
        .areas(body);
        let border = Block::new().borders(Borders::RIGHT);
        let inner = border.inner(left);
        frame.render_widget(border, left);
        detail::draw(frame, inner, pv, index, view);
        right
    };

    // A column in the middle, with a margin even on a narrow screen.
    let width = body.width.saturating_sub(4).clamp(1, COLUMN);
    let column = Rect {
        x: body.x + body.width.saturating_sub(width) / 2,
        width: width.min(body.width),
        ..body
    };
    let source = std::fs::read_to_string(&piece.path)
        .map_err(|e| format!("cannot read {}: {e}", piece.file));
    let mut text = source
        .as_ref()
        .map_err(Clone::clone)
        .and_then(|s| rendered(pv, index, s, column.width, view.line_numbers))
        .unwrap_or_else(|e| Text::from(Line::from(e).red()));
    if let Some(before) = view.jump.take() {
        view.scroll = row_of(pv, index, &before, &text, column.width, view.line_numbers);
    }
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
    draw_status(frame, status, &piece.file, &place);
}

fn draw_status(frame: &mut Frame, area: Rect, file: &str, place: &str) {
    frame.render_widget(Paragraph::new(Line::from(format!(" {file}")).dim()), area);
    frame.render_widget(
        Paragraph::new(Line::from(format!("{place} ")).right_aligned().dim()),
        area,
    );
}

/// The keys to show, which depend on where they go.
pub(super) fn keys(view: &Preview, word: &Word) -> String {
    let word = &word.one;
    if view.focus_panel {
        format!(
            "j/k pick · enter go · c clear note · space tick · tab text · i hide · ←/→ {word} · esc back"
        )
    } else {
        format!("ctrl-f/b page · i details · # numbers · ←/→ {word} · e edit · esc back")
    }
}
