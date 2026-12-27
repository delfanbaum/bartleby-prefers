//! Drives the TUI with key presses against a copy of the fixtures, and renders it to a test
//! backend.

use crate::notes;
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

/// An exit status as an editor would give it.
fn exit(command: &str) -> std::process::ExitStatus {
    std::process::Command::new(command).status().unwrap()
}

fn write_more(path: &Path) -> anyhow::Result<std::process::ExitStatus> {
    let text = fs::read_to_string(path)?;
    fs::write(path, format!("{text}\nThree more words.\n"))?;
    Ok(exit("true"))
}

#[test]
fn editing_asks_for_a_status_and_a_note() {
    let f = Fixture::new();
    let mut app = f.project();
    app.edit_piece(0, write_more);
    let shown = screen(&mut app, 100, 20);
    assert!(shown.contains("+3 words this session"), "{shown}");
    press(&mut app, KeyCode::Char('3'));
    keys(&mut app, "read it 2 times");
    press(&mut app, KeyCode::Enter);
    assert!(app.modal.is_none());
    let piece = f.read("01-arrival.adoc");
    assert!(piece.contains(":status: done"), "{piece}");
    assert!(!piece.contains("read it"), "{piece}");
    let notes = f.read("_notes.adoc");
    assert!(
        notes.ends_with(&format!(
            "== Next time\n\n* 01-arrival.adoc: [{}] read it 2 times\n",
            crate::history::today()
        )),
        "{notes}"
    );
}

#[test]
fn skipping_or_accepting_the_panel_as_it_is_writes_nothing() {
    let f = Fixture::new();
    for key in [KeyCode::Esc, KeyCode::Enter] {
        let mut app = f.project();
        app.edit_piece(0, |_| Ok(exit("true")));
        let before = f.read("01-arrival.adoc");
        press(&mut app, key);
        assert!(app.modal.is_none());
        assert_eq!(f.read("01-arrival.adoc"), before);
    }
}

#[test]
fn a_failing_editor_skips_the_panel() {
    let f = Fixture::new();
    let mut app = f.project();
    app.edit_piece(0, |_| Ok(exit("false")));
    assert!(app.modal.is_none());
    assert!(app.message.is_some_and(|m| m.warn));
}

#[test]
fn a_adds_a_piece_after_the_selected_one() {
    let f = Fixture::new();
    let mut app = f.project();
    keys(&mut app, "a05-the-flood");
    press(&mut app, KeyCode::Enter);
    let manifest = f.read("_book.toml");
    let flood = manifest.find("05-the-flood.adoc").expect("listed");
    assert!(flood < manifest.find("02-the-house.adoc").unwrap());
    assert!(f.read("05-the-flood.adoc").starts_with("= The flood"));
    let pv = app.project.as_ref().unwrap();
    assert_eq!(pv.state.selected(), Some(1));
}

#[test]
fn x_excludes_a_piece_and_includes_it_again() {
    let f = Fixture::new();
    let mut app = f.project();
    keys(&mut app, "x");
    assert!(app.project.as_ref().unwrap().project.pieces[0].excluded);
    assert!(f.read("_book.toml").contains("# The novel."));
    keys(&mut app, "x");
    assert!(!app.project.as_ref().unwrap().project.pieces[0].excluded);
}

#[test]
fn the_project_view_shows_this_weeks_progress_and_the_next_note() {
    let f = Fixture::new();
    let mut app = f.project();
    app.edit_piece(0, write_more);
    keys(&mut app, "look at the tide");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Char('r'));
    let shown = screen(&mut app, 110, 24);
    assert!(shown.contains("today +3"), "{shown}");
    assert!(shown.contains("next: look at the tide"), "{shown}");
}

#[test]
fn help_opens_and_any_key_closes_it() {
    let f = Fixture::new();
    let mut app = f.project();
    keys(&mut app, "?");
    assert!(screen(&mut app, 100, 24).contains("exclude or include"));
    keys(&mut app, "q");
    assert!(app.modal.is_none());
    assert!(!app.quit);
}

#[test]
fn v_toggles_cards_which_move_in_a_grid() {
    let f = Fixture::new();
    let mut app = f.project();
    // Cards come first, three across.
    let shown = screen(&mut app, 100, 32);
    assert!(shown.contains("╔ 1  Arrival"), "{shown}");
    assert!(shown.contains("┌ 2  The House"), "{shown}");
    assert!(shown.contains("status: drafting"), "{shown}");
    assert!(shown.contains("excluded · status: drafting"), "{shown}");
    let selected = |app: &App| app.project.as_ref().unwrap().state.selected();
    keys(&mut app, "l");
    assert_eq!(selected(&app), Some(1));
    keys(&mut app, "j");
    assert_eq!(selected(&app), Some(4));
    keys(&mut app, "k");
    assert_eq!(selected(&app), Some(1));
    // Down from the third card lands on the last one, though nothing is right below it.
    keys(&mut app, "lj");
    assert_eq!(selected(&app), Some(4));
    keys(&mut app, "hv");
    assert!(screen(&mut app, 100, 32).contains("description"));
}

