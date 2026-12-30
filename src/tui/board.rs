//! The board: a column for each status, with a small card for each piece or project in it. The
//! project and workspace views share it.

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::cards::{self, GAP, bar, card};
use super::keys::status_choice;
use super::notes_view::wrap;
use super::projects;
use super::ui::{status_style, week_of};
use super::{App, ProjectView, WorkspaceView};
use crate::format::MetaKey;
use crate::progress::Progress;
use crate::report::{self, TreeRow};
use crate::settings::{ProjectsView, View};
use crate::status::Statuses;

/// The narrowest columns: three statuses of pieces, or the four of projects, fit in 80.
const PIECE_WIDTH: u16 = 24;
const PROJECT_WIDTH: u16 = 18;
const MAX_WIDTH: u16 = 48;
/// The heights of cards, borders included.
const PIECE_HEIGHT: u16 = 4;
const PROJECT_HEIGHT: u16 = 5;
/// The status's name and the line under it.
const HEADER: u16 = 2;

/// How far a board is scrolled. Set by drawing.
#[derive(Default)]
pub(crate) struct Scroll {
    /// The first column on screen.
    left: usize,
    /// The first card on screen in each column.
    tops: Vec<usize>,
}

impl Scroll {
    fn top(&self, column: usize) -> usize {
        self.tops.get(column).copied().unwrap_or(0)
    }
}

/// What's in each column, as indexes into the pieces or the workspace's rows.
type Columns = Vec<Vec<usize>>;

fn piece_columns(pv: &ProjectView) -> Columns {
    let statuses = &pv.project.manifest.statuses;
    let mut columns = vec![Vec::new(); statuses.len()];
    for i in pv.visible() {
        // An unknown status counts as the first.
        let status = &pv.project.pieces[i].status;
        columns[statuses.position(status).unwrap_or(0)].push(i);
    }
    columns
}

fn project_columns(ws: &WorkspaceView) -> Columns {
    let statuses = Statuses::of_projects();
    let mut columns = vec![Vec::new(); statuses.len()];
    for (row, tree) in ws.rows.iter().enumerate() {
        if let TreeRow::Project { index, .. } = tree {
            let status = ws.report.projects[*index].status.as_deref();
            let column = status.and_then(|s| statuses.position(s)).unwrap_or(0);
            columns[column].push(row);
        }
    }
    columns
}

/// The column of `item`, and its place in it.
fn find(columns: &Columns, item: usize) -> Option<(usize, usize)> {
    columns
        .iter()
        .enumerate()
        .find_map(|(c, items)| Some((c, items.iter().position(|i| *i == item)?)))
}

/// What's selected after a key that moves around the board, or `None` for any other key.
fn moved(columns: &Columns, scroll: &Scroll, selected: usize, key: KeyCode) -> Option<usize> {
    let (column, row) = find(columns, selected)?;
    let items = &columns[column];
    let across = |to: Option<usize>| match to {
        // Stay level on the screen, though the columns scroll separately.
        Some(to) => {
            let level = scroll.top(to) + row.saturating_sub(scroll.top(column));
            columns[to][level.min(columns[to].len() - 1)]
        }
        None => selected,
    };
    let full = |c: &usize| !columns[*c].is_empty();
    Some(match key {
        KeyCode::Left | KeyCode::Char('h') => across((0..column).rev().find(full)),
        KeyCode::Right | KeyCode::Char('l') => across((column + 1..columns.len()).find(full)),
        KeyCode::Up | KeyCode::Char('k') => items[row.saturating_sub(1)],
        KeyCode::Down | KeyCode::Char('j') => items[(row + 1).min(items.len() - 1)],
        KeyCode::Home | KeyCode::Char('g') => items[0],
        KeyCode::End | KeyCode::Char('G') => items[items.len() - 1],
        _ => return None,
    })
}

