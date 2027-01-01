//! The workspace view: every project with its status, description and newest note, as rows, as a
//! grid of cards or on a board.

use std::path::Path;

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span, Text};
use ratatui::widgets::{Paragraph, Row, Table};

use super::board;
use super::cards::{GAP, card, columns};
use super::keys;
use super::notes_view::wrap;
use super::ui::{status_style, tally_spans};
use super::{App, Asking, Input, Modal, WorkspaceView};
use crate::edit::{self, Cleared};
use crate::format::MetaKey;
use crate::history;
use crate::manifest::manifest_names;
use crate::notes::Note;
use crate::project::Project;
use crate::report::{self, ProjectSummary, TreeRow};
use crate::settings::ProjectsView;
use crate::status::Statuses;
use crate::workspace;
use crate::write::WriteOutcome;

const CARD_WIDTH: u16 = 44;
const CARD_HEIGHT: u16 = 11;

impl App {
    fn selected_project(&self) -> Option<&ProjectSummary> {
        self.workspace.as_ref()?.selected()
    }

    /// Asks for the selected project's description, or a new note about it.
    pub(super) fn ask_about_project(&mut self, asking: Asking) {
        let Some(p) = self.selected_project() else {
            return;
        };
        if let Some(e) = p.error.clone() {
            return self.warn(e);
        }
        let text = match asking {
            Asking::ProjectDescription => p.description.clone().unwrap_or_default(),
            _ => String::new(),
        };
        self.modal = Some(Modal::Input(Input::new(asking, text)));
    }

    /// Sets the selected project's status to the one `key` picks.
    pub(super) fn set_project_status(&mut self, key: KeyCode) {
        if let Some(status) = keys::picked_status(key, &Statuses::of_projects()) {
            self.set_project(MetaKey::Status, &status);
        }
    }

    pub(super) fn set_project(&mut self, key: MetaKey, value: &str) {
        self.change_project(key.name(), &keys::set_message(key, value), |p| {
            edit::set_project_meta(p, &[(key, value)])
        });
    }

    pub(super) fn add_project_note(&mut self, text: &str) {
        if !text.trim().is_empty() {
            self.change_project("note", "note added", |p| edit::add_project_note(p, text));
        }
    }

    /// Clears the current note about the selected project. The earlier ones are kept.
    pub(super) fn clear_project_note(&mut self) {
        let Some(shown) = self.workspace.as_mut().and_then(|ws| ws.selected_mut()) else {
            return;
        };
        if let Some(e) = shown.error.clone() {
            return self.warn(e);
        }
        let cleared = Project::load(&shown.root)
            .map_err(anyhow::Error::from)
            .and_then(|mut project| {
                let cleared = edit::clear_project_note(&mut project, shown.note.as_ref())?;
                *shown = ProjectSummary::of(&project, shown.path.clone());
                Ok((cleared, project.title))
            });
        match cleared {
            Ok((Cleared::Written(outcome @ WriteOutcome::SideFile { .. }), _)) => {
                self.warn(edit::describe_short(&outcome, "note"))
            }
            Ok((Cleared::Written(_), title)) => self.info(format!("{title}: note cleared.")),
            Ok((Cleared::Nothing, title)) => self.info(format!("{title} has no current note.")),
            Ok((Cleared::Changed, title)) => {
                self.warn(format!("{title}: the note had changed. Kept it."))
            }
            Err(e) => self.warn(format!("{e:#}")),
        }
    }

    /// Makes the selected project a dead letter, or redelivers it.
    pub(super) fn toggle_dead_letter(&mut self) {
        let Some(p) = self.selected_project() else {
            return;
        };
        if workspace::in_dead_letters(Path::new(&p.path)) {
            return self.warn(format!("{}: {}.", p.title, edit::IN_DEAD_LETTERS));
        }
        let dead = !p.dead_letter;
        let done = if dead {
            "made a dead letter (D shows or hides them)"
        } else {
            "redelivered"
        };
        self.change_project("dead letter", done, |p| edit::set_dead_letter(p, dead));
        if let Some(ws) = self.workspace.as_mut() {
            ws.update_rows();
        }
    }

