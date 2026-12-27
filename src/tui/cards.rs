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
const GAP: u16 = 2;

pub(super) fn draw(frame: &mut Frame, area: Rect, pv: &mut ProjectView, progress: &Progress) {
    let across = usize::from((area.width + GAP) / (WIDTH + GAP)).max(1);
    let down = usize::from(area.height / HEIGHT).max(1);
    let rows = pv.project.pieces.len().div_ceil(across);
    let selected = pv.state.selected().unwrap_or(0);
    // Scroll just far enough to show the selected card, and leave no empty rows at the end.
    let row = selected / across;
    pv.columns = across;
    pv.top_row = pv
        .top_row
        .clamp(row.saturating_sub(down - 1), row)
        .min(rows.saturating_sub(down));

    let shown = pv
        .project
        .pieces
        .iter()
        .enumerate()
        .skip(pv.top_row * across)
        .take(down * across);
    for (slot, (i, piece)) in shown.enumerate() {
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
            i,
            piece,
            &pv.project.manifest.statuses,
            week_of(progress, &piece.file),
            i == selected,
        );
    }

    // Say what's off the screen, if there's a spare line to say it in.
    let below = pv
        .project
        .pieces
        .len()
        .saturating_sub((pv.top_row + down) * across);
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

/// `█████░░░░░`
fn bar(words: usize, target: u64) -> String {
    let filled = (words as f64 / target as f64 * 10.0).round().min(10.0) as usize;
    format!("{}{}", "█".repeat(filled), "░".repeat(10 - filled))
}

fn draw_card(
    frame: &mut Frame,
    area: Rect,
    i: usize,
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
    let number = if piece.excluded {
        "x".to_string()
    } else {
        (i + 1).to_string()
    };
    let mut title = vec![Span::from(format!(" {number}  "))];
    if !piece.problems.is_empty() {
        title.push("! ".red().bold());
    }
    title.push(format!("{} ", piece.title).bold());

    let mut block = Block::bordered()
        .border_style(style)
        .title(Line::from(title).style(Style::reset()))
        .padding(ratatui::widgets::Padding::horizontal(1));
    if selected {
        block = block
            .border_type(BorderType::Double)
            .border_style(style.add_modifier(Modifier::BOLD));
    }
    if piece.excluded {
        block = block.style(Style::new().add_modifier(Modifier::DIM));
    }
    let inner = block.inner(area);
    frame.render_widget(block, area);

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
