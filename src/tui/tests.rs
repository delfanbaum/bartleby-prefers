//! Drives the TUI with key presses against a copy of the fixtures, and renders it to a test
//! backend.

use std::fs;
use std::path::{Path, PathBuf};

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use super::*;

struct Fixture {
    tmp: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        copy_dir(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/workspace"),
            tmp.path(),
        );
        Fixture { tmp }
    }

    fn novel(&self) -> PathBuf {
        self.tmp.path().join("prose/the-salt-year")
    }

    fn read(&self, file: &str) -> String {
        fs::read_to_string(self.novel().join(file)).unwrap()
    }

    fn project(&self) -> App {
        App::new(Location::Project(self.novel())).unwrap()
    }

    fn workspace(&self) -> App {
        App::new(Location::Workspace(self.tmp.path().to_path_buf())).unwrap()
    }
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).unwrap();
        }
    }
}

fn press(app: &mut App, code: KeyCode) {
    app.handle_key(KeyEvent::new(code, KeyModifiers::NONE));
}

fn keys(app: &mut App, text: &str) {
    for c in text.chars() {
        press(app, KeyCode::Char(c));
    }
}

fn screen(app: &mut App, width: u16, height: u16) -> String {
    let mut terminal = Terminal::new(TestBackend::new(width, height)).unwrap();
    terminal.draw(|frame| ui::draw(frame, app)).unwrap();
    let buffer = terminal.backend().buffer();
    buffer
        .content()
        .chunks(width as usize)
        .map(|row| {
            let line: String = row.iter().map(|cell| cell.symbol()).collect();
            format!("{}\n", line.trim_end())
        })
        .collect()
}

#[test]
fn the_workspace_opens_a_project_and_comes_back() {
    let f = Fixture::new();
    let mut app = f.workspace();
    assert!(screen(&mut app, 110, 20).contains("The Salt Year"));
    press(&mut app, KeyCode::End);
    press(&mut app, KeyCode::Enter);
    assert!(screen(&mut app, 110, 20).contains("Arrival"));
    press(&mut app, KeyCode::Esc);
    assert!(app.project.is_none());
}

#[test]
fn a_number_sets_the_status_of_the_selected_piece() {
    let f = Fixture::new();
    let mut app = f.project();
    keys(&mut app, "3");
    assert!(f.read("01-arrival.adoc").contains(":status: done"));
}
