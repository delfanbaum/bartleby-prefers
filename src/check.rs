//! `bart check`: what is wrong with a project.
//!
//! Excluded pieces are not checked: whatever is wrong with their metadata or includes is fine.
//! The one thing noted about them is a missing file, which `resolve_missing_excluded` offers to
//! drop from the manifest.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use anyhow::Result;
use serde::Serialize;

use crate::build;
use crate::diff::normalize;
use crate::edit;
use crate::format::Issue;
use crate::manifest::manifests_in;
use crate::project::{Piece, ProblemKind, Project, relative};
use crate::status::Statuses;
use crate::volksbuch;
use crate::workspace;
use crate::write::SIDE_FILE_MARKER;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    /// Makes `bart check` exit 1.
    Error,
    /// Worth knowing, but doesn't fail the check.
    Note,
}

#[derive(Debug, Clone, Serialize)]
pub struct Finding {
    pub severity: Severity,
    /// A stable name for the kind of finding, for scripts.
    pub code: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub piece: Option<String>,
    pub message: String,
    /// The file `line` is in, relative to the project root: the piece, or one it includes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// Where in `file` it is (from 1), when that's known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<usize>,
    /// The finding was fixed during this run (a missing excluded piece, taken out of the manifest).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub removed: bool,
}

impl Finding {
    fn new(severity: Severity, code: &'static str, piece: Option<&str>, message: String) -> Self {
        Finding {
            severity,
            code,
            piece: piece.map(str::to_string),
            message,
            file: None,
            line: None,
            removed: false,
        }
    }

    /// Says where in `piece` it is, or in `file` if that's a file it includes.
    fn at(mut self, root: &Path, piece: &Piece, file: Option<&Path>, line: Option<usize>) -> Self {
        if line.is_some() {
            let path = file.unwrap_or(&piece.path);
            let whole = |path: &Path| normalize(path).unwrap_or_else(|| path.to_path_buf());
            self.file = Some(relative(&whole(root), &whole(path)));
            self.line = line;
        }
        self
    }

    fn note_in(root: &Path, piece: &Piece, code: &'static str, issue: Issue) -> Self {
        Finding::new(Severity::Note, code, Some(&piece.file), issue.message).at(
            root,
            piece,
            issue.file.as_deref(),
            issue.line,
        )
    }