impl App {
    /// Handles the keys that work differently on a board. Returns whether `key` was one.
    pub(super) fn handle_board_key(&mut self, key: KeyCode) -> bool {
        let pieces = self.project.is_some();
        let (columns, scroll, state) = match (&mut self.project, &mut self.workspace) {
            (Some(pv), _) if self.view == View::Board => {
                (piece_columns(pv), &pv.board, &mut pv.state)
            }
            (None, Some(ws)) if self.projects_view == ProjectsView::Board => {
                (project_columns(ws), &ws.board, &mut ws.state)
            }
            _ => return false,
        };
        let shift = match key {
            KeyCode::Char('H') => -1,
            KeyCode::Char('L') => 1,
            KeyCode::Char('J' | 'K') if pieces => {
                let word = self.piece_word().many;
                self.info(format!(
                    "You can't reorder {word} on the board. Press v for the table."
                ));
                return true;
            }
            _ => {
                let to = state
                    .selected()
                    .and_then(|selected| moved(&columns, scroll, selected, key));
                if to.is_some() {
                    state.select(to);
                }
                return to.is_some();
            }
        };
        let selected = state.selected();
        if let Some(item) = selected
            && let Some((column, _)) = find(&columns, item)
            && let Some(to) = column.checked_add_signed(shift)
        {
            self.set_status_at(item, to);
        }
        true
    }

    /// Gives the selected piece or project the status in place `to`, if there is one.
    fn set_status_at(&mut self, item: usize, to: usize) {
        match &self.project {
            Some(pv) => {
                let status = pv.project.manifest.statuses.get(to).map(String::from);
                if let Some(status) = status {
                    self.set(item, MetaKey::Status, &status);
                }
            }
            None => {
                if let Some(status) = Statuses::of_projects().get(to) {
                    self.set_project(MetaKey::Status, status);
                }
            }
        }
    }
}

/// `left` and `right` at the two ends of a line, or only `left` if they don't both fit.
fn ends(mut left: Line<'static>, right: &str, width: usize) -> Line<'static> {
    let used = left.width() + Line::from(right).width();
    if !right.is_empty() && used < width {
        left.push_span(" ".repeat(width - used));
        left.push_span(right.to_string());
    }
    left
}

/// The first line of `text` wrapped to `width`, with a `…` if there's more.
fn first_line(text: &str, width: usize) -> Line<'static> {
    let lines = wrap(text, width).into_iter().map(Line::from).collect();
    projects::cut(lines, 1, width).remove(0)
}

struct Layout<'a> {
    statuses: &'a Statuses,
    /// For each column, how many it counts and what else its header says.
    heads: Vec<(usize, String)>,
    columns: Columns,
    min_width: u16,
    card_height: u16,
}

/// Draws the headers, and calls `draw_card` for each card on screen.
fn draw_board(
    frame: &mut Frame,
    area: Rect,
    board: &Layout,
    selected: Option<usize>,
    scroll: &mut Scroll,
    mut draw_card: impl FnMut(&mut Frame, Rect, usize),
) {
    let count = board.columns.len();
    let across = cards::columns(area, board.min_width).min(count);
    let gaps = GAP * (across as u16 - 1);
    let width = (area.width.saturating_sub(gaps) / across as u16).min(MAX_WIDTH);
    // One line is kept for saying what's off the screen.
    let room = area.height.saturating_sub(HEADER + 1);
    let down = usize::from(room / board.card_height).max(1);

    // Scroll just far enough to show the selected card, and leave no gaps at the ends.
    let at = selected.and_then(|item| find(&board.columns, item));
    if let Some((column, _)) = at {
        let first = (column + 1).saturating_sub(across);
        scroll.left = scroll.left.clamp(first, column);
    }
    scroll.left = scroll.left.min(count - across);
    scroll.tops.resize(count, 0);
    if let Some((column, row)) = at {
        let top = &mut scroll.tops[column];
        *top = (*top).clamp((row + 1).saturating_sub(down), row);
    }

    for slot in 0..across {
        let column = scroll.left + slot;
        let items = &board.columns[column];
        let top = scroll.tops[column].min(items.len().saturating_sub(down));
        scroll.tops[column] = top;
        let place = |y: u16, height: u16| {
            Rect {
                x: area.x + slot as u16 * (width + GAP),
                y: area.y + y,
                width,
                height,
            }
            .intersection(area)
        };

        let name = board.statuses.get(column).unwrap_or_default();
        let (name, style) = status_choice(column, name, count);
        let (n, right) = &board.heads[column];
        let mut head = vec![
            Span::styled(name, style.add_modifier(Modifier::BOLD)),
            Span::raw(format!(" {n}")),
        ];
        // There are more columns this way.
        if slot == 0 && column > 0 {
            head.insert(0, "‹ ".bold());
        }
        let more = slot + 1 == across && column + 1 < count;
        let right = format!("{right}{}", if more { " ›" } else { "" });
        let head = ends(Line::from(head), &right, usize::from(width));
        frame.render_widget(head, place(0, 1));
        let rule = Span::styled("━".repeat(usize::from(width)), style);
        frame.render_widget(rule, place(1, 1));

        for (i, item) in items.iter().skip(top).take(down).enumerate() {
            let y = HEADER + i as u16 * board.card_height;
            draw_card(frame, place(y, board.card_height), *item);
        }
        let below = items.len().saturating_sub(top + down);
        let hidden: Vec<String> = [(top, "above"), (below, "below")]
            .iter()
            .filter(|(n, _)| *n > 0)
            .map(|(n, side)| format!("{n} more {side}"))
            .collect();
        let y = HEADER + down as u16 * board.card_height;
        frame.render_widget(format!(" {}", hidden.join(" · ")).dim(), place(y, 1));
    }
}

