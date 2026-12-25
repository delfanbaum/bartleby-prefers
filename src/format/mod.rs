//! Source formats. Every format provides the same small set of operations so the project model
//! never needs to know which one it is dealing with.

pub mod asciidoc;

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
    pub problems: Vec<String>,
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
}

/// A rendered output, ready to write.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rendered {
    pub bytes: Vec<u8>,
    /// Things that went wrong without stopping the build, such as a missing include.
    pub warnings: Vec<String>,
}

pub trait Format: Send + Sync {
    fn name(&self) -> &'static str;

    /// File extensions (without the dot) recognized as source files.
    fn extensions(&self) -> &'static [&'static str];

    /// Reads `bart`'s keys from the metadata block.
    fn read_metadata(&self, source: &str) -> Metadata;

    /// Returns `source` with one metadata key set. Only the metadata block changes; every other
    /// byte is preserved.
    fn set_metadata(&self, source: &str, key: MetaKey, value: &str) -> String;

    /// Returns `source` with every key in `keys` that isn't already in the metadata block added
    /// with no value. Keys already there are left as they are.
    fn scaffold_metadata(&self, source: &str, keys: &[MetaKey]) -> String;

    /// The contents of a new piece: its title and empty metadata entries.
    fn new_piece(&self, title: &str) -> String;

    /// The piece's "next time" notes, oldest first.
    fn notes(&self, source: &str) -> Vec<String>;

    /// Returns `source` with a "next time" note added at the end. Every byte already there is
    /// preserved, and so is whether the file ends with a newline. `note` is a single line.
    fn append_note(&self, source: &str, note: &str) -> Result<String, String>;

    /// Parses the piece for its title and word count. `path` is used to resolve includes.
    fn analyze(&self, path: &Path, source: &str) -> Result<Analysis, String>;

    /// The text of a throwaway document that combines `pieces` (absolute paths, in order) under
    /// `front`. Each piece's headings move down one level, so its title becomes a chapter
    /// heading. With no `front`, the document has no header.
    fn assemble(&self, front: Option<&BuildFront>, pieces: &[&Path]) -> String;

    /// Renders the combined document `text` as `output`. `origin` is where the document would
    /// live, so relative includes resolve from there.
    fn render(
        &self,
        origin: &Path,
        text: &str,
        output: OutputFormat,
        title_page: bool,
    ) -> Result<Rendered, String>;

    /// A title found without a full parse, for when `analyze` fails.
    fn quick_title(&self, source: &str) -> Option<String>;
}

/// Looks up a format by its manifest name. `None` means the default (AsciiDoc).
pub fn by_name(name: Option<&str>) -> Result<&'static dyn Format, String> {
    match name.map(|n| n.trim().to_ascii_lowercase()).as_deref() {
        None | Some("asciidoc") | Some("adoc") => Ok(&asciidoc::AsciiDoc),
        Some("markdown") | Some("md") => Err("Markdown is not supported yet".to_string()),
        Some(other) => Err(format!("unknown source format `{other}`")),
    }
}