    fn error(code: &'static str, piece: Option<&str>, message: impl Into<String>) -> Self {
        Finding::new(Severity::Error, code, piece, message.into())
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ProjectCheck {
    /// Path relative to where `check` was run ("." for the project itself).
    pub path: String,
    /// The project's full path, which the findings' files are relative to.
    pub root: String,
    pub findings: Vec<Finding>,
}

impl ProjectCheck {
    pub fn errors(&self) -> usize {
        self.findings
            .iter()
            .filter(|f| f.severity == Severity::Error)
            .count()
    }

    /// Notes still standing (a removed piece is no longer a note).
    pub fn notes(&self) -> usize {
        self.findings
            .iter()
            .filter(|f| f.severity == Severity::Note && !f.removed)
            .count()
    }
}

const MISSING_EXCLUDED: &str = "missing-excluded";

/// Checks the project rooted at `root`. Only reads.
pub fn check_project(root: &Path, path: String) -> ProjectCheck {
    let findings = match Project::load(root) {
        Ok(project) => findings_for(&project),
        Err(e) => vec![Finding::error("cannot-load", None, e.to_string())],
    };
    ProjectCheck {
        path,
        root: root.display().to_string(),
        findings,
    }
}

fn findings_for(project: &Project) -> Vec<Finding> {
    let mut findings = Vec::new();
    let root = &project.root;

    // Duplicate manifest entries, whether or not the piece is excluded.
    let mut seen = HashSet::new();
    let mut reported = HashSet::new();
    for file in project.manifest.files() {
        if !seen.insert(file) && reported.insert(file) {
            findings.push(Finding::error(
                "duplicate-entry",
                Some(file),
                "listed more than once in the manifest",
            ));
        }
    }

    for key in &project.manifest.unused_front {
        findings.push(Finding::new(
            Severity::Note,
            "unused-front-key",
            None,
            format!("`{key}` in [front] isn't used; document attributes go in [front.attributes]"),
        ));
    }
    if let Some(raw) = &project.unknown_status {
        findings.push(Finding::error(
            "unknown-status",
            None,
            format!(
                "the project's status, `{raw}`, is not one it can have (use {})",
                Statuses::of_projects().choices()
            ),
        ));
    }
    findings.extend(unresolved_references(project));

    // Each piece once, in manifest order.
    let mut done = HashSet::new();
    for piece in &project.pieces {
        if !done.insert(&piece.file) {
            continue;
        }
        if piece.excluded {
            if !piece.path.exists() {
                findings.push(Finding::new(
                    Severity::Note,
                    MISSING_EXCLUDED,
                    Some(&piece.file),
                    "excluded, and its file is missing".to_string(),
                ));
            }
            continue;
        }
        if let Ok(source) = std::fs::read_to_string(&piece.path) {
            for warning in project.format().warnings(&source) {
                findings.push(Finding::note_in(root, piece, "accidental-heading", warning));
            }
            for name in overridden_attributes(project, &source) {
                findings.push(Finding::new(
                    Severity::Note,
                    "overridden-attribute",
                    Some(&piece.file),
                    format!(
                        "changes `{name}`, which the manifest sets; in a build, the pieces after \
                         it get the change too"
                    ),
                ));
            }
        }
        for problem in &piece.problems {
            let code = match problem.kind {
                ProblemKind::Missing => "missing-file",
                ProblemKind::Unreadable => "unreadable-file",
                ProblemKind::BadStatus => "unknown-status",
                ProblemKind::BadTarget => "bad-target",
                ProblemKind::Include => "broken-include",
                ProblemKind::Parse => "parse-error",
            };
            let finding = Finding::error(code, Some(&piece.file), problem.message.clone());
            findings.push(finding.at(root, piece, problem.file.as_deref(), problem.line));
        }
    }

    for name in unlisted_files(project) {
        findings.push(Finding::error(
            "unlisted-file",
            Some(&name),
            "in the project folder but not listed in the manifest",
        ));
    }

    let manifests = manifests_in(root);
    if let [used, extra @ ..] = manifests.as_slice() {
        for other in extra {
            findings.push(Finding::new(
                Severity::Note,
                "extra-manifest",
                None,
                format!(
                    "{} is ignored, since {} is there too",
                    relative(root, other),
                    relative(root, used)
                ),
            ));
        }
    }

    if let Some(style) = &project.manifest.volksbuch {
        for file in style.files().filter(|f| !root.join(f).is_file()) {
            findings.push(Finding::error(
                "missing-file",
                Some(file),
                "named in [volksbuch], but there's no such file",
            ));
        }
        // Someone who only writes doesn't need it.
        if !volksbuch::is_installed(volksbuch::command()) {
            findings.push(Finding::new(
                Severity::Note,
                "no-volksbuch",
                None,
                volksbuch::not_installed(volksbuch::command()),
            ));
        }
    }

    let notes = project.manifest.notes_file();
    if !root.join(notes).is_file() {
        findings.push(Finding::error(
            "missing-notes",
            None,
            format!("no notes file ({notes})"),
        ));
    }

    for nested in workspace::nested_projects(root) {
        findings.push(Finding::error(
            "nested-project",
            None,
            format!("{} is a project inside this one", relative(root, &nested)),
        ));
    }

    let mut swaps = Vec::new();
    find_swap_files(root, &mut swaps);
    for swap in swaps {
        let name = relative(root, &swap);
        findings.push(Finding::error(
            "swap-file",
            Some(&name),
            format!(
                "left over from a change made while the {} was open; reconcile it by hand",
                project.manifest.piece_word.one
            ),
        ));
    }
    findings
}

/// Attribute references that a build of the whole project would leave as written.
fn unresolved_references(project: &Project) -> Vec<Finding> {
    let Ok(front) = build::front(project, false, true) else {
        return Vec::new();
    };
    let built = project.pieces.iter().filter(|p| !p.excluded);
    let read: Vec<_> = built
        .filter_map(|p| Some((p, std::fs::read_to_string(&p.path).ok()?)))
        .collect();
    let sources: Vec<_> = read
        .iter()
        .map(|(p, source)| (p.path.as_path(), source.as_str()))
        .collect();
    let found = project.format().unresolved_references(&front, &sources);
    found
        .into_iter()
        .map(|(index, issue)| {
            let code = "unresolved-attribute";
            match index {
                Some(i) => Finding::note_in(&project.root, read[i].0, code, issue),
                None => Finding::new(Severity::Note, code, None, issue.message),
            }
        })
        .collect()
}

/// The manifest's document attributes that a piece gives another value or unsets, by name.
fn overridden_attributes<'a>(project: &'a Project, source: &str) -> Vec<&'a str> {
    let own = project.format().attributes(source);
    let bare = |name: &'a str| name.trim_matches('!');
    let globals = project.manifest.attributes.iter();
    globals
        .filter(|(name, value)| {
            own.iter().any(|(n, v)| {
                n.trim_matches('!').eq_ignore_ascii_case(bare(name))
                    && (n.contains('!') != name.contains('!') || v != value)
            })
        })
        .map(|(name, _)| bare(name))
        .collect()
}