#[test]
fn m_shows_the_front_and_back_matter() {
    let f = Fixture::new();
    let manifest = f.read("_book.toml").replace(
        "pieces = [",
        "front_matter = [\"ded.adoc\"]\nback_matter = [\"gone.adoc\"]\npieces = [",
    );
    fs::write(f.novel().join("_book.toml"), manifest).unwrap();
    fs::write(f.novel().join("ded.adoc"), "= For M\n\nWords.\n").unwrap();
    let file = |app: &App| {
        let pv = app.project.as_ref().unwrap();
        let selected = pv.state.selected().unwrap();
        pv.project.pieces[selected].file.clone()
    };
    // In both views, with room for everything.
    for view in ["", "v"] {
        let mut app = f.project();
        keys(&mut app, view);
        let shown = screen(&mut app, 110, 40);
        assert!(!shown.contains("For M"), "{shown}");
        assert!(shown.contains("+1 front, +1 back"), "{shown}");
        // The missing file isn't on show, so the header speaks for it, even in a small window.
        let shown = screen(&mut app, 80, 24);
        assert!(shown.contains("! see the front or back matter"), "{shown}");
        assert_eq!(file(&app), "01-arrival.adoc");
        // Moving stops at what's on show.
        keys(&mut app, "kG");
        assert_eq!(file(&app), "99-acknowledgements.adoc");

        keys(&mut app, "m");
        let shown = screen(&mut app, 110, 40);
        assert!(shown.contains("f1") && shown.contains("For M"), "{shown}");
        assert!(shown.contains("b1") && !shown.contains("! see"), "{shown}");
        assert_eq!(file(&app), "99-acknowledgements.adoc");
        keys(&mut app, "g");
        assert_eq!(file(&app), "ded.adoc");
        // The only one in its list has nowhere to go.
        keys(&mut app, "J");
        assert_eq!(file(&app), "ded.adoc");
        // Hiding it moves to the nearest piece.
        keys(&mut app, "m");
        assert_eq!(file(&app), "01-arrival.adoc");
        keys(&mut app, "JK");
        assert_eq!(file(&app), "01-arrival.adoc");
    }
}

#[test]
fn opening_hidden_matter_shows_it() {
    let f = Fixture::new();
    let manifest = f.read("_book.toml");
    let manifest = format!("front_matter = [\"ded.adoc\"]\n{manifest}");
    fs::write(f.novel().join("_book.toml"), manifest).unwrap();
    fs::write(f.novel().join("ded.adoc"), "= For M\n\nWords.\n").unwrap();
    let mut app = f.project();
    app.open_item("ded.adoc", |_| Ok(exit("true")));
    let pv = app.project.as_ref().unwrap();
    assert!(pv.matter);
    assert_eq!(pv.state.selected(), Some(0));
}

#[test]
fn cards_scroll_to_the_selected_one() {
    let f = Fixture::new();
    let mut app = f.project();
    let shown = screen(&mut app, 40, 24);
    assert!(!shown.contains("Acknowledgements"), "{shown}");
    keys(&mut app, "G");
    let shown = screen(&mut app, 40, 24);
    assert!(shown.contains("╔ 5  Acknowledgements"), "{shown}");
}

#[test]
fn any_size_of_terminal_can_be_drawn() {
    let f = Fixture::new();
    for layout in ["", "v", "?", "a", "d", "t", "na", "review"] {
        let mut app = f.project();
        if layout == "review" {
            app.edit_piece(0, |_| Ok(exit("true")));
        } else {
            keys(&mut app, layout);
        }
        for (width, height) in [(1, 1), (10, 3), (31, 8), (300, 100)] {
            screen(&mut app, width, height);
        }
    }
}

#[test]
fn p_previews_the_piece_and_moves_between_pieces() {
    let f = Fixture::new();
    let mut app = f.project();
    keys(&mut app, "p");
    let shown = screen(&mut app, 100, 24);
    assert!(shown.contains("The boat came in at dawn"), "{shown}");
    // Comments aren't part of the page.
    assert!(!shown.contains("TODO"), "{shown}");
    keys(&mut app, "l");
    let shown = screen(&mut app, 100, 24);
    assert!(shown.contains("02-the-house.adoc"), "{shown}");
    keys(&mut app, "G#");
    screen(&mut app, 30, 8);
    press(&mut app, KeyCode::Esc);
    assert!(app.screen.is_none());
    assert_eq!(app.project.as_ref().unwrap().state.selected(), Some(1));
}

