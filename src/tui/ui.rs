use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Modifier, Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Clear, Padding, Paragraph, Row, Table, Wrap};

use super::cards;
use super::edit_loop::Review;
use super::notes_view;
use super::preview;
use super::{App, Modal, ProjectView, Screen, WorkspaceView};
use crate::format::MetaKey;
use crate::history::{self, History};
use crate::manifest::manifest_names;
use crate::progress::{self, Progress};
use crate::project::{Piece, Rollup};
use crate::report::{self, TreeRow};
use crate::status::Statuses;

pub(super) fn draw(frame: &mut Frame, app: &mut App) {
    if app.screen.is_some() {
        draw_screen(frame, app);
    } else {
        draw_views(frame, app);
    }
    match (&app.modal, &app.project) {
        (Some(Modal::Review(review)), Some(pv)) => draw_review(frame, review, pv),
        (Some(Modal::Help), _) => draw_help(frame, app),
        _ => {}
    }
}

/// A view over the whole screen, with one line below it for keys and messages.
fn draw_screen(frame: &mut Frame, app: &mut App) {
    let [body, footer] =
        Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).areas(frame.area());
    let keys = match (app.screen.as_mut(), app.project.as_ref()) {
        (Some(Screen::Preview(view)), Some(pv)) => {
            preview::draw(frame, body, pv, view);
            preview::keys(view)
        }
        (Some(Screen::Notes(view)), Some(pv)) => {
            notes_view::draw(frame, body, pv, view);
            notes_view::KEYS
        }
        _ => return,
    };
    if let Some(Modal::Jot { todo, text }) = &app.modal {
        let prompt = if *todo { " To-do: " } else { " Note: " };
        return draw_typing(frame, footer, prompt, text, "enter save · esc cancel");
    }
    match &app.message {
        Some(_) => draw_footer(frame, footer, app),
        None => frame.render_widget(Paragraph::new(format!(" {keys}").dim()), footer),
    }
}

fn draw_views(frame: &mut Frame, app: &mut App) {
    // Worked out on each draw, so that it can't fall behind the project.
    let progress = app.project.as_ref().map(|pv| {
        let history = History::load(&pv.project.root);
        let progress = progress::progress(&pv.project, &history, history::today(), None);
        let line = progress_line(&progress, history.is_empty());
        (progress, line)
    });
    let header_height = match &progress {
        Some((_, Some(_))) => 4,
        _ => 3,
    };
    let detail_height = if app.project.is_some() { 3 } else { 2 };
    let [header, body, detail, footer] = Layout::vertical([
        Constraint::Length(header_height),
        Constraint::Min(3),
        Constraint::Length(detail_height),
        Constraint::Length(1),
    ])
    .areas(frame.area());

    if let Some(pv) = app.project.as_mut()
        && let Some((progress, line)) = progress
    {
        draw_project_header(frame, header, pv, line);
        if app.cards && !pv.project.pieces.is_empty() {
            cards::draw(frame, body, pv, &progress);
        } else {
            draw_project(frame, body, pv, &progress);
        }
        draw_piece_detail(frame, detail, pv);
    } else if let Some(ws) = app.workspace.as_mut() {
        draw_workspace_header(frame, header, ws);
        draw_workspace(frame, body, ws);
        draw_workspace_detail(frame, detail, ws);
    }
    draw_footer(frame, footer, app);
}

/// `today +412  ·  this week +1,070  ·  521 a day to reach 90,000 by 2027-06-01`
fn progress_line(progress: &Progress, no_history: bool) -> Option<String> {
    let mut parts = Vec::new();
    if !no_history {
        parts.push(format!("today {}", report::signed(progress.today.change)));
        parts.push(format!(
            "this week {}",
            report::signed(progress.week.change)
        ));
    }
    if let (Some(pace), Some(target)) = (&progress.pace, progress.target) {
        let target = report::thousands(target as usize);
        parts.push(match pace.words_per_day {
            Some(n) => format!(
                "{} a day to reach {target} by {}",
                report::thousands(n),
                pace.deadline
            ),
            None if pace.words_left == 0 => "target reached".to_string(),
            None => format!("the deadline, {}, has passed", pace.deadline),
        });
    }
    (!parts.is_empty()).then(|| parts.join("  ·  "))
}

