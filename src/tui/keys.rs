//! What the workspace and project views share about their keys: choosing a status, the `?` list
//! and the footer.

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::App;
use super::ui::{dialog, status_style};
use crate::format::MetaKey;
use crate::settings::{ProjectsView, View};
use crate::status::Statuses;

/// Number keys reach this many statuses.
const NUMBERED: usize = 9;
/// The width of the keys in the `?` list.
const KEY_WIDTH: usize = 11;
/// The width of what they do.
const WHAT_WIDTH: usize = 41;

/// The status a key picks: `s` the one after `current`, and a number the one in that place.
pub(super) fn picked_status(key: KeyCode, statuses: &Statuses, current: &str) -> Option<String> {
    match key {
        KeyCode::Char('s') => Some(statuses.next(current).to_string()),
        KeyCode::Char(c @ '1'..='9') => statuses.get((c as u8 - b'1') as usize).map(String::from),
        _ => None,
    }
}

/// `status set to hold`, or `description set` for what's too long to repeat.
pub(super) fn set_message(key: MetaKey, value: &str) -> String {
    match key {
        MetaKey::Status => format!("status set to {value}"),
        _ => format!("{} set", key.name()),
    }
}

/// `2 hold` in the status's color, or only its name if no number key reaches it.
pub(super) fn status_choice(index: usize, name: &str, count: usize) -> (String, Style) {
    let label = if index < NUMBERED {
        format!("{} {name}", index + 1)
    } else {
        name.to_string()
    };
    (label, status_style(index, count))
}

/// The number keys that set a status, like `1-4`.
fn numbers(statuses: &Statuses) -> String {
    match statuses.len().min(NUMBERED) {
        1 => "1".to_string(),
        n => format!("1-{n}"),
    }
}

/// The statuses with their numbers, on as many lines as they need.
fn status_lines(statuses: &Statuses) -> Vec<Line<'static>> {
    let mut lines = vec![Line::default()];
    for (i, name) in statuses.iter().enumerate().take(NUMBERED) {
        let (label, style) = status_choice(i, name, statuses.len());
        let choice = Span::styled(label, style);
        let line = lines.last_mut().expect("there is always a line");
        if line.width() == 0 {
            line.push_span(choice);
        } else if line.width() + 2 + choice.width() <= WHAT_WIDTH {
            line.push_span("  ");
            line.push_span(choice);
        } else {
            lines.push(Line::from(choice));
        }
    }
    lines
}

/// The statuses that the keys of the view on screen choose from.
fn statuses(app: &App) -> Statuses {
    match &app.project {
        Some(pv) => pv.project.manifest.statuses.clone(),
        None => Statuses::of_projects(),
    }
}

/// What changes a status by moving a card, on a board.
const SHIFT: (&str, &str) = ("H L", "to the previous or next status");

/// The keys of the view on screen, around those for statuses.
fn help(app: &App) -> [Vec<(&'static str, &'static str)>; 2] {
    if app.project.is_none() {
        let moves = match app.projects_view {
            ProjectsView::Rows => "j k",
            ProjectsView::Cards | ProjectsView::Board => "h j k l",
        };
        let mut before = vec![
            (moves, "move"),
            ("v", "rows, cards or board"),
            ("enter", "open the project"),
        ];
        if app.projects_view == ProjectsView::Board {
            before.push(SHIFT);
        }
        return [
            before,
            vec![
                ("d", "description"),
                ("o", "add a dated note"),
                ("x", "make a dead letter, or redeliver it"),
                ("D", "show or hide the dead letters"),
                ("r", "reload"),
                ("?", "this list"),
                ("q esc", "quit"),
            ],
        ];
    }
    let mut after = vec![("d", "description"), ("t", "target"), ("r", "reload")];
    // There's nowhere to go back to when bart was started in the project.
    if app.workspace.is_some() {
        after.push(("esc", "back"));
    }
    after.extend([("?", "this list"), ("q", "quit")]);
    [
        vec![
            ("h j k l", "move"),
            ("v", "cards, board or table"),
            ("m", "front and back matter"),
            if app.view == View::Board {
                SHIFT
            } else {
                ("J K", "reorder")
            },
            ("e", "edit the piece"),
            ("p", "preview the piece"),
            ("enter", "piece details"),
            ("a", "add a piece"),
            ("x", "exclude or include"),
            ("n", "notes and to-dos"),
            ("E", "edit the notes file"),
        ],
        after,
    ]
}

/// The `?` list, for the view on screen.
pub(super) fn draw_help(frame: &mut Frame, app: &App) {
    let row = |key: &str, what: Line<'static>| {
        let mut line = Line::from(format!("{key:<KEY_WIDTH$}").bold());
        line.extend(what);
        line
    };
    let statuses = statuses(app);
    let [before, after] = help(app);
    let mut lines: Vec<Line> = before.iter().map(|(k, w)| row(k, Line::from(*w))).collect();
    lines.push(row("s", Line::from("next status")));
    let mut key = numbers(&statuses);
    for names in status_lines(&statuses) {
        lines.push(row(&std::mem::take(&mut key), names));
    }
    lines.extend(after.iter().map(|(k, w)| row(k, Line::from(*w))));

    // The border and padding take 4.
    let width = (KEY_WIDTH + WHAT_WIDTH) as u16 + 4;
    let area = dialog(frame, "keys", width, lines.len() as u16);
    frame.render_widget(Paragraph::new(lines), area);
}

/// The main keys of the view on screen, as many as fit in `width`. `?` and `q` always come last,
/// so that a narrow terminal still says where to find the rest.
pub(super) fn footer(app: &App, width: u16) -> String {
    const LAST: &str = "? more · q quit";
    let status = format!("s/{} status", numbers(&statuses(app)));
    let (view, board) = match app.project {
        Some(_) => (app.view.next().name(), app.view == View::Board),
        None => {
            let view = app.projects_view;
            (view.next().name(), view == ProjectsView::Board)
        }
    };
    let view = format!("v {view}");
    let mut keys: Vec<&str> = if app.project.is_some() {
        vec![
            view.as_str(),
            "p preview",
            "n notes",
            "e edit",
            "a add",
            "x exclude",
            &status,
            "d description",
            "t target",
        ]
    } else {
        vec![
            view.as_str(),
            "enter open",
            &status,
            "o note",
            "d description",
            "r reload",
        ]
    };
    if board {
        keys.insert(1, "H/L move");
    }
    let mut line = String::new();
    for key in keys {
        let longer = format!("{line}{key} · ");
        if Line::from(longer.as_str()).width() + Line::from(LAST).width() > usize::from(width) {
            break;
        }
        line = longer;
    }
    line + LAST
}
