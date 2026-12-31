//! Source formats. Every format provides the same small set of operations so the project model
//! never needs to know which one it is dealing with.

pub mod asciidoc;
pub mod markdown;

use std::path::{Path, PathBuf};

use crate::config::OutputFormat;

/// The metadata keys `bart` owns inside a piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetaKey {
    Status,
    Description,
    Target,
}

impl MetaKey {
    pub fn name(self) -> &'static str {
        match self {
            MetaKey::Status => "status",
            MetaKey::Description => "description",
            MetaKey::Target => "target",
        }
    }

    /// Every key, in the order a scaffold writes them.
    pub const ALL: [MetaKey; 3] = [MetaKey::Status, MetaKey::Description, MetaKey::Target];
}

/// Raw metadata values as written in the piece. Interpretation (status parsing, target as a
/// number) happens in the project model, so malformed values can be reported, not lost.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Metadata {
    pub status: Option<String>,
    pub description: Option<String>,
    pub target: Option<String>,
}

/// Something wrong, or probably wrong, in a piece's text.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Issue {
    pub message: String,
    /// The path of the included file it's in, or `None` for the piece itself.
    pub file: Option<PathBuf>,
    /// Its line in that file (from 1), if it has one.
    pub line: Option<usize>,
}

/// What a format learns by parsing a piece.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Analysis {
    /// Document title, or the first heading if there is no document title.
    pub title: Option<String>,
    /// Words in the rendered text: includes resolved, comments and markup left out.
    /// Titles and headings are included.
    pub words: usize,
    /// Things that went wrong without stopping the parse, such as an include whose file is
    /// missing. `words` leaves out whatever they cover.
    pub problems: Vec<Issue>,
    /// The files those missing includes point to, relative to the piece's folder.
    pub missing_includes: Vec<PathBuf>,
}

/// The front matter of a built document, from the manifest's `[front]` table.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BuildFront {
    pub title: Option<String>,
    pub author: Option<String>,
    /// Extra document attributes, as `(name, value)`. A name ending in `!` unsets it.
    pub attributes: Vec<(String, String)>,
    /// The project's folder, where an image that isn't beside its piece is looked for.
    pub root: PathBuf,
}

/// A piece in an outline: number, title, description, status and word count.
pub type OutlineRow = [String; 5];

/// A rendered output, ready to write.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rendered {
    pub bytes: Vec<u8>,
    /// Things that went wrong without stopping the build, such as a missing include.
    pub warnings: Vec<String>,
}

/// What the project notes file holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProjectNotes {
    /// The text of the Notes section, as written.
    pub notes: String,
    /// The checklist items of the To-dos section, in order.
    pub todos: Vec<Todo>,
    /// The list items of the Next time section, in order.
    pub next: Vec<NextNote>,
}

/// One "next time" entry, as written: `piece.adoc: [2026-12-27] text`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextNote {
    pub text: String,
    /// The line (from 1) holding its bullet.
    pub line: usize,
}

/// One checklist item.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Todo {
    pub done: bool,
    pub text: String,
    /// The line (from 1) holding its box.
    pub line: usize,
}

/// What follows `marker` at the start of `comment`, in any case: `todo:` counts as `TODO:`.
fn after_marker<'a>(comment: &'a str, marker: &str) -> Option<&'a str> {
    let start = comment.get(..marker.len())?;
    start
        .eq_ignore_ascii_case(marker)
        .then(|| comment[marker.len()..].trim())
}

/// A stretch of a piece between one heading or scene break and the next.
#[cfg(feature = "tui")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Section {
    /// The included file it's in, as named where it's included, or `None` for the piece.
    pub file: Option<String>,
    /// The source that comes before it, included files spliced in, which is what has to be
    /// rendered to find where it shows.
    pub before: String,
    /// Where it starts in its file (from 1): its heading, or else its first text.
    pub line: usize,
    /// Its heading, if it has one.
    pub title: Option<String>,
    /// The start of its first line of text.
    pub opening: String,
    /// Its own words, its heading's included.
    pub words: usize,
}

