use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Table};

use super::edit_loop::Review;
use super::{App, Modal, ProjectView, WorkspaceView};
use crate::format::MetaKey;
use crate::project::{Piece, Rollup};
use crate::report::{self, TreeRow};
use crate::status::Statuses;

pub(super) fn draw(frame: &mut Frame, app: &mut App) {
    // The panel after an editing session takes the place of the detail and footer lines.
    let reviewing = matches!(app.modal, Some(Modal::Review(_)));
    let [header, body, detail, footer] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(3),
        Constraint::Length(if reviewing { 0 } else { 2 }),
        Constraint::Length(if reviewing { 5 } else { 1 }),
    ])
    .areas(frame.area());

    if let Some(pv) = app.project.as_mut() {
        draw_project_header(frame, header, pv);
        draw_project(frame, body, pv);
        draw_piece_detail(frame, detail, pv);
    } else if let Some(ws) = app.workspace.as_mut() {
        draw_workspace_header(frame, header, ws);
        draw_workspace(frame, body, ws);
        draw_workspace_detail(frame, detail, ws);
    }
    match (&app.modal, &app.project) {
        (Some(Modal::Review(review)), Some(pv)) => draw_review(frame, footer, review, pv),
        _ => draw_footer(frame, footer, app),
    }
}

/// The end of `text` that fits in `width` columns, so that typing stays in view.
fn tail(text: &str, width: usize) -> &str {
    let mut start = 0;
    let mut rest = text;
    while Line::from(rest).width() > width {
        start += rest.chars().next().map_or(0, char::len_utf8);
        rest = &text[start..];
    }
    rest
}

/// One line of typing after `prompt`, with the cursor at its end.
fn draw_typing(frame: &mut Frame, area: Rect, prompt: &str, text: &str, hint: &str) {
    let used = Line::from(prompt).width();
    let shown = tail(text, (area.width as usize).saturating_sub(used + 1));
    let x = area.x + (used + Line::from(shown).width()) as u16;
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::from(prompt.to_string()).bold(),
            Span::from(shown.to_string()),
            format!("   {hint}").dim(),
        ])),
        area,
    );
    frame.set_cursor_position((x.min(area.right().saturating_sub(1)), area.y));
}

fn draw_review(frame: &mut Frame, area: Rect, review: &Review, pv: &ProjectView) {
    let block = Block::new().borders(Borders::TOP);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [summary, status, note, help] = Layout::vertical([Constraint::Length(1); 4]).areas(inner);

    let change = match review.change {
        Some(n) => format!("{} words this session", report::signed(n)),
        None => "words couldn't be counted".to_string(),
    };
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::from(review.title.clone()).bold(),
            format!(": {change}").into(),
        ])),
        summary,
    );

    let statuses = &pv.project.manifest.statuses;
    let mut choices = vec![Span::from("status  ").bold()];
    for (i, name) in statuses.iter().enumerate() {
        let style = status_style(i, statuses.len());
        let number = if i < 9 {
            format!("{} ", i + 1)
        } else {
            String::new()
        };
        choices.push(if i == review.status {
            Span::styled(
                format!("[{number}{name}]"),
                style.add_modifier(Modifier::BOLD),
            )
        } else {
            Span::styled(format!(" {number}{name} "), style)
        });
        choices.push(Span::from("  "));
    }
    frame.render_widget(Paragraph::new(Line::from(choices)), status);

    draw_typing(frame, note, "next time: ", &review.note, "");
    frame.render_widget(
        Paragraph::new("tab or a number: status · enter save · esc skip both".dim()),
        help,
    );
}

/// Colors by position: the first status is yellow, the last green, the ones between take turns.
fn status_style(index: usize, count: usize) -> Style {
    const BETWEEN: [Color; 3] = [Color::Cyan, Color::Magenta, Color::Blue];
    let color = if index == 0 {
        Color::Yellow
    } else if index + 1 >= count {
        Color::Green
    } else {
        BETWEEN[(index - 1) % BETWEEN.len()]
    };
    Style::new().fg(color)
}

/// `drafting 2  revision 1  done 0`, each in its color. `zeros` keeps the empty ones.
fn tally_spans(r: &Rollup, zeros: bool) -> Vec<Span<'static>> {
    let count = r.by_status.iter().count();
    r.by_status
        .iter()
        .enumerate()
        .filter(|(_, (_, n))| zeros || *n > 0)
        .flat_map(|(i, (s, n))| {
            [
                Span::styled(format!("{s} {n}"), status_style(i, count)),
                Span::raw("  "),
            ]
        })
        .collect()
}

fn selected_style() -> Style {
    Style::new().add_modifier(Modifier::REVERSED)
}

