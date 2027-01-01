//! End-to-end tests against the fixture workspace in `tests/fixtures/workspace`.
//!
//! Each test copies the fixtures into a temp folder, so writes never touch the repo.

use std::fs;
use std::path::{Path, PathBuf};

use assert_cmd::Command;
use predicates::prelude::*;
use serde_json::Value;

struct Fixture {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    /// Isolated neovim state dir, so the user's real swap files never affect tests.
    state: PathBuf,
}

impl Fixture {
    fn new() -> Fixture {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("workspace");
        copy_dir(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/workspace"),
            &root,
        );
        let state = tmp.path().join("state");
        fs::create_dir_all(state.join("nvim/swap")).unwrap();
        Fixture {
            _tmp: tmp,
            root,
            state,
        }
    }

    fn novel(&self) -> PathBuf {
        self.root.join("prose/the-salt-year")
    }

    fn bart(&self, dir: &Path) -> Command {
        let mut cmd = Command::cargo_bin("bart").unwrap();
        cmd.current_dir(dir)
            .env("XDG_STATE_HOME", &self.state)
            // Never the real one.
            .env("BART_CONFIG", self.config());
        cmd
    }

    /// Where the test's global config goes. There is none unless a test writes it.
    fn config(&self) -> PathBuf {
        self.state.join("config.toml")
    }

    fn json(&self, dir: &Path, args: &[&str]) -> Value {
        let out = self.bart(dir).args(args).arg("--json").output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let dest = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &dest);
        } else {
            fs::copy(entry.path(), dest).unwrap();
        }
    }
}

#[test]
fn workspace_status_finds_projects_and_skips_the_rest() {
    let f = Fixture::new();
    let v = f.json(&f.root, &["status"]);
    let paths: Vec<&str> = v["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["path"].as_str().unwrap())
        .collect();
    // No build/, hidden folders, or projects nested inside projects.
    assert_eq!(
        paths,
        ["poetry/small-hours", "prose/messy", "prose/the-salt-year"]
    );
    assert_eq!(v["words"], 50);
}

#[test]
fn workspace_status_text_is_a_tree() {
    let f = Fixture::new();
    f.bart(&f.root)
        .arg("status")
        .assert()
        .success()
        .stdout(predicate::str::contains("poetry/\n  small-hours"))
        .stdout(predicate::str::contains("4 pieces (+1 excluded)"))
        .stdout(predicate::str::contains("32 / 90,000 (0%)"));
}

#[test]
fn project_status_excludes_excluded_pieces_from_counts() {
    let f = Fixture::new();
    let v = f.json(&f.novel(), &["status"]);
    assert_eq!(v["title"], "The Salt Year");
    assert_eq!(v["type"], "novel");
    assert_eq!(v["target"], 90000);
    assert_eq!(v["pieces"], 4);
    assert_eq!(v["excluded"], 1);
    assert_eq!(v["words"], 32); // 03-cut-dream's 8 words are not counted
    assert_eq!(v["by_status"]["drafting"], 2);
    assert_eq!(v["by_status"]["revision"], 1);
    assert_eq!(v["by_status"]["done"], 1);
}

#[test]
fn status_from_a_subfolder_finds_the_project() {
    let f = Fixture::new();
    let v = f.json(&f.novel().join("sketches"), &["status"]);
    assert_eq!(v["title"], "The Salt Year");
}

#[test]
fn list_reads_piece_metadata() {
    let f = Fixture::new();
    let v = f.json(&f.novel(), &["list"]);
    let pieces = v["pieces"].as_array().unwrap();
    assert_eq!(pieces.len(), 5);

    let arrival = &pieces[0];
    assert_eq!(arrival["file"], "01-arrival.adoc");
    assert_eq!(arrival["title"], "Arrival");
    assert_eq!(arrival["status"], "drafting");
    assert_eq!(arrival["description"], "The boat comes in.");
    assert_eq!(arrival["target"], 3000);
    assert_eq!(arrival["words"], 11); // title included, TODO comment not

    assert_eq!(pieces[1]["words"], 9); // counted through include::
    assert_eq!(pieces[2]["excluded"], true);
    // No header: title falls back to the filename, status to drafting.
    assert_eq!(pieces[3]["title"], "04-tide");
    assert_eq!(pieces[3]["status"], "drafting");
    assert_eq!(v["rollup"]["words"], 32);
}

#[test]
fn list_reports_problems_without_failing() {
    let f = Fixture::new();
    let v = f.json(&f.root.join("prose/messy"), &["list"]);
    let pieces = v["pieces"].as_array().unwrap();
    assert_eq!(pieces[0]["status"], "drafting");
    assert_eq!(pieces[0]["unknown_status"], "idea");
    assert!(
        pieces[1]["problems"][0]
            .as_str()
            .unwrap()
            .contains("not found")
    );
    assert_eq!(pieces[2]["title"], "Broken");
    // A missing include is reported, and the rest of the piece is still counted.
    assert_eq!(pieces[2]["words"], 1);
    assert_eq!(
        pieces[2]["problems"][0],
        "include not found: nowhere.adoc (line 3)"
    );
    assert!(pieces[1]["words"].is_null());
    assert_eq!(v["rollup"]["uncounted"], 1);
}

#[test]
fn list_outside_a_project_fails() {
    let f = Fixture::new();
    f.bart(&f.root)
        .arg("list")
        .assert()
        .failure()
        .stderr(predicate::str::contains("not inside a project"));
}

#[test]
fn set_changes_only_the_metadata_lines() {
    let f = Fixture::new();
    let path = f.novel().join("01-arrival.adoc");
    let before = fs::read_to_string(&path).unwrap();
    f.bart(&f.novel())
        .args([
            "set",
            "01-arrival.adoc",
            "--status",
            "revision",
            "--target",
            "3,500",
        ])
        .assert()
        .success();
    let after = fs::read_to_string(&path).unwrap();
    assert_eq!(
        after,
        before
            .replace(":status: drafting", ":status: revision")
            .replace(":target: 3000", ":target: 3500")
    );
    let v = f.json(&f.novel(), &["list"]);
    assert_eq!(v["pieces"][0]["status"], "revision");
    assert_eq!(v["pieces"][0]["target"], 3500);
}

#[test]
fn set_adds_a_header_to_a_headerless_piece() {
    let f = Fixture::new();
    f.bart(&f.novel())
        .args(["set", "04-tide.adoc", "-d", "The flood."])
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(f.novel().join("04-tide.adoc")).unwrap(),
        ":description: The flood.\n\nThe water rose all night.\n"
    );
}

#[test]
fn set_scaffold_adds_missing_entries_without_values() {
    let f = Fixture::new();
    let path = f.novel().join("04-tide.adoc");
    f.bart(&f.novel())
        .args(["set", "04-tide.adoc", "--scaffold"])
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        ":status:\n:description:\n:target:\n\nThe water rose all night.\n"
    );
    // The piece still reads as before: drafting, no description, no target.
    let v = f.json(&f.novel(), &["list"]);
    assert_eq!(v["pieces"][3]["status"], "drafting");
    assert!(v["pieces"][3]["problems"].is_null());
    // Running it again changes nothing.
    f.bart(&f.novel())
        .args(["set", "04-tide.adoc", "--scaffold"])
        .assert()
        .success()
        .stdout(predicate::str::contains("already has every"));
}

#[test]
fn set_scaffold_keeps_existing_entries_and_combines_with_values() {
    let f = Fixture::new();
    let path = f.novel().join("01-arrival.adoc");
    let before = fs::read_to_string(&path).unwrap();
    // Already complete: untouched.
    f.bart(&f.novel())
        .args(["set", "01-arrival.adoc", "--scaffold"])
        .assert()
        .success();
    assert_eq!(fs::read_to_string(&path).unwrap(), before);

    f.bart(&f.novel())
        .args(["set", "04-tide.adoc", "--scaffold", "--status", "revision"])
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(f.novel().join("04-tide.adoc")).unwrap(),
        ":status: revision\n:description:\n:target:\n\nThe water rose all night.\n"
    );
}

#[test]
fn set_accepts_a_relative_path_from_a_subfolder() {
    let f = Fixture::new();
    f.bart(&f.novel().join("sketches"))
        .args(["set", "../02-the-house.adoc", "--status", "done"])
        .assert()
        .success();
    assert!(
        fs::read_to_string(f.novel().join("02-the-house.adoc"))
            .unwrap()
            .contains(":status: done\n")
    );
}