pub(super) fn draw_pieces(
    frame: &mut Frame,
    area: Rect,
    pv: &mut ProjectView,
    progress: &Progress,
) {
    let statuses = &pv.project.manifest.statuses;
    let rollup = pv.project.rollup();
    let words = rollup.words_by_status.iter().map(|(_, n)| n);
    let board = Layout {
        statuses,
        heads: rollup
            .by_status
            .iter()
            .map(|(_, n)| n)
            .zip(words.map(report::thousands))
            .collect(),
        columns: piece_columns(pv),
        min_width: PIECE_WIDTH,
        card_height: PIECE_HEIGHT,
    };
    let selected = pv.state.selected();
    let project = &pv.project;
    draw_board(
        frame,
        area,
        &board,
        selected,
        &mut pv.board,
        |frame, area, i| {
            let piece = &project.pieces[i];
            let style = match &piece.unknown_status {
                Some(_) => Style::new().red(),
                None => {
                    let index = statuses.position(&piece.status).unwrap_or(0);
                    status_style(index, statuses.len())
                }
            };
            let title = cards::piece_title(&project.number(i), piece);
            let inner = card(
                frame,
                area,
                title,
                style,
                selected == Some(i),
                piece.excluded,
            );
            let width = usize::from(inner.width);
            let count = match (piece.words, piece.target) {
                (None, _) => "-".to_string(),
                (Some(w), Some(t)) if t > 0 => format!("{} {}", bar(w, t), report::thousands(w)),
                (Some(w), _) => report::thousands(w),
            };
            let week = week_of(progress, &piece.file).map(report::signed);
            let lines = vec![
                first_line(piece.description.as_deref().unwrap_or_default(), width),
                ends(Line::from(count), &week.unwrap_or_default(), width),
            ];
            frame.render_widget(Paragraph::new(lines), inner);
        },
    );
}

pub(super) fn draw_projects(frame: &mut Frame, area: Rect, ws: &mut WorkspaceView) {
    let columns = project_columns(ws);
    let board = Layout {
        statuses: &Statuses::of_projects(),
        heads: columns.iter().map(|c| (c.len(), String::new())).collect(),
        columns,
        min_width: PROJECT_WIDTH,
        card_height: PROJECT_HEIGHT,
    };
    let selected = ws.state.selected();
    let (rows, projects) = (&ws.rows, &ws.report.projects);
    draw_board(
        frame,
        area,
        &board,
        selected,
        &mut ws.board,
        |frame, area, row| {
            let TreeRow::Project { index, .. } = &rows[row] else {
                return;
            };
            let p = &projects[*index];
            let title = vec![format!(" {} ", p.title).bold()];
            let style = projects::border_style(p);
            let inner = card(
                frame,
                area,
                title,
                style,
                selected == Some(row),
                p.dead_letter,
            );
            let width = usize::from(inner.width);
            let folder = first_line(&projects::folder(&p.path), width).dim();
            let lines = match &p.error {
                Some(e) => vec![folder, first_line(&format!("error: {e}"), width).red()],
                None => {
                    let mut count = report::thousands(p.rollup.words);
                    if let Some(t) = p.target.filter(|t| *t > 0) {
                        let percent = (p.rollup.words as f64 / t as f64 * 100.0).round();
                        count = format!("{count} {percent}%");
                    }
                    let week = p.words_this_week.map(report::signed).unwrap_or_default();
                    let note = p.note.iter().flat_map(|n| projects::note_lines(n, width));
                    let mut lines = vec![folder, ends(Line::from(count), &week, width)];
                    lines.extend(projects::cut(note.collect(), 1, width));
                    lines
                }
            };
            frame.render_widget(Paragraph::new(lines), inner);
        },
    );
}