    /// Makes one change to the selected project, and brings what's shown of it up to date.
    fn change_project(
        &mut self,
        what: &str,
        done: &str,
        change: impl FnOnce(&mut Project) -> anyhow::Result<WriteOutcome>,
    ) {
        let Some(shown) = self.workspace.as_mut().and_then(|ws| ws.selected_mut()) else {
            return;
        };
        let changed = Project::load(&shown.root)
            .map_err(anyhow::Error::from)
            .and_then(|mut project| {
                let outcome = change(&mut project)?;
                *shown = ProjectSummary::of(&project, shown.path.clone());
                Ok((outcome, project.title))
            });
        match changed {
            Ok((outcome @ WriteOutcome::SideFile { .. }, _)) => {
                self.warn(edit::describe_short(&outcome, what))
            }
            Ok((_, title)) => self.info(format!("{title}: {done}.")),
            Err(e) => self.warn(format!("{e:#}")),
        }
    }
}

pub(super) fn draw(frame: &mut Frame, area: Rect, ws: &mut WorkspaceView, view: ProjectsView) {
    if ws.rows.is_empty() && !ws.report.projects.is_empty() {
        let lines = vec![
            Line::from("Every project here is a dead letter."),
            Line::from("Press D to show them.").dim(),
        ];
        frame.render_widget(Paragraph::new(lines), area);
    } else if ws.rows.is_empty() {
        let names = manifest_names().join(" or ");
        let lines = vec![
            Line::from("No projects found here."),
            Line::from(format!("A project is a folder with a {names} file.")).dim(),
        ];
        frame.render_widget(Paragraph::new(lines), area);
    } else {
        match view {
            ProjectsView::Rows => draw_rows(frame, area, ws),
            ProjectsView::Cards => draw_cards(frame, area, ws),
            ProjectsView::Board => board::draw_projects(frame, area, ws),
        }
    }
}

fn status_span(p: &ProjectSummary) -> Span<'static> {
    let style = match &p.unknown_status {
        Some(_) => Style::new().red(),
        None => status_color(p),
    };
    Span::styled(format!("[{}]", p.shown_status()), style)
}

fn status_color(p: &ProjectSummary) -> Style {
    let statuses = Statuses::of_projects();
    let index = p.status.as_deref().and_then(|s| statuses.position(s));
    status_style(index.unwrap_or(0), statuses.len())
}

/// The color of a project's box: its status's, or red if something's wrong.
pub(super) fn border_style(p: &ProjectSummary) -> Style {
    if p.error.is_some() || p.unknown_status.is_some() {
        Style::new().red()
    } else {
        status_color(p)
    }
}

/// `prose/` for `prose/the-salt-year`, or `./` for a project right in the workspace.
pub(super) fn folder(path: &str) -> String {
    let parent = path.rsplit_once(['/', '\\']).map_or("", |(p, _)| p);
    format!("{}/", if parent.is_empty() { "." } else { parent })
}

/// `12-28`, or the whole date if it's from another year.
fn day(note: &Note) -> String {
    match note.date {
        Some(d) if d.year() == history::today().year() => {
            format!("{:02}-{:02}", d.month(), d.day())
        }
        Some(d) => d.to_string(),
        None => String::new(),
    }
}

/// The note under its date, wrapped to `width` with its text lined up.
pub(super) fn note_lines(note: &Note, width: usize) -> Vec<Line<'static>> {
    let day = day(note);
    let indent = if day.is_empty() { 0 } else { day.len() + 2 };
    wrap(&note.text, width.saturating_sub(indent))
        .into_iter()
        .enumerate()
        .map(|(i, text)| {
            let before = if i == 0 { day.as_str() } else { "" };
            Line::from(vec![format!("{before:<indent$}").dim(), Span::raw(text)])
        })
        .collect()
}

