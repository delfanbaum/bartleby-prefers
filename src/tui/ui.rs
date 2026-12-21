use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Paragraph, Row, Table};

use super::{App, ProjectView, WorkspaceView};
use crate::format::MetaKey;
use crate::project::Piece;
use crate::report::{self, TreeRow};
use crate::status::Status;

pub(super) fn draw(frame: &mut Frame, app: &mut App) {
    let [header, body, detail, footer] = Layout::vertical([
        Constraint::Length(3),
        Constraint::Min(3),
        Constraint::Length(2),
        Constraint::Length(1),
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
    draw_footer(frame, footer, app);
}

fn status_style(status: Status) -> Style {
    match status {
        Status::Drafting => Style::new().fg(Color::Yellow),
        Status::Revision => Style::new().fg(Color::Cyan),
        Status::Done => Style::new().fg(Color::Green),
    }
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
            let n = |s| r.by_status.get(&s).copied().unwrap_or(0).to_string();
            Row::new(vec![
                name,
                Cell::from(p.title.clone()),
                Cell::from(p.kind.clone().unwrap_or_default()).dim(),
                Cell::from(report::piece_count(r)),
                Cell::from(n(Status::Drafting)).style(status_style(Status::Drafting)),
                Cell::from(n(Status::Revision)).style(status_style(Status::Revision)),
                Cell::from(n(Status::Done)).style(status_style(Status::Done)),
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
            Constraint::Length(8),
            Constraint::Length(8),
            Constraint::Length(5),
            Constraint::Length(24),
        ],
    )
    .header(
        Row::new([
            "project", "title", "type", "pieces", "drafting", "revision", "done", "words",
        ])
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
    for s in Status::ALL {
        let n = r.by_status.get(&s).copied().unwrap_or(0);
        stats.push(Span::styled(format!("{s} {n}"), status_style(s)));
        stats.push(Span::raw("  "));
    }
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

fn piece_row(i: usize, piece: &Piece) -> Row<'static> {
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
        None => Cell::from(piece.status.to_string()).style(status_style(piece.status)),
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
    let rows = pv
        .project
        .pieces
        .iter()
        .enumerate()
        .map(|(i, p)| piece_row(i, p));
    let table = Table::new(
        rows,
        [
            Constraint::Length(3),
            Constraint::Fill(2),
            Constraint::Length(9),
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
    if let Some(input) = &app.input {
        let label = match input.key {
            MetaKey::Description => "description",
            MetaKey::Target => "target (words)",
            MetaKey::Status => "status",
        };
        let prompt = format!("{label}: ");
        let x = area.x + (prompt.chars().count() + input.buffer.chars().count()) as u16;
        frame.render_widget(
            Paragraph::new(Line::from(vec![
                prompt.bold(),
                Span::raw(input.buffer.clone()),
                "   enter save · esc cancel · ctrl-u clear".dim(),
            ])),
            area,
        );
        frame.set_cursor_position((x.min(area.right().saturating_sub(1)), area.y));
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
    let help = if app.project.is_some() {
        let back = if app.workspace.is_some() {
            "esc back · "
        } else {
            ""
        };
        format!(
            "j/k move · s cycle status · 1/2/3 drafting/revision/done · d description · t target · r reload · {back}q quit"
        )
    } else {
        "j/k move · enter open · r reload · q quit".to_string()
    };
    frame.render_widget(Paragraph::new(Span::raw(help).dim()), area);
}