#[test]
fn n_shows_notes_beside_todos_and_ticks_them_off() {
    let f = Fixture::new();
    let mut app = f.project();
    let open = |text: &str| text.lines().filter(|l| l.starts_with("* [ ]")).count();
    let before = open(&f.read("_notes.adoc"));
    keys(&mut app, "n");
    let shown = screen(&mut app, 100, 30);
    assert!(
        shown.contains("notes") && shown.contains("To-dos"),
        "{shown}"
    );
    keys(&mut app, "aCheck the tides");
    press(&mut app, KeyCode::Enter);
    keys(&mut app, "oA second thought");
    press(&mut app, KeyCode::Enter);
    let notes = f.read("_notes.adoc");
    assert!(notes.contains("Check the tides") && notes.contains("A second thought"));
    assert_eq!(open(&notes), before + 1);

    keys(&mut app, " ");
    assert_eq!(open(&f.read("_notes.adoc")), before);
    // Narrow screens stack the panes.
    screen(&mut app, 40, 12);
    press(&mut app, KeyCode::Tab);
    keys(&mut app, "Gfd");
    screen(&mut app, 100, 8);
    press(&mut app, KeyCode::Esc);
    assert!(app.screen.is_none());
}

#[test]
fn f_narrows_to_the_selected_piece_and_new_todos_are_about_it() {
    let f = Fixture::new();
    let mut app = f.project();
    keys(&mut app, "jnfaFix the stairs");
    press(&mut app, KeyCode::Enter);
    assert!(
        f.read("_notes.adoc")
            .contains("02-the-house.adoc: Fix the stairs")
    );
    let shown = screen(&mut app, 100, 30);
    assert!(shown.contains("only The House"), "{shown}");
    assert!(shown.contains("Fix the stairs"), "{shown}");
}

#[test]
fn vims_paging_keys_scroll_the_preview() {
    let f = Fixture::new();
    let mut app = f.project();
    let file = app.project.as_ref().unwrap().project.pieces[0].path.clone();
    let body: String = (1..=80).map(|n| format!("Line number {n}.\n\n")).collect();
    fs::write(file, format!("= Long\n\n{body}")).unwrap();
    keys(&mut app, "p");
    screen(&mut app, 100, 24);
    let ctrl = |app: &mut App, c: char| {
        app.handle_key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::CONTROL));
        let Some(Screen::Preview(view)) = &app.screen else {
            panic!("left the preview on ctrl-{c}");
        };
        (view.scroll, view.page)
    };
    let (down, page) = ctrl(&mut app, 'f');
    assert_eq!(down, page - 1);
    assert_eq!(ctrl(&mut app, 'd').0, down + page / 2);
    assert_eq!(ctrl(&mut app, 'u').0, down);
    assert_eq!(ctrl(&mut app, 'b').0, 0);
    // `ctrl-e` isn't `e`.
    ctrl(&mut app, 'e');
    assert!(app.action.is_none());
}

#[test]
fn enter_opens_the_details_and_jumps_to_a_section() {
    let f = Fixture::new();
    let mut app = f.project();
    let file = app.project.as_ref().unwrap().project.pieces[0].path.clone();
    let filler: String = (1..=40).map(|n| format!("Line number {n}.\n\n")).collect();
    let source = format!(
        "= Long\n:description: A long one.\n\n{filler}'''\n\nThe far side.\n\n\
         // TODO: fix the far side\n\n{filler}"
    );
    fs::write(file, source).unwrap();
    keys(&mut app, "r");
    press(&mut app, KeyCode::Enter);
    let shown = screen(&mut app, 100, 24);
    for part in [
        "A long one.",
        "Sections",
        "line 4",
        "The far side.",
        "··· fix the far side",
    ] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
    keys(&mut app, "j");
    press(&mut app, KeyCode::Enter);
    let shown = screen(&mut app, 100, 24);
    let top = shown.lines().nth(2).unwrap();
    assert!(
        top.contains("│") && top.ends_with("The far side."),
        "{shown}"
    );
    // The panel hides, and comes back.
    keys(&mut app, "i");
    assert!(!screen(&mut app, 100, 24).contains("Sections"));
    keys(&mut app, "i");
    assert!(screen(&mut app, 100, 24).contains("Sections"));
    // A narrow screen shows one at a time.
    let shown = screen(&mut app, 60, 20);
    assert!(
        shown.contains("Sections") && !shown.contains("Line number 9."),
        "{shown}"
    );
    press(&mut app, KeyCode::Tab);
    let shown = screen(&mut app, 60, 20);
    assert!(
        !shown.contains("Sections") && shown.contains("Line number 7."),
        "{shown}"
    );
    keys(&mut app, "l");
    screen(&mut app, 30, 8);
    press(&mut app, KeyCode::Esc);
    assert!(app.screen.is_none());
}