fn is_side_file(name: &str) -> bool {
    name.contains(&format!(".{SIDE_FILE_MARKER}."))
}

/// Source files directly in the project folder that the manifest doesn't list. Names starting
/// with `_` or `.` (the notes file included) and `bart`'s side files don't count.
fn unlisted_files(project: &Project) -> Vec<String> {
    let extensions = project.format().extensions();
    let Ok(entries) = std::fs::read_dir(&project.root) else {
        return Vec::new();
    };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_file() && e.file_name() != project.manifest.notes_file())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| !name.starts_with(['_', '.']) && !is_side_file(name))
        .filter(|name| {
            Path::new(name)
                .extension()
                .is_some_and(|ext| extensions.iter().any(|x| ext == *x))
        })
        .filter(|name| !project.manifest.lists(name) && !project.format().ignores(name))
        .collect();
    names.sort();
    names
}

/// Side files anywhere in the project, skipping hidden folders, `build/` and nested projects.
fn find_swap_files(dir: &Path, found: &mut Vec<PathBuf>) {
    if let Ok(entries) = std::fs::read_dir(dir) {
        let mut files: Vec<PathBuf> = entries
            .filter_map(|e| e.ok())
            .filter(|e| e.path().is_file())
            .filter(|e| is_side_file(&e.file_name().to_string_lossy()))
            .map(|e| e.path())
            .collect();
        files.sort();
        found.extend(files);
    }
    for sub in workspace::subfolders(dir) {
        if !workspace::is_project(&sub) {
            find_swap_files(&sub, found);
        }
    }
}