const HELP: [(&str, &str); 18] = [
    ("h j k l", "move"),
    ("v", "table or cards"),
    ("J K", "reorder"),
    ("e", "edit the piece"),
    ("p", "preview the piece"),
    ("enter", "piece details"),
    ("a", "add a piece"),
    ("x", "exclude or include"),
    ("n", "notes and to-dos"),
    ("E", "edit the notes file"),
    ("s", "cycle status"),
    ("1-9", "set status"),
    ("d", "description"),
    ("t", "target"),
    ("r", "reload"),
    ("esc", "back"),
    ("?", "this list"),
    ("q", "quit"),
];

fn draw_help(frame: &mut Frame, app: &App) {
    let area = popup(frame, 36, HELP.len() as u16 + 2);
    let lines: Vec<Line> = HELP
        .iter()
        // There's nowhere to go back to when bart was started in the project.
        .filter(|(key, _)| *key != "esc" || app.workspace.is_some())
        .map(|(key, what)| {
            Line::from(vec![
                Span::from(format!(" {key:<11}")).bold(),
                Span::from(*what),
            ])
        })
        .collect();
    frame.render_widget(
        Paragraph::new(lines).block(Block::bordered().title(" keys ")),
        area,
    );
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

/// A box of this size in the middle of the screen, or as much of one as fits, cleared.
fn popup(frame: &mut Frame, width: u16, height: u16) -> Rect {
    let area = frame.area();
    let width = width.min(area.width);
    let height = height.min(area.height);
    let popup = Rect {
        x: area.x + (area.width - width) / 2,
        y: area.y + (area.height - height) / 2,
        width,
        height,
    };
    frame.render_widget(Clear, popup);
    popup
}

fn draw_review(frame: &mut Frame, review: &Review, pv: &ProjectView) {
    let area = popup(frame, 72, 9);
    let block = Block::bordered()
        .title(format!(" {} ", review.title).bold())
        .padding(Padding::horizontal(1));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    // Two lines for the statuses, since a project can have more than the usual three.
    let [summary, _, status, note, _, help] =
        Layout::vertical([1, 1, 2, 1, 1, 1].map(Constraint::Length)).areas(inner);

    let change = match review.change {
        Some(n) => format!("{} words this session", report::signed(n)),
        None => "words couldn't be counted".to_string(),
    };
    frame.render_widget(Paragraph::new(change), summary);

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
    frame.render_widget(
        Paragraph::new(Line::from(choices)).wrap(Wrap { trim: true }),
        status,
    );

    draw_typing(frame, note, "next time: ", &review.note, "");
    frame.render_widget(
        Paragraph::new("tab or a number: status · enter save · esc skip both".dim()),
        help,
    );
}

/// Colors by position: the first status is yellow, the last green, the ones between take turns.
pub(super) fn status_style(index: usize, count: usize) -> Style {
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
    let week: Vec<i64> = ws
        .report
        .projects
        .iter()
        .filter_map(|p| p.words_this_week)
        .collect();
    let week = if week.is_empty() {
        String::new()
    } else {
        format!(" · {} this week", report::signed(week.iter().sum()))
    };
    let text = vec![
        Line::from(vec![
            "bart".bold(),
            "  workspace  ".dim(),
            Span::raw(ws.root.display().to_string()),
        ]),
        Line::from(format!(
            "{n} project{} · {} words{week}",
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
                Line::from(format!(
                    "A project is a folder with a {} file.",
                    manifest_names().join(" or ")
                ))
                .dim(),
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
                Cell::from(if r.excluded > 0 {
                    format!("{} (+{})", r.pieces, r.excluded)
                } else {
                    r.pieces.to_string()
                }),
                Cell::from(Line::from(tally_spans(r, false))),
                Cell::from(report::count_against(r.words, p.target)),
                week_cell(p.words_this_week),
            ])
        }
    });
    // Each column is as wide as what's in it; the status breakdown takes what's left.
    let widest = |texts: &mut dyn Iterator<Item = String>, min: usize, max: usize| {
        let width = texts.map(|t| Line::from(t).width()).max().unwrap_or(0);
        Constraint::Length(width.clamp(min, max) as u16)
    };
    let projects = &ws.report.projects;
    let mut names = ws.rows.iter().map(|row| match row {
        TreeRow::Folder { name, depth } | TreeRow::Project { name, depth, .. } => {
            format!("{}{name}/", "  ".repeat(*depth))
        }
    });
    let table = Table::new(
        rows,
        [
            widest(&mut names, 7, 28),
            widest(&mut projects.iter().map(|p| p.title.clone()), 5, 28),
            widest(&mut projects.iter().filter_map(|p| p.kind.clone()), 4, 16),
            Constraint::Length(6),
            Constraint::Fill(1),
            widest(
                &mut projects
                    .iter()
                    .map(|p| report::count_against(p.rollup.words, p.target)),
                5,
                24,
            ),
            Constraint::Length(7),
        ],
    )
    .header(
        Row::new([
            Cell::from("project"),
            Cell::from("title"),
            Cell::from("type"),
            Cell::from("pieces"),
            Cell::from("status"),
            Cell::from("words"),
            Cell::from(Line::from("week").right_aligned()),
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

fn week_cell(change: Option<i64>) -> Cell<'static> {
    let text = change.map(report::signed).unwrap_or_default();
    Cell::from(Line::from(text).right_aligned())
}

fn draw_project_header(frame: &mut Frame, area: Rect, pv: &ProjectView, progress: Option<String>) {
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
    let mut lines = vec![Line::from(title), Line::from(stats)];
    lines.extend(progress.map(Line::from));
    frame.render_widget(
        Paragraph::new(lines).block(Block::new().borders(Borders::BOTTOM)),
        area,
    );
}

fn piece_row(i: usize, piece: &Piece, statuses: &Statuses, week: Option<i64>) -> Row<'static> {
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
        week_cell(week),
        Cell::from(piece.description.clone().unwrap_or_default()).dim(),
    ]);
    if piece.excluded {
        row.style(Style::new().add_modifier(Modifier::DIM | Modifier::ITALIC))
    } else {
        row
    }
}

