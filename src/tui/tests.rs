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
fn help_lists_the_keys_and_statuses_of_the_view_it_is_opened_in() {
    let f = Fixture::new();
    let mut app = f.workspace();
    press(&mut app, KeyCode::End);
    keys(&mut app, "?");
    let shown = screen(&mut app, 80, 24);
    for part in [
        "open the project",
        "choose a status",
        "1-4        1 active  2 hold  3 review  4 done",
        "add a dated note",
        "q esc      quit",
    ] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
    assert!(!shown.contains("exclude or include"), "{shown}");
    // Any key closes it, and does nothing else.
    keys(&mut app, "q");
    assert!(app.modal.is_none() && !app.quit);

    press(&mut app, KeyCode::Enter);
    keys(&mut app, "?");
    let shown = screen(&mut app, 80, 24);
    for part in [
        "h j k l    move",
        "1-3        1 drafting  2 revision  3 done",
        "esc        back",
        "q          quit",
    ] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
}

#[test]
fn help_wraps_a_projects_own_statuses_and_still_fits() {
    let f = Fixture::new();
    let manifest = f.read("_book.toml");
    let statuses =
        r#"statuses = ["sketch", "draft", "review", "revise", "out on submission", "done"]"#;
    fs::write(
        f.novel().join("_book.toml"),
        format!("{statuses}\n{manifest}"),
    )
    .unwrap();
    let mut app = f.project();
    assert!(screen(&mut app, 130, 24).contains("s/1-6 status"));
    keys(&mut app, "?");
    let shown = screen(&mut app, 80, 24);
    for part in [
        "h j k l    move",
        "1-6        1 sketch",
        "5 out on submission",
        "6 done",
        "q          quit",
    ] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
}

#[test]
fn the_footer_always_has_room_for_help() {
    let f = Fixture::new();
    assert!(screen(&mut f.workspace(), 80, 24).contains("s/1-4 status"));
    for mut app in [f.workspace(), f.project()] {
        for width in [40, 80, 130] {
            let shown = screen(&mut app, width, 24);
            assert!(shown.contains("? more · q quit"), "{width}: {shown}");
        }
    }
}

