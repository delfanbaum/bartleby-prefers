//! Choosing a status from a list, for a piece or for a project.

use ratatui::Frame;
use ratatui::crossterm::event::{KeyCode, KeyEvent};
use ratatui::style::{Modifier, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use super::keys::{picked_status, status_choice};
use super::ui::dialog;
use super::{App, Modal};
use crate::format::MetaKey;
use crate::status::Statuses;

const KEYS: &str = "j/k or s move · enter set · esc cancel";
const WIDTH: u16 = 44;

pub(crate) struct StatusPicker {
    /// The piece it's for, or `None` for the project selected in the workspace.
    piece: Option<usize>,
    title: String,
    statuses: Statuses,
    /// The one it has, by position. `None` if it isn't one it can have.
    current: Option<usize>,
    choice: usize,
}

impl App {
    /// Opens the list for what's selected in the view on screen.
    pub(super) fn pick_status(&mut self) {
        let picker = if let Some(pv) = &self.project {
            let Some(index) = pv.state.selected() else {
                return;
            };
            let piece = &pv.project.pieces[index];
            let statuses = pv.project.manifest.statuses.clone();
            let known = piece.unknown_status.is_none();
            StatusPicker {
                piece: Some(index),
                title: piece.title.clone(),
                current: statuses.position(&piece.status).filter(|_| known),
                choice: 0,
                statuses,
            }
        } else {
            let Some(p) = self.workspace.as_ref().and_then(|ws| ws.selected()) else {
                return;
            };
            if let Some(e) = p.error.clone() {
                return self.warn(e);
            }
            let statuses = Statuses::of_projects();
            let status = p.status.as_deref().filter(|_| p.unknown_status.is_none());
            StatusPicker {
                piece: None,
                title: p.title.clone(),
                current: status.and_then(|s| statuses.position(s)),
                choice: 0,
                statuses,
            }
        };
        self.modal = Some(Modal::Status(StatusPicker {
            choice: picker.current.unwrap_or(0),
            ..picker
        }));
    }

    pub(super) fn handle_status_key(&mut self, key: KeyEvent) {
        let Some(Modal::Status(picker)) = self.modal.as_mut() else {
            return;
        };
        let count = picker.statuses.len();
        let status = match key.code {
            KeyCode::Esc | KeyCode::Char('q') => {
                self.modal = None;
                return;
            }
            KeyCode::Down | KeyCode::Tab | KeyCode::Char('j' | 's') => {
                picker.choice = (picker.choice + 1) % count;
                return;
            }
            KeyCode::Up | KeyCode::BackTab | KeyCode::Char('k') => {
                picker.choice = (picker.choice + count - 1) % count;
                return;
            }
            KeyCode::Enter => picker.statuses.get(picker.choice).map(String::from),
            code => picked_status(code, &picker.statuses),
        };
        let Some(status) = status else {
            return;
        };
        let piece = picker.piece;
        self.modal = None;
        match piece {
            Some(index) => self.set(index, MetaKey::Status, &status),
            None => self.set_project(MetaKey::Status, &status),
        }
    }
}

pub(super) fn draw(frame: &mut Frame, picker: &StatusPicker) {
    let count = picker.statuses.len();
    let title = format!("{}: status", picker.title);
    let inner = dialog(frame, &title, WIDTH, count as u16 + 2);
    let mut lines: Vec<Line> = picker
        .statuses
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let (label, style) = status_choice(i, name, count);
            let mut line = Line::from(if i == picker.choice {
                vec![
                    "▌ ".cyan(),
                    Span::styled(label, style.add_modifier(Modifier::BOLD)),
                ]
            } else {
                vec![Span::raw("  "), Span::styled(label, style)]
            });
            if picker.current == Some(i) {
                line.push_span("  now".dim());
            }
            line
        })
        .collect();
    lines.extend([Line::default(), Line::from(KEYS).dim()]);
    // In a small window, keep the choice in sight.
    let scroll = (picker.choice as u16 + 1).saturating_sub(inner.height);
    frame.render_widget(Paragraph::new(lines).scroll((scroll, 0)), inner);
}