/// Offers to take each missing excluded piece out of the manifest. `ask` gets the finding and
/// says yes or no. This is the only thing `check` ever writes, and only on a yes.
pub fn resolve_missing_excluded(
    root: &Path,
    check: &mut ProjectCheck,
    mut ask: impl FnMut(&Finding) -> bool,
) -> Result<()> {
    if !check.findings.iter().any(|f| f.code == MISSING_EXCLUDED) {
        return Ok(());
    }
    let mut project = Project::load(root)?;
    for finding in check
        .findings
        .iter_mut()
        .filter(|f| f.code == MISSING_EXCLUDED)
    {
        let Some(file) = finding.piece.clone() else {
            continue;
        };
        if !ask(finding) {
            continue;
        }
        if let Some(index) = project.pieces.iter().position(|p| p.file == file) {
            edit::remove_piece(&mut project, index)?;
            finding.removed = true;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn project(files: &[(&str, &str)], manifest: &str) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        fs::write(dir.path().join("_book.toml"), manifest).unwrap();
        dir
    }

    fn codes(dir: &Path) -> Vec<(&'static str, Option<String>)> {
        check_project(dir, ".".into())
            .findings
            .into_iter()
            .map(|f| (f.code, f.piece))
            .collect()
    }

    #[test]
    fn a_clean_project_has_no_findings() {
        let dir = project(
            &[
                ("a.adoc", "= A\n:status:\n:target:\n\nWords.\n"),
                ("_notes.adoc", "= Notes\n"),
            ],
            "pieces = [\"a.adoc\"]\n",
        );
        assert_eq!(codes(dir.path()), []);
    }

    #[test]
    fn a_piece_that_changes_a_project_attribute_is_noted() {
        let dir = project(
            &[
                (
                    "header.adoc",
                    "= A\n:status: done\n:place: Oslo\n\nWords.\n",
                ),
                ("body.adoc", "= B\n\nWords.\n\n:place: Oslo\n\nWords.\n"),
                ("unset.adoc", "= C\n:place!:\n\nWords.\n"),
                // The same value, one of its own, one only the whole document can set, and one
                // in a listing.
                (
                    "fine.adoc",
                    "= D\n:place: Rome\n:other: x\n:doctype: article\n\n----\n:place: Oslo\n----\n",
                ),
                ("_notes.adoc", ""),
            ],
            "pieces = [\"header.adoc\", \"body.adoc\", \"unset.adoc\", \"fine.adoc\"]\n\
             [front.attributes]\nplace = \"Rome\"\ndoctype = \"book\"\nstatus = \"x\"\n",
        );
        let noted = |file: &str| ("overridden-attribute", Some(file.to_string()));
        assert_eq!(
            codes(dir.path()),
            [
                noted("header.adoc"),
                noted("body.adoc"),
                noted("unset.adoc")
            ]
        );
        assert_eq!(check_project(dir.path(), ".".into()).errors(), 0);
    }

    #[test]
    fn an_attribute_in_the_wrong_table_is_noted() {
        let files = [
            ("a.adoc", "= A\n\nSee {the-foo}.\n"),
            ("cut.adoc", "{gone}\n"),
            ("_notes.adoc", ""),
        ];
        let manifest = |table: &str| {
            format!(
                "pieces = [\"a.adoc\", \"cut.adoc\"]\nexclude = [\"cut.adoc\"]\n\
                 [front]\ntitle = \"T\"\ntoc = true\n{table}the-foo = \"bar\"\n"
            )
        };
        let wrong = project(&files, &manifest(""));
        assert_eq!(
            codes(wrong.path()),
            [
                ("unused-front-key", None),
                ("unresolved-attribute", Some("a.adoc".to_string())),
            ]
        );
        assert_eq!(check_project(wrong.path(), ".".into()).errors(), 0);
        let right = project(&files, &manifest("[front.attributes]\n"));
        assert_eq!(codes(right.path()), []);
    }

    #[test]
    fn counted_pieces_are_checked() {
        let dir = project(
            &[
                (
                    "a.adoc",
                    "= A\n:status: idea\n:target: lots\n\ninclude::nope.adoc[]\n",
                ),
                ("_notes.adoc", ""),
            ],
            "pieces = [\"a.adoc\", \"gone.adoc\"]\n",
        );
        let found = codes(dir.path());
        for expected in [
            ("unknown-status", Some("a.adoc".to_string())),
            ("bad-target", Some("a.adoc".to_string())),
            ("broken-include", Some("a.adoc".to_string())),
            ("missing-file", Some("gone.adoc".to_string())),
        ] {
            assert!(found.contains(&expected), "{expected:?} in {found:?}");
        }
    }

    #[test]
    fn excluded_pieces_are_not_checked() {
        let dir = project(
            &[
                (
                    "a.adoc",
                    "= A\n:status: idea\n:target: lots\n\ninclude::nope.adoc[]\n",
                ),
                ("_notes.adoc", ""),
            ],
            "pieces = [\"a.adoc\"]\nexclude = [\"a.adoc\"]\n",
        );
        assert_eq!(codes(dir.path()), []);
    }

    #[test]
    fn a_missing_excluded_piece_is_a_note() {
        let dir = project(
            &[("_notes.adoc", "")],
            "pieces = [\"gone.adoc\"]\nexclude = [\"gone.adoc\"]\n",
        );
        let c = check_project(dir.path(), ".".into());
        assert_eq!((c.errors(), c.notes()), (0, 1));
        assert_eq!(c.findings[0].code, "missing-excluded");
    }

    #[test]
    fn resolving_removes_only_what_is_confirmed() {
        let dir = project(
            &[("_notes.adoc", ""), ("a.adoc", "Words.\n")],
            "# keep me\npieces = [\"a.adoc\", \"gone.adoc\", \"gone2.adoc\"]\nexclude = [\"gone.adoc\", \"gone2.adoc\"]\n",
        );
        let mut c = check_project(dir.path(), ".".into());
        resolve_missing_excluded(dir.path(), &mut c, |f| {
            f.piece.as_deref() == Some("gone.adoc")
        })
        .unwrap();
        assert_eq!((c.errors(), c.notes()), (0, 1));
        let text = fs::read_to_string(dir.path().join("_book.toml")).unwrap();
        assert!(text.contains("# keep me"));
        assert!(!text.contains("\"gone.adoc\""));
        assert!(text.contains("gone2.adoc"));
        assert_eq!(
            fs::read_to_string(dir.path().join("a.adoc")).unwrap(),
            "Words.\n"
        );
        // Declining everything writes nothing.
        let before = text;
        let mut again = check_project(dir.path(), ".".into());
        resolve_missing_excluded(dir.path(), &mut again, |_| false).unwrap();
        assert_eq!(
            fs::read_to_string(dir.path().join("_book.toml")).unwrap(),
            before
        );
    }

    #[test]
    fn manifest_and_folder_problems() {
        let dir = project(
            &[
                ("a.adoc", "Words.\n"),
                ("stray.adoc", "Words.\n"),
                ("_scratch.adoc", "Words.\n"),
                ("scenes/inner.adoc", "Words.\n"),
                ("a.bart.swap.adoc", "Words.\n"),
                ("sub/a.bart.swap.adoc", "Words.\n"),
                ("sub/deeper/_book.toml", ""),
                ("sub/deeper/b.bart.swap.adoc", "Words.\n"),
                (".hidden/x.bart.swap.adoc", "Words.\n"),
            ],
            "pieces = [\"a.adoc\", \"a.adoc\"]\n",
        );
        let found = codes(dir.path());
        assert_eq!(
            found,
            [
                ("duplicate-entry", Some("a.adoc".to_string())),
                ("unlisted-file", Some("stray.adoc".to_string())),
                ("missing-notes", None),
                ("nested-project", None),
                ("swap-file", Some("a.bart.swap.adoc".to_string())),
                ("swap-file", Some("sub/a.bart.swap.adoc".to_string())),
            ]
        );
    }

    #[test]
    fn a_broken_manifest_is_one_error() {
        let dir = project(&[], "pieces = 3\n");
        let c = check_project(dir.path(), ".".into());
        assert_eq!(c.findings.len(), 1);
        assert_eq!(c.findings[0].code, "cannot-load");
    }
}
