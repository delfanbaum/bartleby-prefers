//! Reports shared by the CLI and the TUI: what's in a workspace and a project.
//!
//! These structs are also the `--json` output.

use std::path::{Path, PathBuf};

use serde::{Serialize, Serializer};

use crate::history::{self, History};
use crate::notes::Note;
use crate::progress;
use crate::project::{Project, Rollup};
use crate::status::PROJECT_STATUSES;
use crate::workspace;

#[derive(Debug, Clone, Serialize)]
pub struct ProjectSummary {
    /// Path relative to the workspace root ("." for a project report).
    pub path: String,
    pub title: String,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    /// The project's own status. `None` when the project could not be loaded.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    /// The status as written, when it isn't one a project can have.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unknown_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The newest note about the project as a whole.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<Note>,
    pub target: Option<u64>,
    /// The project's statuses, in order. JSON readers needn't keep the order of the maps' keys.
    /// Empty when the project could not be loaded.
    pub statuses: Vec<String>,
    /// The statuses a project itself can have, in order.
    pub project_statuses: [&'static str; 4],
    #[serde(flatten)]
    pub rollup: Rollup,
    /// Net words written since Monday, for a project with a progress log.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub words_this_week: Option<i64>,
    /// Set when the project could not be loaded at all (e.g. a broken manifest).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// The project's full path.
    #[serde(serialize_with = "as_shown")]
    pub root: PathBuf,
}

/// Unlike a `PathBuf`'s own way, doesn't fail on one that isn't UTF-8.
fn as_shown<S: Serializer>(path: &Path, serializer: S) -> Result<S::Ok, S::Error> {
    serializer.collect_str(&path.display())
}

impl ProjectSummary {
    pub fn of(project: &Project, path: String) -> Self {
        ProjectSummary {
            path,
            title: project.title.clone(),
            kind: project.kind.clone(),
            status: Some(project.status.clone()),
            unknown_status: project.unknown_status.clone(),
            description: project.description.clone(),
            note: project.notes.last().cloned(),
            target: project.target,
            statuses: project.manifest.statuses.iter().map(String::from).collect(),
            project_statuses: PROJECT_STATUSES,
            rollup: project.rollup(),
            words_this_week: words_this_week(project),
            error: None,
            root: project.root.clone(),
        }
    }
}

impl ProjectSummary {
    /// The project's status as it's shown, with a `?` if it isn't one it can have.
    pub fn shown_status(&self) -> String {
        match &self.unknown_status {
            Some(raw) => format!("{raw}?"),
            None => self.status.clone().unwrap_or_default(),
        }
    }
}

/// Read from the log without adding to it.
fn words_this_week(project: &Project) -> Option<i64> {
    let history = History::load(&project.root);
    let start = progress::week_start(history::today());
    (!history.is_empty()).then(|| progress::change_since(project, &history, start))
}

#[derive(Debug, Clone, Serialize)]
pub struct WorkspaceReport {
    pub root: String,
    pub projects: Vec<ProjectSummary>,
    pub words: usize,
}

pub fn workspace_report(root: &Path) -> WorkspaceReport {
    let projects: Vec<ProjectSummary> = workspace::discover(root)
        .into_iter()
        .map(|dir| {
            let rel = dir
                .strip_prefix(root)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|_| dir.display().to_string());
            match Project::load(&dir) {
                Ok(p) => ProjectSummary::of(&p, rel),
                Err(e) => ProjectSummary {
                    title: dir
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    path: rel,
                    kind: None,
                    status: None,
                    unknown_status: None,
                    description: None,
                    note: None,
                    target: None,
                    statuses: vec![],
                    project_statuses: PROJECT_STATUSES,
                    rollup: Rollup::default(),
                    words_this_week: None,
                    error: Some(e.to_string()),
                    root: dir,
                },
            }
        })
        .collect();
    let words = projects.iter().map(|p| p.rollup.words).sum();
    WorkspaceReport {
        root: root.display().to_string(),
        projects,
        words,
    }
}

/// One row of the workspace tree: a grouping folder or a project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TreeRow {
    Folder {
        name: String,
        depth: usize,
    },
    Project {
        index: usize,
        name: String,
        depth: usize,
    },
}