/// Words written in `file` this week, if any.
pub(super) fn week_of(progress: &Progress, file: &str) -> Option<i64> {
    progress
        .pieces
        .iter()
        .find(|p| p.file == file)
        .map(|p| p.change)
}

fn draw_project(frame: &mut Frame, area: Rect, pv: &mut ProjectView, progress: &Progress) {
    if pv.project.pieces.is_empty() {
        frame.render_widget(
            Paragraph::new(vec![
                Line::from("This project has no pieces yet."),
                Line::from("Press a to add one.").dim(),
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
        .map(|(i, p)| piece_row(i, p, statuses, week_of(progress, &p.file)));
    let table = Table::new(
        rows,
        [
            Constraint::Length(3),
            Constraint::Fill(2),
            Constraint::Length(status_width),
            Constraint::Length(22),
            Constraint::Length(7),
            Constraint::Fill(3),
        ],
    )
    .header(
        Row::new([
            Cell::from("#"),
            Cell::from("title"),
            Cell::from("status"),
            Cell::from("words"),
            Cell::from(Line::from("week").right_aligned()),
            Cell::from("description"),
        ])
        .style(Style::new().dim()),
    )
    .row_highlight_style(selected_style())
    .column_spacing(2);
    frame.render_stateful_widget(table, area, &mut pv.state);
}

fn draw_piece_detail(frame: &mut Frame, area: Rect, pv: &ProjectView) {
    let lines = pv
        .state
        .selected()
        .and_then(|i| pv.project.pieces.get(i))
        .map(|p| {
            let mut file = vec![Span::raw(p.file.clone()).dim()];
            if p.excluded {
                file.push("  excluded".dim());
            }
            if !p.problems.is_empty() {
                let problems: Vec<&str> = p.problems.iter().map(|p| p.message.as_str()).collect();
                file.push(format!("  {}", problems.join("; ")).red());
            }
            let next = p.next_note.as_ref().map(|note| format!("next: {note}"));
            vec![Line::from(file), Line::from(next.unwrap_or_default())]
        })
        .unwrap_or_default();
    frame.render_widget(
        Paragraph::new(lines).block(Block::new().borders(Borders::TOP)),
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
    let help = if app.project.is_some() && app.cards {
        "v table · p preview · n notes · e edit · a add · x exclude · s status · d description · t target · ? more · q quit"
    } else if app.project.is_some() {
        "v cards · p preview · n notes · e edit · a add · x exclude · s status · d description · t target · ? more · q quit"
    } else {
        "j/k move · enter open · r reload · q quit"
    };
    frame.render_widget(Paragraph::new(Span::raw(help).dim()), area);
}
