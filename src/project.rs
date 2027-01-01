//! Projects, pieces and their rollups.

use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::diff::normalize;
use crate::format::{self, Format, Issue, MetaKey};
use crate::manifest::{Manifest, Part, manifest_path};
use crate::notes::{self, Note};
use crate::status::Statuses;

/// What kind of thing went wrong with a piece. `check` reports these by kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProblemKind {
    /// The file doesn't exist.
    Missing,
    /// The file exists but can't be read.
    Unreadable,
    /// A status the project doesn't have.
    BadStatus,
    /// A target that isn't a whole number.
    BadTarget,
    /// An `include::` whose file is missing.
    Include,
    /// The parser rejected the piece.
    Parse,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub kind: ProblemKind,
    pub message: String,
    /// The included file it's in, or `None` for the piece itself.
    pub file: Option<PathBuf>,
    /// Its line in that file (from 1), when it's known.
    pub line: Option<usize>,
}

impl Problem {
    fn new(kind: ProblemKind, message: impl Into<String>) -> Problem {
        Problem {
            kind,
            message: message.into(),
            file: None,
            line: None,
        }
    }

    fn at_line(self, line: Option<usize>) -> Problem {
        Problem { line, ..self }
    }

    fn from_issue(kind: ProblemKind, issue: Issue) -> Problem {
        Problem {
            kind,
            message: issue.message,
            file: issue.file,
            line: issue.line,
        }
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// Serialized as its message, so `--json` shows plain strings.
impl Serialize for Problem {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.message)
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Piece {
    /// The manifest entry: the piece's path relative to the project root.
    pub file: String,
    #[serde(skip)]
    pub path: PathBuf,
    pub title: String,
    pub description: Option<String>,
    /// One of the project's statuses.
    pub status: String,
    /// The status as written, when it isn't one of them (it then counts as the first).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unknown_status: Option<String>,
    pub target: Option<u64>,
    /// The current "next time" note: the newest, unless it has been cleared.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_note: Option<String>,
    /// Every "next time" note, oldest first.
    #[serde(skip)]
    pub notes: Vec<Note>,
    /// `None` when the piece could not be read or parsed (see `problems`).
    pub words: Option<usize>,
    pub excluded: bool,
    /// Whether it's front matter, back matter or, like most, neither.
    pub part: Part,
    /// The files this piece pulls in that aren't listed as pieces themselves, relative to the
    /// project root, in the order they come.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub includes: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub problems: Vec<Problem>,
}

impl Piece {
    /// Whether its words count toward the project's.
    pub fn counted(&self) -> bool {
        !self.excluded && self.part == Part::Body
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Project {
    #[serde(skip)]
    pub root: PathBuf,
    pub title: String,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    /// The project's own status, one of `PROJECT_STATUSES`. The first, unless it says.
    pub status: String,
    /// The status as written, when it isn't one of them (it then counts as the first).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unknown_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub target: Option<u64>,
    /// The dated notes about the project as a whole, oldest first.
    #[serde(skip)]
    pub notes: Vec<Note>,
    /// The front matter, the pieces proper, then the back matter.
    pub pieces: Vec<Piece>,
    #[serde(skip)]
    pub manifest: Manifest,
}

/// A number for each status, in the project's order. Serialized as a map.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tally(Vec<(String, usize)>);

impl Tally {
    fn new(statuses: &Statuses) -> Tally {
        Tally(statuses.iter().map(|s| (s.to_string(), 0)).collect())
    }

    fn add(&mut self, status: &str, n: usize) {
        match self.0.iter_mut().find(|(s, _)| s == status) {
            Some((_, total)) => *total += n,
            None => self.0.push((status.to_string(), n)),
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, usize)> {
        self.0.iter().map(|(s, n)| (s.as_str(), *n))
    }
}

impl Serialize for Tally {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map(self.iter())
    }
}

/// Counts over a project's included pieces. Excluded pieces and front and back matter are never
/// counted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Rollup {
    pub pieces: usize,
    pub excluded: usize,
    /// How many files are listed as front and back matter.
    pub front: usize,
    pub back: usize,
    pub by_status: Tally,
    pub words: usize,
    /// Words by status.
    pub words_by_status: Tally,
    /// Included pieces whose count could not be computed.
    pub uncounted: usize,
}

#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    #[error(transparent)]
    Manifest(#[from] crate::manifest::ManifestError),
    #[error("{0}")]
    Format(String),
}

impl Project {
    /// Loads the project rooted at `root` (the folder holding its manifest).
    pub fn load(root: &Path) -> Result<Project, ProjectError> {
        let manifest = Manifest::load(&manifest_path(root))?;
        let fmt = format::by_name(manifest.format.as_deref()).map_err(ProjectError::Format)?;
        let pieces: Vec<Piece> = Part::ALL
            .into_iter()
            .flat_map(|part| manifest.part(part).iter().map(move |file| (part, file)))
            .map(|(part, file)| {
                let excluded = manifest.is_excluded(file);
                let piece = load_piece(
                    root,
                    file,
                    excluded,
                    fmt,
                    &manifest.statuses,
                    &manifest.attributes,
                );
                Piece { part, ..piece }
            })
            .collect();
        let title = match &manifest.title {
            Some(title) => fmt.fill_in(title, &manifest.attributes),
            None => folder_name(root),
        };
        let statuses = Statuses::of_projects();
        let written = manifest.status.as_deref();
        let status = written.and_then(|s| statuses.parse(s));
        let mut project = Project {
            status: status.unwrap_or(statuses.first()).to_string(),
            unknown_status: written.filter(|_| status.is_none()).map(str::to_string),
            description: manifest.description.clone(),
            notes: Vec::new(),
            root: root.to_path_buf(),
            title,
            kind: manifest.kind.clone(),
            target: manifest.target,
            pieces: Vec::new(),
            manifest,
        };
        let mut pieces = pieces;
        project.notes = notes::attach_next_notes(&project, &mut pieces);
        attach_includes(&project, &mut pieces);
        project.pieces = pieces;
        Ok(project)
    }

    pub fn format(&self) -> &'static dyn Format {
        format::by_name(self.manifest.format.as_deref()).expect("format checked at load")
    }

    /// Where in `pieces` those of `part` are.
    pub fn range(&self, part: Part) -> Range<usize> {
        let start = self.pieces.iter().take_while(|p| p.part < part).count();
        let len = self.pieces.iter().filter(|p| p.part == part).count();
        start..start + len
    }

    /// The place of piece `index` in its own list, from 0.
    pub fn place(&self, index: usize) -> usize {
        index - self.range(self.pieces[index].part).start
    }

    /// The number piece `index` is shown with: `3`, `f1` or `b1` in the front or back matter,
    /// and `x` for one that's excluded.
    pub fn number(&self, index: usize) -> String {
        let piece = &self.pieces[index];
        if piece.excluded {
            "x".to_string()
        } else {
            part_number(piece.part, self.place(index) + 1)
        }
    }

    pub fn rollup(&self) -> Rollup {
        let mut r = Rollup {
            by_status: Tally::new(&self.manifest.statuses),
            words_by_status: Tally::new(&self.manifest.statuses),
            ..Rollup::default()
        };
        r.front = self.range(Part::Front).len();
        r.back = self.range(Part::Back).len();
        for p in &self.pieces[self.range(Part::Body)] {
            if p.excluded {
                r.excluded += 1;
                continue;
            }
            r.pieces += 1;
            r.by_status.add(&p.status, 1);
            match p.words {
                Some(w) => {
                    r.words += w;
                    r.words_by_status.add(&p.status, w);
                }
                None => r.uncounted += 1,
            }
        }
        r
    }

    /// Finds a piece by manifest entry, by path (relative to `cwd` or absolute), or by unique
    /// file name.
    pub fn find_piece(&self, query: &str, cwd: &Path) -> Result<usize, String> {
        if let Some(i) = self.pieces.iter().position(|p| p.file == query) {
            return Ok(i);
        }
        let candidate = cwd.join(query);
        if let Ok(canon) = candidate.canonicalize()
            && let Some(i) = self
                .pieces
                .iter()
                .position(|p| p.path.canonicalize().ok().as_ref() == Some(&canon))
        {
            return Ok(i);
        }
        let by_name: Vec<usize> = self
            .pieces
            .iter()
            .enumerate()
            .filter(|(_, p)| Path::new(&p.file).file_name().and_then(|n| n.to_str()) == Some(query))
            .map(|(i, _)| i)
            .collect();
        match by_name.as_slice() {
            [i] => Ok(*i),
            [] => Err(format!(
                "`{query}` is not {} in {}",
                self.manifest.piece_word.a(),
                self.title
            )),
            _ => Err(format!(
                "`{query}` matches more than one {}; use its full path",
                self.manifest.piece_word.one
            )),
        }
    }

    /// Re-reads a single piece from disk.
    pub fn reload_piece(&mut self, index: usize) {
        let fmt = self.format();
        let old = &self.pieces[index];
        let mut piece = Piece {
            part: old.part,
            ..load_piece(
                &self.root,
                &old.file,
                old.excluded,
                fmt,
                &self.manifest.statuses,
                &self.manifest.attributes,
            )
        };
        notes::attach_next_notes(self, std::slice::from_mut(&mut piece));
        attach_includes(self, std::slice::from_mut(&mut piece));
        self.pieces[index] = piece;
    }
}

/// `3`, or `f3` and `b3` for front and back matter.
pub fn part_number(part: Part, n: usize) -> String {
    match part {
        Part::Front => format!("f{n}"),
        Part::Body => n.to_string(),
        Part::Back => format!("b{n}"),
    }
}

/// Fills in the files each piece includes.
fn attach_includes(project: &Project, pieces: &mut [Piece]) {
    let format = project.format();
    let Some(root) = normalize(&project.root) else {
        return;
    };
    let listed: HashSet<PathBuf> = project
        .manifest
        .files()
        .filter_map(|file| normalize(&root.join(file)))
        .collect();
    for piece in pieces {
        let mut found = Vec::new();
        let mut seen = listed.clone();
        // Depth first, so that a file's own includes follow it.
        let mut queue = vec![root.join(&piece.file)];
        while let Some(path) = queue.pop() {
            // Missing and unreadable files are among the piece's problems already.
            let Ok(source) = std::fs::read_to_string(&path) else {
                continue;
            };
            if let Ok(name) = path.strip_prefix(&root)
                && !listed.contains(&path)
            {
                found.push(name.to_string_lossy().into_owned());
            }
            let folder = path.parent().unwrap_or(&root);
            let targets = format.includes(&source).into_iter().rev();
            for target in targets.filter_map(|t| normalize(&folder.join(t))) {
                if seen.insert(target.clone()) {
                    queue.push(target);
                }
            }
        }
        piece.includes = found;
    }
}

fn folder_name(root: &Path) -> String {
    root.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| root.display().to_string())
}

fn file_stem(file: &str) -> String {
    Path::new(file)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| file.to_string())
}