#[test]
fn space_in_the_panel_ticks_a_todo() {
    let f = Fixture::new();
    let mut app = f.project();
    let project = &app.project.as_ref().unwrap().project;
    notes::add_todo(project, "Mind the gap", Some("01-arrival.adoc")).unwrap();
    press(&mut app, KeyCode::Enter);
    screen(&mut app, 100, 30);
    keys(&mut app, "G");
    // The last thing listed is a comment, so the one before it is the new to-do.
    let shown = screen(&mut app, 100, 30);
    if shown.contains("··· ") {
        keys(&mut app, "k");
    }
    keys(&mut app, " ");
    assert!(
        f.read("_notes.adoc")
            .contains("[x] 01-arrival.adoc: Mind the gap")
    );
    assert!(!screen(&mut app, 100, 30).contains("Mind the gap"));
}

#[test]
fn d_edits_the_description_in_a_dialog() {
    let f = Fixture::new();
    let mut app = f.project();
    keys(&mut app, "d");
    let shown = screen(&mut app, 100, 24);
    let row = |text: &str| shown.lines().position(|l| l.contains(text));
    assert!(row("┌ Arrival: description ").is_some(), "{shown}");
    let typing = row("│ The boat comes in.").expect("the description as it was");
    assert!((6..18).contains(&typing), "{shown}");
    // A change at the start, and enough at the end to wrap.
    press(&mut app, KeyCode::Home);
    keys(&mut app, "Dawn. ");
    press(&mut app, KeyCode::End);
    let more = " Nobody on the quay is waiting for it, or so they all say later.";
    keys(&mut app, more);
    let shown = screen(&mut app, 100, 24);
    assert!(shown.contains("│ Dawn. The boat comes in."), "{shown}");
    assert!(shown.contains("say later."), "{shown}");
    press(&mut app, KeyCode::Enter);
    assert!(app.modal.is_none());
    let line = format!(":description: Dawn. The boat comes in.{more}\n");
    assert!(f.read("01-arrival.adoc").contains(&line));
}

#[test]
fn every_prompt_is_a_dialog() {
    let f = Fixture::new();
    for (opened_by, title) in [
        ("t", "┌ Arrival: target (words) "),
        ("a", "┌ Add a piece after 01-arrival.adoc "),
        ("na", "┌ New to-do "),
        ("no", "┌ New note "),
    ] {
        let mut app = f.project();
        keys(&mut app, opened_by);
        let shown = screen(&mut app, 100, 24);
        assert!(shown.contains(title), "{shown}");
        press(&mut app, KeyCode::Esc);
        assert!(!screen(&mut app, 100, 24).contains(title));
    }
}

#[test]
fn the_panel_shows_the_newest_note_and_the_older_ones_when_asked() {
    let f = Fixture::new();
    let piece = f.novel().join("01-arrival.adoc");
    fs::write(&piece, "= Arrival\n").unwrap();
    let notes = f.read("_notes.adoc")
        + "\n== Next time\n\n* 01-arrival.adoc: by hand\n\
           * 01-arrival.adoc: [2026-12-20] the quay\n* 01-arrival.adoc: [2026-12-21] the tide\n";
    fs::write(f.novel().join("_notes.adoc"), notes).unwrap();
    let mut app = f.project();
    press(&mut app, KeyCode::Enter);
    let shown = screen(&mut app, 100, 30);
    for part in ["- the tide", "2026-12-21", "▸ 2 older"] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
    assert!(!shown.contains("the quay"), "{shown}");

    let at = |app: &App| {
        let Some(Screen::Preview(view)) = &app.screen else {
            panic!("left the preview");
        };
        let mut targets = view.targets.iter();
        targets.position(|t| matches!(t, detail::Target::OlderNotes))
    };
    for _ in 0..at(&app).expect("a line to pick") {
        keys(&mut app, "j");
    }
    press(&mut app, KeyCode::Enter);
    let shown = screen(&mut app, 100, 30);
    let find = |text: &str| {
        shown
            .find(text)
            .unwrap_or_else(|| panic!("{text}: {shown}"))
    };
    assert!(find("▾ 2 older") < find("- the quay"));
    assert!(find("2026-12-20") < find("- by hand"));
    press(&mut app, KeyCode::Enter);
    assert!(!screen(&mut app, 100, 30).contains("the quay"));
}