fn draw_workspace_header(frame: &mut Frame, area: Rect, ws: &WorkspaceView) {
    let n = ws.report.projects.len();
    let text = vec![
        Line::from(vec![
            "bart".bold(),
            "  workspace  ".dim(),
            Span::raw(ws.root.display().to_string()),
        ]),
        Line::from(format!(
            "{n} project{} · {} words",
            if n == 1 { "" } else { "s" },
            report::thousands(ws.report.words)
        )),
    ];
    frame.render_widget(
        Paragraph::new(text).block(Block::new().borders(Borders::BOTTOM)),
        area,
    );
}

fn draw_workspace(frame: &mut Frame, area: Rect, ws: &mut WorkspaceView) {
    if ws.rows.is_empty() {
        frame.render_widget(
            Paragraph::new(vec![
                Line::from("No projects found here."),
                Line::from("A project is a folder with a _book.toml manifest.").dim(),
            ]),
            area,
        );
        return;
    }
    let rows = ws.rows.iter().map(|row| match row {
        TreeRow::Folder { name, depth } => Row::new(vec![Cell::from(
            format!("{}{name}/", "  ".repeat(*depth)).bold(),
        )]),
        TreeRow::Project { index, name, depth } => {
            let p = &ws.report.projects[*index];
            let name = Cell::from(format!("{}{name}", "  ".repeat(*depth)));
            if let Some(e) = &p.error {
                return Row::new(vec![
                    name,
                    Cell::from(p.title.clone()),
                    Cell::from(format!("error: {e}").red()),
                ]);
            }
            let r = &p.rollup;
            Row::new(vec![
                name,
                Cell::from(p.title.clone()),
                Cell::from(p.kind.clone().unwrap_or_default()).dim(),
                Cell::from(report::piece_count(r)),
                Cell::from(Line::from(tally_spans(r, false))),
                Cell::from(report::count_against(r.words, p.target)),
            ])
        }
    });
    let table = Table::new(
        rows,
        [
            Constraint::Fill(2),
            Constraint::Fill(3),
            Constraint::Length(12),
            Constraint::Length(22),
            Constraint::Fill(5),
            Constraint::Length(24),
        ],
    )
    .header(
        Row::new(["project", "title", "type", "pieces", "status", "words"])
            .style(Style::new().dim()),
    )
    .row_highlight_style(selected_style())
    .column_spacing(2);
    frame.render_stateful_widget(table, area, &mut ws.state);
}

fn draw_workspace_detail(frame: &mut Frame, area: Rect, ws: &WorkspaceView) {
    let line = ws
        .state
        .selected()
        .and_then(|r| ws.rows.get(r))
        .and_then(|row| match row {
            TreeRow::Project { index, .. } => Some(&ws.report.projects[*index]),
            TreeRow::Folder { .. } => None,
        })
        .map(|p| {
            let mut spans = vec![Span::raw(p.root.display().to_string()).dim()];
            if p.rollup.uncounted > 0 {
                spans.push(format!("  {} piece(s) could not be counted", p.rollup.uncounted).red());
            }
            Line::from(spans)
        })
        .unwrap_or_default();
    frame.render_widget(
        Paragraph::new(line).block(Block::new().borders(Borders::TOP)),
        area,
    );
}

fn draw_project_header(frame: &mut Frame, area: Rect, pv: &ProjectView) {
    let p = &pv.project;
    let r = p.rollup();
    let mut title = vec![Span::raw(p.title.clone()).bold()];
    if let Some(kind) = &p.kind {
        title.push(format!("  {kind}").dim());
    }
    let mut stats: Vec<Span> = vec![Span::raw(format!("{}  ·  ", report::piece_count(&r)))];
    stats.extend(tally_spans(&r, true));
    stats.push(Span::raw(format!(
        "·  words {}",
        report::count_against(r.words, p.target)
    )));
    frame.render_widget(
        Paragraph::new(vec![Line::from(title), Line::from(stats)])
            .block(Block::new().borders(Borders::BOTTOM)),
        area,
    );
}

fn piece_row(i: usize, piece: &Piece, statuses: &Statuses) -> Row<'static> {
    let num = if piece.excluded {
        "x".to_string()
    } else {
        (i + 1).to_string()
    };
    let mut title = vec![Span::raw(piece.title.clone())];
    if !piece.problems.is_empty() {
        title.insert(0, "! ".red().bold());
    }
    let status = match &piece.unknown_status {
        Some(raw) => Cell::from(format!("{raw}?").red()),
        None => {
            let index = statuses.position(&piece.status).unwrap_or(0);
            Cell::from(piece.status.clone()).style(status_style(index, statuses.len()))
        }
    };
    let words = match piece.words {
        Some(w) => report::count_against(w, piece.target),
        None => "-".into(),
    };
    let row = Row::new(vec![
        Cell::from(num),
        Cell::from(Line::from(title)),
        status,
        Cell::from(words),
        Cell::from(piece.description.clone().unwrap_or_default()).dim(),
    ]);
    if piece.excluded {
        row.style(Style::new().add_modifier(Modifier::DIM | Modifier::ITALIC))
    } else {
        row
    }
}