/// Loads one piece. An excluded piece is still read for its title and count, but it is not
/// checked: whatever is wrong with its metadata or includes is not recorded.
pub fn load_piece(
    root: &Path,
    file: &str,
    excluded: bool,
    fmt: &dyn Format,
    statuses: &Statuses,
    attributes: &[(String, String)],
) -> Piece {
    let mut piece = read_piece(root, file, excluded, fmt, statuses, attributes);
    if excluded {
        piece.problems.clear();
        piece.unknown_status = None;
    }
    piece
}

/// `path` as reports show it: relative to `root`, or whole if it's outside.
pub(crate) fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

fn read_piece(
    root: &Path,
    file: &str,
    excluded: bool,
    fmt: &dyn Format,
    statuses: &Statuses,
    attributes: &[(String, String)],
) -> Piece {
    let path = root.join(file);
    let mut piece = Piece {
        file: file.to_string(),
        path: path.clone(),
        title: file_stem(file),
        description: None,
        status: statuses.first().to_string(),
        unknown_status: None,
        target: None,
        next_note: None,
        notes: vec![],
        words: None,
        excluded,
        part: Part::default(),
        includes: vec![],
        problems: vec![],
    };

    let source = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            piece
                .problems
                .push(Problem::new(ProblemKind::Missing, "file not found"));
            return piece;
        }
        Err(e) => {
            piece.problems.push(Problem::new(
                ProblemKind::Unreadable,
                format!("cannot read file: {e}"),
            ));
            return piece;
        }
    };

    piece.notes = fmt.notes(&source).into_iter().map(Note::undated).collect();
    piece.next_note = Note::current(&piece.notes).map(|n| n.text.clone());

    let meta = fmt.read_metadata(&source);
    piece.description = meta.description.filter(|d| !d.is_empty());
    if let Some(raw) = meta.status.filter(|s| !s.is_empty()) {
        match statuses.parse(&raw) {
            Some(s) => piece.status = s.to_string(),
            None => {
                let problem =
                    Problem::new(ProblemKind::BadStatus, format!("unknown status `{raw}`"));
                let line = fmt.metadata_line(&source, MetaKey::Status);
                piece.problems.push(problem.at_line(line));
                piece.unknown_status = Some(raw);
            }
        }
    }
    if let Some(raw) = meta.target.filter(|t| !t.is_empty()) {
        match raw.replace([',', '_'], "").parse::<u64>() {
            Ok(n) => piece.target = Some(n),
            Err(_) => {
                let problem = Problem::new(
                    ProblemKind::BadTarget,
                    format!("target `{raw}` is not a whole number"),
                );
                let line = fmt.metadata_line(&source, MetaKey::Target);
                piece.problems.push(problem.at_line(line));
            }
        }
    }

    match fmt.analyze(&path, &source, attributes) {
        Ok(a) => {
            if let Some(t) = a.title {
                piece.title = t;
            }
            piece.words = Some(a.words);
            piece.problems.extend(
                a.problems
                    .into_iter()
                    .map(|issue| Problem::from_issue(ProblemKind::Include, issue)),
            );
        }
        Err(e) => {
            if let Some(t) = fmt.quick_title(&source) {
                piece.title = t;
            }
            piece.problems.push(Problem::new(ProblemKind::Parse, e));
        }
    }
    piece
}
