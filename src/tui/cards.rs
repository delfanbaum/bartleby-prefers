//! The project view as a grid of cards, in the manifest's order, left to right and then down.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Paragraph, Wrap};

use super::ProjectView;
use super::ui::{status_style, week_of};
use crate::progress::Progress;
use crate::project::Piece;
use crate::report;
use crate::status::Statuses;

const WIDTH: u16 = 32;
const HEIGHT: u16 = 11;
pub(super) const GAP: u16 = 2;

/// How many cards `width` wide fit across `area`: always at least one.
pub(super) fn columns(area: Rect, width: u16) -> usize {
    usize::from((area.width + GAP) / (width + GAP)).max(1)
}

/// The box of a card, with a double border if it's `selected`, and the area inside it.
pub(super) fn card(
    frame: &mut Frame,
    area: Rect,
    title: Vec<Span<'static>>,
    border: Style,
    selected: bool,
    dim: bool,
) -> Rect {
    let mut plain = Style::reset();
    if dim {
        plain = plain.add_modifier(Modifier::DIM);
    }
    let mut block = Block::bordered()
        .border_style(border)
        .title(Line::from(title).style(plain))
        .padding(ratatui::widgets::Padding::horizontal(1));
    if selected {
        block = block
            .border_type(BorderType::Double)
            .border_style(border.add_modifier(Modifier::BOLD));
    }
    if dim {
        block = block.style(Style::new().add_modifier(Modifier::DIM));
    }
    let inner = block.inner(area);
    frame.render_widget(block, area);
    inner
}

pub(super) fn draw(frame: &mut Frame, area: Rect, pv: &mut ProjectView, progress: &Progress) {
    let across = columns(area, WIDTH);
    let down = usize::from(area.height / HEIGHT).max(1);
    let visible = pv.visible();
    let rows = visible.len().div_ceil(across);
    let selected = pv.state.selected().unwrap_or(visible.start);
    // Scroll just far enough to show the selected card, and leave no empty rows at the end.
    let row = (selected - visible.start) / across;
    pv.columns = across;
    pv.top_row = pv
        .top_row
        .clamp(row.saturating_sub(down - 1), row)
        .min(rows.saturating_sub(down));

    let shown = visible
        .clone()
        .skip(pv.top_row * across)
        .take(down * across);
    for (slot, i) in shown.enumerate() {
        let piece = &pv.project.pieces[i];
        let card = Rect {
            x: area.x + (slot % across) as u16 * (WIDTH + GAP),
            y: area.y + (slot / across) as u16 * HEIGHT,
            width: WIDTH,
            height: HEIGHT,
        }
        .intersection(area);
        draw_card(
            frame,
            card,
            &pv.project.number(i),
            piece,
            &pv.project.manifest.statuses,
            week_of(progress, &piece.file),
            i == selected,
        );
    }

    // Say what's off the screen, if there's a spare line to say it in.
    let below = visible.len().saturating_sub((pv.top_row + down) * across);
    let used = down as u16 * HEIGHT;
    if below > 0 && area.height > used {
        let line = Rect {
            y: area.y + used,
            height: 1,
            ..area
        };
        frame.render_widget(Paragraph::new(format!(" {below} more below").dim()), line);
    }
}

/// ` 3  ! Tide `, with the mark only if it has a problem.
pub(super) fn piece_title(number: &str, piece: &Piece) -> Vec<Span<'static>> {
    let mut title = vec![Span::from(format!(" {number}  "))];
    if !piece.problems.is_empty() {
        title.push("! ".red().bold());
    }
    title.push(format!("{} ", piece.title).bold());
    title
}

/// `█████░░░░░`
pub(super) fn bar(words: usize, target: u64) -> String {
    let filled = (words as f64 / target as f64 * 10.0).round().min(10.0) as usize;
    format!("{}{}", "█".repeat(filled), "░".repeat(10 - filled))
}

fn draw_card(
    frame: &mut Frame,
    area: Rect,
    number: &str,
    piece: &Piece,
    statuses: &Statuses,
    week: Option<i64>,
    selected: bool,
) {
    let (status, style) = match &piece.unknown_status {
        Some(raw) => (format!("{raw}?"), Style::new().red()),
        None => (
            piece.status.clone(),
            status_style(
                statuses.position(&piece.status).unwrap_or(0),
                statuses.len(),
            ),
        ),
    };
    let title = piece_title(number, piece);
    let inner = card(frame, area, title, style, selected, piece.excluded);

    let [description, _, next, _, state, words] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Length(1),
        Constraint::Length(2),
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(1),
    ])
    .areas(inner);
    let wrapped = |text: String| Paragraph::new(text).wrap(Wrap { trim: true });
    frame.render_widget(
        wrapped(piece.description.clone().unwrap_or_default()),
        description,
    );
    if let Some(note) = &piece.next_note {
        frame.render_widget(wrapped(format!("next: {note}")), next);
    }

    let label = if piece.excluded {
        "excluded · status: "
    } else {
        "status: "
    };
    let line = Line::from(vec![Span::raw(label), Span::styled(status, style)]);
    frame.render_widget(Paragraph::new(line), state);
    if let Some(week) = week {
        frame.render_widget(
            Paragraph::new(Line::from(report::signed(week)).right_aligned()),
            state,
        );
    }
    let count = match (piece.words, piece.target) {
        (None, _) => "-".to_string(),
        (Some(w), Some(t)) if t > 0 => format!(
            "{}  {} / {}",
            bar(w, t),
            report::thousands(w),
            report::thousands(t as usize)
        ),
        (Some(w), _) => report::thousands(w),
    };
    frame.render_widget(Paragraph::new(count), words);
}