fn draw_project(frame: &mut Frame, area: Rect, pv: &mut ProjectView) {
    if pv.project.pieces.is_empty() {
        frame.render_widget(
            Paragraph::new(vec![
                Line::from("This project has no pieces yet."),
                Line::from("List files under `pieces` in _book.toml.").dim(),
            ]),
            area,
        );
        return;
    }
    let statuses = &pv.project.manifest.statuses;
    // Wide enough for the longest name, and the `?` of an unknown one.
    let status_width = pv
        .project
        .pieces
        .iter()
        .map(|p| match &p.unknown_status {
            Some(raw) => raw.chars().count() + 1,
            None => p.status.chars().count(),
        })
        .chain(statuses.iter().map(|s| s.chars().count()))
        .max()
        .unwrap_or(0)
        .clamp(6, 24) as u16;
    let rows = pv
        .project
        .pieces
        .iter()
        .enumerate()
        .map(|(i, p)| piece_row(i, p, statuses));
    let table = Table::new(
        rows,
        [
            Constraint::Length(3),
            Constraint::Fill(2),
            Constraint::Length(status_width),
            Constraint::Length(22),
            Constraint::Fill(3),
        ],
    )
    .header(Row::new(["#", "title", "status", "words", "description"]).style(Style::new().dim()))
    .row_highlight_style(selected_style())
    .column_spacing(2);
    frame.render_stateful_widget(table, area, &mut pv.state);
}

fn draw_piece_detail(frame: &mut Frame, area: Rect, pv: &ProjectView) {
    let line = pv
        .state
        .selected()
        .and_then(|i| pv.project.pieces.get(i))
        .map(|p| {
            let mut spans = vec![Span::raw(p.file.clone()).dim()];
            if p.excluded {
                spans.push("  excluded".dim());
            }
            if let Some(note) = &p.next_note {
                spans.push(format!("  next: {note}").into());
            }
            if !p.problems.is_empty() {
                spans.push(
                    format!(
                        "  {}",
                        p.problems
                            .iter()
                            .map(|p| p.message.as_str())
                            .collect::<Vec<_>>()
                            .join("; ")
                    )
                    .red(),
                );
            }
            Line::from(spans)
        })
        .unwrap_or_default();
    frame.render_widget(
        Paragraph::new(line).block(Block::new().borders(Borders::TOP)),
        area,
    );
}

fn draw_footer(frame: &mut Frame, area: Rect, app: &App) {
    if let Some(Modal::Input(input)) = &app.modal {
        let label = match input.key {
            MetaKey::Description => "description",
            MetaKey::Target => "target (words)",
            MetaKey::Status => "status",
        };
        draw_typing(
            frame,
            area,
            &format!("{label}: "),
            &input.buffer,
            "enter save · esc cancel · ctrl-u clear",
        );
        return;
    }
    if let Some(Modal::Add(name)) = &app.modal {
        let after = app
            .project
            .as_ref()
            .and_then(|pv| pv.state.selected().and_then(|i| pv.project.pieces.get(i)))
            .map_or("add".to_string(), |p| format!("add after {}", p.file));
        draw_typing(
            frame,
            area,
            &format!("{after}: "),
            name,
            "a new name makes the file · enter add · esc cancel",
        );
        return;
    }
    if let Some(msg) = &app.message {
        let style = if msg.warn {
            Style::new().fg(Color::Red)
        } else {
            Style::new().fg(Color::Green)
        };
        frame.render_widget(Paragraph::new(Span::styled(msg.text.clone(), style)), area);
        return;
    }
    let help = if let Some(pv) = &app.project {
        let back = if app.workspace.is_some() {
            "esc back · "
        } else {
            ""
        };
        let statuses = &pv.project.manifest.statuses;
        let numbers = match statuses.len().min(9) {
            1 => "1".to_string(),
            n => format!("1-{n}"),
        };
        format!(
            "j/k move · J/K reorder · e edit · a add · x exclude · s status · {numbers} set status · d description · t target · r reload · {back}q quit"
        )
    } else {
        "j/k move · enter open · r reload · q quit".to_string()
    };
    frame.render_widget(Paragraph::new(Span::raw(help).dim()), area);
}