#[test]
fn setting_a_status_says_which() {
    let f = Fixture::new();
    let mut app = f.workspace();
    press(&mut app, KeyCode::End);
    keys(&mut app, "2");
    assert!(screen(&mut app, 80, 24).contains("The Salt Year: status set to hold."));
    press(&mut app, KeyCode::Enter);
    keys(&mut app, "3");
    assert!(screen(&mut app, 80, 24).contains("Arrival: status set to done."));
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
    // Then the board, then the table.
    keys(&mut app, "hvv");
    assert!(screen(&mut app, 100, 32).contains("description"));
    keys(&mut app, "v");
    assert_eq!(app.view, View::Cards);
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
    // In the cards and the table, with room for everything.
    for view in ["", "vv"] {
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
    for layout in [
        "", "v", "vG", "vmL", "vv", "?", "s", "a", "d", "t", "na", "review",
    ] {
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

#[test]
fn c_clears_a_pieces_note_and_keeps_it_among_the_older_ones() {
    let f = Fixture::new();
    fs::write(f.novel().join("01-arrival.adoc"), "= Arrival\n").unwrap();
    let notes = f.read("_notes.adoc") + "\n== Next time\n\n* 01-arrival.adoc: the quay\n";
    fs::write(f.novel().join("_notes.adoc"), notes).unwrap();

    // From the list of pieces, and from the panel.
    for enter in [false, true] {
        let mut app = f.project();
        if enter {
            keys(&mut app, "c");
            let cleared = f.read("_notes.adoc") + "* 01-arrival.adoc: the tide\n";
            fs::write(f.novel().join("_notes.adoc"), cleared).unwrap();
            app = f.project();
            press(&mut app, KeyCode::Enter);
            assert!(screen(&mut app, 100, 30).contains("- the tide"));
        }
        keys(&mut app, "c");
        let pv = app.project.as_ref().unwrap();
        assert_eq!(pv.project.pieces[0].next_note, None);
        let written = f.read("_notes.adoc");
        assert!(written.ends_with("] (done)\n"), "{written}");
        // Again writes nothing.
        keys(&mut app, "c");
        assert_eq!(f.read("_notes.adoc"), written);
    }

    let mut app = f.project();
    press(&mut app, KeyCode::Enter);
    let shown = screen(&mut app, 100, 30);
    assert!(shown.contains("▸ 2 older"), "{shown}");
    assert!(!shown.contains("the tide"), "{shown}");
}

#[test]
fn c_clears_a_projects_note_in_the_workspace() {
    let f = Fixture::new();
    describe_novel(&f);
    let mut app = f.workspace();
    press(&mut app, KeyCode::End);
    keys(&mut app, "c");
    let shown = screen(&mut app, 92, 40);
    assert!(!shown.contains("Part two is drafted"), "{shown}");
    let written = f.read("_notes.adoc");
    assert!(written.contains("Part two is drafted"), "{written}");
    assert!(written.ends_with("] (done)\n"), "{written}");
}

#[test]
fn c_keeps_a_note_that_was_added_since_it_was_shown() {
    let f = Fixture::new();
    fs::write(f.novel().join("01-arrival.adoc"), "= Arrival\n").unwrap();
    let path = f.novel().join("_notes.adoc");
    let first = f.read("_notes.adoc") + "\n== Next time\n\n* 01-arrival.adoc: the quay\n";
    // Added to one that was shown, and to a piece that showed none.
    for before in [first.clone(), f.read("_notes.adoc")] {
        fs::write(&path, &before).unwrap();
        let mut app = f.project();
        let unseen = format!("{first}* 01-arrival.adoc: unseen\n");
        fs::write(&path, &unseen).unwrap();
        keys(&mut app, "c");
        assert_eq!(f.read("_notes.adoc"), unseen);
        assert!(app.message.as_ref().is_some_and(|m| m.warn));
        assert!(screen(&mut app, 110, 24).contains("next: unseen"));
        // Now that it has been seen.
        keys(&mut app, "c");
        assert!(f.read("_notes.adoc").ends_with("] (done)\n"));
    }
}

#[test]
fn c_keeps_a_project_note_that_was_added_since_it_was_shown() {
    let f = Fixture::new();
    describe_novel(&f);
    let mut app = f.workspace();
    press(&mut app, KeyCode::End);
    let unseen = f.read("_notes.adoc") + "* [2019-12-30] unseen\n";
    fs::write(f.novel().join("_notes.adoc"), &unseen).unwrap();
    keys(&mut app, "c");
    assert_eq!(f.read("_notes.adoc"), unseen);
    assert!(screen(&mut app, 92, 40).contains("unseen"));
}

/// Gives the novel a status, a description and dated notes, one of them about a piece.
fn describe_novel(f: &Fixture) {
    let manifest = f.read("_book.toml").replace(
        "target = 90000",
        "target = 90000\nstatus = \"hold\"\ndescription = \"Mara goes home to sell the house.\"",
    );
    fs::write(f.novel().join("_book.toml"), manifest).unwrap();
    let notes = f.read("_notes.adoc")
        + "\n== Next time\n\n* [2019-12-20] an old plan\n* [2019-12-28] Part two is drafted. Next \
           is the flood, but the letters need dates first or the timeline will not hold up at \
           all by the end of it.\n* 01-arrival.adoc: [2019-12-29] the tide\n";
    fs::write(f.novel().join("_notes.adoc"), notes).unwrap();
}

#[test]
fn the_workspace_shows_each_projects_status_description_and_newest_note() {
    let f = Fixture::new();
    describe_novel(&f);
    let mut app = f.workspace();
    press(&mut app, KeyCode::End);
    let rows = screen(&mut app, 92, 40);
    for part in [
        "prose/",
        "▌ The Salt Year  [hold]  novel",
        "▌ Mara goes home to sell the house.",
        "▌ 2019-12-28  Part two is drafted.",
        // Wrapped, not cut off.
        "by the end of it.",
        "[active]",
    ] {
        assert!(rows.contains(part), "{part}: {rows}");
    }
    assert!(
        !rows.contains("an old plan") && !rows.contains("the tide"),
        "{rows}"
    );

    keys(&mut app, "v");
    let cards = screen(&mut app, 92, 40);
    for part in [
        "╔ The Salt Year [hold] ═",
        "Mara goes home",
        "2019-12-28  Part two",
    ] {
        assert!(cards.contains(part), "{part}: {cards}");
    }
    // The settings are separate.
    press(&mut app, KeyCode::Enter);
    assert_eq!(app.view, View::Cards);
    assert!(screen(&mut app, 92, 40).contains("Arrival"));
}

#[test]
fn a_project_is_changed_from_the_workspace_in_the_same_dialog() {
    let f = Fixture::new();
    let mut app = f.workspace();
    press(&mut app, KeyCode::End);
    keys(&mut app, "ss");
    press(&mut app, KeyCode::Enter);
    assert!(f.read("_book.toml").contains("status = \"hold\""));
    keys(&mut app, "3");
    assert!(f.read("_book.toml").contains("status = \"review\""));
    assert!(screen(&mut app, 92, 40).contains("The Salt Year  [review]"));

    keys(&mut app, "d");
    assert!(screen(&mut app, 92, 40).contains("┌ The Salt Year: description "));
    keys(&mut app, "A house by the sea.");
    press(&mut app, KeyCode::Enter);
    keys(&mut app, "o");
    assert!(screen(&mut app, 92, 40).contains("┌ The Salt Year: new note "));
    keys(&mut app, "Send it to Sam");
    press(&mut app, KeyCode::Enter);
    let shown = screen(&mut app, 92, 40);
    for part in [
        "A house by the sea.",
        "Send it to Sam",
        "The Salt Year: note added.",
    ] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
    let today = crate::history::today();
    let entry = format!("* [{today}] Send it to Sam\n");
    assert!(f.read("_notes.adoc").contains(&entry));
    assert!(
        f.read("_book.toml")
            .contains("# The novel. Comments here must survive")
    );

    // Skipped or empty, a note writes nothing.
    let before = f.read("_notes.adoc");
    keys(&mut app, "ono");
    press(&mut app, KeyCode::Esc);
    keys(&mut app, "o");
    press(&mut app, KeyCode::Enter);
    assert_eq!(f.read("_notes.adoc"), before);

    // It's with the other notes in the project too.
    press(&mut app, KeyCode::Enter);
    keys(&mut app, "n");
    assert!(screen(&mut app, 92, 40).contains("Send it to Sam"));
}

#[test]
fn a_project_open_in_an_editor_is_left_alone() {
    let f = Fixture::new();
    let mut app = f.workspace();
    press(&mut app, KeyCode::End);
    let before = f.read("_book.toml");
    fs::write(f.novel().join("._book.toml.swp"), "").unwrap();
    keys(&mut app, "2");
    assert_eq!(f.read("_book.toml"), before);
    assert!(app.message.as_ref().is_some_and(|m| m.warn));
    assert!(screen(&mut app, 92, 40).contains("The Salt Year  [active]"));
}

#[test]
fn a_broken_project_says_so_and_cannot_be_changed() {
    let f = Fixture::new();
    fs::write(f.novel().join("_book.toml"), "pieces = 3\n").unwrap();
    let mut app = f.workspace();
    press(&mut app, KeyCode::End);
    for key in ["s", "d", "o"] {
        keys(&mut app, key);
        assert!(app.modal.is_none());
        assert!(app.message.as_ref().is_some_and(|m| m.warn), "{key}");
    }
    assert_eq!(f.read("_book.toml"), "pieces = 3\n");
    keys(&mut app, "k");
    assert!(screen(&mut app, 92, 40).contains("error:"));
    keys(&mut app, "v");
    assert!(screen(&mut app, 92, 40).contains("error:"));
}

#[test]
fn project_cards_move_by_strip_and_scroll() {
    let f = Fixture::new();
    for name in ["a", "b", "c"] {
        copy_dir(&f.novel(), &f.tmp.path().join("prose").join(name));
    }
    let mut app = f.workspace();
    keys(&mut app, "v");
    let selected = |app: &App| {
        let root = app
            .workspace
            .as_ref()
            .unwrap()
            .selected()
            .unwrap()
            .root
            .clone();
        root.file_name().unwrap().to_string_lossy().into_owned()
    };
    // Two across: small-hours alone, then a b, c messy, and the-salt-year.
    let shown = screen(&mut app, 92, 20);
    assert!(
        shown.contains("poetry/") && shown.contains("╔ Small Hours"),
        "{shown}"
    );
    keys(&mut app, "j");
    assert_eq!(selected(&app), "a");
    keys(&mut app, "lj");
    assert_eq!(selected(&app), "messy");
    let shown = screen(&mut app, 92, 20);
    assert!(shown.contains("╔ "), "{shown}");
    keys(&mut app, "j");
    assert_eq!(selected(&app), "the-salt-year");
    keys(&mut app, "jh");
    assert_eq!(selected(&app), "messy");
    keys(&mut app, "gk");
    assert_eq!(selected(&app), "small-hours");
    assert!(screen(&mut app, 92, 20).contains("poetry/"));
}

#[test]
fn any_size_of_terminal_can_show_the_workspace() {
    let f = Fixture::new();
    describe_novel(&f);
    for layout in ["", "v", "d", "o", "vG", "G", "vv", "vvlL", "s"] {
        let mut app = f.workspace();
        keys(&mut app, layout);
        for (width, height) in [(1, 1), (10, 3), (31, 8), (60, 12), (300, 100)] {
            screen(&mut app, width, height);
        }
    }
}

#[test]
fn the_board_has_a_column_for_each_status() {
    let f = Fixture::new();
    let mut app = f.project();
    keys(&mut app, "v");
    let shown = screen(&mut app, 94, 30);
    let headers = shown.lines().find(|l| l.contains("1 drafting")).unwrap();
    assert!(
        headers.contains("2 revision 1") && headers.contains("3 done 1"),
        "{shown}"
    );
    assert!(shown.contains("╔ 1  Arrival"), "{shown}");
    assert!(shown.contains("v table · H/L move"), "{shown}");
    // All three fit in the usual width.
    let shown = screen(&mut app, 80, 24);
    assert!(shown.contains("3 done") && !shown.contains('›'), "{shown}");
}

#[test]
fn moving_a_card_on_the_board_sets_its_status_and_keeps_it_selected() {
    let f = Fixture::new();
    let mut app = f.project();
    let selected = |app: &App| app.project.as_ref().unwrap().state.selected();
    keys(&mut app, "vL");
    assert!(f.read("01-arrival.adoc").contains(":status: revision"));
    assert_eq!(selected(&app), Some(0));
    assert!(screen(&mut app, 94, 30).contains("Arrival: status set to revision."));
    // It stops at the last column.
    keys(&mut app, "LLL");
    assert!(f.read("01-arrival.adoc").contains(":status: done"));
    keys(&mut app, "HHH");
    assert!(f.read("01-arrival.adoc").contains(":status: drafting"));
    assert_eq!(selected(&app), Some(0));
}

#[test]
fn the_board_moves_by_column_and_never_reorders() {
    let f = Fixture::new();
    let mut app = f.project();
    keys(&mut app, "v");
    screen(&mut app, 94, 30);
    let status = |app: &App| {
        let pv = app.project.as_ref().unwrap();
        pv.project.pieces[pv.state.selected().unwrap()]
            .status
            .clone()
    };
    keys(&mut app, "j");
    assert_eq!(status(&app), "drafting");
    keys(&mut app, "l");
    assert_eq!(status(&app), "revision");
    keys(&mut app, "ll");
    assert_eq!(status(&app), "done");
    // With nothing in revision, it goes straight past.
    keys(&mut app, "hLh");
    assert_eq!(status(&app), "drafting");

    let before = f.read("_book.toml");
    keys(&mut app, "gJK");
    assert_eq!(f.read("_book.toml"), before);
    assert!(screen(&mut app, 94, 30).contains("can't reorder pieces on the board"));
}

#[test]
fn a_board_scrolls_down_and_across() {
    let f = Fixture::new();
    let mut app = f.project();
    keys(&mut app, "v");
    // One column across, and one card down.
    let shown = screen(&mut app, 30, 15);
    assert!(
        shown.contains("Arrival") && shown.contains("more below") && shown.contains('›'),
        "{shown}"
    );
    keys(&mut app, "G");
    let shown = screen(&mut app, 30, 15);
    assert!(
        shown.contains("╔ ") && shown.contains("more above"),
        "{shown}"
    );
    keys(&mut app, "l");
    let shown = screen(&mut app, 30, 15);
    assert!(
        shown.contains("‹ 2 revision") && shown.contains("╔ 2  The House"),
        "{shown}"
    );
}

#[test]
fn projects_have_a_board_too() {
    let f = Fixture::new();
    describe_novel(&f);
    let mut app = f.workspace();
    keys(&mut app, "vv");
    let shown = screen(&mut app, 80, 30);
    for part in ["1 active", "2 hold 1", "3 review 0", "4 done 0", "prose/"] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
    keys(&mut app, "l");
    assert!(screen(&mut app, 80, 30).contains("╔ The Salt Year"));
    keys(&mut app, "L");
    assert!(f.read("_book.toml").contains("status = \"review\""));
    let shown = screen(&mut app, 80, 30);
    assert!(
        shown.contains("3 review 1") && shown.contains("╔ The Salt Year"),
        "{shown}"
    );
    press(&mut app, KeyCode::Enter);
    assert!(app.project.is_some());
}

#[test]
fn a_broken_project_stays_put_on_the_board() {
    let f = Fixture::new();
    fs::write(f.novel().join("_book.toml"), "pieces = 3\n").unwrap();
    let mut app = f.workspace();
    press(&mut app, KeyCode::End);
    keys(&mut app, "vvL");
    assert!(app.message.as_ref().is_some_and(|m| m.warn));
    assert_eq!(f.read("_book.toml"), "pieces = 3\n");
    assert!(screen(&mut app, 80, 40).contains("error:"));
}

/// Whether the workspace on screen has this text, at the usual size.
fn shows(app: &mut App, text: &str) -> bool {
    screen(app, 92, 40).contains(text)
}

#[test]
fn x_makes_a_dead_letter_and_d_shows_it_dimmed() {
    let f = Fixture::new();
    for views in ["", "v", "vv"] {
        let mut app = f.workspace();
        keys(&mut app, views);
        press(&mut app, KeyCode::End);
        while !app
            .workspace
            .as_ref()
            .unwrap()
            .selected()
            .unwrap()
            .root
            .ends_with("the-salt-year")
        {
            keys(&mut app, "j");
        }
        keys(&mut app, "x");
        assert!(f.read("_book.toml").contains("dead_letter = true"));
        assert!(shows(&mut app, "made a dead letter"));
        keys(&mut app, "k");
        assert!(!shows(&mut app, "The Salt Year"));
        assert!(shows(&mut app, "2 projects  ·  1 dead letter (D)"));
        assert!(app.workspace.as_ref().unwrap().selected().is_some());

        keys(&mut app, "D");
        assert!(shows(&mut app, "The Salt Year") && shows(&mut app, "1 dead letter shown (D)"));
        let mut terminal = Terminal::new(TestBackend::new(92, 40)).unwrap();
        terminal.draw(|frame| ui::draw(frame, &mut app)).unwrap();
        let buffer = terminal.backend().buffer();
        let dim = |text: &str| {
            let cells = buffer.content().windows(text.len());
            let mut found = cells.filter(|w| {
                w.iter()
                    .map(|c| c.symbol())
                    .eq(text.split("").filter(|s| !s.is_empty()))
            });
            let cell = &found.next().unwrap()[0];
            cell.modifier.contains(ratatui::style::Modifier::DIM)
        };
        assert!(dim("The Salt Year"), "{views}");
        assert!(!dim("Small Hours"), "{views}");

        press(&mut app, KeyCode::End);
        while !app
            .workspace
            .as_ref()
            .unwrap()
            .selected()
            .unwrap()
            .root
            .ends_with("the-salt-year")
        {
            keys(&mut app, "j");
        }
        keys(&mut app, "x");
        assert!(f.read("_book.toml").contains("dead_letter = false"));
        assert!(shows(&mut app, "3 projects") && !shows(&mut app, "(D)"));
    }
}

#[test]
fn a_dead_letters_folder_is_out_of_sight_and_x_cannot_change_that() {
    let f = Fixture::new();
    copy_dir(&f.novel(), &f.tmp.path().join("dead-letters/old-novel"));
    let before =
        fs::read_to_string(f.tmp.path().join("dead-letters/old-novel/_book.toml")).unwrap();
    let mut app = f.workspace();
    assert!(shows(&mut app, "3 projects  ·  1 dead letter (D)"));
    assert!(!shows(&mut app, "dead-letters/"));
    keys(&mut app, "Dgx");
    assert!(shows(&mut app, "move it out of there"));
    let after = fs::read_to_string(f.tmp.path().join("dead-letters/old-novel/_book.toml")).unwrap();
    assert_eq!(before, after);
}

#[test]
fn a_workspace_of_only_dead_letters_says_so() {
    let f = Fixture::new();
    let mut app = f.workspace();
    keys(&mut app, "xxx");
    for layout in ["", "v", "v"] {
        keys(&mut app, layout);
        assert!(shows(&mut app, "Every project here is a dead letter."));
        // Nothing is selected, so nothing happens.
        keys(&mut app, "jklhLHsxdo");
        press(&mut app, KeyCode::Enter);
        assert!(app.project.is_none() && app.modal.is_none());
    }
    keys(&mut app, "D");
    assert!(shows(&mut app, "The Salt Year"));
}

#[test]
fn editing_a_dead_letter_asks_whether_to_redeliver_it() {
    let f = Fixture::new();
    let manifest = format!("dead_letter = true\n{}", f.read("_book.toml"));
    fs::write(f.novel().join("_book.toml"), &manifest).unwrap();
    let mut app = f.project();
    assert!(screen(&mut app, 100, 24).contains("novel  dead letter"));
    for close in [KeyCode::Esc, KeyCode::Enter] {
        app.edit_piece(0, write_more);
        assert!(matches!(app.modal, Some(Modal::Review(_))));
        press(&mut app, close);
        assert!(screen(&mut app, 100, 24).contains("I would prefer not to"));
        // An extra enter isn't an answer.
        press(&mut app, KeyCode::Enter);
        assert!(app.modal.is_some());
        keys(&mut app, "n");
        assert!(app.modal.is_none());
        assert_eq!(f.read("_book.toml"), manifest);
    }
    app.edit_piece(0, write_more);
    press(&mut app, KeyCode::Esc);
    keys(&mut app, "y");
    assert!(app.modal.is_none());
    assert!(f.read("_book.toml").contains("dead_letter = false"));
    assert!(screen(&mut app, 100, 24).contains("The Salt Year: redelivered."));
    // It's not one any more, so it isn't asked again.
    app.edit_piece(0, write_more);
    press(&mut app, KeyCode::Esc);
    assert!(app.modal.is_none());
}

#[test]
fn s_opens_a_list_of_statuses_for_a_piece_or_a_project() {
    let f = Fixture::new();
    let mut app = f.project();
    let before = f.read("01-arrival.adoc");
    keys(&mut app, "s");
    let shown = screen(&mut app, 80, 24);
    for part in [
        "Arrival: status",
        "▌ 1 drafting  now",
        "  2 revision",
        "  3 done",
    ] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
    // It goes round, and nothing is written until it's chosen.
    keys(&mut app, "kjsj");
    assert!(screen(&mut app, 80, 24).contains("▌ 3 done"));
    press(&mut app, KeyCode::Esc);
    assert!(app.modal.is_none() && !app.quit);
    assert_eq!(f.read("01-arrival.adoc"), before);

    keys(&mut app, "sj");
    press(&mut app, KeyCode::Enter);
    assert!(app.modal.is_none());
    assert!(f.read("01-arrival.adoc").contains(":status: revision"));
    // A number chooses at once.
    keys(&mut app, "s3");
    assert!(app.modal.is_none());
    assert!(f.read("01-arrival.adoc").contains(":status: done"));

    let mut app = f.workspace();
    press(&mut app, KeyCode::End);
    keys(&mut app, "s");
    let shown = screen(&mut app, 80, 24);
    assert!(
        shown.contains("The Salt Year: status") && shown.contains("▌ 1 active  now"),
        "{shown}"
    );
    keys(&mut app, "3");
    assert!(f.read("_book.toml").contains("status = \"review\""));
}

#[test]
fn a_project_can_have_its_own_word_for_pieces() {
    let f = Fixture::new();
    let manifest = format!("piece_word = \"essay\"\n{}", f.read("_book.toml"));
    fs::write(f.novel().join("_book.toml"), manifest).unwrap();
    let mut app = f.project();
    assert!(screen(&mut app, 100, 30).contains("4 essays (+1 excluded)"));
    for (typed, part) in [
        ("?", "add an essay"),
        ("a", "Add an essay after 01-arrival.adoc"),
        ("p", "←/→ essay"),
        ("n", "f this essay"),
    ] {
        keys(&mut app, typed);
        let shown = screen(&mut app, 100, 30);
        assert!(shown.contains(part) && !shown.contains("piece"), "{shown}");
        press(&mut app, KeyCode::Esc);
    }
    // Each project in a workspace keeps its own.
    let mut app = f.workspace();
    let shown = screen(&mut app, 110, 40);
    assert!(
        shown.contains("4 essays (+1 excluded)") && shown.contains("2 pieces"),
        "{shown}"
    );
}

#[test]
fn the_details_fill_in_attributes_in_headings() {
    let f = Fixture::new();
    let manifest = f.read("_book.toml").replace(
        "[front.attributes]\n",
        "[front.attributes]\nplace = \"Rome\"\n",
    );
    fs::write(f.novel().join("_book.toml"), manifest).unwrap();
    fs::write(
        f.novel().join("01-arrival.adoc"),
        "= Arrival\n:who: Mara\n\n== {who} in {place}\n\nHere is {who}.\n\n:who: Sam\n\n== {who}, {nope}\n\nText.\n",
    )
    .unwrap();
    let mut app = f.project();
    press(&mut app, KeyCode::Enter);
    let shown = screen(&mut app, 120, 30);
    for part in ["Mara in Rome", "Sam, {nope}"] {
        assert!(shown.contains(part), "{part}: {shown}");
    }
}

/// Points the ideas folder at one inside the fixture. The setting is installed once for the whole
/// test run, so every test that reads ideas is in this one.
#[test]
fn ideas_are_listed_jotted_started_and_retired() {
    let f = Fixture::new();
    let folder = f.tmp.path().join("ideas");
    crate::settings::install(crate::settings::Settings {
        ideas: Some(folder.clone()),
        ..Default::default()
    });
    let mut app = f.project();
    keys(&mut app, "I");
    assert!(screen(&mut app, 100, 24).contains("No ideas yet"));

    keys(&mut app, "aTide tables");
    press(&mut app, KeyCode::Enter);
    keys(&mut app, "oWho printed them?");
    press(&mut app, KeyCode::Enter);
    let shown = screen(&mut app, 100, 24);
    assert!(shown.contains("▌ "), "{shown}");
    assert!(shown.contains("Who printed them?"), "{shown}");

    // Retired, shown again, and brought back.
    keys(&mut app, "x");
    assert!(folder.join("dead-letters/tide-tables.adoc").is_file());
    keys(&mut app, "Dx");
    assert!(folder.join("tide-tables.adoc").is_file());

    // Into the open project, as a sketch.
    keys(&mut app, "s");
    assert!(screen(&mut app, 100, 24).contains("Start it where?"));
    press(&mut app, KeyCode::Enter);
    keys(&mut app, "s");
    assert!(f.novel().join("sketches/tide-tables.adoc").is_file());
    assert!(!folder.join("tide-tables.adoc").exists());

    // Into a new project beside it, as a piece.
    keys(&mut app, "aLow water");
    press(&mut app, KeyCode::Enter);
    keys(&mut app, "sk");
    press(&mut app, KeyCode::Enter);
    press(&mut app, KeyCode::Enter);
    // Nothing is made until it's known what the idea becomes.
    let made = f.tmp.path().join("prose/low-water");
    assert!(!made.exists());
    keys(&mut app, "p");
    let manifest = fs::read_to_string(made.join("_book.toml")).unwrap();
    assert!(manifest.contains("low-water.adoc"), "{manifest}");

    // An edit dates it.
    keys(&mut app, "aOld one");
    press(&mut app, KeyCode::Enter);
    let path = folder.join("old-one.adoc");
    fs::write(&path, "= Old one\n:updated: 2001-01-01\n").unwrap();
    app.edit_idea(&path, write_more);
    let text = fs::read_to_string(&path).unwrap();
    assert!(!text.contains("2001-01-01"), "{text}");
    press(&mut app, KeyCode::Esc);
    assert!(app.screen.is_none());
}