/// `left` and `right` at the two ends of a line, or on a line each if they don't both fit.
fn ends(left: Line<'static>, right: String, width: usize) -> Vec<Line<'static>> {
    let used = left.width() + Line::from(right.as_str()).width();
    if used + 2 > width {
        return vec![left, Line::from(right)];
    }
    let mut line = left;
    line.push_span(" ".repeat(width - used));
    line.push_span(right);
    vec![line]
}

/// `15,620 words`, or `52,310 / 90,000 (58%)` with a target.
fn words(p: &ProjectSummary) -> String {
    let count = report::count_against(p.rollup.words, p.target);
    if p.target.is_some_and(|t| t > 0) {
        count
    } else {
        format!("{count} words")
    }
}

/// Everything shown of a project, in lines of at most `width` where they can be wrapped.
fn row_lines(p: &ProjectSummary, width: usize) -> Vec<Line<'static>> {
    let mut title = vec![p.title.clone().bold()];
    if let Some(e) = &p.error {
        let error = wrap(&format!("error: {e}"), width);
        let error = error.into_iter().map(|l| Line::from(l.red()));
        return std::iter::once(Line::from(title)).chain(error).collect();
    }
    title.extend([Span::raw("  "), status_span(p)]);
    if let Some(kind) = &p.kind {
        title.push(format!("  {kind}").dim());
    }
    if p.dead_letter {
        title.push("  dead letter".dim());
    }
    let week = p.words_this_week.map(report::signed).unwrap_or_default();
    let words = words(p);
    let pieces = report::piece_count(&p.rollup, &p.piece_word);
    let mut lines = ends(
        Line::from(title),
        format!("{pieces} · {words}  {week:>6}"),
        width,
    );
    if p.rollup.pieces > 0 {
        lines.push(Line::from(tally_spans(&p.rollup, false)));
    }
    if let Some(description) = &p.description {
        lines.extend(wrap(description, width).into_iter().map(Line::from));
    }
    if let Some(note) = &p.note {
        lines.extend(note_lines(note, width));
    }
    lines
}

fn draw_rows(frame: &mut Frame, area: Rect, ws: &mut WorkspaceView) {
    let selected = ws.state.selected();
    let rows = ws.rows.iter().enumerate().map(|(i, row)| match row {
        TreeRow::Folder { name, depth } => {
            Row::new([Line::from(format!("{}{name}/", "  ".repeat(*depth)).bold())])
        }
        TreeRow::Project { index, depth, .. } => {
            // The mark takes the last step of the indent, so the text lines up under the folder.
            let indent = "  ".repeat(depth.saturating_sub(1));
            let mark = if selected == Some(i) { "▌ " } else { "  " };
            let width = usize::from(area.width).saturating_sub(indent.len() + 2);
            let lines: Vec<Line> = row_lines(&ws.report.projects[*index], width)
                .into_iter()
                .map(|mut line| {
                    line.spans.insert(0, format!("{indent}{mark}").cyan());
                    line
                })
                .collect();
            let height = lines.len() as u16;
            let dim = if ws.report.projects[*index].dead_letter {
                Style::new().dim()
            } else {
                Style::new()
            };
            Row::new([Text::from(lines)])
                .style(dim)
                .height(height)
                .bottom_margin(1)
        }
    });
    let table = Table::new(rows, [Constraint::Fill(1)]);
    // Going up to the first project in a folder shows the folder's name too.
    if let Some(selected) = selected {
        let folders = ws.rows[..selected]
            .iter()
            .rev()
            .take_while(|r| matches!(r, TreeRow::Folder { .. }))
            .count();
        let offset = ws.state.offset_mut();
        *offset = (*offset).min(selected - folders);
    }
    frame.render_stateful_widget(table, area, &mut ws.state);
}

/// A strip of the grid, all the way across.
pub(super) enum Band {
    Folder(String),
    /// Projects, as indexes into the workspace's rows.
    Cards(Vec<usize>),
}

impl Band {
    fn height(&self) -> u16 {
        match self {
            Band::Folder(_) => 1,
            Band::Cards(_) => CARD_HEIGHT,
        }
    }

    fn holds(&self, row: usize) -> bool {
        matches!(self, Band::Cards(rows) if rows.contains(&row))
    }
}