#[test]
fn set_rejects_bad_values_and_writes_nothing() {
    let f = Fixture::new();
    let path = f.novel().join("01-arrival.adoc");
    let before = fs::read_to_string(&path).unwrap();
    f.bart(&f.novel())
        .args([
            "set",
            "01-arrival.adoc",
            "--status",
            "finished",
            "--description",
            "x",
        ])
        .assert()
        .failure()
        .stderr(predicate::str::contains("not a status"));
    f.bart(&f.novel())
        .args(["set", "01-arrival.adoc", "--target", "many"])
        .assert()
        .failure();
    f.bart(&f.novel())
        .args(["set", "nope.adoc", "--status", "done"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("not a piece"));
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
}

#[test]
fn set_stdin_prints_the_changed_text_and_writes_nothing() {
    let f = Fixture::new();
    let path = f.novel().join("01-arrival.adoc");
    let before = fs::read_to_string(&path).unwrap();
    // Open in an editor, with text that isn't saved, Windows line endings and a control character.
    fs::write(f.novel().join(".01-arrival.adoc.swp"), "").unwrap();
    let buffer = "= Arrival\r\n:status: drafting\r\n\r\nNot\u{c} saved.";
    f.bart(&f.novel())
        .args(["set", "01-arrival.adoc", "--status", "Done", "--stdin"])
        .write_stdin(buffer)
        .assert()
        .success()
        .stdout(buffer.replace("drafting", "done"))
        .stderr("");
    f.bart(&f.novel())
        .args(["set", "04-tide.adoc", "--scaffold", "-t", "3,000"])
        .arg("--stdin")
        .write_stdin("The water rose.\n")
        .assert()
        .success()
        .stdout(":status:\n:description:\n:target: 3000\n\nThe water rose.\n");
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    assert!(!f.novel().join("01-arrival.bart.swap.adoc").exists());
}

#[test]
fn set_stdin_prints_nothing_when_it_fails() {
    let f = Fixture::new();
    for (piece, status, expected) in [
        ("01-arrival.adoc", "finished", "not a status"),
        ("nope.adoc", "done", "not a piece"),
    ] {
        f.bart(&f.novel())
            .args(["set", piece, "--status", status, "--stdin"])
            .write_stdin("Text.\n")
            .assert()
            .failure()
            .stdout("")
            .stderr(predicate::str::contains(expected));
    }
}

#[test]
fn status_json_lists_the_statuses_in_order() {
    let f = Fixture::new();
    let v = f.json(&f.novel(), &["status"]);
    assert_eq!(
        v["statuses"],
        serde_json::json!(["drafting", "revision", "done"])
    );
}

#[test]
fn set_writes_a_side_file_when_the_piece_is_open_in_vim() {
    let f = Fixture::new();
    let path = f.novel().join("01-arrival.adoc");
    let before = fs::read_to_string(&path).unwrap();
    fs::write(f.novel().join(".01-arrival.adoc.swp"), "").unwrap();
    f.bart(&f.novel())
        .args(["set", "01-arrival.adoc", "--status", "done"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("01-arrival.bart.swap.adoc"));
    assert_eq!(fs::read_to_string(&path).unwrap(), before);
    let side = fs::read_to_string(f.novel().join("01-arrival.bart.swap.adoc")).unwrap();
    assert_eq!(side, before.replace(":status: drafting", ":status: done"));
}

#[test]
fn set_writes_a_side_file_when_the_piece_is_open_in_neovim() {
    let f = Fixture::new();
    let path = f.novel().join("01-arrival.adoc");
    let encoded = path
        .canonicalize()
        .unwrap()
        .to_string_lossy()
        .replace('/', "%");
    fs::write(f.state.join("nvim/swap").join(format!("{encoded}.swp")), "").unwrap();
    f.bart(&f.novel())
        .args(["set", "01-arrival.adoc", "--status", "done"])
        .assert()
        .code(3);
    assert!(f.novel().join("01-arrival.bart.swap.adoc").exists());
}

#[test]
fn init_adopts_a_folder() {
    let f = Fixture::new();
    let dir = f.root.join("fresh");
    fs::create_dir_all(dir.join("sketches")).unwrap();
    for name in [
        "02-b.adoc",
        "01-a \"quoted\".adoc",
        "_draft.adoc",
        ".hidden.adoc",
        "02-b.bart.swap.adoc",
        "readme.txt",
        "sketches/idea.adoc",
    ] {
        fs::write(dir.join(name), "Some words.\n").unwrap();
    }
    f.bart(&dir).arg("init").assert().success();
    let v = f.json(&dir, &["list"]);
    let files: Vec<&str> = v["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["file"].as_str().unwrap())
        .collect();
    assert_eq!(files, ["01-a \"quoted\".adoc", "02-b.adoc"]);
    // Every piece got empty entries, and nothing else changed. Skipped files are untouched.
    assert_eq!(
        fs::read_to_string(dir.join("02-b.adoc")).unwrap(),
        ":status:\n:description:\n:target:\n\nSome words.\n"
    );
    assert_eq!(
        fs::read_to_string(dir.join("_draft.adoc")).unwrap(),
        "Some words.\n"
    );
    assert!(v["pieces"][0]["problems"].is_null());
    assert!(
        fs::read_to_string(dir.join("_notes.adoc"))
            .unwrap()
            .contains("== To-dos")
    );
}

#[test]
fn init_writes_front_matter_from_flags() {
    let f = Fixture::new();
    let dir = f.root.join("titled");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a.adoc"), "Words.\n").unwrap();
    f.bart(&dir)
        .args([
            "init",
            "--title",
            "The \"Big\" Book",
            "--author",
            "A. Writer",
        ])
        .assert()
        .success();
    let v = f.json(&dir, &["status"]);
    assert_eq!(v["title"], "The \"Big\" Book");
    assert_eq!(v["type"], "generic");
    let text = fs::read_to_string(dir.join("_book.toml")).unwrap();
    assert!(text.contains("[front]") && text.contains("author = \"A. Writer\""));

    // Without the flags, and with no terminal to ask on, there is no [front] table.
    let plain = f.root.join("plain");
    fs::create_dir_all(&plain).unwrap();
    f.bart(&plain).arg("init").assert().success();
    assert!(
        !fs::read_to_string(plain.join("_book.toml"))
            .unwrap()
            .contains("[front]")
    );
}

#[test]
fn init_writes_type_and_target_from_flags() {
    let f = Fixture::new();
    let dir = f.root.join("typed");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a.adoc"), "Words.\n").unwrap();
    f.bart(&dir)
        .args(["init", "--type", "Chapbook", "--target", "12,000"])
        .assert()
        .success();
    let v = f.json(&dir, &["status"]);
    assert_eq!(v["type"], "chapbook");
    assert_eq!(v["target"], 12000);

    // Bad values fail before anything is written.
    let bad = f.root.join("bad");
    fs::create_dir_all(&bad).unwrap();
    f.bart(&bad)
        .args(["init", "--type", "memoir"])
        .assert()
        .failure();
    f.bart(&bad)
        .args(["init", "--target", "lots"])
        .assert()
        .failure();
    assert!(!bad.join("_book.toml").exists());
    assert!(!bad.join("_notes.adoc").exists());
}

#[test]
fn init_exclude_lists_pieces_but_leaves_them_out_of_counts() {
    let f = Fixture::new();
    let dir = f.root.join("excl");
    fs::create_dir_all(&dir).unwrap();
    for name in ["a.adoc", "b.adoc", "c.adoc"] {
        fs::write(dir.join(name), "One two three.\n").unwrap();
    }
    f.bart(&dir)
        .args(["init", "--exclude", "b.adoc", "./c.adoc", "-y"])
        .assert()
        .success()
        .stdout(predicate::str::contains("(2 excluded)"));
    let v = f.json(&dir, &["status"]);
    assert_eq!(v["pieces"], 1);
    assert_eq!(v["excluded"], 2);
    assert_eq!(v["words"], 3);
    // Excluded pieces are scaffolded too.
    assert!(
        fs::read_to_string(dir.join("b.adoc"))
            .unwrap()
            .starts_with(":status:\n")
    );

    // An unknown name fails before anything is written.
    let bad = f.root.join("bad-exclude");
    fs::create_dir_all(&bad).unwrap();
    fs::write(bad.join("a.adoc"), "Words.\n").unwrap();
    f.bart(&bad)
        .args(["init", "--exclude", "nope.adoc", "-y"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("cannot exclude `nope.adoc`"));
    assert!(!bad.join("_book.toml").exists());
    assert_eq!(fs::read_to_string(bad.join("a.adoc")).unwrap(), "Words.\n");
}

#[test]
fn init_writes_a_side_file_for_a_piece_open_in_vim() {
    let f = Fixture::new();
    let dir = f.root.join("open");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a.adoc"), "Words.\n").unwrap();
    fs::write(dir.join("b.adoc"), "More.\n").unwrap();
    fs::write(dir.join(".a.adoc.swp"), "").unwrap();
    f.bart(&dir)
        .args(["init", "-y"])
        .assert()
        .code(3)
        .stderr(predicate::str::contains("a.bart.swap.adoc"));
    assert_eq!(fs::read_to_string(dir.join("a.adoc")).unwrap(), "Words.\n");
    assert!(dir.join("a.bart.swap.adoc").exists());
    assert!(dir.join("_book.toml").exists());
    assert!(
        fs::read_to_string(dir.join("b.adoc"))
            .unwrap()
            .starts_with(":status:")
    );
}

#[test]
fn init_works_on_an_empty_folder_and_keeps_existing_notes() {
    let f = Fixture::new();
    let dir = f.root.join("empty");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("_notes.adoc"), "mine\n").unwrap();
    f.bart(&dir).arg("init").assert().success();
    assert_eq!(
        fs::read_to_string(dir.join("_notes.adoc")).unwrap(),
        "mine\n"
    );
    assert_eq!(
        f.json(&dir, &["list"])["pieces"].as_array().unwrap().len(),
        0
    );
}

#[test]
fn init_refuses_existing_and_nested_projects() {
    let f = Fixture::new();
    let manifest = f.novel().join("_book.toml");
    let before = fs::read(&manifest).unwrap();
    for dir in [f.novel(), f.novel().join("scenes")] {
        f.bart(&dir)
            .arg("init")
            .assert()
            .failure()
            .stderr(predicate::str::contains("already in a project"));
    }
    f.bart(&f.root)
        .arg("init")
        .assert()
        .failure()
        .stderr(predicate::str::contains("can't be nested"));
    assert_eq!(fs::read(&manifest).unwrap(), before);
    assert!(!f.root.join("_book.toml").exists());
    assert!(!f.root.join("_notes.adoc").exists());
}

#[test]
fn exclude_and_include_edit_only_the_manifest_list() {
    let f = Fixture::new();
    let manifest = f.novel().join("_book.toml");
    let before = fs::read_to_string(&manifest).unwrap();
    let piece = f.novel().join("01-arrival.adoc");
    let piece_before = fs::read(&piece).unwrap();

    f.bart(&f.novel())
        .args(["exclude", "01-arrival.adoc"])
        .assert()
        .success()
        .stdout(predicate::str::contains("is now excluded"));
    assert_eq!(
        fs::read_to_string(&manifest).unwrap(),
        before.replace(
            r#"exclude = ["03-cut-dream.adoc"]"#,
            r#"exclude = ["03-cut-dream.adoc", "01-arrival.adoc"]"#
        )
    );
    let v = f.json(&f.novel(), &["status"]);
    assert_eq!(v["pieces"], 3);
    assert_eq!(v["excluded"], 2);
    assert_eq!(v["words"], 21); // 32 minus Arrival's 11

    f.bart(&f.novel())
        .args(["exclude", "01-arrival.adoc"])
        .assert()
        .success()
        .stdout(predicate::str::contains("already excluded"));

    f.bart(&f.novel())
        .args(["include", "01-arrival.adoc"])
        .assert()
        .success()
        .stdout(predicate::str::contains("is now included"));
    assert_eq!(fs::read_to_string(&manifest).unwrap(), before);
    assert_eq!(fs::read(&piece).unwrap(), piece_before);
}

#[test]
fn exclude_rejects_unknown_pieces() {
    let f = Fixture::new();
    let manifest = f.novel().join("_book.toml");
    let before = fs::read(&manifest).unwrap();
    f.bart(&f.novel())
        .args(["exclude", "nope.adoc"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("not a piece"));
    // In the folder but not in the manifest.
    f.bart(&f.novel())
        .args(["exclude", "project-notes.adoc"])
        .assert()
        .failure();
    assert_eq!(fs::read(&manifest).unwrap(), before);
}

fn finding_codes(v: &Value) -> Vec<(String, String)> {
    v["projects"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|p| p["findings"].as_array().unwrap())
        .map(|f| {
            (
                f["code"].as_str().unwrap().to_string(),
                f["piece"].as_str().unwrap_or("").to_string(),
            )
        })
        .collect()
}

fn check_json(f: &Fixture, dir: &Path, extra: &[&str]) -> (Option<i32>, Value) {
    let out = f
        .bart(dir)
        .args(["check", "--json"])
        .args(extra)
        .output()
        .unwrap();
    (
        out.status.code(),
        serde_json::from_slice(&out.stdout).unwrap(),
    )
}

#[test]
fn check_reports_errors_and_exits_1() {
    let f = Fixture::new();
    let (code, v) = check_json(&f, &f.root.join("prose/messy"), &[]);
    assert_eq!(code, Some(1));
    let found = finding_codes(&v);
    for expected in [
        ("unknown-status", "a.adoc"),
        ("bad-target", "a.adoc"),
        ("missing-file", "missing.adoc"),
        ("broken-include", "broken.adoc"),
        ("missing-notes", ""),
    ] {
        assert!(
            found.contains(&(expected.0.to_string(), expected.1.to_string())),
            "{expected:?} in {found:?}"
        );
    }
    assert_eq!(v["errors"], 5);
    f.bart(&f.root.join("prose/messy"))
        .arg("check")
        .assert()
        .code(1)
        .stdout(predicate::str::contains(
            "error  a.adoc: unknown status `idea`",
        ))
        .stdout(predicate::str::contains("5 errors, 0 notes."));
}

#[test]
fn check_json_says_where_findings_are() {
    let f = Fixture::new();
    let dir = f.root.join("prose/messy");
    fs::create_dir_all(dir.join("scenes/more")).unwrap();
    fs::write(
        dir.join("scenes/s.adoc"),
        "{gone}\n\ninclude::more/m.adoc[]\n",
    )
    .unwrap();
    fs::write(dir.join("scenes/more/m.adoc"), "\ninclude::no.adoc[]\n").unwrap();
    fs::write(
        dir.join("broken.adoc"),
        "= Broken\n\ninclude::nowhere.adoc[]\n\ninclude::scenes/s.adoc[]\n",
    )
    .unwrap();
    // However the folder is named.
    let (_, v) = check_json(&f, &dir.join("../messy"), &[]);
    let places: Vec<_> = v["projects"][0]["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|f| !f["line"].is_null() || !f["file"].is_null())
        .map(|f| {
            (
                f["code"].as_str().unwrap(),
                f["piece"].as_str().unwrap(),
                f["file"].as_str().unwrap(),
                f["line"].as_u64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        places,
        [
            ("unresolved-attribute", "broken.adoc", "scenes/s.adoc", 1),
            ("unknown-status", "a.adoc", "a.adoc", 2),
            ("bad-target", "a.adoc", "a.adoc", 3),
            ("broken-include", "broken.adoc", "broken.adoc", 3),
            ("broken-include", "broken.adoc", "scenes/more/m.adoc", 2),
        ]
    );
}

#[test]
fn json_reports_say_where_the_project_is() {
    let f = Fixture::new();
    let is_novel = |v: &Value| {
        let root = Path::new(v["root"].as_str().unwrap());
        assert!(root.is_absolute(), "{v}");
        assert_eq!(
            root.canonicalize().unwrap(),
            f.novel().canonicalize().unwrap()
        );
    };
    for args in [
        &["status"][..],
        &["list"],
        &["notes"],
        &["todo"],
        &["progress"],
        &["outline"],
        &["note", "01-arrival.adoc"],
    ] {
        is_novel(&f.json(&f.novel().join("scenes"), args));
    }
    is_novel(&check_json(&f, &f.novel(), &[]).1["projects"][0]);
    is_novel(&check_json(&f, &f.root, &[]).1["projects"][2]);
    is_novel(&f.json(&f.root, &["status"])["projects"][2]);
}

#[test]
fn check_finds_nested_projects() {
    let f = Fixture::new();
    let (code, v) = check_json(&f, &f.novel(), &[]);
    assert_eq!(code, Some(1));
    assert_eq!(
        finding_codes(&v),
        [("nested-project".to_string(), String::new())]
    );
}

#[test]
fn check_from_a_workspace_checks_every_project() {
    let f = Fixture::new();
    let (code, v) = check_json(&f, &f.root, &[]);
    assert_eq!(code, Some(1));
    let projects = v["projects"].as_array().unwrap();
    let paths: Vec<&str> = projects
        .iter()
        .map(|p| p["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        paths,
        ["poetry/small-hours", "prose/messy", "prose/the-salt-year"]
    );
}

#[test]
fn check_passes_a_fresh_project() {
    let f = Fixture::new();
    let dir = f.root.join("fresh");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a.adoc"), "Words.\n").unwrap();
    f.bart(&dir).args(["init", "-y"]).assert().success();
    f.bart(&dir)
        .arg("check")
        .assert()
        .success()
        .stdout(predicate::str::contains("No problems found."));
}

#[test]
fn check_notes_a_missing_excluded_piece_without_failing() {
    let f = Fixture::new();
    let dir = f.root.join("gone");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("a.adoc"), "Words.\n").unwrap();
    f.bart(&dir).args(["init", "-y"]).assert().success();
    fs::write(
        dir.join("_book.toml"),
        "pieces = [\"a.adoc\", \"old.adoc\"]\nexclude = [\"old.adoc\"]\n",
    )
    .unwrap();
    let before = fs::read(dir.join("_book.toml")).unwrap();
    let (code, v) = check_json(&f, &dir, &[]);
    assert_eq!(code, Some(0));
    assert_eq!(
        finding_codes(&v),
        [("missing-excluded".to_string(), "old.adoc".to_string())]
    );
    assert_eq!(
        (v["errors"].as_u64(), v["notes"].as_u64()),
        (Some(0), Some(1))
    );
    // No terminal here, so nothing is asked and nothing is written.
    f.bart(&dir)
        .arg("check")
        .assert()
        .success()
        .stdout(predicate::str::contains("note"))
        .stdout(predicate::str::contains("0 errors, 1 note."));
    assert_eq!(fs::read(dir.join("_book.toml")).unwrap(), before);
}

#[test]
fn excluded_pieces_show_no_problems() {
    let f = Fixture::new();
    let dir = f.root.join("excluded-bad");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("a.adoc"),
        "= A\n:status: idea\n:target: lots\n\ninclude::nope.adoc[]\n",
    )
    .unwrap();
    f.bart(&dir)
        .args(["init", "-y", "--exclude", "a.adoc"])
        .assert()
        .success();
    // init scaffolds around the existing entries, so the bad ones are still there.
    assert!(
        fs::read_to_string(dir.join("a.adoc"))
            .unwrap()
            .contains(":status: idea")
    );
    let v = f.json(&dir, &["list"]);
    assert!(v["pieces"][0]["problems"].is_null());
    assert!(v["pieces"][0]["unknown_status"].is_null());
    let (code, v) = check_json(&f, &dir, &[]);
    assert_eq!(code, Some(0));
    assert_eq!(v["errors"], 0);
}

#[test]
fn check_reports_unlisted_files_and_swap_files() {
    let f = Fixture::new();
    let dir = f.root.join("messy-folder");
    fs::create_dir_all(dir.join("scenes")).unwrap();
    fs::write(dir.join("a.adoc"), "Words.\n").unwrap();
    f.bart(&dir).args(["init", "-y"]).assert().success();
    fs::write(dir.join("stray.adoc"), "Words.\n").unwrap();
    fs::write(dir.join("_scratch.adoc"), "Words.\n").unwrap();
    fs::write(dir.join("scenes/inner.adoc"), "Words.\n").unwrap();
    fs::write(dir.join("scenes/inner.bart.swap.adoc"), "Words.\n").unwrap();
    let (code, v) = check_json(&f, &dir, &[]);
    assert_eq!(code, Some(1));
    assert_eq!(
        finding_codes(&v),
        [
            ("unlisted-file".to_string(), "stray.adoc".to_string()),
            (
                "swap-file".to_string(),
                "scenes/inner.bart.swap.adoc".to_string()
            ),
        ]
    );
}

#[test]
fn manifest_is_never_modified() {
    let f = Fixture::new();
    let manifest = f.novel().join("_book.toml");
    let before = fs::read(&manifest).unwrap();
    f.bart(&f.novel())
        .args(["set", "01-arrival.adoc", "--status", "done"])
        .assert()
        .success();
    assert_eq!(fs::read(&manifest).unwrap(), before);
}

// --- build and outline ---

fn read_zip_text(path: &Path) -> String {
    let out = std::process::Command::new("unzip")
        .args(["-p"])
        .arg(path)
        .arg("word/document.xml")
        .output()
        .unwrap();
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn build_makes_html_in_manifest_order_without_excluded_pieces() {
    let fx = Fixture::new();
    let dir = fx.novel();
    fx.bart(&dir)
        .arg("build")
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "build/the-salt-year.html (4 pieces)",
        ));
    let html = fs::read_to_string(dir.join("build/the-salt-year.html")).unwrap();
    let arrival = html.find("Arrival").unwrap();
    let house = html.find("The House").unwrap();
    let thanks = html.find("Acknowledgements").unwrap();
    assert!(arrival < house && house < thanks);
    // The excluded piece and the pieces' metadata stay out; an include inside a piece resolves.
    assert!(!html.contains("Cut Dream") && !html.contains("cut-dream"));
    assert!(!html.contains("drafting") && !html.contains("Mara finds the letters."));
    assert!(html.contains("She found the letters under the floor."));
    assert!(html.contains("A. Writer"));
}

#[test]
fn build_selects_pieces_in_manifest_order_and_can_skip_the_front() {
    let fx = Fixture::new();
    let dir = fx.novel();
    fx.bart(&dir)
        .args([
            "build",
            "04-tide.adoc",
            "01-arrival.adoc",
            "--no-front",
            "-o",
            "out",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "out/the-salt-year-partial.html (2 pieces)",
        ));
    let html = fs::read_to_string(dir.join("out/the-salt-year-partial.html")).unwrap();
    assert!(html.find("boat came in").unwrap() < html.find("water rose").unwrap());
    assert!(!html.contains("A. Writer") && !html.contains("The Salt Year"));
    assert!(!html.contains("The House"));
}

#[test]
fn front_attributes_reach_every_piece_with_or_without_the_front() {
    let fx = Fixture::new();
    let dir = fx.root.join("attributes");
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("_book.toml"),
        "pieces = [\"a.adoc\", \"b.adoc\"]\n[front]\ntitle = \"To {place}\"\nauthor = \"A. Writer\"\n\
         [front.attributes]\nplace = \"Rome\"\nsectids = false\n",
    )
    .unwrap();
    fs::write(dir.join("a.adoc"), "= One\n\nFirst {place}.\n").unwrap();
    fs::write(dir.join("b.adoc"), "= Two\n\nThen {place}.\n").unwrap();
    for extra in [None, Some("--no-front")] {
        fx.bart(&dir).arg("build").args(extra).assert().success();
        let html = fs::read_to_string(dir.join("build/to-rome.html")).unwrap();
        assert!(html.contains("First Rome."), "{html}");
        assert!(html.contains("Then Rome."), "{html}");
        assert!(!html.contains("id=\"_one\""), "{html}");
        assert_eq!(html.contains("<h1>To Rome</h1>"), extra.is_none(), "{html}");
        assert_eq!(html.contains("A. Writer"), extra.is_none(), "{html}");
    }
}

/// A project with a dedication, two chapters and acknowledgements.
fn book_with_matter(fx: &Fixture) -> PathBuf {
    let dir = fx.root.join("matter");
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("_book.toml"),
        "front_matter = [\"ded.adoc\"]\npieces = [\"one.adoc\", \"two.adoc\"]\n\
         back_matter = [\"ack.adoc\"]\n\n[front]\ntitle = \"T\"\n",
    )
    .unwrap();
    fs::write(dir.join("_notes.adoc"), "= Notes\n").unwrap();
    fs::write(dir.join("ded.adoc"), "For the sea.\n").unwrap();
    fs::write(dir.join("one.adoc"), "= One\n\nFirst words.\n").unwrap();
    fs::write(dir.join("two.adoc"), "= Two\n\nSecond words.\n").unwrap();
    fs::write(dir.join("ack.adoc"), "= Thanks\n\nThank you all.\n").unwrap();
    dir
}

#[test]
fn front_and_back_matter_are_built_but_not_listed_or_counted() {
    let fx = Fixture::new();
    let dir = book_with_matter(&fx);
    let print = |args: &[&str]| {
        let done = fx.bart(&dir).args(args).assert().success();
        String::from_utf8(done.get_output().stdout.clone()).unwrap()
    };
    let list = print(&["list"]);
    assert!(
        !list.contains("ded.adoc") && !list.contains("ack.adoc"),
        "{list}"
    );
    assert!(list.contains("2 pieces (+1 front, +1 back)"), "{list}");
    let all = print(&["list", "--all"]);
    assert!(
        all.contains("f1  ded.adoc") && all.contains("b1  ack.adoc"),
        "{all}"
    );
    assert!(all.contains("1   one.adoc"), "{all}");

    // Three words in each chapter, and none from the rest.
    let v = fx.json(&dir, &["list"]);
    assert_eq!(v["rollup"]["words"], 6);
    assert_eq!(v["pieces"][0]["part"], "front");
    assert_eq!(v["pieces"][1]["part"], "body");

    let outline = |args: &[&str]| fx.json(&dir, args)["pieces"].as_array().unwrap().len();
    assert_eq!(outline(&["outline"]), 2);
    assert_eq!(outline(&["outline", "--all"]), 4);

    fx.bart(&dir).arg("check").assert().success();
    fx.bart(&dir).arg("build").assert().success();
    let html = fs::read_to_string(dir.join("build/t.html")).unwrap();
    let at = |text: &str| {
        html.find(text)
            .unwrap_or_else(|| panic!("no {text} in {html}"))
    };
    assert!(at("For the sea.") < at("First words."));
    assert!(at("Second words.") < at("Thank you all."));

    // Each can be left out, unless it's what was asked for.
    let build = |args: &[&str], file: &str| {
        fx.bart(&dir).arg("build").args(args).assert().success();
        fs::read_to_string(dir.join("build").join(file)).unwrap()
    };
    let html = build(&["--no-front"], "t.html");
    assert!(
        !html.contains("For the sea.") && !html.contains("<h1>T</h1>"),
        "{html}"
    );
    assert!(
        html.contains("First words.") && html.contains("Thank you all."),
        "{html}"
    );
    let html = build(&["--no-back"], "t.html");
    assert!(
        html.contains("For the sea.") && html.contains("<h1>T</h1>"),
        "{html}"
    );
    assert!(
        html.contains("Second words.") && !html.contains("Thank you all."),
        "{html}"
    );
    let html = build(&["ded.adoc", "--no-front"], "ded.html");
    assert!(html.contains("For the sea."), "{html}");
}

#[test]
fn check_looks_at_front_and_back_matter() {
    let fx = Fixture::new();
    let dir = book_with_matter(&fx);
    fs::remove_file(dir.join("ded.adoc")).unwrap();
    let manifest = fs::read_to_string(dir.join("_book.toml")).unwrap();
    fs::write(
        dir.join("_book.toml"),
        manifest.replace("[\"ack.adoc\"]", "[\"ack.adoc\", \"one.adoc\"]"),
    )
    .unwrap();
    fx.bart(&dir)
        .arg("check")
        .assert()
        .failure()
        .stdout(predicate::str::contains("ded.adoc: file not found"))
        .stdout(predicate::str::contains("one.adoc: listed more than once"));
    // Out of the list, but its problem isn't.
    fx.bart(&dir)
        .arg("list")
        .assert()
        .success()
        .stdout(predicate::str::contains("ded.adoc: file not found"));
}

#[test]
fn front_and_back_matter_can_be_added_moved_and_renamed() {
    let fx = Fixture::new();
    let dir = book_with_matter(&fx);
    let says = |args: &[&str], text: &str| {
        fx.bart(&dir)
            .args(args)
            .assert()
            .success()
            .stdout(predicate::str::contains(text.to_string()));
    };
    says(
        &["add", "epi", "--front"],
        "number 2 of 2 in the front matter",
    );
    says(
        &["add", "map", "--before", "ack.adoc"],
        "number 1 of 2 in the back matter",
    );
    says(&["add", "three"], "number 3 of 3");
    says(
        &["reorder", "epi.adoc", "--to", "1"],
        "number 1 of 2 in the front matter",
    );
    says(
        &["rename", "ded.adoc", "for"],
        "Renamed ded.adoc to for.adoc",
    );
    fx.bart(&dir)
        .args(["reorder", "for.adoc", "--after", "one.adoc"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("not listed under `front_matter`"));
    let manifest = fs::read_to_string(dir.join("_book.toml")).unwrap();
    let doc: toml_edit::DocumentMut = manifest.parse().unwrap();
    let files = |key: &str| -> Vec<String> {
        let list = doc[key].as_array().unwrap().iter();
        list.map(|v| v.as_str().unwrap().to_string()).collect()
    };
    assert_eq!(files("front_matter"), ["epi.adoc", "for.adoc"]);
    assert_eq!(files("pieces"), ["one.adoc", "two.adoc", "three.adoc"]);
    assert_eq!(files("back_matter"), ["map.adoc", "ack.adoc"]);
}

#[test]
fn a_novel_builds_as_a_book_and_its_pieces_as_articles() {
    let fx = Fixture::new();
    let dir = fx.root.join("implied");
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("_book.toml"),
        "type = \"novel\"\npieces = [\"a.adoc\"]\n[front]\ntitle = \"T\"\n",
    )
    .unwrap();
    fs::write(dir.join("a.adoc"), "= One\n\nWords.\n").unwrap();
    fx.bart(&dir).arg("build").assert().success();
    let html = fs::read_to_string(dir.join("build/t.html")).unwrap();
    assert!(html.contains("class=\"book\""), "{html}");
    fx.bart(&dir).args(["build", "a.adoc"]).assert().success();
    let html = fs::read_to_string(dir.join("build/a.html")).unwrap();
    assert!(html.contains("class=\"article\""), "{html}");
}

#[test]
fn one_named_piece_builds_as_an_article() {
    let fx = Fixture::new();
    let dir = fx.root.join("article");
    fs::create_dir_all(dir.join("scenes")).unwrap();
    fs::write(
        dir.join("_book.toml"),
        "pieces = [\"titled.adoc\", \"scenes/bare.adoc\"]\n\
         [front]\ntitle = \"The Book\"\nauthor = \"A. Writer\"\n\
         [front.attributes]\ndoctype = \"book\"\nplace = \"Rome\"\n",
    )
    .unwrap();
    fs::write(
        dir.join("titled.adoc"),
        "= One\n:status: done\n\nIn {place}.\n\n== Later\n\nMore.\n",
    )
    .unwrap();
    fs::write(dir.join("scenes/bare.adoc"), "Still in {place}.\n").unwrap();
    let build = |args: &[&str], file: &str| {
        fx.bart(&dir).arg("build").args(args).assert().success();
        fs::read_to_string(dir.join("build").join(file)).unwrap()
    };

    // The piece's own title and levels, with the project's author and attributes.
    let html = build(&["titled.adoc"], "titled.html");
    assert!(html.contains("<h1>One</h1>"), "{html}");
    assert!(html.contains(">Later</h2>"), "{html}");
    assert!(html.contains("A. Writer"), "{html}");
    assert!(html.contains("In Rome."), "{html}");
    assert!(html.contains("class=\"article\""), "{html}");
    assert!(!html.contains("The Book"), "{html}");
    let html = build(&["titled.adoc", "--no-front"], "titled.html");
    assert!(html.contains("<h1>One</h1>") && !html.contains("A. Writer"));

    // Without a title there's no header.
    let html = build(&["scenes/bare.adoc"], "scenes-bare.html");
    assert!(html.contains("Still in Rome."), "{html}");
    assert!(
        !html.contains("<h1") && !html.contains("A. Writer"),
        "{html}"
    );

    fx.bart(&dir)
        .args(["build", "titled.adoc", "-f", "docx"])
        .assert()
        .success()
        .stdout(predicate::str::contains("build/titled.docx (1 piece)"));
    assert!(!dir.join("build/the-book.html").exists());

    // The whole project is still a book.
    let html = build(&[], "the-book.html");
    assert!(html.contains("<h1>The Book</h1>") && html.contains("class=\"book\""));
}

#[test]
fn one_named_markdown_piece_builds_as_an_article() {
    let fx = Fixture::new();
    let dir = fx.root.join("article");
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("_book.toml"),
        "format = \"markdown\"\npieces = [\"a.md\", \"b.md\", \"c.md\"]\n\
         [front]\ntitle = \"The Book\"\nauthor = \"A. Writer\"\n",
    )
    .unwrap();
    fs::write(dir.join("a.md"), "# One\n\nText.\n\n## Later\n").unwrap();
    fs::write(dir.join("b.md"), "---\ntitle: Two\n---\n\nText.\n").unwrap();
    fs::write(dir.join("c.md"), "Text.\n").unwrap();
    let build = |piece: &str, file: &str| {
        fx.bart(&dir).args(["build", piece]).assert().success();
        let html = fs::read_to_string(dir.join("build").join(file)).unwrap();
        assert!(!html.contains("The Book"), "{html}");
        html
    };
    let author = "<p class=\"author\">A. Writer</p>";
    let html = build("a.md", "a.html");
    assert!(html.contains(&format!("<h1>One</h1>\n{author}")), "{html}");
    assert!(html.contains("<h2>Later</h2>") && html.contains("<title>One</title>"));
    let html = build("b.md", "b.html");
    assert!(html.contains(&format!("<h1>Two</h1>\n{author}")), "{html}");
    let html = build("c.md", "c.html");
    assert!(
        !html.contains("<h1") && !html.contains("A. Writer"),
        "{html}"
    );
}

#[test]
fn build_refuses_an_excluded_piece_unless_asked() {
    let fx = Fixture::new();
    let dir = fx.novel();
    fx.bart(&dir)
        .args(["build", "03-cut-dream.adoc"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("--include-excluded"));
    fx.bart(&dir)
        .args(["build", "--include-excluded"])
        .assert()
        .success()
        .stdout(predicate::str::contains("(5 pieces)"));
}

#[test]
fn build_does_not_touch_the_pieces_or_leave_files_among_them() {
    let fx = Fixture::new();
    let dir = fx.novel();
    let before: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    fx.bart(&dir).arg("build").assert().success();
    let mut after: Vec<_> = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    after.retain(|n| n != "build");
    let mut before = before;
    before.sort();
    after.sort();
    assert_eq!(before, after);
}

#[test]
fn build_makes_docx() {
    let fx = Fixture::new();
    let dir = fx.novel();
    fx.bart(&dir)
        .args(["build", "--format", "docx"])
        .assert()
        .success();
    let xml = read_zip_text(&dir.join("build/the-salt-year.docx"));
    assert!(xml.contains("The Salt Year") && xml.contains("She found the letters"));
    assert!(!xml.contains("drafting"));
}

#[test]
fn build_makes_htmlbook_beside_the_html() {
    let fx = Fixture::new();
    let dir = fx.root.join("small-hours");
    fs::create_dir(&dir).unwrap();
    let manifest = "type = \"chapbook\"\npieces = [\"rain.adoc\"]\nback_matter = [\"back.adoc\"]\n\
                    [front]\ntitle = \"Small Hours\"\nauthor = \"A. Poet\"\n";
    fs::write(dir.join("_book.toml"), manifest).unwrap();
    fs::write(
        dir.join("rain.adoc"),
        "= Rain\n:status: drafting\n\n[verse]\n____\nIt came\n    in.\n____\n\nA note.footnote:[Here.]\n",
    )
    .unwrap();
    fs::write(dir.join("back.adoc"), "[.back-cover]\n--\nThe end.\n--\n").unwrap();
    fx.bart(&dir).arg("build").assert().success();
    let html = fs::read_to_string(dir.join("build/small-hours.html")).unwrap();
    fx.bart(&dir)
        .args(["build", "--format", "htmlbook"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "build/small-hours.htmlbook.html (2 pieces)",
        ));
    let book = fs::read_to_string(dir.join("build/small-hours.htmlbook.html")).unwrap();
    for expected in [
        "<body data-type=\"article\">",
        "<h1>Small Hours</h1>",
        "<p data-type=\"author\">A. Poet</p>",
        "<h1>Rain</h1>",
        "<pre data-type=\"verse\">It came\n    in.</pre>",
        "<span data-type=\"footnote\">Here.</span>",
        "<div class=\"back-cover\">",
    ] {
        assert!(book.contains(expected), "no {expected} in {book}");
    }
    assert!(!book.contains("drafting"), "{book}");
    // The plain HTML is still there, as it was.
    let after = fs::read_to_string(dir.join("build/small-hours.html")).unwrap();
    assert_eq!(after, html);
}

/// A chapbook with a stylesheet, a cover and images, and a stand-in for `volksbuch` that keeps
/// what it's given in `args` and `input`.
#[cfg(unix)]
fn chapbook(fx: &Fixture) -> PathBuf {
    let dir = fx.root.join("small-hours");
    for folder in ["poems", "style", "cover"] {
        fs::create_dir_all(dir.join(folder)).unwrap();
    }
    for (file, text) in [
        (
            "_book.toml",
            "type = \"chapbook\"\npieces = [\"poems/rain.adoc\", \"tide.adoc\"]\n\
             [front]\ntitle = \"Small Hours\"\nauthor = \"A. Poet\"\n\
             [volksbuch]\ncss = [\"style/book.css\"]\nfront_cover = \"cover/front.html\"\n\
             cover = \"separate\"\nflip = \"short\"\n",
        ),
        ("_notes.adoc", "= Project notes\n"),
        (
            "poems/rain.adoc",
            "= Rain\n\nimage::rain.png[]\n\nSee image:rain.png[] here.\n\nimage::gone.png[]\n\n\
             |===\n|image:rain.png[]\na|image::rain.png[]\n|===\n",
        ),
        ("poems/rain.png", ""),
        ("tide.adoc", "= Tide\n\nimage::poems/rain.png[]\n"),
        ("style/book.css", ""),
        (
            "cover/front.html",
            "<h1>Mine</h1>\n<img src=\"art.png\" alt=\"\"/>\n",
        ),
        ("cover/art.png", ""),
    ] {
        fs::write(dir.join(file), text).unwrap();
    }
    let kept = fx.state.display();
    fs::write(
        fx.state.join("fake.sh"),
        format!(
            "echo \"$@\" > '{kept}/args'\ncat > '{kept}/input'\n\
             while [ \"$1\" != --output ]; do shift; done\n\
             echo pages > \"$2\"\necho cover > \"${{2%.pdf}}-cover.pdf\"\n"
        ),
    )
    .unwrap();
    let config = format!("[volksbuch]\ncommand = \"sh '{kept}/fake.sh'\"\nflip = \"long\"\n");
    fs::write(fx.config(), config).unwrap();
    dir
}

#[cfg(unix)]
#[test]
fn build_makes_a_chapbook_to_print() {
    let fx = Fixture::new();
    let dir = chapbook(&fx);
    fx.bart(&dir)
        .args(["build", "--format", "print"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "build/small-hours-print.pdf (2 pieces)",
        ))
        .stderr(predicate::str::contains(
            "poems/rain.adoc: there's no image gone.png",
        ))
        .stderr(predicate::str::contains("there's no image rain.png").not());
    let built = |name: &str| fs::read_to_string(dir.join("build").join(name)).unwrap();
    assert_eq!(built("small-hours-print.pdf"), "pages\n");
    assert_eq!(built("small-hours-print-cover.pdf"), "cover\n");
    assert_eq!(fs::read_dir(dir.join("build")).unwrap().count(), 2);

    // The project's flip is used, not the config's.
    let args = fs::read_to_string(fx.state.join("args")).unwrap();
    assert!(args.contains("--flip short"), "{args}");
    assert!(args.contains("/small-hours/style/book.css"), "{args}");
    assert!(args.contains("--cover separate"), "{args}");
    let input = fs::read_to_string(fx.state.join("input")).unwrap();
    assert!(input.contains("<section class=\"front-cover\">\n<h1>Mine</h1>"));
    assert!(input.contains("/small-hours/cover/art.png\""), "{input}");
    // Beside their piece: a block, one in a paragraph and two in a table. One named from the
    // project's folder, and the cover's.
    let found = input.matches("src=\"file:///").count();
    assert_eq!(found, 6, "{input}");

    fx.bart(&dir)
        .args(["build", "--format", "print", "--flip", "long"])
        .assert()
        .success();
    let args = fs::read_to_string(fx.state.join("args")).unwrap();
    assert!(args.contains("--flip long"), "{args}");
}

#[cfg(unix)]
#[test]
fn part_of_a_chapbook_has_no_cover() {
    let fx = Fixture::new();
    let dir = chapbook(&fx);
    fx.bart(&dir)
        .args(["build", "tide.adoc", "--format", "pdf"])
        .assert()
        .success()
        .stdout(predicate::str::contains("build/tide.pdf (1 piece)"));
    let args = fs::read_to_string(fx.state.join("args")).unwrap();
    assert!(!args.contains("--make-default-cover"), "{args}");
    assert!(args.contains("book.css"), "{args}");
    let input = fs::read_to_string(fx.state.join("input")).unwrap();
    assert!(!input.contains("front-cover"), "{input}");
}

#[cfg(unix)]
#[test]
fn a_pdf_that_cannot_be_made_is_an_error() {
    let fx = Fixture::new();
    let dir = chapbook(&fx);
    let build = |says: &str| {
        fx.bart(&dir)
            .args(["build", "--format", "pdf"])
            .assert()
            .failure()
            .stderr(predicate::str::contains(says));
    };
    fs::write(fx.state.join("fake.sh"), "exit 1\n").unwrap();
    build("volksbuch could not make the PDF");
    assert_eq!(fs::read_dir(dir.join("build")).unwrap().count(), 0);

    fs::write(
        fx.config(),
        "[volksbuch]\ncommand = \"no-such-volksbuch\"\n",
    )
    .unwrap();
    fs::remove_dir(dir.join("build")).unwrap();
    build("uv tool install");
    assert!(!dir.join("build").exists());
    // Writing doesn't need it, so that's only a note.
    fx.bart(&dir)
        .arg("check")
        .assert()
        .success()
        .stdout(predicate::str::contains("uv tool install"));

    fs::remove_file(dir.join("style/book.css")).unwrap();
    fx.bart(&dir)
        .arg("check")
        .assert()
        .failure()
        .stdout(predicate::str::contains("style/book.css"));
}

#[cfg(unix)]
#[test]
fn preview_keeps_the_document_up_to_date() {
    let fx = Fixture::new();
    let dir = chapbook(&fx);
    let kept = fx.state.display();
    // Changes a piece, and stops once that shows in the document it was given.
    fs::write(
        fx.state.join("fake.sh"),
        format!(
            "echo \"$@\" > '{kept}/args'\ncp \"$2\" '{kept}/first'\n\
             printf '\\nThe tide turned.\\n' >> '{}/tide.adoc'\n\
             for i in $(seq 100); do\n\
             if grep -q 'tide turned' \"$2\"; then cp \"$2\" '{kept}/second'; exit 0; fi\n\
             sleep 0.1\ndone\nexit 1\n",
            dir.display()
        ),
    )
    .unwrap();
    fx.bart(&dir)
        .args(["preview", "--no-open", "--port", "0"])
        .assert()
        .success();
    let args = fs::read_to_string(fx.state.join("args")).unwrap();
    assert!(args.starts_with("preview /"), "{args}");
    assert!(args.contains("book.css") && args.contains("--port 0 --no-open"));
    for name in ["first", "second"] {
        let page = fs::read_to_string(fx.state.join(name)).unwrap();
        assert!(page.contains("<h1>Mine</h1>") && page.contains("src=\"file:///"));
    }
    // Nothing is left behind.
    assert_eq!(fs::read_dir(dir.join("build")).unwrap().count(), 0);
}

#[test]
fn an_outline_is_never_a_pdf() {
    let fx = Fixture::new();
    let dir = fx.novel();
    fx.bart(&dir)
        .args(["outline", "--format", "print"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "an outline can't be built as print",
        ));
    fs::write(fx.config(), "[build]\nformat = \"pdf\"\n").unwrap();
    fx.bart(&dir)
        .arg("outline")
        .assert()
        .success()
        .stdout(predicate::str::contains("the-salt-year-outline.html"));
    fx.bart(&dir)
        .args(["build", "--flip", "long"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("only for --format print"));
}

#[test]
fn build_defaults_come_from_the_manifest_and_the_command_line_wins() {
    let fx = Fixture::new();
    let dir = fx.novel();
    let manifest = dir.join("_book.toml");
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(
        &manifest,
        format!("{text}\n[build]\nformat = \"docx\"\noutput = \"dist\"\n"),
    )
    .unwrap();
    fx.bart(&dir).arg("build").assert().success();
    assert!(dir.join("dist/the-salt-year.docx").is_file());
    fx.bart(&dir)
        .args(["build", "-f", "html", "-o", "other"])
        .assert()
        .success();
    assert!(dir.join("other/the-salt-year.html").is_file());
}

#[test]
fn a_build_can_list_the_open_todos() {
    let fx = Fixture::new();
    let dir = fx.novel();
    let build = |args: &[&str]| {
        let out = fx.bart(&dir).arg("build").args(args).assert().success();
        String::from_utf8(out.get_output().stdout.clone()).unwrap()
    };
    // Both of these pieces are built, and both include the letters.
    let arrival = dir.join("01-arrival.adoc");
    let text = fs::read_to_string(&arrival).unwrap();
    fs::write(
        &arrival,
        format!("{text}\n\ninclude::scenes/letters.adoc[]\n"),
    )
    .unwrap();
    fs::write(dir.join("scenes/letters.adoc"), "// TODO: date them\n").unwrap();
    for args in [
        &["finished"][..],
        &["decide on a title"],
        &["cut for good?", "--piece", "03-cut-dream.adoc"],
    ] {
        fx.bart(&dir)
            .args(["todo", "add"])
            .args(args)
            .assert()
            .success();
    }
    fx.bart(&dir).args(["todo", "done", "1"]).assert().success();

    assert!(!build(&[]).contains("to-do"));
    let whole = build(&["--todos"]);
    assert!(whole.contains("3 open to-dos:"), "{whole}");
    assert!(whole.contains("  2. [ ] decide on a title"), "{whole}");
    assert!(
        whole.contains("[ ] 01-arrival.adoc:6: who is on the dock?"),
        "{whole}"
    );
    assert_eq!(whole.matches("date them").count(), 1, "{whole}");
    assert!(!whole.contains("cut for good?") && !whole.contains("finished"));
    assert!(build(&["--todos", "--include-excluded"]).contains("cut for good?"));

    // The global config turns it on, the project overrides that, and the command line wins.
    fs::write(fx.config(), "[build]\ntodos = true\n").unwrap();
    let one = build(&["01-arrival.adoc"]);
    assert!(one.contains("2 open to-dos:"), "{one}");
    assert!(!one.contains("decide on a title"), "{one}");
    assert!(build(&["04-tide.adoc"]).contains("No open to-dos."));
    assert!(!build(&["--no-todos"]).contains("to-do"));
    let manifest = dir.join("_book.toml");
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, format!("{text}\n[build]\ntodos = false\n")).unwrap();
    assert!(!build(&[]).contains("to-do"));
    assert!(build(&["--todos"]).contains("3 open to-dos:"));
    fx.bart(&dir)
        .arg("config")
        .assert()
        .success()
        .stdout(predicate::str::is_match("build.todos +false +project").unwrap());

    fs::write(&manifest, format!("{text}\n[build]\ntodos = \"yes\"\n")).unwrap();
    fx.bart(&dir)
        .arg("build")
        .assert()
        .failure()
        .stderr(predicate::str::contains("in [build], `todos` must be"));
}

#[test]
fn a_bad_build_format_in_the_manifest_is_reported() {
    let fx = Fixture::new();
    let dir = fx.novel();
    let manifest = dir.join("_book.toml");
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, format!("{text}\n[build]\nformat = \"epub\"\n")).unwrap();
    fx.bart(&dir)
        .arg("build")
        .assert()
        .failure()
        .stderr(predicate::str::contains("build.format"));
}

#[test]
fn build_outside_a_project_is_an_error() {
    let fx = Fixture::new();
    fx.bart(&fx.root)
        .arg("build")
        .assert()
        .failure()
        .stderr(predicate::str::contains("not inside a project"));
}

#[test]
fn outline_lists_included_pieces() {
    let fx = Fixture::new();
    let dir = fx.novel();
    fx.bart(&dir)
        .arg("outline")
        .assert()
        .success()
        .stdout(predicate::str::contains("build/the-salt-year-outline.html"));
    let html = fs::read_to_string(dir.join("build/the-salt-year-outline.html")).unwrap();
    assert!(html.contains("The boat comes in."));
    assert!(html.contains("revision"));
    assert!(!html.contains("Cut Dream"));
}

fn git(dir: &Path, args: &[&str]) {
    let done = std::process::Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
        .args([
            "-c",
            "commit.gpgsign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(done.status.success(), "git {args:?}: {done:?}");
}

/// A committed project in a subfolder of a repository, with one piece that includes a file.
fn committed_book(f: &Fixture) -> PathBuf {
    let repo = f.root.join("repo");
    let book = repo.join("book");
    fs::create_dir_all(&book).unwrap();
    fs::create_dir_all(repo.join("shared")).unwrap();
    fs::write(
        book.join("_book.toml"),
        "pieces = [\"a.adoc\", \"b.adoc\", \"c.adoc\"]\n",
    )
    .unwrap();
    fs::write(book.join("a.adoc"), "One two three.\n").unwrap();
    fs::write(book.join("b.adoc"), "include::../shared/s.adoc[]\n").unwrap();
    fs::write(book.join("c.adoc"), "Four five.\n").unwrap();
    fs::write(repo.join("shared/s.adoc"), "Six seven.\n").unwrap();
    git(&repo, &["init", "-q"]);
    git(&repo, &["add", "."]);
    git(&repo, &["commit", "-q", "-m", "start"]);
    book
}

#[test]
fn diff_counts_changes_since_the_last_commit() {
    let f = Fixture::new();
    let book = committed_book(&f);
    f.bart(&book)
        .arg("diff")
        .assert()
        .success()
        .stdout(predicate::str::contains("No word count changes"));

    // Staged, unstaged, included, removed and new.
    fs::write(book.join("a.adoc"), "One two three four five.\n").unwrap();
    git(&book, &["add", "a.adoc"]);
    fs::write(book.join("../shared/s.adoc"), "Six.\n").unwrap();
    fs::remove_file(book.join("c.adoc")).unwrap();
    fs::write(book.join("d.adoc"), "New words here now.\n").unwrap();
    fs::write(
        book.join("_book.toml"),
        "pieces = [\"a.adoc\", \"b.adoc\", \"d.adoc\"]\n",
    )
    .unwrap();

    let v = f.json(&book, &["diff"]);
    let rows: Vec<(&str, i64, &str)> = v["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                p["file"].as_str().unwrap(),
                p["change"].as_i64().unwrap(),
                p["state"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("a.adoc", 2, "kept"),
            ("b.adoc", -1, "kept"),
            ("d.adoc", 4, "new"),
            ("c.adoc", -2, "removed"),
        ]
    );
    assert_eq!(v["change"], 3);

    f.bart(&book)
        .args(["diff", "a.adoc"])
        .assert()
        .success()
        .stdout(predicate::str::contains("total: +2 words"))
        .stdout(predicate::str::contains("b.adoc").not());
}

#[test]
fn diff_follows_nested_includes_as_committed() {
    let f = Fixture::new();
    let book = committed_book(&f);
    let shared = book.join("../shared");
    fs::create_dir_all(shared.join("deep")).unwrap();
    fs::create_dir_all(book.join("notes")).unwrap();
    fs::write(
        book.join("a.adoc"),
        "include::notes/../../shared/t.adoc[]\n",
    )
    .unwrap();
    fs::write(shared.join("t.adoc"), "include::deep/u.adoc[]\n").unwrap();
    fs::write(shared.join("deep/u.adoc"), "One two three.\n").unwrap();
    fs::write(book.join("notes/keep.adoc"), "x\n").unwrap();
    git(&book, &["add", "-A", ".."]);
    git(&book, &["commit", "-q", "-m", "nest"]);

    fs::write(shared.join("deep/u.adoc"), "One two three four five.\n").unwrap();
    let out = f.bart(&book).args(["diff", "a.adoc"]).assert().success();
    out.stdout(predicate::str::contains("total: +2 words"))
        .stderr(predicate::str::is_empty());
}

#[test]
fn diff_leaves_excluded_pieces_out_of_the_total() {
    let f = Fixture::new();
    let book = committed_book(&f);
    fs::write(
        book.join("_book.toml"),
        "pieces = [\"a.adoc\", \"b.adoc\", \"c.adoc\"]\nexclude = [\"a.adoc\"]\n",
    )
    .unwrap();
    let v = f.json(&book, &["diff"]);
    assert_eq!(v["pieces"][0]["state"], "newly-excluded");
    assert_eq!(v["change"], -3);
}

#[test]
fn diff_needs_a_commit() {
    let f = Fixture::new();
    git(&f.novel(), &["init", "-q"]);
    f.bart(&f.novel())
        .arg("diff")
        .assert()
        .failure()
        .stderr(predicate::str::contains("no commits yet"));
}

#[test]
fn a_project_can_have_its_own_statuses() {
    let f = Fixture::new();
    let manifest = f.novel().join("_book.toml");
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(
        &manifest,
        format!("statuses = [\"idea\", \"drafting\", \"revision\", \"sent out\"]\n{text}"),
    )
    .unwrap();

    f.bart(&f.novel())
        .args(["set", "01-arrival.adoc", "--status", "Sent Out"])
        .assert()
        .success();
    let piece = fs::read_to_string(f.novel().join("01-arrival.adoc")).unwrap();
    assert!(piece.contains(":status: sent out\n"));

    f.bart(&f.novel())
        .args(["set", "01-arrival.adoc", "--status", "done"])
        .assert()
        .failure()
        .stderr(predicate::str::contains(
            "use idea, drafting, revision or sent out",
        ));

    f.bart(&f.novel()).arg("status").assert().success().stdout(
        predicate::str::is_match("idea \\d+ · drafting \\d+ · revision \\d+ · sent out 1").unwrap(),
    );
}

#[test]
fn notes_for_next_time_go_in_the_notes_file_and_leave_the_piece_alone() {
    let f = Fixture::new();
    let piece = f.novel().join("01-arrival.adoc");
    // A comment from before notes moved to the notes file.
    let before = fs::read_to_string(&piece).unwrap() + "\n// bart-next: an old one\n";
    fs::write(&piece, &before).unwrap();
    let list = f.json(&f.novel(), &["list"]);
    assert_eq!(list["pieces"][0]["next_note"], "an old one");

    f.bart(&f.novel())
        .args(["note", "01-arrival.adoc", "date the", "letters"])
        .assert()
        .success();
    f.bart(&f.novel())
        .args(["note", "01-arrival.adoc", "then the boat"])
        .assert()
        .success();
    assert_eq!(fs::read_to_string(&piece).unwrap(), before);
    let notes = fs::read_to_string(f.novel().join("_notes.adoc")).unwrap();
    let today = bart::history::today().to_string();
    assert!(
        notes.ends_with(&format!(
            "== Next time\n\n* 01-arrival.adoc: [{today}] date the letters\n\
             * 01-arrival.adoc: [{today}] then the boat\n"
        )),
        "{notes}"
    );

    let history = f.json(&f.novel(), &["note", "01-arrival.adoc"]);
    assert_eq!(
        history["notes"],
        serde_json::json!([
            { "text": "an old one" },
            { "date": today, "text": "date the letters" },
            { "date": today, "text": "then the boat" },
        ])
    );
    f.bart(&f.novel())
        .args(["note", "01-arrival.adoc"])
        .assert()
        .success()
        .stdout(format!(
            "- an old one\n- [{today}] date the letters\n- [{today}] then the boat\n"
        ));
    let list = f.json(&f.novel(), &["list"]);
    assert_eq!(list["pieces"][0]["next_note"], "then the boat");

    // Renaming the piece keeps its notes.
    f.bart(&f.novel())
        .args(["rename", "01-arrival.adoc", "01-landing"])
        .assert()
        .success();
    let list = f.json(&f.novel(), &["list"]);
    assert_eq!(list["pieces"][0]["next_note"], "then the boat");

    f.bart(&f.novel())
        .args(["note", "01-landing.adoc", "  "])
        .assert()
        .failure();
}

#[test]
fn a_note_can_be_cleared_and_stays_in_the_history() {
    let f = Fixture::new();
    let dir = f.novel();
    let today = bart::history::today().to_string();
    // A comment from before notes moved to the notes file is cleared too.
    let piece = dir.join("01-arrival.adoc");
    let before = fs::read_to_string(&piece).unwrap() + "\n// bart-next: an old one\n";
    fs::write(&piece, &before).unwrap();

    f.bart(&dir)
        .args(["note", "01-arrival.adoc", "--done"])
        .assert()
        .success();
    assert_eq!(fs::read_to_string(&piece).unwrap(), before);
    let list = f.json(&dir, &["list"]);
    assert!(list["pieces"][0].get("next_note").is_none(), "{list}");
    f.bart(&dir)
        .args(["note", "01-arrival.adoc"])
        .assert()
        .success()
        .stdout(format!("- an old one\n- [{today}] (done)\n"));

    // Nothing left to clear, so nothing is written.
    let notes = fs::read_to_string(dir.join("_notes.adoc")).unwrap();
    f.bart(&dir)
        .args(["note", "01-arrival.adoc", "--done"])
        .assert()
        .success()
        .stdout("01-arrival.adoc has no current note.\n");
    assert_eq!(fs::read_to_string(dir.join("_notes.adoc")).unwrap(), notes);

    f.bart(&dir)
        .args(["note", "01-arrival.adoc", "the boat"])
        .assert()
        .success();
    let list = f.json(&dir, &["list"]);
    assert_eq!(list["pieces"][0]["next_note"], "the boat");

    f.bart(&dir)
        .args(["note", "--project", "send it"])
        .assert()
        .success();
    for args in [
        &["note", "--project", "--done", "words"][..],
        &["note", "--project", "words", "--done"],
        &["note", "01-arrival.adoc", "words", "--done"],
    ] {
        f.bart(&dir).args(args).assert().failure();
    }
    f.bart(&dir)
        .args(["note", "--project", "--done"])
        .assert()
        .success();
    let status = f.json(&f.root, &["status"]);
    assert!(status["projects"][2].get("note").is_none(), "{status}");
    let history = f.json(&dir, &["note", "--project"]);
    assert_eq!(history["notes"].as_array().unwrap().len(), 2);
}

#[test]
fn done_fails_when_the_notes_file_cannot_be_read() {
    let f = Fixture::new();
    let dir = f.novel();
    fs::write(dir.join("_notes.adoc"), [0xff, b'\n']).unwrap();
    for args in [
        &["note", "01-arrival.adoc", "--done"][..],
        &["note", "--project", "--done"],
    ] {
        f.bart(&dir)
            .args(args)
            .assert()
            .failure()
            .stderr(predicate::str::contains("cannot read _notes.adoc"));
    }
}

#[test]
fn a_removed_pieces_notes_do_not_become_the_projects() {
    let f = Fixture::new();
    let dir = f.novel();
    fs::write(
        dir.join("_notes.adoc"),
        "== Next time\n\n* [2026-12-01] see notes.adoc: the map\n\
         * my b.adoc: [2026-12-02] gone\n* my b.adoc: [2026-12-03] (done)\n",
    )
    .unwrap();
    let history = f.json(&dir, &["note", "--project"]);
    assert_eq!(
        history["notes"],
        serde_json::json!([{ "date": "2026-12-01", "text": "see notes.adoc: the map" }])
    );
}

#[test]
fn note_writes_a_side_file_when_the_notes_file_is_open() {
    let f = Fixture::new();
    let notes = f.novel().join("_notes.adoc");
    let before = fs::read_to_string(&notes).unwrap();
    fs::write(f.novel().join("._notes.adoc.swp"), "").unwrap();
    f.bart(&f.novel())
        .args(["note", "01-arrival.adoc", "later"])
        .assert()
        .code(3);
    assert_eq!(fs::read_to_string(&notes).unwrap(), before);
    let side = fs::read_to_string(f.novel().join("_notes.bart.swap.adoc")).unwrap();
    assert!(side.ends_with(&format!(
        "* 01-arrival.adoc: [{}] later\n",
        bart::history::today()
    )));
}

#[test]
fn reorder_changes_only_the_manifest() {
    let f = Fixture::new();
    let order = |f: &Fixture| -> Vec<String> {
        f.json(&f.novel(), &["list"])["pieces"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| p["file"].as_str().unwrap().to_string())
            .collect()
    };
    let before = order(&f);
    f.bart(&f.novel())
        .args(["reorder", "04-tide.adoc", "--to", "1"])
        .assert()
        .success()
        .stdout(predicate::str::contains("number 1 of"));
    assert_eq!(order(&f)[0], "04-tide.adoc");
    f.bart(&f.novel())
        .args(["reorder", "04-tide.adoc", "--after", "03-cut-dream.adoc"])
        .assert()
        .success();
    assert_eq!(order(&f), before);
    f.bart(&f.novel())
        .args(["reorder", "04-tide.adoc", "--to", "99"])
        .assert()
        .failure();
    f.bart(&f.novel())
        .args(["reorder", "04-tide.adoc"])
        .assert()
        .failure();
}

#[test]
fn rename_updates_the_manifest_and_includes() {
    let f = Fixture::new();
    let novel = f.novel();
    fs::write(
        novel.join("sketches/all.adoc"),
        "include::../01-arrival.adoc[]\n",
    )
    .unwrap();
    let text = fs::read_to_string(novel.join("01-arrival.adoc")).unwrap();

    f.bart(&novel)
        .args(["rename", "01-arrival.adoc", "part-one/01-landing"])
        .assert()
        .success()
        .stdout(predicate::str::contains("sketches/all.adoc"));
    assert!(!novel.join("01-arrival.adoc").exists());
    assert!(novel.join("part-one/01-landing.adoc").is_file());
    assert_eq!(
        fs::read_to_string(novel.join("sketches/all.adoc")).unwrap(),
        "include::../part-one/01-landing.adoc[]\n"
    );
    assert!(
        text.len()
            <= fs::read_to_string(novel.join("part-one/01-landing.adoc"))
                .unwrap()
                .len()
    );
    let list = f.json(&novel, &["list"]);
    assert_eq!(list["pieces"][0]["file"], "part-one/01-landing.adoc");
}

#[test]
fn rename_refuses_rather_than_overwrite_or_half_finish() {
    let f = Fixture::new();
    let novel = f.novel();
    let manifest = fs::read_to_string(novel.join("_book.toml")).unwrap();
    for target in [
        "02-the-house.adoc",
        "../elsewhere",
        "_notes.adoc",
        "build/x",
    ] {
        f.bart(&novel)
            .args(["rename", "01-arrival.adoc", target])
            .assert()
            .failure();
    }
    // An open file that includes the piece stops the whole rename.
    fs::write(
        novel.join("sketches/all.adoc"),
        "include::../01-arrival.adoc[]\n",
    )
    .unwrap();
    fs::write(novel.join("sketches/.all.adoc.swp"), "").unwrap();
    f.bart(&novel)
        .args(["rename", "01-arrival.adoc", "landing"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("nothing was changed"));
    assert!(novel.join("01-arrival.adoc").is_file());
    assert!(!novel.join("landing.adoc").exists());
    assert_eq!(
        fs::read_to_string(novel.join("_book.toml")).unwrap(),
        manifest
    );
}

#[test]
fn add_creates_a_new_piece_where_asked() {
    let f = Fixture::new();
    let novel = f.novel();
    f.bart(&novel)
        .args(["add", "05-the-flood", "--after", "01-arrival.adoc"])
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "Created 05-the-flood.adoc: number 2 of",
        ));
    assert_eq!(
        fs::read_to_string(novel.join("05-the-flood.adoc")).unwrap(),
        "= The flood\n:status:\n:description:\n:target:\n\n"
    );
    let list = f.json(&novel, &["list"]);
    assert_eq!(list["pieces"][1]["title"], "The flood");

    f.bart(&novel)
        .args(["add", "part-two/coda", "--title", "Coda, again"])
        .assert()
        .success();
    let coda = fs::read_to_string(novel.join("part-two/coda.adoc")).unwrap();
    assert!(coda.starts_with("= Coda, again\n"));
}

#[test]
fn add_lists_an_existing_file_without_changing_it() {
    let f = Fixture::new();
    let novel = f.novel();
    let path = novel.join("sketches/offcut.adoc");
    fs::write(&path, "Just words.\n").unwrap();
    f.bart(&novel.join("sketches"))
        .args(["add", "offcut.adoc"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Added sketches/offcut.adoc"));
    assert_eq!(fs::read_to_string(&path).unwrap(), "Just words.\n");
}

#[test]
fn add_takes_several_files_and_keeps_their_order() {
    let f = Fixture::new();
    let novel = f.novel();
    fs::write(novel.join("found.adoc"), "Just words.\n").unwrap();
    let files = || -> Vec<String> {
        let text = fs::read_to_string(novel.join("_book.toml")).unwrap();
        let doc: toml_edit::DocumentMut = text.parse().unwrap();
        let list = doc["pieces"].as_array().unwrap().iter();
        list.map(|v| v.as_str().unwrap().to_string()).collect()
    };
    let mut expected = files();
    f.bart(&novel)
        .args(["add", "x", "found.adoc", "part-two/y"])
        .args(["--after", "01-arrival.adoc"])
        .assert()
        .success()
        .stdout(predicate::str::contains("Created x.adoc: number 2 of"))
        .stdout(predicate::str::contains("Added found.adoc: number 3 of"))
        .stdout(predicate::str::contains(
            "Created part-two/y.adoc: number 4 of",
        ));
    let new = ["x.adoc", "found.adoc", "part-two/y.adoc"].map(String::from);
    expected.splice(1..1, new);
    assert_eq!(files(), expected);

    f.bart(&novel).args(["add", "p", "q"]).assert().success();
    expected.extend(["p.adoc", "q.adoc"].map(String::from));
    assert_eq!(files(), expected);

    f.bart(&novel)
        .args(["add", "map", "ded", "--front", "--title", "Untitled"])
        .assert()
        .success()
        .stdout(predicate::str::contains("in the front matter").count(2));
    for name in ["map.adoc", "ded.adoc"] {
        let text = fs::read_to_string(novel.join(name)).unwrap();
        assert!(text.starts_with("= Untitled\n"));
    }
}

#[test]
fn add_refuses_without_leaving_anything_behind() {
    let f = Fixture::new();
    let novel = f.novel();
    let manifest = fs::read_to_string(novel.join("_book.toml")).unwrap();
    fs::write(novel.join("list.txt"), "x").unwrap();
    for args in [
        &["add", "01-arrival"][..],
        &["add", "_notes.adoc"],
        &["add", "../outside"],
        &["add", "list.txt"],
        &["add", "new", "--to", "99"],
        &["add", "new", "--before", "nope.adoc"],
        &["add"],
        &["add", "new", "01-arrival"],
        &["add", "new", "new.adoc"],
        // Only fails once `new.adoc` has been made.
        &["add", "new", "list.txt/inside"],
    ] {
        f.bart(&novel).args(args).assert().failure();
    }
    assert!(!novel.join("new.adoc").exists());
    assert!(!novel.join("list.txt.adoc").exists());
    assert_eq!(
        fs::read_to_string(novel.join("_book.toml")).unwrap(),
        manifest
    );
}

#[test]
fn remove_takes_a_piece_out_of_the_manifest_and_keeps_the_file() {
    let f = Fixture::new();
    let novel = f.novel();
    let text = fs::read_to_string(novel.join("03-cut-dream.adoc")).unwrap();
    f.bart(&novel)
        .args(["remove", "03-cut-dream.adoc"])
        .assert()
        .success()
        .stdout(predicate::str::contains("the file is still there"));
    assert_eq!(
        fs::read_to_string(novel.join("03-cut-dream.adoc")).unwrap(),
        text
    );
    let manifest = fs::read_to_string(novel.join("_book.toml")).unwrap();
    assert!(!manifest.contains("03-cut-dream"));
}

#[test]
fn remove_can_move_the_file_to_sketches() {
    let f = Fixture::new();
    let novel = f.novel();
    fs::write(novel.join("04-tide.adoc"), "include::01-arrival.adoc[]\n").unwrap();
    f.bart(&novel)
        .args(["remove", "01-arrival.adoc", "--sketch"])
        .assert()
        .success()
        .stderr(predicate::str::contains("still included by 04-tide.adoc"));
    assert!(!novel.join("01-arrival.adoc").exists());
    assert!(novel.join("sketches/01-arrival.adoc").is_file());
    assert_eq!(
        fs::read_to_string(novel.join("04-tide.adoc")).unwrap(),
        "include::sketches/01-arrival.adoc[]\n"
    );
    let manifest = fs::read_to_string(novel.join("_book.toml")).unwrap();
    assert!(!manifest.contains("01-arrival"));

    // A sketch of the same name is never overwritten.
    fs::write(novel.join("sketches/02-the-house.adoc"), "old\n").unwrap();
    f.bart(&novel)
        .args(["remove", "02-the-house.adoc", "--sketch"])
        .assert()
        .failure();
    assert!(novel.join("02-the-house.adoc").is_file());
    assert_eq!(
        fs::read_to_string(novel.join("_book.toml")).unwrap(),
        manifest
    );
}

#[test]
fn todos_come_from_the_notes_file_and_the_pieces() {
    let f = Fixture::new();
    let novel = f.novel();
    let piece = novel.join("01-arrival.adoc");
    let text = fs::read_to_string(&piece).unwrap();
    fs::write(
        &piece,
        format!("{text}\n// TODO: name the boat\ninclude::scenes/letters.adoc[]\n"),
    )
    .unwrap();
    fs::write(novel.join("scenes/letters.adoc"), "// TODO: date them\n").unwrap();

    f.bart(&novel)
        .args([
            "todo",
            "add",
            "check the",
            "dates",
            "--piece",
            "02-the-house.adoc",
        ])
        .assert()
        .success();
    f.bart(&novel)
        .args(["todo", "add", "decide on a title"])
        .assert()
        .success();
    let todos = f.json(&novel, &["todo"])["todos"].clone();
    assert_eq!(todos[0]["number"], 1);
    assert_eq!(todos[0]["piece"], "02-the-house.adoc");
    assert_eq!(todos[0]["text"], "check the dates");
    assert_eq!(todos[1]["piece"], Value::Null);
    // The fixture has a comment of its own in the first piece.
    assert_eq!(todos[2]["text"], "who is on the dock?");
    assert_eq!(todos[3]["text"], "name the boat");
    let included = todos
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["text"] == "date them" && t["piece"] == "01-arrival.adoc")
        .unwrap();
    assert_eq!(included["file"], "scenes/letters.adoc");

    let about = f.json(&novel, &["todo", "--piece", "02-the-house.adoc"]);
    // The piece also includes the letters, so their comment counts as its own.
    assert_eq!(about["todos"].as_array().unwrap().len(), 2);
    assert_eq!(about["todos"][1]["file"], "scenes/letters.adoc");

    f.bart(&novel)
        .args(["todo", "done", "1"])
        .assert()
        .success()
        .stdout(predicate::str::contains("check the dates"));
    let open = f.json(&novel, &["todo"])["todos"].clone();
    // Numbers don't shift when an earlier one is finished.
    assert_eq!(open[0]["number"], 2);
    assert_eq!(f.json(&novel, &["todo", "--all"])["todos"][0]["done"], true);
    f.bart(&novel)
        .args(["todo", "done", "9"])
        .assert()
        .failure();
}

#[test]
fn notes_are_added_and_shown_with_the_todos() {
    let f = Fixture::new();
    let novel = f.novel();
    f.bart(&novel)
        .args(["notes", "the sea is", "a character"])
        .assert()
        .success();
    f.bart(&novel)
        .args(["todo", "add", "read about tides"])
        .assert()
        .success();
    f.bart(&novel)
        .arg("notes")
        .assert()
        .success()
        .stdout(predicate::str::contains("the sea is a character"))
        .stdout(predicate::str::contains("[ ] read about tides"));

    // With the file open, the change goes beside it.
    let before = fs::read_to_string(novel.join("_notes.adoc")).unwrap();
    fs::write(novel.join("._notes.adoc.swp"), "").unwrap();
    f.bart(&novel).args(["notes", "later"]).assert().code(3);
    assert_eq!(
        fs::read_to_string(novel.join("_notes.adoc")).unwrap(),
        before
    );
    assert!(novel.join("_notes.bart.swap.adoc").is_file());
}

#[test]
fn renaming_a_piece_keeps_its_todos() {
    let f = Fixture::new();
    let novel = f.novel();
    f.bart(&novel)
        .args([
            "todo",
            "add",
            "check the dates",
            "--piece",
            "02-the-house.adoc",
        ])
        .assert()
        .success();
    f.bart(&novel)
        .args(["rename", "02-the-house.adoc", "02-the-home"])
        .assert()
        .success()
        .stdout(predicate::str::contains("_notes.adoc"));
    let todos = f.json(&novel, &["todo"])["todos"].clone();
    assert_eq!(todos[0]["piece"], "02-the-home.adoc");
}

fn log_lines(project: &Path) -> Vec<Vec<String>> {
    fs::read_to_string(project.join(".project.log"))
        .unwrap_or_default()
        .lines()
        .map(|l| l.split('\t').skip(1).map(str::to_string).collect())
        .collect()
}

#[test]
fn the_progress_log_starts_with_new_pieces_and_follows_renames() {
    let f = Fixture::new();
    let novel = f.novel();
    f.bart(&novel)
        .args(["add", "05-the-flood"])
        .assert()
        .success();
    assert!(log_lines(&novel).contains(&vec![
        "count".to_string(),
        "2".into(),
        "05-the-flood.adoc".into()
    ]));
    f.bart(&novel)
        .args(["rename", "05-the-flood.adoc", "05-the-tide"])
        .assert()
        .success();
    assert_eq!(
        log_lines(&novel).last().unwrap(),
        &["rename", "05-the-flood.adoc", "05-the-tide.adoc"]
    );
}

#[test]
fn progress_counts_from_the_log_and_records_the_counts() {
    let f = Fixture::new();
    let novel = f.novel();
    // Long ago, the first piece had one word.
    fs::write(
        novel.join(".project.log"),
        "2020-01-01T12:00:00Z\tcount\t1\t01-arrival.adoc\n",
    )
    .unwrap();
    let v = f.json(&novel, &["progress"]);
    let words = f.json(&novel, &["list"])["pieces"][0]["words"]
        .as_i64()
        .unwrap();
    assert_eq!(v["week"]["change"], words - 1);
    assert_eq!(v["pieces"][0]["file"], "01-arrival.adoc");
    assert_eq!(v["records_from"], "2020-01-01");
    assert!(v.get("pace").is_none());

    // Other pieces were recorded just now, so only new writing counts for them.
    let piece = novel.join("02-the-house.adoc");
    let text = fs::read_to_string(&piece).unwrap();
    fs::write(&piece, format!("{text}\nThree more words.\n")).unwrap();
    let again = f.json(&novel, &["progress"]);
    assert_eq!(again["week"]["change"], words - 1 + 3);
}

#[test]
fn progress_shows_the_pace_a_deadline_asks_for() {
    let f = Fixture::new();
    let novel = f.novel();
    let manifest = novel.join("_book.toml");
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, format!("deadline = 2999-01-01\n{text}")).unwrap();
    f.bart(&novel)
        .args(["progress", "--since", "2020-01-01"])
        .assert()
        .success()
        .stdout(predicate::str::contains("words a day"))
        .stdout(predicate::str::contains("since 2020-01-01: 0"));
    f.bart(&novel)
        .args(["progress", "--since", "lately"])
        .assert()
        .failure();
}

#[test]
fn status_shows_this_weeks_words_without_writing_to_the_log() {
    let f = Fixture::new();
    let log = "2020-01-01T12:00:00Z\tcount\t1\t01-arrival.adoc\n";
    fs::write(f.novel().join(".project.log"), log).unwrap();
    f.bart(&f.root)
        .arg("status")
        .assert()
        .success()
        .stdout(predicate::str::contains("this week"));
    let v = f.json(&f.novel(), &["status"]);
    assert!(v["words_this_week"].as_i64().unwrap() > 0);
    assert_eq!(
        fs::read_to_string(f.novel().join(".project.log")).unwrap(),
        log
    );
}

/// An `$EDITOR` that runs `script` with the file as `$1`.
fn fake_editor(f: &Fixture, script: &str) -> String {
    let path = f.state.join("editor.sh");
    fs::write(&path, script).unwrap();
    format!("sh '{}'", path.display())
}

#[test]
fn edit_counts_the_session_and_logs_it() {
    let f = Fixture::new();
    let novel = f.novel();
    let editor = fake_editor(&f, "printf '\\nFour more words here.\\n' >> \"$1\"\n");
    f.bart(&novel)
        .env_remove("VISUAL")
        .env("EDITOR", &editor)
        .args(["edit", "02-the-house.adoc"])
        .assert()
        .success()
        .stdout(predicate::str::contains("02-the-house.adoc: +4 words"));
    let counts: Vec<i64> = log_lines(&novel)
        .iter()
        .filter(|l| l[2] == "02-the-house.adoc")
        .map(|l| l[1].parse().unwrap())
        .collect();
    assert_eq!(counts.len(), 2);
    assert_eq!(counts[1] - counts[0], 4);
    assert_eq!(f.json(&novel, &["progress"])["today"]["change"], 4);
}

#[test]
fn edit_opens_other_files_and_reports_a_failed_editor() {
    let f = Fixture::new();
    let novel = f.novel();
    // `$VISUAL` wins, and may carry arguments.
    let editor = fake_editor(&f, "echo \"$1\" > \"$2\"\n");
    f.bart(&novel)
        .env("VISUAL", format!("{editor} opened"))
        .env("EDITOR", "false")
        .args(["edit", "sketches/idea.adoc"])
        .assert()
        .success();
    assert_eq!(
        fs::read_to_string(novel.join("sketches/idea.adoc")).unwrap(),
        "opened\n"
    );
    assert!(!novel.join(".project.log").exists());

    f.bart(&novel)
        .env_remove("VISUAL")
        .env("EDITOR", "false")
        .args(["edit", "02-the-house.adoc"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("editor exited"));
    f.bart(&novel)
        .env_remove("VISUAL")
        .env_remove("EDITOR")
        .args(["edit", "02-the-house.adoc"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("$EDITOR"));
}

#[test]
fn the_global_config_sets_statuses_the_editor_and_new_projects() {
    let f = Fixture::new();
    f.bart(&f.root)
        .arg("config")
        .assert()
        .success()
        .stdout(predicate::str::contains("not there"));
    f.bart(&f.root)
        .args(["config", "--init"])
        .assert()
        .success();
    f.bart(&f.root)
        .args(["config", "--init"])
        .assert()
        .failure();

    fs::write(
        f.config(),
        "editor = \"true\"\nauthor = \"Me\"\nstatuses = [\"idea\", \"drafting\", \"revision\", \"done\"]\nnope = 1\n",
    )
    .unwrap();
    f.bart(&f.novel())
        .arg("config")
        .env("EDITOR", "false")
        .assert()
        .success()
        .stderr(predicate::str::contains("unknown setting `nope`"))
        .stdout(predicate::str::is_match("editor +true +config").unwrap())
        .stdout(predicate::str::is_match("statuses +idea, drafting").unwrap());
    f.bart(&f.novel())
        .args(["set", "01-arrival.adoc", "--status", "idea"])
        .assert()
        .success();

    let new = f.root.join("new");
    fs::create_dir(&new).unwrap();
    f.bart(&new).args(["init", "-y"]).assert().success();
    let manifest = fs::read_to_string(new.join("_book.toml")).unwrap();
    assert!(manifest.contains("statuses = [\"idea\""), "{manifest}");
    assert!(manifest.contains("author = \"Me\""), "{manifest}");

    fs::write(f.config(), "view = 3").unwrap();
    f.bart(&f.novel())
        .arg("status")
        .assert()
        .failure()
        .stderr(predicate::str::contains("config.toml"));
}

#[test]
fn a_project_and_the_global_config_can_rename_things() {
    let f = Fixture::new();
    fs::write(
        f.config(),
        "todo_marker = \"FIXME:\"\nsketches_dir = \"offcuts\"\n",
    )
    .unwrap();
    let manifest = f.novel().join("_book.toml");
    let text = fs::read_to_string(&manifest).unwrap();
    fs::write(&manifest, format!("notes_file = \"journal.adoc\"\n{text}")).unwrap();
    let piece = f.novel().join("04-tide.adoc");
    let text = fs::read_to_string(&piece).unwrap();
    fs::write(&piece, text + "\n// FIXME: the causeway\n").unwrap();

    f.bart(&f.novel())
        .args(["note", "04-tide.adoc", "high water"])
        .assert()
        .success()
        .stdout(predicate::str::contains("journal.adoc"));
    let journal = fs::read_to_string(f.novel().join("journal.adoc")).unwrap();
    assert!(
        journal.contains(&format!(
            "* 04-tide.adoc: [{}] high water",
            bart::history::today()
        )),
        "{journal}"
    );
    f.bart(&f.novel())
        .arg("todo")
        .assert()
        .success()
        .stdout(predicate::str::contains("the causeway"));
    // The notes file isn't a stray piece.
    f.bart(&f.novel())
        .arg("check")
        .assert()
        .stdout(predicate::str::contains("journal.adoc").not());
    f.bart(&f.novel())
        .args(["remove", "04-tide.adoc", "--sketch"])
        .assert()
        .success();
    assert!(f.novel().join("offcuts/04-tide.adoc").is_file());
}

#[test]
fn a_project_file_can_have_any_of_the_configured_names() {
    let f = Fixture::new();
    fs::rename(
        f.novel().join("_book.toml"),
        f.novel().join("_project.toml"),
    )
    .unwrap();
    assert_eq!(f.json(&f.novel(), &["list"])["title"], "The Salt Year");
    f.bart(&f.novel())
        .args(["exclude", "04-tide.adoc"])
        .assert()
        .success();
    assert!(!f.novel().join("_book.toml").exists());

    fs::write(f.config(), "manifests = [\"story.toml\"]\n").unwrap();
    f.bart(&f.novel()).arg("list").assert().failure();
    let new = f.root.join("new");
    fs::create_dir(&new).unwrap();
    f.bart(&new).args(["init", "-y"]).assert().success();
    assert!(new.join("story.toml").is_file());

    // The command line wins, and a folder with two says which it ignores.
    fs::remove_file(f.config()).unwrap();
    f.bart(&new)
        .args(["status", "--manifest", "story.toml"])
        .assert()
        .success();
    fs::write(new.join("_book.toml"), "pieces = []\n").unwrap();
    fs::write(new.join("_project.toml"), "pieces = []\n").unwrap();
    f.bart(&new)
        .arg("check")
        .assert()
        .success()
        .stdout(predicate::str::contains("_project.toml is ignored"));
}

#[test]
fn new_creates_a_project_that_is_ready_to_use() {
    let f = Fixture::new();
    f.bart(&f.root)
        .args([
            "new",
            "prose/the-flood",
            "--type",
            "novel",
            "--target",
            "80,000",
            "-y",
        ])
        .assert()
        .success()
        .stdout(predicate::str::contains("Created prose/the-flood"));
    let dir = f.root.join("prose/the-flood");
    assert!(dir.join("sketches").is_dir() && dir.join("reference").is_dir());
    let manifest = fs::read_to_string(dir.join("_book.toml")).unwrap();
    assert!(manifest.contains("type = \"novel\""), "{manifest}");
    assert!(manifest.contains("target = 80000"), "{manifest}");
    f.bart(&dir).arg("check").assert().success();
    f.bart(&dir).args(["add", "01-rain"]).assert().success();
}

#[test]
fn new_refuses_without_leaving_anything_behind() {
    let f = Fixture::new();
    let refused = |dir: &Path, name: &str, why: &str| {
        f.bart(dir)
            .args(["new", name, "-y"])
            .assert()
            .failure()
            .stderr(predicate::str::contains(why));
    };
    refused(&f.novel(), "inner", "can't be nested");
    refused(&f.novel(), "deep/inner", "can't be nested");
    refused(&f.root, "prose", "already has files");
    refused(&f.root, "build", "skips");
    refused(&f.root, ".secret", "skips");
    assert!(!f.novel().join("inner").exists());
    assert!(!f.novel().join("deep").exists());
    assert!(!f.root.join(".secret").exists());

    // An empty folder is fine, and the names follow the config.
    fs::write(f.config(), "reference_dir = \"research\"\n").unwrap();
    fs::create_dir(f.root.join("empty")).unwrap();
    f.bart(&f.root)
        .args(["new", "empty", "-y"])
        .assert()
        .success();
    assert!(f.root.join("empty/research").is_dir());
    let manifest = fs::read_to_string(f.root.join("empty/_book.toml")).unwrap();
    assert!(
        manifest.contains("reference_dir = \"research\""),
        "{manifest}"
    );
}

#[test]
fn a_markdown_folder_can_be_adopted_and_worked_in() {
    let f = Fixture::new();
    let dir = f.root.join("md");
    fs::create_dir(&dir).unwrap();
    let prose = "# Rain\n\nIt fell.\n---\n\n<!-- TODO: more -->\n";
    fs::write(dir.join("01.md"), prose).unwrap();
    fs::write(dir.join("README.md"), "About.\n").unwrap();

    f.bart(&dir).args(["init", "-y"]).assert().success();
    let manifest = fs::read_to_string(dir.join("_book.toml")).unwrap();
    assert!(manifest.contains("format = \"markdown\""), "{manifest}");
    assert!(!manifest.contains("README"), "{manifest}");
    assert!(dir.join("_notes.md").exists());
    let piece = fs::read_to_string(dir.join("01.md")).unwrap();
    let block = "---\nstatus:\ndescription:\ntarget:\n---\n\n";
    assert_eq!(piece, format!("{block}{prose}"));

    f.bart(&dir)
        .args(["set", "01.md", "-s", "done", "-d", "The first: rain"])
        .assert()
        .success();
    let piece = fs::read_to_string(dir.join("01.md")).unwrap();
    assert!(
        piece.contains("status: done\ndescription: \"The first: rain\"\n"),
        "{piece}"
    );
    assert!(piece.ends_with(prose));

    f.bart(&dir).args(["add", "02-tide"]).assert().success();
    assert!(
        fs::read_to_string(dir.join("02-tide.md"))
            .unwrap()
            .ends_with("# Tide\n\n")
    );
    f.bart(&dir)
        .arg("check")
        .assert()
        .stdout(predicate::str::contains(
            "makes the text above it a heading",
        ))
        .stdout(predicate::str::contains("README").not());
    f.bart(&dir)
        .arg("todo")
        .assert()
        .success()
        .stdout(predicate::str::contains("more"));
    for args in [
        &["todo", "add", "check the tide", "--piece", "02-tide.md"][..],
        &["notes", "A", "second", "thought"],
        &["note", "01.md", "start at the door"],
        &["todo", "done", "1"],
        &["rename", "02-tide.md", "03-ebb"],
    ] {
        f.bart(&dir).args(args).assert().success();
    }
    let notes = fs::read_to_string(dir.join("_notes.md")).unwrap();
    let next = format!(
        "## Next time\n\n- 01.md: [{}] start at the door",
        bart::history::today()
    );
    for part in [
        "## Notes\n\nA second thought\n",
        "- [x] 03-ebb.md: check the tide",
        &next,
    ] {
        assert!(notes.contains(part), "{notes}");
    }
}

#[test]
fn a_markdown_project_builds_to_html_and_docx() {
    let f = Fixture::new();
    let dir = f.root.join("md");
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("01.md"),
        "# Rain\n\nIt \"rained\" <!-- TODO: how -->.\n",
    )
    .unwrap();
    fs::write(
        dir.join("02.md"),
        "---\nstatus: done\n---\n\n# Tide\n\nOut.\n---\n",
    )
    .unwrap();
    f.bart(&dir).arg("init").assert().success();
    // A global choice of format applies to Markdown as to AsciiDoc.
    fs::write(f.config(), "[build]\nformat = \"docx\"\n").unwrap();
    f.bart(&dir)
        .arg("build")
        .assert()
        .success()
        .stdout(predicate::str::contains("build/md.docx (2 pieces)"));
    let xml = read_zip_text(&dir.join("build/md.docx"));
    assert!(xml.find("Rain").unwrap() < xml.find("Tide").unwrap());
    assert!(xml.contains("\u{201c}rained\u{201d}"), "{xml}");
    assert!(!xml.contains("TODO") && !xml.contains("status"), "{xml}");
    f.bart(&dir)
        .args(["outline", "-f", "docx"])
        .assert()
        .success();
    assert!(read_zip_text(&dir.join("build/md-outline.docx")).contains("Rain"));
    f.bart(&dir)
        .args(["build", "-f", "html"])
        .assert()
        .success()
        .stdout(predicate::str::contains("build/md.html (2 pieces)"))
        .stderr(predicate::str::contains("02.md: line 10:"));
    let html = fs::read_to_string(dir.join("build/md.html")).unwrap();
    assert!(html.find("<h2>Rain</h2>").unwrap() < html.find("Tide").unwrap());
    assert!(html.contains("\u{201c}rained\u{201d}"), "{html}");
    assert!(!html.contains("TODO") && !html.contains("status"), "{html}");
    f.bart(&dir)
        .args(["outline", "-f", "html"])
        .assert()
        .success();
    let outline = fs::read_to_string(dir.join("build/md-outline.html")).unwrap();
    assert!(outline.contains("<td>Rain</td>") && outline.contains("<td>done</td>"));
    f.bart(&dir)
        .args(["build", "--format", "htmlbook"])
        .assert()
        .success();
    let book = fs::read_to_string(dir.join("build/md.htmlbook.html")).unwrap();
    assert!(book.contains("<section data-type=\"sect1\">\n<h1>Rain</h1>"));
    assert!(!book.contains("TODO") && !book.contains("status"), "{book}");
}

#[test]
fn markdown_docx_has_poems_and_images_and_survives_what_is_missing() {
    let f = Fixture::new();
    let dir = f.root.join("md");
    fs::create_dir_all(dir.join("parts")).unwrap();
    // A 1x1 PNG.
    let png: &[u8] =
        b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\
        \0\0\0\rIDATx\xdacd\xf8\xcfP\x0f\0\x03\x86\x01\x80Z4}k\0\0\0\0IEND\xaeB`\x82";
    fs::write(dir.join("parts/beside it.png"), png).unwrap();
    fs::write(dir.join("shared.png"), png).unwrap();
    fs::write(
        dir.join("parts/01.md"),
        "---\ntitle: Ebb\n---\n\n![a](<beside it.png>)\n\n![b](shared.png)\n\n\
         ![Lost chart](gone.png)\n\n```verse A. Poet, Some Book\nOne *line*,\n    indented\n```\n\
         \n<div>raw</div>\n",
    )
    .unwrap();
    fs::write(
        dir.join("_book.toml"),
        "format = \"markdown\"\npieces = [\"parts/01.md\"]\n[front]\ntitle = \"Tides\"\n\
         author = \"A. Poet <a@example.com>\"\n",
    )
    .unwrap();
    for (args, built) in [
        (&["build", "-f", "docx"][..], "build/tides.docx"),
        (
            &["build", "parts/01.md", "-f", "docx"],
            "build/parts-01.docx",
        ),
    ] {
        f.bart(&dir)
            .args(args)
            .assert()
            .success()
            .stderr(predicate::str::contains(
                "parts/01.md: there's no image gone.png",
            ))
            .stderr(predicate::str::contains("parts/01.md: Line 16: HTML"));
        let xml = read_zip_text(&dir.join(built));
        assert_eq!(xml.matches("<w:drawing").count(), 2, "{xml}");
        for part in [
            "Ebb",
            "Lost chart",
            "    indented",
            "Some Book",
            "(A. Poet)",
        ] {
            assert!(xml.contains(part), "no {part} in {xml}");
        }
    }
}

#[test]
fn asciidoc_docx_finds_images_and_says_which_are_missing() {
    let f = Fixture::new();
    let dir = f.root.join("pictures");
    fs::create_dir_all(dir.join("parts")).unwrap();
    // A 1x1 PNG.
    let png: &[u8] =
        b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01\x08\x06\0\0\0\x1f\x15\xc4\x89\
        \0\0\0\rIDATx\xdacd\xf8\xcfP\x0f\0\x03\x86\x01\x80Z4}k\0\0\0\0IEND\xaeB`\x82";
    fs::write(dir.join("parts/beside.png"), png).unwrap();
    fs::write(dir.join("shared.png"), png).unwrap();
    fs::write(
        dir.join("parts/01.adoc"),
        "= Ebb\n\nimage::beside.png[]\n\nimage::shared.png[]\n\nimage::gone.png[]\n",
    )
    .unwrap();
    fs::write(
        dir.join("_book.toml"),
        "pieces = [\"parts/01.adoc\"]\n[front]\ntitle = \"Tides\"\n",
    )
    .unwrap();
    for (args, built) in [
        (&["build", "-f", "docx"][..], "build/tides.docx"),
        (
            &["build", "parts/01.adoc", "-f", "docx"],
            "build/parts-01.docx",
        ),
    ] {
        let run = f.bart(&dir).args(args).assert().success();
        let said = String::from_utf8_lossy(&run.get_output().stderr).into_owned();
        assert_eq!(said.matches("gone.png").count(), 1, "{said}");
        assert!(
            said.contains("parts/01.adoc: there's no image gone.png"),
            "{said}"
        );
        let xml = read_zip_text(&dir.join(built));
        assert_eq!(xml.matches("<w:drawing").count(), 2, "{said}");
    }
}

#[test]
fn the_format_comes_from_the_flag_then_the_files_then_the_config() {
    let f = Fixture::new();
    fs::write(
        f.config(),
        "format = \"markdown\"\nnotes_file = \"_journal.adoc\"\n",
    )
    .unwrap();
    let format_of = |name: &str| {
        let manifest = fs::read_to_string(f.root.join(name).join("_book.toml")).unwrap();
        manifest.contains("format = \"markdown\"")
    };
    // Nothing to go on but the config. A notes file named for AsciiDoc doesn't apply.
    f.bart(&f.root)
        .args(["new", "one", "-y"])
        .assert()
        .success();
    assert!(format_of("one") && f.root.join("one/_notes.md").exists());
    f.bart(&f.root)
        .args(["new", "two", "-y", "--format", "asciidoc"])
        .assert()
        .success();
    assert!(!format_of("two") && f.root.join("two/_journal.adoc").exists());

    let three = f.root.join("three");
    fs::create_dir(&three).unwrap();
    fs::write(three.join("a.adoc"), "Words.\n").unwrap();
    fs::write(three.join("README.md"), "About.\n").unwrap();
    f.bart(&three).args(["init", "-y"]).assert().success();
    assert!(!format_of("three"));
}

#[cfg(feature = "completions")]
/// What the shell would be offered for the last of `words`, as zsh asks.
fn completions(f: &Fixture, dir: &Path, words: &[&str]) -> Vec<String> {
    let index = words.len();
    let out = f
        .bart(dir)
        .env("BART_COMPLETE", "zsh")
        .env("_CLAP_COMPLETE_INDEX", index.to_string())
        .args(["--", "bart"])
        .args(words)
        .assert()
        .success();
    String::from_utf8_lossy(&out.get_output().stdout)
        .lines()
        .map(|l| l.split(':').next().unwrap_or_default().to_string())
        .collect()
}

#[cfg(feature = "completions")]
#[test]
fn completions_offer_the_projects_pieces_and_statuses() {
    let f = Fixture::new();
    let dir = f.novel();
    let offered = |words: &[&str]| completions(&f, &dir, words);
    let all = offered(&["set", ""]);
    assert!(all.contains(&"01-arrival.adoc".to_string()), "{all:?}");
    assert_eq!(offered(&["set", "02"]), ["02-the-house.adoc"]);
    assert_eq!(offered(&["include", ""])[0], "03-cut-dream.adoc");
    assert!(!offered(&["exclude", ""]).contains(&"03-cut-dream.adoc".to_string()));
    for words in [
        &["note", ""][..],
        &["rename", ""],
        &["build", "01-arrival.adoc", ""],
        &["todo", "add", "x", "--piece", ""],
        &["reorder", "01-arrival.adoc", "--before", ""],
        &["edit", "02"],
    ] {
        let found = offered(words);
        assert!(
            found.contains(&"02-the-house.adoc".to_string()),
            "{words:?}: {found:?}"
        );
    }
    let statuses = offered(&["set", "01-arrival.adoc", "--status", ""]);
    assert_eq!(statuses, ["drafting", "revision", "done"]);
    // `-C` says which project is meant.
    let from_outside = completions(&f, &f.root, &["-C", dir.to_str().unwrap(), "set", "02"]);
    assert_eq!(from_outside, ["02-the-house.adoc"]);
    assert!(offered(&["che"]).contains(&"check".to_string()));
    // Someone else's `COMPLETE` is nothing to do with bart.
    f.bart(&dir)
        .env("COMPLETE", "1")
        .arg("list")
        .assert()
        .success();
}

#[test]
fn outline_can_be_printed_as_json() {
    let f = Fixture::new();
    let dir = f.novel();
    let out = f.bart(&dir).args(["outline", "--json"]).assert().success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(json["title"], "The Salt Year");
    assert_eq!(json["pieces"][0]["file"], "01-arrival.adoc");
    assert_eq!(json["pieces"].as_array().unwrap().len(), 4);
    assert!(!dir.join("build").exists());
    f.bart(&dir)
        .args(["outline", "--json", "--output", "out"])
        .assert()
        .failure();
}

#[test]
fn list_shows_included_files_under_their_piece() {
    let f = Fixture::new();
    let dir = f.novel();
    fs::create_dir_all(dir.join("parts")).unwrap();
    fs::write(dir.join("parts/a.adoc"), "A.\n\ninclude::b.adoc[]\n").unwrap();
    fs::write(dir.join("parts/b.adoc"), "B.\n").unwrap();
    let piece = dir.join("01-arrival.adoc");
    let mut text = fs::read_to_string(&piece).unwrap();
    // A listed piece that's included stays a piece of its own.
    text.push_str("\ninclude::parts/a.adoc[]\n\ninclude::04-tide.adoc[]\n");
    fs::write(&piece, text).unwrap();
    f.bart(&dir)
        .arg("list")
        .assert()
        .success()
        .stdout(predicate::str::contains("+ parts/a.adoc\n"))
        .stdout(predicate::str::contains("+ parts/b.adoc\n"))
        .stdout(predicate::str::contains("+ 04-tide.adoc").not());
    let out = f.bart(&dir).args(["list", "--json"]).assert().success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert_eq!(json["pieces"][0]["includes"][0], "parts/a.adoc");
}

#[test]
fn a_project_cannot_reach_outside_itself() {
    let f = Fixture::new();
    let dir = f.novel();
    let manifest = dir.join("_book.toml");
    let good = fs::read_to_string(&manifest).unwrap();
    for (bad, said) in [
        ("pieces = [\"../x.adoc\"]\n", "inside the project"),
        ("pieces = [\"/etc/hosts\"]\n", "inside the project"),
        ("exclude = [\"a/../../x.adoc\"]\n", "inside the project"),
        ("[build]\noutput = \"../out\"\n", "inside the project"),
        ("[front]\ntitle = \"a\\ninclude::x[]\"\n", "one line"),
        ("[front.attributes]\nx = \"1\\ninclude::x[]\"\n", "one line"),
    ] {
        fs::write(&manifest, bad).unwrap();
        f.bart(&dir)
            .arg("build")
            .assert()
            .failure()
            .stderr(predicate::str::contains(said));
    }
    fs::write(&manifest, good).unwrap();
    // The command line still can.
    let out = f.root.join("elsewhere");
    f.bart(&dir)
        .args(["build", "--output", out.to_str().unwrap()])
        .assert()
        .success();
}

#[cfg(unix)]
#[test]
fn linked_pieces_and_folders_are_left_alone() {
    let f = Fixture::new();
    let dir = f.novel();
    let outside = f.root.join("shared");
    fs::create_dir(&outside).unwrap();
    let source = "= Shared\n\nWords.\n";
    fs::write(outside.join("s.adoc"), source).unwrap();
    std::os::unix::fs::symlink(outside.join("s.adoc"), dir.join("linked.adoc")).unwrap();
    std::os::unix::fs::symlink(&outside, dir.join("folder")).unwrap();
    fs::write(
        dir.join("_book.toml"),
        "pieces = [\"linked.adoc\", \"folder/s.adoc\"]\n",
    )
    .unwrap();
    for (piece, said) in [
        ("linked.adoc", "is a link"),
        ("folder/s.adoc", "leads outside"),
    ] {
        f.bart(&dir)
            .args(["set", piece, "--status", "done"])
            .assert()
            .failure()
            .stderr(predicate::str::contains(said));
    }
    assert!(dir.join("linked.adoc").is_symlink());
    assert_eq!(fs::read_to_string(outside.join("s.adoc")).unwrap(), source);
}

#[test]
fn escape_codes_in_files_are_not_printed() {
    let f = Fixture::new();
    let dir = f.novel();
    let piece = dir.join("01-arrival.adoc");
    let mut text = fs::read_to_string(&piece).unwrap();
    text.push_str("\n// TODO: \u{1b}]0;x\u{7}hidden \u{9b}2J\n");
    fs::write(&piece, text).unwrap();
    let out = f.bart(&dir).arg("todo").assert().success();
    let shown = String::from_utf8(out.get_output().stdout.clone()).unwrap();
    assert!(shown.contains("]0;xhidden 2J"), "{shown:?}");
    assert!(!shown.contains(['\u{1b}', '\u{7}', '\u{9b}']), "{shown:?}");
}

#[test]
fn a_markdown_poem_is_counted_and_built_as_a_poem() {
    let f = Fixture::new();
    let dir = f.root.join("poems");
    fs::create_dir(&dir).unwrap();
    fs::write(
        dir.join("tide.md"),
        "# Tide\n\n```verse\n_The_ water comes <!-- TODO: which? -->\n    and goes.\n```\n",
    )
    .unwrap();
    f.bart(&dir).args(["init", "--yes"]).assert().success();
    f.bart(&dir)
        .arg("todo")
        .assert()
        .success()
        .stdout(predicate::str::contains("which?"));
    let out = f.bart(&dir).args(["list", "--json"]).assert().success();
    let json: serde_json::Value = serde_json::from_slice(&out.get_output().stdout).unwrap();
    assert!(json.to_string().contains("\"words\":6"), "{json}");
    f.bart(&dir).arg("build").assert().success();
    let page = fs::read_to_string(dir.join("build/poems.html")).unwrap();
    assert!(
        page.contains("<pre class=\"content\"><em>The</em> water comes\n    and goes.</pre>"),
        "{page}"
    );
}

#[test]
fn a_project_has_its_own_status_description_and_notes() {
    let f = Fixture::new();
    let dir = f.novel();
    let v = f.json(&dir, &["status"]);
    assert_eq!(v["status"], "active");
    assert_eq!(
        v["project_statuses"],
        serde_json::json!(["active", "hold", "review", "done"])
    );
    assert!(v.get("note").is_none() && v.get("description").is_none());

    f.bart(&dir)
        .args(["set", "--project", "--status", "Hold"])
        .args(["--description", "Mara goes home.", "--target", "80,000"])
        .assert()
        .success();
    let manifest = fs::read_to_string(dir.join("_book.toml")).unwrap();
    for line in [
        "status = \"hold\"\n",
        "description = \"Mara goes home.\"\n",
        "target = 80000\n",
        "# The novel. Comments here must survive any rewrite.\n",
    ] {
        assert!(manifest.contains(line), "{line}: {manifest}");
    }
    f.bart(&dir)
        .args(["set", "--project", "--status", "drafting"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("active, hold, review or done"));

    // With or without quotes.
    f.bart(&dir)
        .args(["note", "--project", "first one"])
        .assert()
        .success();
    f.bart(&dir)
        .args(["note", "--project", "send", "it", "to", "Sam"])
        .assert()
        .success();
    f.bart(&dir)
        .args(["note", "--project"])
        .assert()
        .success()
        .stdout(
            predicate::str::is_match(r"first one\n- \[\d{4}-\d\d-\d\d\] send it to Sam\n").unwrap(),
        );
    let v = f.json(&dir, &["note", "--project"]);
    assert_eq!(v["notes"].as_array().unwrap().len(), 2);

    let v = f.json(&f.root, &["status"]);
    let novel = &v["projects"][2];
    assert_eq!(novel["status"], "hold");
    assert_eq!(novel["description"], "Mara goes home.");
    assert_eq!(novel["note"]["text"], "send it to Sam");
    f.bart(&dir)
        .arg("status")
        .assert()
        .success()
        .stdout(predicate::str::contains(
            "The Salt Year [hold]\nMara goes home.\n",
        ))
        .stdout(predicate::str::contains("send it to Sam"));

    for args in [
        &["set", "--status", "done"][..],
        &["set", "--project"],
        &["set", "--project", "01-arrival.adoc", "--status", "done"],
        &["note"],
    ] {
        f.bart(&dir).args(args).assert().failure();
    }
}

#[test]
fn check_reports_a_status_a_project_cannot_have() {
    let f = Fixture::new();
    let path = f.novel().join("_book.toml");
    let manifest = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("status = \"paused\"\n{manifest}")).unwrap();
    let (_, v) = check_json(&f, &f.novel(), &[]);
    assert!(
        finding_codes(&v)
            .iter()
            .any(|(code, _)| code == "unknown-status"),
        "{v}"
    );
    assert_eq!(f.json(&f.novel(), &["status"])["unknown_status"], "paused");
}

#[test]
fn dead_letters_are_left_out_until_asked_for() {
    let f = Fixture::new();
    let before = fs::read_to_string(f.novel().join("_book.toml")).unwrap();
    let run = |dir: &Path, args: &[&str]| {
        let out = f.bart(dir).args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8(out.stdout).unwrap()
    };
    assert!(run(&f.novel(), &["redeliver"]).contains("isn't a dead letter"));
    assert_eq!(
        fs::read_to_string(f.novel().join("_book.toml")).unwrap(),
        before
    );
    assert!(run(&f.novel(), &["dead-letter"]).contains("The Salt Year is now a dead letter."));
    assert!(run(&f.novel(), &["dead-letter"]).contains("already"));
    assert!(run(&f.novel(), &["status"]).contains("The Salt Year [active]  dead letter"));

    let shown = run(&f.root, &["status"]);
    assert!(
        shown.contains("2 projects\n1 dead letter not shown"),
        "{shown}"
    );
    assert!(!shown.contains("The Salt Year"), "{shown}");
    let shown = run(&f.root, &["status", "--with-dead-letters"]);
    assert!(shown.contains("active (dead letter)"), "{shown}");

    // Scripts still see it, marked, but its words aren't in the total.
    let v = f.json(&f.root, &["status"]);
    let dead: Vec<bool> = v["projects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| p["dead_letter"].as_bool().unwrap())
        .collect();
    assert_eq!(dead, [false, false, true]);
    assert_eq!(v["words"], 18);

    assert!(run(&f.novel(), &["redeliver"]).contains("Redelivered The Salt Year."));
    assert!(run(&f.root, &["status"]).contains("The Salt Year"));
}

#[test]
fn a_workspace_check_skips_dead_letters() {
    let f = Fixture::new();
    let messy = f.root.join("prose/messy");
    f.bart(&messy).arg("dead-letter").assert().success();
    let check = |dir: &Path, args: &[&str]| {
        let out = f.bart(dir).arg("check").args(args).output().unwrap();
        String::from_utf8(out.stdout).unwrap()
    };
    let shown = check(&f.root, &[]);
    assert!(!shown.contains("prose/messy"), "{shown}");
    assert!(shown.contains("Skipped 1 dead letter ("), "{shown}");
    let shown = check(&f.root, &["--with-dead-letters"]);
    assert!(
        shown.contains("prose/messy") && !shown.contains("Skipped"),
        "{shown}"
    );
    let out = f.bart(&f.root).args(["check", "--json"]).output().unwrap();
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["dead_letters_skipped"], 1);
    assert_eq!(v["projects"].as_array().unwrap().len(), 2);
    // In the project itself, it's checked as ever.
    assert!(check(&messy, &[]).contains("missing.adoc"));
}

#[test]
fn a_dead_letters_folder_needs_no_flag() {
    let f = Fixture::new();
    let dead = f.root.join("prose/dead-letters/the-salt-year");
    copy_dir(&f.novel(), &dead);
    f.bart(&f.root)
        .arg("status")
        .assert()
        .success()
        .stdout(predicate::str::contains("1 dead letter not shown"));
    f.bart(&dead)
        .arg("redeliver")
        .assert()
        .failure()
        .stderr(predicate::str::contains("move it out"));
    // Started in the folder itself, there's nothing to hide from.
    f.bart(dead.parent().unwrap())
        .arg("status")
        .assert()
        .success()
        .stdout(predicate::str::contains("The Salt Year"));
}

#[test]
fn a_piece_can_be_called_something_else() {
    let f = Fixture::new();
    let config = f.state.join("config.toml");
    fs::write(&config, "piece_word = \"file\"\n").unwrap();
    let run = |dir: &Path, args: &[&str]| {
        let out = f.bart(dir).args(args).output().unwrap();
        String::from_utf8_lossy(&out.stdout).into_owned() + &String::from_utf8_lossy(&out.stderr)
    };
    let shown = run(&f.novel(), &["status"]);
    assert!(shown.contains("files:   4 files (+1 excluded)"), "{shown}");
    assert!(run(&f.novel(), &["set", "nope", "-s", "done"]).contains("`nope` is not a file in"));

    // The project's own word wins, and the names of keys and commands stay.
    let path = f.novel().join("_book.toml");
    let manifest = fs::read_to_string(&path).unwrap();
    fs::write(&path, format!("piece_word = \"story\"\n{manifest}")).unwrap();
    let shown = run(&f.root, &["status"]);
    assert!(
        shown.contains("4 stories (+1 excluded)") && shown.contains("2 files"),
        "{shown}"
    );
    let v = f.json(&f.novel(), &["list"]);
    assert_eq!(v["piece_word"]["many"], "stories");
    assert_eq!(v["pieces"].as_array().unwrap().len(), 5);
    let shown = run(&f.novel(), &["config"]);
    assert!(shown.contains("story, stories"), "{shown}");

    // A new project gets the global one, so that it reads the same for everyone.
    run(&f.root, &["new", "fresh", "-y"]);
    let manifest = fs::read_to_string(f.root.join("fresh/_book.toml")).unwrap();
    assert!(manifest.contains("piece_word = \"file\""), "{manifest}");

    fs::write(&path, "piece_word = \"files\"\npieces = []\n").unwrap();
    assert!(run(&f.novel(), &["status"]).contains("must be the word for one"));
}

/// The `[front]` table of the novel, with `toc = true` in it already, with lines added.
fn front(f: &Fixture, more: &str) {
    let path = f.novel().join("_book.toml");
    let manifest = fs::read_to_string(&path).unwrap();
    assert!(manifest.contains("toc = true"));
    fs::write(&path, manifest.replace("toc = true\n", more)).unwrap();
}

#[test]
fn the_front_table_can_ask_for_a_table_of_contents() {
    let f = Fixture::new();
    let build = |args: &[&str], file: &str| {
        f.bart(&f.novel())
            .arg("build")
            .args(args)
            .assert()
            .success();
        fs::read_to_string(f.novel().join("build").join(file)).unwrap()
    };
    let has = |html: &str| html.contains("Table of Contents");
    assert!(has(&build(&[], "the-salt-year.html")));
    assert!(has(&build(
        &["-f", "htmlbook"],
        "the-salt-year.htmlbook.html"
    )));
    // It's the book's, so not for a piece on its own, nor without the title.
    assert!(!has(&build(&["02-the-house.adoc"], "02-the-house.html")));
    assert!(!has(&build(&["--no-front"], "the-salt-year.html")));

    front(&f, "toc = false\n");
    assert!(!has(&build(&[], "the-salt-year.html")));
    // The document attributes have the last word.
    let path = f.novel().join("_book.toml");
    let manifest = fs::read_to_string(&path).unwrap();
    let manifest = manifest
        .replace("toc = false\n", "toc = true\n")
        .replace("[front.attributes]\n", "[front.attributes]\ntoc = false\n");
    fs::write(&path, manifest).unwrap();
    assert!(!has(&build(&[], "the-salt-year.html")));
}

#[test]
fn a_markdown_book_has_a_table_of_contents_too() {
    let f = Fixture::new();
    let dir = f.root.join("md");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("_book.toml"),
        "format = \"markdown\"\ntype = \"novel\"\npieces = [\"a.md\", \"b.md\"]\n\
         [front]\ntitle = \"Tides\"\ntoc = true\n",
    )
    .unwrap();
    fs::write(
        dir.join("a.md"),
        "# *Ebb* & [Flow](x.html)[^1]\n\nOut.\n\n## Low\n\n### Lower\n\n> # Said\n\n[^1]: Note.\n",
    )
    .unwrap();
    fs::write(dir.join("b.md"), "---\ntitle: Silt\n---\n\nIn.\n").unwrap();
    for (format, file, heading) in [
        ("html", "tides.html", "<h2 id=\"section-1\">"),
        (
            "htmlbook",
            "tides.htmlbook.html",
            "<section data-type=\"chapter\" id=\"section-1\">",
        ),
    ] {
        f.bart(&dir)
            .args(["build", "-f", format])
            .assert()
            .success();
        let html = fs::read_to_string(dir.join("build").join(file)).unwrap();
        assert!(html.contains(heading), "{html}");
        let nav = &html[html.find("<nav ").unwrap()..html.find("</nav>").unwrap()];
        for part in [
            "<li><a href=\"#section-1\"><em>Ebb</em> &amp; Flow</a>\n<ol>",
            "<li><a href=\"#section-2\">Low</a></li>",
            "<li><a href=\"#section-3\">Silt</a></li>",
        ] {
            assert!(nav.contains(part), "{part}: {nav}");
        }
        assert!(!nav.contains("Lower") && !nav.contains("Said"), "{nav}");
        assert!(!html.contains("<!-- contents -->"), "{html}");
        assert!(html.find("Tides</h1>") < html.find("<nav "), "{html}");
    }
}

#[test]
fn attributes_are_filled_in_wherever_the_title_and_author_show() {
    let f = Fixture::new();
    let path = f.novel().join("_book.toml");
    let manifest = fs::read_to_string(&path).unwrap();
    let manifest = manifest
        .replace("title = \"The Salt Year\"", "title = \"A Year in {place}\"")
        .replace("author = \"A. Writer\"", "author = \"{pen} Writer\"")
        .replace(
            "[front.attributes]\n",
            "[front.attributes]\nplace = \"Rome\"\npen = \"B.\"\n",
        );
    fs::write(&path, manifest).unwrap();
    assert_eq!(f.json(&f.novel(), &["status"])["title"], "A Year in Rome");
    f.bart(&f.root)
        .arg("status")
        .assert()
        .success()
        .stdout(predicate::str::contains("A Year in Rome"));
    f.bart(&f.novel()).arg("build").assert().success();
    let html = fs::read_to_string(f.novel().join("build/a-year-in-rome.html")).unwrap();
    assert!(
        html.contains("<h1>A Year in Rome</h1>") && html.contains("B. Writer"),
        "{html}"
    );
    let checked = f.bart(&f.novel()).arg("check").output().unwrap();
    let checked = String::from_utf8_lossy(&checked.stdout).into_owned();
    assert!(!checked.contains("stays as written"), "{checked}");
}

/// A folder with a manifest, one piece and notes.
fn small_project(dir: &Path, manifest: &str) {
    fs::create_dir_all(dir).unwrap();
    fs::write(dir.join("_book.toml"), manifest).unwrap();
    fs::write(dir.join("a.adoc"), "= Mara's\n\nText.\n").unwrap();
    fs::write(dir.join("_notes.adoc"), "= Notes\n").unwrap();
}

#[test]
fn punctuation_and_spaces_in_attributes_come_out_as_text() {
    let f = Fixture::new();
    let dir = f.root.join("who");
    small_project(
        &dir,
        "pieces = [\"a.adoc\"]\n[front]\ntitle = \"{who}'s{sp}{what}\"\n\
         author = \"{who}{nbsp}Jr.\"\n[front.attributes]\nwho = \"Tim O'Brien\"\n\
         what = \"Wait... (C)\"\n",
    );
    let status = f.json(&dir, &["status"]);
    let title = status["title"].as_str().unwrap();
    assert!(title.starts_with("Tim O'Brien's Wait… ©"), "{title}");
    assert_eq!(f.json(&dir, &["list"])["pieces"][0]["title"], "Mara's");
    f.bart(&dir).arg("build").assert().success();
    let html = fs::read_to_string(dir.join("build/tim-o-brien-s-wait.html")).unwrap();
    let author = "<meta name=\"author\" content=\"Tim O'Brien Jr.\">";
    assert!(html.contains(author), "{html}");
    assert!(!html.contains("author2"), "{html}");
}

#[test]
fn the_table_of_contents_setting_must_be_one_line() {
    let f = Fixture::new();
    let dir = f.root.join("lines");
    small_project(
        &dir,
        "pieces = [\"a.adoc\"]\n[front]\ntitle = \"T\"\ntoc = \"left\\n\\nInjected\"\n",
    );
    f.bart(&dir)
        .arg("build")
        .assert()
        .failure()
        .stderr(predicate::str::contains("must be one line"));
}

#[test]
fn a_path_with_dots_out_of_the_dead_letters_folder_is_not_in_it() {
    let f = Fixture::new();
    let dead = f.root.join("shelf/dead-letters/old");
    small_project(&dead, "pieces = [\"a.adoc\"]\n");
    small_project(&f.root.join("shelf/alive"), "pieces = [\"a.adoc\"]\n");
    let status = |dir: &str| {
        let output = f.bart(&dead).args(["-C", dir, "status"]).output().unwrap();
        String::from_utf8(output.stdout).unwrap()
    };
    assert!(status(".").contains("dead letter"));
    let alive = status("../../alive");
    assert!(
        alive.contains("alive") && !alive.contains("dead letter"),
        "{alive}"
    );
}

#[test]
fn a_dead_letter_with_a_mistake_in_it_stays_hidden() {
    let f = Fixture::new();
    let shelf = f.root.join("shelf");
    small_project(
        &shelf.join("gone"),
        "pieces = [\"a.adoc\"]\ndead_letter = true\nformat = \"docx\"\n",
    );
    let report = f.json(&shelf, &["status"]);
    assert_eq!(report["projects"][0]["dead_letter"], true);
    assert!(report["projects"][0]["error"].is_string());
    f.bart(&shelf)
        .arg("status")
        .assert()
        .success()
        .stdout(predicate::str::contains("docx").not());
}

#[test]
fn windows_line_endings_in_a_manifest_are_kept() {
    let f = Fixture::new();
    let dir = f.root.join("windows");
    let before = "\u{feff}pieces = [\r\n  \"a.adoc\",\r\n]\r\n# Mine\r\ntype = \"novel\"\r\n";
    small_project(&dir, before);
    let read = || fs::read_to_string(dir.join("_book.toml")).unwrap();
    f.bart(&dir).arg("dead-letter").assert().success();
    assert_eq!(read(), format!("{before}dead_letter = true\r\n"));
    f.bart(&dir).arg("redeliver").assert().success();
    f.bart(&dir).args(["add", "b.adoc"]).assert().success();
    let after = read();
    assert!(after.contains("  \"b.adoc\",\r\n"), "{after:?}");
    assert_eq!(after.matches('\n').count(), after.matches("\r\n").count());
}

#[test]
fn conditionals_on_the_backend_follow_the_build_format() {
    let fx = Fixture::new();
    let dir = fx.root.join("novel");
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("_book.toml"),
        "type = \"book\"\npieces = [\"one.adoc\"]\n",
    )
    .unwrap();
    fs::write(dir.join("_notes.adoc"), "= Project notes\n").unwrap();
    fs::write(
        dir.join("one.adoc"),
        "= One\n\nifdef::backend-html5[For the web.]\n\n\
         ifdef::backend-docx[For the manuscript.]\n",
    )
    .unwrap();
    for format in ["html", "htmlbook"] {
        fx.bart(&dir)
            .args(["build", "--format", format])
            .assert()
            .success();
        let html = fs::read_to_string(dir.join("build/novel.html")).unwrap();
        assert!(html.contains("For the web."), "{format}: {html}");
        assert!(!html.contains("For the manuscript."), "{format}: {html}");
    }
}

/// A fixture whose config names an ideas folder, which isn't made yet.
fn with_ideas() -> (Fixture, PathBuf) {
    let fx = Fixture::new();
    let folder = fx.state.join("ideas");
    fs::write(fx.config(), format!("ideas = '{}'\n", folder.display())).unwrap();
    (fx, folder)
}

#[test]
fn an_idea_needs_a_folder_to_go_in() {
    let fx = Fixture::new();
    fx.bart(&fx.root)
        .args(["idea", "Tide tables"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("ideas = \"~/writing/ideas\""));
}

#[test]
fn ideas_are_kept_from_anywhere() {
    let (fx, folder) = with_ideas();
    // From inside a project and from outside one.
    fx.bart(&fx.novel())
        .args(["idea", "Tide tables", "Who printed them?"])
        .assert()
        .success();
    fx.bart(&fx.root)
        .args(["idea", "--", "list"])
        .assert()
        .success();
    fx.bart(&fx.root)
        .args(["idea", "tide tables"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("idea add tide-tables"));
    fx.bart(&fx.root)
        .args(["idea", "add", "Tide tables", "And who trusted them?"])
        .assert()
        .success();
    let text = fs::read_to_string(folder.join("tide-tables.adoc")).unwrap();
    assert!(text.starts_with("= Tide tables\n:updated: "), "{text}");
    assert!(
        text.ends_with("\n\nWho printed them?\n\nAnd who trusted them?\n"),
        "{text}"
    );

    // The most recently updated come first.
    fs::write(folder.join("old.adoc"), "= Ancient\n:updated: 2001-01-01\n").unwrap();
    let v = fx.json(&fx.root, &["idea", "list"]);
    let titles: Vec<&str> = v["ideas"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["title"].as_str().unwrap())
        .collect();
    assert_eq!(titles, ["list", "Tide tables", "Ancient"]);

    fx.bart(&fx.root)
        .args(["idea", "retire", "old"])
        .assert()
        .success();
    assert!(folder.join("dead-letters/old.adoc").is_file());
    assert_eq!(
        fx.json(&fx.root, &["idea", "list"])["ideas"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[test]
fn an_idea_becomes_a_piece_or_a_sketch() {
    let (fx, folder) = with_ideas();
    let novel = fx.novel();
    for title in ["Tide tables", "The ferryman", "Low water"] {
        fx.bart(&fx.root).args(["idea", title]).assert().success();
    }

    fx.bart(&novel)
        .args(["idea", "start", "tide-tables", "--piece"])
        .assert()
        .success();
    let piece = fs::read_to_string(novel.join("tide-tables.adoc")).unwrap();
    assert!(!piece.contains(":updated:"), "{piece}");
    assert!(piece.contains(":status:"), "{piece}");
    let manifest = fs::read_to_string(novel.join("_book.toml")).unwrap();
    assert!(manifest.contains("tide-tables.adoc"), "{manifest}");
    assert!(!folder.join("tide-tables.adoc").exists());

    fx.bart(&fx.root)
        .args(["idea", "start", "the-ferryman", "--sketch", "--into"])
        .arg(&novel)
        .assert()
        .success();
    assert!(novel.join("sketches/the-ferryman.adoc").is_file());

    fx.bart(&fx.root)
        .args([
            "idea",
            "start",
            "low-water",
            "--new",
            "low",
            "--piece",
            "-y",
        ])
        .assert()
        .success();
    let manifest = fs::read_to_string(fx.root.join("low/_book.toml")).unwrap();
    assert!(manifest.contains("title = \"Low water\""), "{manifest}");
    assert!(manifest.contains("low-water.adoc"), "{manifest}");
}

#[test]
fn an_idea_stays_put_if_it_cannot_be_started() {
    let (fx, folder) = with_ideas();
    fx.bart(&fx.root).args(["idea", "Tides"]).assert().success();
    fx.bart(&fx.root)
        .args(["idea", "start", "tides", "--piece"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("--into"));
    fx.bart(&fx.novel())
        .args(["idea", "start", "tides"])
        .assert()
        .failure()
        .stderr(predicate::str::contains("--piece or --sketch"));
    assert!(folder.join("tides.adoc").is_file());
}
