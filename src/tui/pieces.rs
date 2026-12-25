//! Adding, excluding and including pieces from the project view.

use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::{App, Modal};
use crate::add::{self, Added};
use crate::edit;
use crate::manifest::Place;
use crate::project::Project;
use crate::write::WriteOutcome;

impl App {
    pub(super) fn handle_add_key(&mut self, key: KeyEvent) {
        let Some(Modal::Add(name)) = self.modal.as_mut() else {
            return;
        };
        match key.code {
            KeyCode::Esc => self.modal = None,
            KeyCode::Enter => {
                let name = name.trim().to_string();
                self.modal = None;
                if !name.is_empty() {
                    self.add_piece(&name);
                }
            }
            KeyCode::Backspace => {
                name.pop();
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => name.clear(),
            KeyCode::Char(c) => name.push(c),
            _ => {}
        }
    }

    /// Adds `name`, relative to the project, after the selected piece and selects it.
    fn add_piece(&mut self, name: &str) {
        let Some(pv) = self.project.as_mut() else {
            return;
        };
        let after = pv
            .state
            .selected()
            .and_then(|i| pv.project.pieces.get(i))
            .map(|p| p.file.clone());
        let place = after.as_deref().map_or(Place::At(usize::MAX), Place::After);
        let root = pv.project.root.clone();
        match add::add(&mut pv.project, name, None, place, &root) {
            Err(e) => self.warn(format!("{e:#}")),
            Ok(Added {
                outcome: outcome @ WriteOutcome::SideFile { .. },
                ..
            }) => self.warn(edit::describe_short(&outcome, "order")),
            Ok(added) => {
                let index = pv.project.pieces.iter().position(|p| p.file == added.file);
                if index.is_some() {
                    pv.state.select(index);
                }
                match added.warning {
                    Some(warning) => self.warn(format!("progress not recorded: {warning}")),
                    None if added.created => self.info(format!("Created {}.", added.file)),
                    None => self.info(format!("Added {}.", added.file)),
                }
            }
        }
    }

    pub(super) fn toggle_excluded(&mut self) {
        let Some(pv) = self.project.as_mut() else {
            return;
        };
        let Some(index) = pv.state.selected() else {
            return;
        };
        let excluded = !pv.project.pieces[index].excluded;
        let file = pv.project.pieces[index].file.clone();
        let outcome = edit::set_excluded(&mut pv.project, index, excluded);
        // Reload either way: an included piece is checked again, and if the manifest was open
        // in an editor, nothing changed.
        match Project::load(&pv.project.root) {
            Ok(project) => pv.replace(project, Some(index)),
            Err(e) => return self.warn(e.to_string()),
        }
        match outcome {
            Err(e) => self.warn(e.to_string()),
            Ok(outcome @ WriteOutcome::SideFile { .. }) => {
                self.warn(edit::describe_short(&outcome, "exclude list"))
            }
            Ok(_) => {
                let verb = if excluded { "excluded" } else { "included" };
                self.info(format!("{file} is now {verb}."));
            }
        }
    }
}