/// The grid: each folder's name, then its projects, `across` to a strip.
pub(super) fn bands(ws: &WorkspaceView, across: usize) -> Vec<Band> {
    let mut bands = Vec::new();
    let mut current = String::new();
    for (row, tree) in ws.rows.iter().enumerate() {
        let TreeRow::Project { index, .. } = tree else {
            continue;
        };
        let name = folder(&ws.report.projects[*index].path);
        // Projects right in the workspace come first, and need no heading.
        if name != current && !(current.is_empty() && name == "./") {
            bands.push(Band::Folder(name.clone()));
        }
        current = name;
        match bands.last_mut() {
            Some(Band::Cards(rows)) if rows.len() < across => rows.push(row),
            _ => bands.push(Band::Cards(vec![row])),
        }
    }
    bands
}

fn draw_cards(frame: &mut Frame, area: Rect, ws: &mut WorkspaceView) {
    ws.columns = columns(area, CARD_WIDTH);
    let bands = bands(ws, ws.columns);
    let selected = ws.state.selected().unwrap_or(0);
    let at = bands.iter().position(|b| b.holds(selected)).unwrap_or(0);
    // Scroll just far enough to show the selected card, with its folder's name if it's in the
    // first strip.
    let named = at > 0 && matches!(bands[at - 1], Band::Folder(_));
    ws.top_band = ws.top_band.min(at - usize::from(named));
    let height = |top: usize| bands[top..=at].iter().map(Band::height).sum::<u16>();
    while ws.top_band < at && height(ws.top_band) > area.height {
        ws.top_band += 1;
    }

    let mut y = area.y;
    for band in &bands[ws.top_band..] {
        let strip = Rect {
            y,
            height: band.height(),
            ..area
        };
        // A strip that doesn't fit is left out, unless there's nothing else to show.
        if strip.bottom() > area.bottom() && y > area.y {
            break;
        }
        match band {
            Band::Folder(name) => {
                frame.render_widget(name.clone().bold(), strip.intersection(area));
            }
            Band::Cards(rows) => {
                for (slot, row) in rows.iter().enumerate() {
                    let place = Rect {
                        x: strip.x + slot as u16 * (CARD_WIDTH + GAP),
                        width: CARD_WIDTH,
                        ..strip
                    };
                    if let TreeRow::Project { index, .. } = &ws.rows[*row] {
                        let p = &ws.report.projects[*index];
                        draw_card(frame, place.intersection(area), p, *row == selected);
                    }
                }
            }
        }
        y = strip.bottom();
    }
}

/// At most `rows` of `lines`, with a `…` if that leaves some out.
pub(super) fn cut(mut lines: Vec<Line<'static>>, rows: usize, width: usize) -> Vec<Line<'static>> {
    if lines.len() > rows {
        lines.truncate(rows);
        if let Some(last) = lines.last_mut() {
            while last.width() >= width.max(1)
                && last
                    .spans
                    .last_mut()
                    .is_some_and(|s| s.content.to_mut().pop().is_some())
            {}
            last.push_span("…");
        }
    }
    lines.resize(rows, Line::default());
    lines
}

fn draw_card(frame: &mut Frame, area: Rect, p: &ProjectSummary, selected: bool) {
    let mut title = vec![format!(" {} ", p.title).bold()];
    let style = border_style(p);
    if p.error.is_none() {
        title.extend([status_span(p), Span::raw(" ")]);
    }
    let inner = card(frame, area, title, style, selected, p.dead_letter);
    let width = usize::from(inner.width);
    if let Some(e) = &p.error {
        let lines = wrap(&format!("error: {e}"), width);
        let lines: Vec<Line> = lines.into_iter().map(|l| Line::from(l.red())).collect();
        frame.render_widget(Paragraph::new(lines), inner);
        return;
    }
    let description = p.description.iter().flat_map(|d| wrap(d, width));
    let note = p.note.iter().flat_map(|n| note_lines(n, width));
    let week = p.words_this_week.map(report::signed).unwrap_or_default();
    let pieces = p.piece_word.count(p.rollup.pieces);
    let words = words(p);

    let mut lines = cut(description.map(Line::from).collect(), 2, width);
    lines.push(Line::default());
    lines.extend(cut(note.collect(), 3, width));
    lines.push(Line::from(tally_spans(&p.rollup, false)));
    lines.extend(ends(Line::from(format!("{pieces} · {words}")), week, width));
    frame.render_widget(Paragraph::new(lines), inner);
}