/// Lays projects out as a tree following their folders.
pub fn tree_rows(projects: &[ProjectSummary]) -> Vec<TreeRow> {
    let mut rows = Vec::new();
    let mut open: Vec<String> = Vec::new();
    for (index, p) in projects.iter().enumerate() {
        let parts: Vec<&str> = p
            .path
            .split(['/', '\\'])
            .filter(|s| !s.is_empty())
            .collect();
        let (folders, name) = match parts.split_last() {
            Some((last, rest)) => (rest, last.to_string()),
            None => (&[][..], p.path.clone()),
        };
        let common = open
            .iter()
            .zip(folders.iter())
            .take_while(|(a, b)| a.as_str() == **b)
            .count();
        open.truncate(common);
        for (depth, f) in folders.iter().enumerate().skip(common) {
            rows.push(TreeRow::Folder {
                name: f.to_string(),
                depth,
            });
            open.push(f.to_string());
        }
        rows.push(TreeRow::Project {
            index,
            name,
            depth: folders.len(),
        });
    }
    rows
}

/// `52310` → `52,310`
pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// `+1,200`, `-30` or `0`.
pub fn signed(n: i64) -> String {
    let size = thousands(n.unsigned_abs() as usize);
    match n {
        0 => size,
        n if n > 0 => format!("+{size}"),
        _ => format!("-{size}"),
    }
}

/// `52,310 / 90,000 (58%)`, or just the count with no target.
pub fn count_against(words: usize, target: Option<u64>) -> String {
    match target {
        Some(t) if t > 0 => {
            let pct = (words as f64 / t as f64 * 100.0).round() as u64;
            format!("{} / {} ({pct}%)", thousands(words), thousands(t as usize))
        }
        _ => thousands(words),
    }
}

/// `drafting 2 · revision 1 · done 1`
pub fn status_breakdown(r: &Rollup) -> String {
    r.by_status
        .iter()
        .map(|(s, n)| format!("{s} {n}"))
        .collect::<Vec<_>>()
        .join(" · ")
}

pub fn piece_count(r: &Rollup) -> String {
    let base = format!("{} piece{}", r.pieces, if r.pieces == 1 { "" } else { "s" });
    let others = [
        (r.excluded, "excluded"),
        (r.front, "front"),
        (r.back, "back"),
    ];
    let others: Vec<String> = others
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, what)| format!("+{n} {what}"))
        .collect();
    if others.is_empty() {
        base
    } else {
        format!("{base} ({})", others.join(", "))
    }
}

/// Text safe to print: nothing in it can drive the terminal. Titles, notes and file names come
/// from files that someone else may have written.
pub fn clean(text: &str) -> String {
    let allowed = |c: &char| !c.is_control() || matches!(c, '\n' | '\t');
    text.chars().filter(allowed).collect()
}

/// Passes on what's written to it, cleaned. Each write has to be whole UTF-8, as formatted
/// output is.
pub struct Cleaned<W>(pub W);

impl<W: std::io::Write> std::io::Write for Cleaned<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        let text = String::from_utf8_lossy(buf);
        self.0.write_all(clean(&text).as_bytes())?;
        Ok(buf.len())
    }

    fn write_all(&mut self, buf: &[u8]) -> std::io::Result<()> {
        self.write(buf).map(drop)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.0.flush()
    }
}

/// `eprintln!`, cleaned.
#[macro_export]
macro_rules! warn_line {
    ($($arg:tt)*) => {
        eprintln!("{}", $crate::report::clean(&format!($($arg)*)))
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(path: &str) -> ProjectSummary {
        ProjectSummary {
            path: path.into(),
            title: path.into(),
            kind: None,
            status: None,
            unknown_status: None,
            description: None,
            note: None,
            target: None,
            statuses: vec![],
            project_statuses: PROJECT_STATUSES,
            rollup: Rollup::default(),
            words_this_week: None,
            error: None,
            root: PathBuf::new(),
        }
    }

    #[test]
    fn formats_numbers() {
        assert_eq!(thousands(0), "0");
        assert_eq!(thousands(999), "999");
        assert_eq!(thousands(1000), "1,000");
        assert_eq!(thousands(1234567), "1,234,567");
        assert_eq!(count_against(45000, Some(90000)), "45,000 / 90,000 (50%)");
        assert_eq!(count_against(10, None), "10");
    }

    #[test]
    fn builds_tree() {
        let ps = vec![
            summary("loose"),
            summary("poetry/small-hours"),
            summary("prose/a"),
            summary("prose/b"),
            summary("prose/x/c"),
        ];
        let rows = tree_rows(&ps);
        let f = |n: &str, d| TreeRow::Folder {
            name: n.into(),
            depth: d,
        };
        let p = |i, n: &str, d| TreeRow::Project {
            index: i,
            name: n.into(),
            depth: d,
        };
        assert_eq!(
            rows,
            vec![
                p(0, "loose", 0),
                f("poetry", 0),
                p(1, "small-hours", 1),
                f("prose", 0),
                p(2, "a", 1),
                p(3, "b", 1),
                f("x", 1),
                p(4, "c", 2),
            ]
        );
    }
}