/// An inline TODO comment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TodoMarker {
    pub text: String,
    /// From 1.
    pub line: usize,
}

pub trait Format: Send + Sync {
    fn name(&self) -> &'static str;

    /// The format's name as people write it.
    fn label(&self) -> &'static str;

    /// The outputs this format can be built as.
    fn outputs(&self) -> &'static [OutputFormat];

    /// Whether a source file at the top of a project is something other than a piece.
    fn ignores(&self, _name: &str) -> bool {
        false
    }

    /// Things in a piece that are probably not what the writer meant.
    fn warnings(&self, _source: &str) -> Vec<Issue> {
        Vec::new()
    }

    /// The document attributes a piece sets that would carry over to the pieces built after it,
    /// as `(name, value)`. A name with a `!` unsets it. `bart`'s own keys are left out.
    fn attributes(&self, _source: &str) -> Vec<(String, String)> {
        Vec::new()
    }

    /// The references to document attributes that a build of `pieces` (each a path and its source,
    /// in order) under `front` would leave as written. Each comes with the index of the piece it's
    /// in, or `None` for one in `front`.
    fn unresolved_references(
        &self,
        _front: &BuildFront,
        _pieces: &[(&Path, &str)],
    ) -> Vec<(Option<usize>, Issue)> {
        Vec::new()
    }

    /// Returns `text` with the references to document attributes in it filled in, as plain text,
    /// where `attributes` has them. One that isn't set stays as written.
    fn fill_in(&self, text: &str, _attributes: &[(String, String)]) -> String {
        text.to_string()
    }

    /// What a project's notes file is called unless the config says otherwise.
    fn notes_file(&self) -> &'static str;

    /// The contents of a new notes file.
    fn notes_template(&self) -> &'static str;

    /// The targets of the files `source` includes, as written. A format without includes has
    /// none.
    fn includes(&self, source: &str) -> Vec<String>;

    /// Returns `source` with each include target that `replace` gives a new one for changed.
    /// Every other byte is preserved.
    fn retarget_includes(
        &self,
        source: &str,
        replace: &mut dyn FnMut(&str) -> Option<String>,
    ) -> String;

