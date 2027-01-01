//! What the workspace and project views share about their keys: choosing a status, the `?` list
//! and the footer.

use ratatui::Frame;
use ratatui::crossterm::event::KeyCode;
use ratatui::style::{Style, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::ideas_view;
use super::ui::{dialog, status_style};
use super::{App, Screen};
use crate::format::MetaKey;
use crate::settings::{ProjectsView, View};
use crate::status::Statuses;

/// Number keys reach this many statuses.
const NUMBERED: usize = 9;
/// The width of the keys in the `?` list.
const KEY_WIDTH: usize = 11;
/// The width of what they do.
const WHAT_WIDTH: usize = 41;

/// The status a number key picks: the one in that place.
pub(super) fn picked_status(key: KeyCode, statuses: &Statuses) -> Option<String> {
    match key {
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
fn help(app: &App) -> [Vec<(&'static str, String)>; 2] {
    if app.project.is_none() {
        let moves = match app.projects_view {
            ProjectsView::Rows => "j k",
            ProjectsView::Cards | ProjectsView::Board => "h j k l",
        };
        let mut before = vec![
            (moves, "move".to_string()),
            ("v", "rows, cards or board".to_string()),
            ("enter", "open the project".to_string()),
        ];
        if app.projects_view == ProjectsView::Board {
            before.push((SHIFT.0, SHIFT.1.to_string()));
        }
        return [
            before,
            vec![
                ("d", "description".to_string()),
                ("o", "add a dated note".to_string()),
                ("c", "clear the note".to_string()),
                ("x", "make a dead letter, or redeliver it".to_string()),
                ("D", "show or hide the dead letters".to_string()),
                ("I", "your ideas".to_string()),
                ("r", "reload".to_string()),
                ("?", "this list".to_string()),
                ("q esc", "quit".to_string()),
            ],
        ];
    }
    let word = app.piece_word();
    let one = &word.one;
    let mut after = vec![
        ("d", "description".to_string()),
        ("t", "target".to_string()),
        ("r", "reload".to_string()),
    ];
    // There's nowhere to go back to when bart was started in the project.
    if app.workspace.is_some() {
        after.push(("esc", "back".to_string()));
    }
    after.extend([("?", "this list".to_string()), ("q", "quit".to_string())]);
    [
        vec![
            ("h j k l", "move".to_string()),
            ("v", "cards, board or table".to_string()),
            ("m", "front and back matter".to_string()),
            if app.view == View::Board {
                (SHIFT.0, SHIFT.1.to_string())
            } else {
                ("J K", "reorder".to_string())
            },
            ("e", format!("edit the {one}")),
            ("p", format!("preview the {one}")),
            ("enter", format!("{one} details")),
            ("a", format!("add {}", word.a())),
            ("x", "exclude or include".to_string()),
            ("c", "clear the next time note".to_string()),
            ("n", "notes and to-dos".to_string()),
            ("E", "edit the notes file".to_string()),
            ("I", "your ideas".to_string()),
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
    // The border and padding take 4.
    let width = (KEY_WIDTH + WHAT_WIDTH) as u16 + 4;
    if matches!(app.screen, Some(Screen::Ideas(_))) {
        let lines: Vec<Line> = ideas_view::HELP
            .iter()
            .map(|(k, w)| row(k, Line::from(*w)))
            .collect();
        let area = dialog(frame, "keys", width, lines.len() as u16);
        return frame.render_widget(Paragraph::new(lines), area);
    }
    let statuses = statuses(app);
    let [before, after] = help(app);
    let mut lines: Vec<Line> = before
        .iter()
        .map(|(k, w)| row(k, Line::from(w.clone())))
        .collect();
    lines.push(row("s", Line::from("choose a status")));
    let mut key = numbers(&statuses);
    for names in status_lines(&statuses) {
        lines.push(row(&std::mem::take(&mut key), names));
    }
    lines.extend(after.iter().map(|(k, w)| row(k, Line::from(w.clone()))));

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
            "I ideas",
        ]
    } else {
        vec![
            view.as_str(),
            "enter open",
            &status,
            "o note",
            "d description",
            "r reload",
            "I ideas",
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