    /// File extensions (without the dot) recognized as source files.
    fn extensions(&self) -> &'static [&'static str];

    /// Reads `bart`'s keys from the metadata block.
    fn read_metadata(&self, source: &str) -> Metadata;

    /// The line (from 1) of the entry that `read_metadata` takes `key` from.
    fn metadata_line(&self, source: &str, key: MetaKey) -> Option<usize>;

    /// Returns `source` with one metadata key set. Only the metadata block changes; every other
    /// byte is preserved. Fails rather than guess at a block it can't safely change.
    fn set_metadata(&self, source: &str, key: MetaKey, value: &str) -> Result<String, String>;

    /// Returns `source` with every key in `keys` that isn't already in the metadata block added
    /// with no value. Keys already there are left as they are.
    fn scaffold_metadata(&self, source: &str, keys: &[MetaKey]) -> String;

    /// The contents of a new piece: its title and empty metadata entries.
    fn new_piece(&self, title: &str) -> String;

    /// The contents of a new idea: its title, the day it was updated, and any first words.
    fn new_idea(&self, title: &str, updated: &str, text: &str) -> String;

    /// The day an idea says it was last updated, as written.
    fn updated(&self, source: &str) -> Option<String>;

    /// Returns `source` with that day set.
    fn set_updated(&self, source: &str, day: &str) -> Result<String, String>;

    /// Returns `source` without it.
    fn remove_updated(&self, source: &str) -> String;

    /// The "next time" notes written as comments in the piece itself, oldest first. New notes go
    /// in the project notes file, so these are only ever read.
    fn notes(&self, source: &str) -> Vec<String>;

    /// Reads the project notes file.
    fn project_notes(&self, source: &str) -> ProjectNotes;

    /// Returns the notes file with `note` added at the end of its Notes section.
    fn add_project_note(&self, source: &str, note: &str) -> Result<String, String>;

    /// Returns the notes file with an open item added at the end of its To-dos section.
    fn add_todo(&self, source: &str, text: &str) -> Result<String, String>;

    /// Returns the notes file with `entry` added at the end of its Next time section.
    fn add_next_note(&self, source: &str, entry: &str) -> Result<String, String>;

    /// Returns the notes file with the item on `line` (from 1) checked off.
    fn complete_todo(&self, source: &str, line: usize) -> String;

    /// The inline TODO comments in a piece or a file it includes.
    fn todo_markers(&self, source: &str, marker: &str) -> Vec<TodoMarker>;

    /// Parses the piece for its title and word count. `path` is used to resolve includes.
    /// `attributes` are the project's, as in `BuildFront`.
    fn analyze(
        &self,
        path: &Path,
        source: &str,
        attributes: &[(String, String)],
    ) -> Result<Analysis, String>;

    /// Builds `pieces` (absolute paths, in order) under `front` into one document. With no
    /// title in `front`, the document has no header, but its attributes still apply. Each piece's
    /// headings move down one level, so its title becomes a chapter heading. `scratch` is an
    /// empty folder for working files.
    ///
    /// For a PDF, this is the HTMLBook that `volksbuch` makes it from, with the images' full
    /// paths. The same goes for `article`.
    fn build(
        &self,
        scratch: &Path,
        front: &BuildFront,
        pieces: &[&Path],
        output: OutputFormat,
    ) -> Result<Rendered, String>;

    /// Builds `piece` as a document of its own: its title, if it has one, is the document's, and
    /// its headings stay at their levels. Of `front`, the author goes under that title and the
    /// attributes apply, but the project's title is not used.
    fn article(
        &self,
        scratch: &Path,
        front: &BuildFront,
        piece: &Path,
        output: OutputFormat,
    ) -> Result<Rendered, String>;

    /// A document tabling the pieces of the project called `title`.
    fn outline(
        &self,
        scratch: &Path,
        title: &str,
        rows: &[OutlineRow],
        output: OutputFormat,
    ) -> Result<Rendered, String>;

    /// The document laid out to read in a terminal, `width` columns wide, as text with color
    /// codes. Comments are left out. `path` is used to resolve includes, and `line_numbers` puts
    /// the source line beside each line that starts one. `attributes` are the project's, as in
    /// `BuildFront`.
    #[cfg(feature = "tui")]
    fn preview(
        &self,
        path: &Path,
        source: &str,
        attributes: &[(String, String)],
        width: usize,
        line_numbers: bool,
    ) -> Result<String, String>;

    /// The piece split at its headings and scene breaks, in order. The document's title isn't
    /// part of any section, and a stretch with no words isn't one. `attributes` are as in
    /// `analyze`.
    #[cfg(feature = "tui")]
    fn sections(&self, path: &Path, source: &str, attributes: &[(String, String)]) -> Vec<Section>;

    /// A title found without a full parse, for when `analyze` fails.
    fn quick_title(&self, source: &str) -> Option<String>;
}

/// Every format there is.
pub const ALL: [&dyn Format; 2] = [&asciidoc::AsciiDoc, &markdown::Markdown];

/// Whether `name` has one of the format's extensions.
pub fn is_source(format: &dyn Format, name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|e| format.extensions().iter().any(|known| e == *known))
}

/// Looks up a format by its manifest name. `None` means the default (AsciiDoc).
pub fn by_name(name: Option<&str>) -> Result<&'static dyn Format, String> {
    match name.map(|n| n.trim().to_ascii_lowercase()).as_deref() {
        None | Some("asciidoc") | Some("adoc") => Ok(&asciidoc::AsciiDoc),
        Some("markdown") | Some("md") => Ok(&markdown::Markdown),
        Some(other) => Err(format!("unknown source format `{other}`")),
    }
}
