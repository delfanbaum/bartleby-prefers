//! The project manifest, `_book.toml` or another of the configured names.
//!
//! The manifest is parsed with `toml_edit`, so writes (so far only `exclude`) keep comments and
//! layout.

use std::path::{Path, PathBuf};

use jiff::civil::Date;
use serde::Serialize;
use toml_edit::{Array, DocumentMut, Item, Value, value};

use crate::config::{BuildConfig, OutputFormat};
use crate::format;
use crate::settings::{self, Names};
use crate::status::Statuses;
use crate::volksbuch::Volksbuch;
use crate::word::Word;

/// The names a manifest can have unless the global config says otherwise. `init` creates the
/// first.
pub const DEFAULT_MANIFESTS: [&str; 2] = ["_book.toml", "_project.toml"];

/// The names a manifest can have, the preferred one first.
pub fn manifest_names() -> Vec<String> {
    match &settings::get().manifests {
        Some(names) => names.clone(),
        None => DEFAULT_MANIFESTS.map(String::from).to_vec(),
    }
}

/// The manifests in `dir`, the preferred one first.
pub fn manifests_in(dir: &Path) -> Vec<PathBuf> {
    manifest_names()
        .iter()
        .map(|name| dir.join(name))
        .filter(|path| path.is_file())
        .collect()
}

/// The manifest of the project in `dir`: the one there, or where a new one would go.
pub fn manifest_path(dir: &Path) -> PathBuf {
    manifests_in(dir)
        .into_iter()
        .next()
        .unwrap_or_else(|| dir.join(&manifest_names()[0]))
}

/// The project types that are built as books. A chapbook is too short to be one.
const BOOK_TYPES: [&str; 3] = ["novel", "story collection", "essay collection"];

/// Which of the manifest's lists a piece is in.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Part {
    /// Before the first chapter: a dedication, an epigraph.
    Front,
    #[default]
    Body,
    /// After the last: acknowledgements, notes.
    Back,
}

impl Part {
    /// In the order they're built.
    pub const ALL: [Part; 3] = [Part::Front, Part::Body, Part::Back];

    /// The list's key in the manifest.
    pub fn key(self) -> &'static str {
        match self {
            Part::Front => "front_matter",
            Part::Body => "pieces",
            Part::Back => "back_matter",
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Manifest {
    /// Project type (`type = "novel"`).
    pub kind: Option<String>,
    /// The project's own status (`status = "hold"`), as written.
    pub status: Option<String>,
    /// Whether the project is out of sight in its workspace (`dead_letter`).
    pub dead_letter: bool,
    /// What the project is, in a line or so (`description`).
    pub description: Option<String>,
    /// Source format (`format = "asciidoc"`). Defaults to AsciiDoc.
    pub format: Option<String>,
    /// The statuses a piece can have (`statuses`), or the default three.
    pub statuses: Statuses,
    /// What the project calls its pieces (`piece_word`).
    pub piece_word: Word,
    /// Whether that is the project's own, not the global or default one.
    pub own_piece_word: bool,
    /// Whether the statuses are the project's own, not the global or default ones.
    pub own_statuses: bool,
    /// The project's own names for things, over the global ones.
    pub names: Names,
    /// The day the target is due (`deadline = 2027-06-01`).
    pub deadline: Option<Date>,
    /// Project word target.
    pub target: Option<u64>,
    /// Piece filenames, in order, relative to the project root.
    pub pieces: Vec<String>,
    /// Built before the pieces, and neither counted nor shown with them unless asked for.
    pub front_matter: Vec<String>,
    /// The same, built after them.
    pub back_matter: Vec<String>,
    /// Listed files that default builds skip.
    pub exclude: Vec<String>,
    pub title: Option<String>,
    pub author: Option<String>,
    /// Extra document attributes for builds (`[front.attributes]`), in file order. A name
    /// ending in `!` unsets it.
    pub attributes: Vec<(String, String)>,
    /// The `toc` attribute that `[front]` asks for, for a build of the whole project.
    pub toc: Option<(String, String)>,
    /// Keys in `[front]` that nothing reads.
    pub unused_front: Vec<String>,
    /// Build defaults (`[build]`).
    pub build: BuildConfig,
    /// How a PDF looks (`[volksbuch]`), if the project says.
    pub volksbuch: Option<Volksbuch>,
}

#[derive(Debug, thiserror::Error)]
pub enum ManifestError {
    #[error("cannot read {path}: {source}")]
    Io {
        path: String,
        source: std::io::Error,
    },
    #[error("{path} is not valid TOML: {message}")]
    Toml { path: String, message: String },
    #[error("{path}: {message}")]
    Invalid { path: String, message: String },
    #[error("{path}: `{key}` {message}")]
    Field {
        path: String,
        key: String,
        message: String,
    },
}

pub const DEFAULT_SKETCHES: &str = "sketches";
pub const DEFAULT_REFERENCE: &str = "reference";
pub const DEFAULT_TODO_MARKER: &str = "TODO:";

/// Whether a path written in a manifest stays inside its project.
pub(crate) fn is_inside(path: &str) -> bool {
    use std::path::Component;
    !path.contains(char::is_control)
        && Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

/// The name of the notes file of the project in `dir`, if it is one.
pub fn notes_file_in(dir: &Path) -> String {
    match Manifest::load(&manifest_path(dir)) {
        Ok(manifest) => manifest.notes_file().to_string(),
        Err(_) => Manifest::default().notes_file().to_string(),
    }
}

impl Manifest {
    pub fn notes_file(&self) -> &str {
        // An unknown format is reported when the project loads.
        let format = format::by_name(self.format.as_deref()).unwrap_or(format::ALL[0]);
        let own = self.names.notes_file.as_deref();
        // Your own name for it applies to projects in the format it's written in.
        own.or(settings::get()
            .notes_file
            .as_deref()
            .filter(|name| format::is_source(format, name)))
            .unwrap_or_else(|| format.notes_file())
    }

    pub fn sketches_dir(&self) -> &str {
        let own = self.names.sketches_dir.as_deref();
        let dir = own
            .or(settings::get().sketches_dir.as_deref())
            .unwrap_or(DEFAULT_SKETCHES);
        dir.trim_end_matches('/')
    }

    pub fn reference_dir(&self) -> &str {
        let own = self.names.reference_dir.as_deref();
        let dir = own
            .or(settings::get().reference_dir.as_deref())
            .unwrap_or(DEFAULT_REFERENCE);
        dir.trim_end_matches('/')
    }

    pub fn todo_marker(&self) -> &str {
        let own = self.names.todo_marker.as_deref();
        own.or(settings::get().todo_marker.as_deref())
            .unwrap_or(DEFAULT_TODO_MARKER)
    }

    pub fn load(path: &Path) -> Result<Manifest, ManifestError> {
        let text = std::fs::read_to_string(path).map_err(|source| ManifestError::Io {
            path: path.display().to_string(),
            source,
        })?;
        Manifest::parse(&text, &path.display().to_string())
    }

    pub fn parse(text: &str, path: &str) -> Result<Manifest, ManifestError> {
        let doc: DocumentMut =
            text.parse()
                .map_err(|e: toml_edit::TomlError| ManifestError::Toml {
                    path: path.to_string(),
                    message: e.message().to_string(),
                })?;
        let field_err = |key: &str, message: &str| ManifestError::Field {
            path: path.to_string(),
            key: key.to_string(),
            message: message.to_string(),
        };

        let get_str = |item: Option<&Item>, key: &str| -> Result<Option<String>, ManifestError> {
            match item {
                None => Ok(None),
                Some(i) => i
                    .as_str()
                    .map(|s| Some(s.to_string()))
                    .ok_or_else(|| field_err(key, "must be a string")),
            }
        };
        let get_list = |key: &str| -> Result<Vec<String>, ManifestError> {
            match doc.get(key) {
                None => Ok(vec![]),
                Some(item) => {
                    let arr = item
                        .as_array()
                        .ok_or_else(|| field_err(key, "must be a list of filenames"))?;
                    arr.iter()
                        .map(|v| match v {
                            Value::String(s) => Ok(s.value().to_string()),
                            _ => Err(field_err(key, "must contain only strings")),
                        })
                        .collect()
                }
            }
        };

        let statuses = match doc.get("statuses") {
            None => settings::get().statuses.clone().unwrap_or_default(),
            Some(item) => {
                let not_names = || field_err("statuses", "must be a list of names");
                let names = item
                    .as_array()
                    .ok_or_else(not_names)?
                    .iter()
                    .map(|v| v.as_str().map(str::to_string).ok_or_else(not_names))
                    .collect::<Result<Vec<_>, _>>()?;
                Statuses::new(names).map_err(|m| field_err("statuses", &m))?
            }
        };

        let own_word = doc
            .get("piece_word")
            .map(|item| Word::parse(item).map_err(|m| field_err("piece_word", &m)))
            .transpose()?;

        let dead_letter = match doc.get("dead_letter") {
            None => false,
            Some(item) => item
                .as_bool()
                .ok_or_else(|| field_err("dead_letter", "must be true or false"))?,
        };

        let deadline = match doc.get("deadline") {
            None => None,
            Some(item) => {
                // A TOML date, or the same in quotes.
                let text = item
                    .as_datetime()
                    .map(ToString::to_string)
                    .or_else(|| item.as_str().map(str::to_string));
                let date = text.filter(|t| t.len() == 10).and_then(|t| t.parse().ok());
                Some(date.ok_or_else(|| field_err("deadline", "must be a date, like 2027-06-01"))?)
            }
        };

        let target = match doc.get("target") {
            None => None,
            Some(item) => match item.as_integer() {
                Some(n) if n >= 0 => Some(n as u64),
                _ => return Err(field_err("target", "must be a non-negative whole number")),
            },
        };

        let front = doc.get("front");
        if let Some(f) = front
            && !f.is_table_like()
        {
            return Err(field_err("front", "must be a table"));
        }
        let front_get = |key: &str| {
            front
                .and_then(|f| f.as_table_like())
                .and_then(|t| t.get(key))
        };

        const FRONT_KEYS: [&str; 4] = ["title", "author", "toc", "attributes"];
        let unused_front = front
            .and_then(Item::as_table_like)
            .into_iter()
            .flat_map(|t| t.iter())
            .map(|(key, _)| key.to_string())
            .filter(|key| !FRONT_KEYS.contains(&key.as_str()))
            .collect();

        let attribute = |name: &str, item: &Item| match item.as_value() {
            Some(Value::String(s)) => Some((name.to_string(), s.value().to_string())),
            Some(Value::Integer(n)) => Some((name.to_string(), n.value().to_string())),
            Some(Value::Boolean(b)) if *b.value() => Some((name.to_string(), String::new())),
            Some(Value::Boolean(_)) => Some((format!("{name}!"), String::new())),
            _ => None,
        };
        let toc = front_get("toc")
            .map(|item| {
                attribute("toc", item).ok_or_else(|| {
                    field_err(
                        "front.toc",
                        "must be true, false or where to put it, like \"left\"",
                    )
                })
            })
            .transpose()?
            .filter(|(name, _)| name == "toc");

        let attributes = match front_get("attributes") {
            None => vec![],
            Some(item) => {
                let table = item
                    .as_table_like()
                    .ok_or_else(|| field_err("front.attributes", "must be a table"))?;
                table
                    .iter()
                    .map(|(name, v)| {
                        attribute(name, v).ok_or_else(|| {
                            field_err(
                                "front.attributes",
                                "values must be strings, numbers or true/false",
                            )
                        })
                    })
                    .collect::<Result<_, _>>()?
            }
        };

        let build = match doc.get("build") {
            None => BuildConfig::default(),
            Some(item) => {
                let table = item
                    .as_table_like()
                    .ok_or_else(|| field_err("build", "must be a table"))?;
                BuildConfig {
                    format: get_str(table.get("format"), "build.format")?
                        .map(|f| OutputFormat::parse(&f))
                        .transpose()
                        .map_err(|m| field_err("build.format", &m))?,
                    output: get_str(table.get("output"), "build.output")?.map(Into::into),
                    todos: settings::flag(table, "todos").map_err(|e| ManifestError::Invalid {
                        path: path.to_string(),
                        message: format!("in [build], {e}"),
                    })?,
                }
            }
        };

        let volksbuch = match doc.get("volksbuch") {
            None => None,
            Some(item) => {
                let table = item
                    .as_table_like()
                    .ok_or_else(|| field_err("volksbuch", "must be a table"))?;
                let parsed = Volksbuch::parse(table);
                Some(parsed.map_err(|e| ManifestError::Invalid {
                    path: path.to_string(),
                    message: format!("in [volksbuch], {e}"),
                })?)
            }
        };

        let names = settings::layout(doc.as_table()).map_err(|e| ManifestError::Invalid {
            path: path.to_string(),
            message: e.to_string(),
        })?;

        let title = get_str(front_get("title"), "front.title")?;
        let author = get_str(front_get("author"), "front.author")?;
        // These go into the header of a build, where a second line could say anything.
        let broken = |text: &str| text.contains(char::is_control);
        for (key, value) in [("front.title", &title), ("front.author", &author)] {
            if value.as_deref().is_some_and(broken) {
                return Err(field_err(key, "must be one line"));
            }
        }
        if toc.as_ref().is_some_and(|(_, place)| broken(place)) {
            return Err(field_err("front.toc", "must be one line"));
        }
        if attributes.iter().any(|(n, v)| broken(n) || broken(v)) {
            return Err(field_err("front.attributes", "must each be one line"));
        }

        // Written below a `[table]`, these would belong to it and go unnoticed.
        for table in ["front", "build", "volksbuch"] {
            for part in [Part::Front, Part::Back] {
                let inside = doc.get(table).and_then(Item::as_table_like);
                if inside.is_some_and(|t| t.contains_key(part.key())) {
                    let message = format!("must go above the first [table], not in [{table}]");
                    return Err(field_err(part.key(), &message));
                }
            }
        }
        let pieces = get_list(Part::Body.key())?;
        let front_matter = get_list(Part::Front.key())?;
        let back_matter = get_list(Part::Back.key())?;
        let exclude = get_list("exclude")?;
        for (key, list) in [
            (Part::Body.key(), &pieces),
            (Part::Front.key(), &front_matter),
            (Part::Back.key(), &back_matter),
            ("exclude", &exclude),
        ] {
            if let Some(file) = list.iter().find(|f| !is_inside(f)) {
                let message = format!("has {file:?}, which isn't a file inside the project");
                return Err(field_err(key, &message));
            }
        }
        if let Some(output) = build.output.as_ref().and_then(|p| p.to_str())
            && !is_inside(output)
        {
            return Err(field_err(
                "build.output",
                "must be a folder inside the project; `bart build --output` can go anywhere",
            ));
        }

        Ok(Manifest {
            names,
            own_piece_word: own_word.is_some(),
            piece_word: own_word
                .or_else(|| settings::get().piece_word.clone())
                .unwrap_or_default(),
            own_statuses: doc.contains_key("statuses"),
            kind: get_str(doc.get("type"), "type")?,
            status: get_str(doc.get("status"), "status")?.filter(|s| !s.trim().is_empty()),
            dead_letter,
            // Shown as one paragraph, however it's laid out in the file.
            description: get_str(doc.get("description"), "description")?
                .map(|d| d.split_whitespace().collect::<Vec<_>>().join(" "))
                .filter(|d| !d.is_empty()),
            format: get_str(doc.get("format"), "format")?,
            statuses,
            deadline,
            target,
            pieces,
            front_matter,
            back_matter,
            exclude,
            title,
            author,
            attributes,
            toc,
            unused_front,
            build,
            volksbuch,
        })
    }

    pub fn is_excluded(&self, piece: &str) -> bool {
        self.exclude.iter().any(|e| e == piece)
    }

    /// The document attributes a build sets: the manifest's own, and `doctype = "book"` for one
    /// of `BOOK_TYPES` that doesn't say otherwise.
    pub fn build_attributes(&self) -> Vec<(String, String)> {
        let kind = self.kind.as_deref().unwrap_or_default().trim();
        let book = BOOK_TYPES.iter().any(|t| t.eq_ignore_ascii_case(kind));
        let own = self.attributes.iter();
        let says = own.clone().any(|(n, _)| n.trim_matches('!') == "doctype");
        let implied = (book && !says).then(|| ("doctype".to_string(), "book".to_string()));
        implied.into_iter().chain(own.cloned()).collect()
    }

    /// The files listed in `part`, in order.
    pub fn part(&self, part: Part) -> &[String] {
        match part {
            Part::Front => &self.front_matter,
            Part::Body => &self.pieces,
            Part::Back => &self.back_matter,
        }
    }

    /// Every listed file, in the order they're built.
    pub fn files(&self) -> impl Iterator<Item = &String> + Clone {
        Part::ALL.into_iter().flat_map(|part| self.part(part))
    }

    pub fn lists(&self, file: &str) -> bool {
        self.files().any(|f| f == file)
    }

    pub fn part_of(&self, file: &str) -> Option<Part> {
        let listed = |part: &Part| self.part(*part).iter().any(|f| f == file);
        Part::ALL.into_iter().find(listed)
    }

    /// Drops `file` from every list.
    pub fn forget(&mut self, file: &str) {
        for list in [
            &mut self.pieces,
            &mut self.front_matter,
            &mut self.back_matter,
            &mut self.exclude,
        ] {
            list.retain(|f| f != file);
        }
    }
}

/// Every list of files in a manifest.
const LISTS: [&str; 4] = ["front_matter", "pieces", "back_matter", "exclude"];

/// The list of `doc` that `file` is in.
fn part_in(doc: &DocumentMut, file: &str) -> Option<Part> {
    Part::ALL.into_iter().find(|part| {
        doc.get(part.key())
            .and_then(Item::as_array)
            .is_some_and(|a| a.iter().any(|v| v.as_str() == Some(file)))
    })
}

/// Returns the manifest text with `file` added to (or removed from) the `exclude` list. Comments
/// and layout are kept. The text comes back unchanged if `file` is already in that state.
pub fn with_excluded(text: &str, file: &str, excluded: bool) -> Result<String, String> {
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| e.message().to_string())?;
    if part_in(&doc, file).is_none() {
        return Err(format!("`{file}` is not listed in the manifest"));
    }

    if !excluded {
        if let Some(arr) = doc.get_mut("exclude").and_then(Item::as_array_mut) {
            loop {
                let found = arr.iter().position(|v| v.as_str() == Some(file));
                match found {
                    Some(i) => {
                        arr.remove(i);
                    }
                    None => break,
                }
            }
        }
        return Ok(laid_out_like(text, &doc.to_string()));
    }

    match doc.get_mut("exclude") {
        None => {
            let mut arr = Array::new();
            arr.push(file);
            doc["exclude"] = value(arr);
        }
        Some(item) => {
            let arr = item
                .as_array_mut()
                .ok_or_else(|| "`exclude` must be a list of filenames".to_string())?;
            if arr.iter().any(|v| v.as_str() == Some(file)) {
                return Ok(text.to_string());
            }
            // Follow the list's layout: one entry per line, or all on one line.
            let trailing = arr.trailing().as_str().unwrap_or("").to_string();
            match trailing.find('\n') {
                Some(nl) => {
                    // A comment after the last entry stays on that entry's line: it moves into
                    // the new entry's leading space.
                    let (comment, rest) = trailing.split_at(nl);
                    arr.set_trailing(rest);
                    arr.push(file);
                    if let Some(last) = arr.iter_mut().last() {
                        last.decor_mut().set_prefix(format!("{comment}\n  "));
                    }
                }
                None => arr.push(file),
            }
        }
    }
    Ok(laid_out_like(text, &doc.to_string()))
}

/// Returns the manifest text with the top-level `key` set to `new`. Comments and layout are kept.
pub fn with_value(text: &str, key: &str, new: impl Into<Value>) -> Result<String, String> {
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| e.message().to_string())?;
    let mut new = new.into();
    match doc.get_mut(key) {
        None => doc[key] = value(new),
        Some(item) => {
            let old = item
                .as_value_mut()
                .ok_or_else(|| format!("`{key}` must not be a table"))?;
            *new.decor_mut() = old.decor().clone();
            *old = new;
        }
    }
    Ok(laid_out_like(text, &doc.to_string()))
}

/// Returns the manifest text with every entry for `file` removed from its lists.
/// Comments and layout elsewhere are kept.
pub fn without_piece(text: &str, file: &str) -> Result<String, String> {
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| e.message().to_string())?;
    if part_in(&doc, file).is_none() {
        return Err(format!("`{file}` is not listed in the manifest"));
    }
    for key in LISTS {
        if let Some(arr) = doc.get_mut(key).and_then(Item::as_array_mut) {
            // Last first, so the indexes still to come don't shift.
            let found: Vec<usize> = arr
                .iter()
                .enumerate()
                .filter(|(_, v)| v.as_str() == Some(file))
                .map(|(i, _)| i)
                .collect();
            for i in found.into_iter().rev() {
                remove_entry(arr, i);
            }
        }
    }
    Ok(laid_out_like(text, &doc.to_string()))
}

/// Removes entry `i`. A comment on its line goes with it; other comments stay.
fn remove_entry(arr: &mut Array, i: usize) {
    let raw =
        |s: Option<&toml_edit::RawString>| s.and_then(|s| s.as_str()).unwrap_or("").to_string();
    // Splits at the first line break: what's left on the line, and everything below it.
    let split = |s: &str| {
        let at = s.find('\n').unwrap_or(s.len());
        (s[..at].to_string(), s[at..].to_string())
    };
    let prefix = raw(arr.get(i).and_then(|v| v.decor().prefix()));
    let suffix = raw(arr.get(i).and_then(|v| v.decor().suffix()));
    let trailing = arr.trailing().as_str().unwrap_or("").to_string();
    // What shares the line before this entry, and the comment lines above it.
    let (before, above) = match prefix.find('\n') {
        Some(_) => split(&prefix),
        None => (String::new(), prefix.clone()),
    };
    let comments = match above.rfind('\n') {
        Some(end) if above.contains('#') => &above[..end],
        _ => "",
    };
    let last = i + 1 == arr.len();
    arr.remove(i);

    if !last {
        let next = arr.get_mut(i).expect("there was an entry after it");
        let next_prefix = raw(next.decor().prefix());
        if next_prefix.contains('\n') {
            let (_, next_above) = split(&next_prefix);
            next.decor_mut()
                .set_prefix(format!("{before}{comments}{next_above}"));
        } else if i == 0 {
            // A list on one line: the new first entry takes the first one's spacing.
            next.decor_mut().set_prefix(prefix);
        }
        return;
    }
    let (_, closing) = if arr.trailing_comma() {
        split(&trailing)
    } else {
        split(&(suffix.clone() + &trailing))
    };
    if prefix.contains('\n') || trailing.contains('\n') || suffix.contains('\n') {
        arr.set_trailing(format!("{before}{comments}{closing}"));
        // The comma goes before any comment on the new last entry's line.
        arr.set_trailing_comma(true);
    }
    if arr.is_empty() {
        arr.set_trailing_comma(false);
    }
}

/// Where `reordered` puts a piece.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place<'a> {
    /// At this index in its list, counting from 0. Past the end means last.
    At(usize),
    Before(&'a str),
    After(&'a str),
}

/// Returns the manifest text with `file` moved to `place` in its list. Comments move with the
/// entry they're beside or above. The text comes back unchanged if the order wouldn't change.
pub fn reordered(text: &str, file: &str, place: Place) -> Result<String, String> {
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| e.message().to_string())?;
    let key = part_in(&doc, file).unwrap_or_default().key();
    let unlisted = |name: &str| format!("`{name}` is not listed under `{key}`");
    let arr = doc
        .get_mut(key)
        .and_then(Item::as_array_mut)
        .ok_or_else(|| unlisted(file))?;
    let index_of = |arr: &Array, name: &str| {
        arr.iter()
            .position(|v| v.as_str() == Some(name))
            .ok_or_else(|| unlisted(name))
    };
    let from = index_of(arr, file)?;
    let to = match place {
        Place::At(i) => i.min(arr.len() - 1),
        // Indexes as they are once `file` has been taken out.
        Place::Before(other) | Place::After(other) => {
            if other == file {
                return Ok(text.to_string());
            }
            let at = index_of(arr, other)?;
            let at = if at > from { at - 1 } else { at };
            at + usize::from(matches!(place, Place::After(_)))
        }
    };
    if to == from {
        return Ok(text.to_string());
    }

    let raw =
        |s: Option<&toml_edit::RawString>| s.and_then(|s| s.as_str()).unwrap_or("").to_string();
    let mut values: Vec<Value> = arr.iter().cloned().collect();
    let prefixes: Vec<String> = values.iter().map(|v| raw(v.decor().prefix())).collect();
    let suffixes: Vec<String> = values.iter().map(|v| raw(v.decor().suffix())).collect();
    let trailing = arr.trailing().as_str().unwrap_or("").to_string();
    let multiline = prefixes
        .iter()
        .chain(&suffixes)
        .chain([&trailing])
        .any(|s| s.contains('\n'));

    if !multiline {
        // Spacing belongs to the position.
        let value = values.remove(from);
        values.insert(to, value);
        for (i, v) in values.iter_mut().enumerate() {
            v.decor_mut().set_prefix(prefixes[i].clone());
            v.decor_mut().set_suffix(suffixes[i].clone());
        }
    } else {
        // A comment on an entry's line is stored with whatever follows the entry: the next
        // entry's prefix, or for the last one the array's trailing text (or its own suffix,
        // with no trailing comma). Take each entry apart into what's on its line and above it.
        let split = |s: &str| {
            let at = s.find('\n').unwrap_or(s.len());
            (s[..at].to_string(), s[at..].to_string())
        };
        let last = values.len() - 1;
        let (last_line, closing) = if arr.trailing_comma() {
            split(&trailing)
        } else {
            let (line, rest) = split(&suffixes[last]);
            (line, rest + &trailing)
        };
        let (opening, first_above) = split(&prefixes[0]);
        // A first entry on the bracket's line has no line break to split on.
        let (opening, first_above) = if first_above.is_empty() {
            (String::new(), opening)
        } else {
            (opening, first_above)
        };
        let mut entries: Vec<(String, Value, String)> = Vec::new();
        for (i, v) in values.into_iter().enumerate() {
            let above = if i == 0 {
                first_above.clone()
            } else {
                split(&prefixes[i]).1
            };
            let above = if above.is_empty() {
                prefixes[i].clone()
            } else {
                above
            };
            let beside = if i == last {
                last_line.clone()
            } else {
                let (head, rest) = split(&prefixes[i + 1]);
                if rest.is_empty() { String::new() } else { head }
            };
            entries.push((above, v, beside));
        }
        let entry = entries.remove(from);
        entries.insert(to, entry);

        let mut before = opening;
        values = Vec::new();
        for (above, mut v, beside) in entries {
            // Nothing may follow a comment on the same line.
            let line_break = if before.contains('#') && !above.starts_with('\n') {
                "\n  "
            } else {
                ""
            };
            v.decor_mut()
                .set_prefix(format!("{before}{line_break}{above}"));
            v.decor_mut().set_suffix("");
            values.push(v);
            before = beside;
        }
        let closing = if closing.starts_with('\n') {
            closing
        } else {
            format!("\n{closing}")
        };
        arr.set_trailing(format!("{before}{closing}"));
        arr.set_trailing_comma(true);
    }

    arr.clear();
    for v in values {
        arr.push_formatted(v);
    }
    Ok(laid_out_like(text, &doc.to_string()))
}

/// Returns the manifest text with `file` listed at `place`, in the same list as the piece
/// that names, or else in `part`'s. Comments and layout are kept.
pub fn with_piece(text: &str, file: &str, place: Place, part: Part) -> Result<String, String> {
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| e.message().to_string())?;
    if let Some(part) = part_in(&doc, file) {
        return Err(format!("`{file}` is already listed under `{}`", part.key()));
    }
    let part = match place {
        Place::Before(other) | Place::After(other) => part_in(&doc, other).unwrap_or(part),
        Place::At(_) => part,
    };
    let key = part.key();
    let item = &mut doc[key];
    if item.is_none() {
        *item = value(Array::new());
    }
    let arr = item
        .as_array_mut()
        .ok_or_else(|| format!("`{key}` must be a list of filenames"))?;

    let trailing = arr.trailing().as_str().unwrap_or("").to_string();
    let multiline = arr.is_empty()
        || trailing.contains('\n')
        || arr.iter().any(|v| {
            let decor = v.decor();
            [decor.prefix(), decor.suffix()]
                .into_iter()
                .any(|s| s.and_then(|s| s.as_str()).is_some_and(|s| s.contains('\n')))
        });
    if !multiline {
        arr.push(file);
    } else {
        // One entry per line, indented like the first.
        let indent = arr
            .get(0)
            .and_then(|v| v.decor().prefix()?.as_str()?.rsplit_once('\n'))
            .map_or("  ", |(_, indent)| indent)
            .to_string();
        // Whatever shares the last entry's line stays there: without a trailing comma, that is
        // in the entry's suffix; with one (or in an empty list), in the array's trailing text.
        let before = match arr.len().checked_sub(1) {
            Some(last) if !arr.trailing_comma() => {
                let last = arr.get_mut(last).expect("index is in range");
                let suffix = last.decor().suffix().and_then(|s| s.as_str());
                let before = suffix.unwrap_or("").to_string() + &trailing;
                last.decor_mut().set_suffix("");
                before
            }
            _ => trailing,
        };
        // A full-line comment before `]` stays at the end.
        let (beside, closing) = before.split_at(before.find('\n').unwrap_or(before.len()));
        let closing = if closing.is_empty() { "\n" } else { closing };
        let mut entry = Value::from(file);
        entry.decor_mut().set_prefix(format!("{beside}\n{indent}"));
        arr.push_formatted(entry);
        arr.set_trailing(closing);
        arr.set_trailing_comma(true);
    }
    let listed = laid_out_like(text, &doc.to_string());
    reordered(&listed, file, place)
}

/// Returns the manifest text with every `old` entry renamed to `new`.
/// Comments and layout are kept.
pub fn renamed(text: &str, old: &str, new: &str) -> Result<String, String> {
    let mut doc: DocumentMut = text
        .parse()
        .map_err(|e: toml_edit::TomlError| e.message().to_string())?;
    for key in LISTS {
        if let Some(arr) = doc.get_mut(key).and_then(Item::as_array_mut) {
            for v in arr.iter_mut() {
                if v.as_str() == Some(old) {
                    let decor = v.decor().clone();
                    *v = Value::from(new);
                    *v.decor_mut() = decor;
                }
            }
        }
    }
    Ok(laid_out_like(text, &doc.to_string()))
}

/// Returns `new`, a changed version of `old`, with the line endings and byte order mark of `old`,
/// which `toml_edit` doesn't keep.
fn laid_out_like(old: &str, new: &str) -> String {
    let (mark, old) = match old.strip_prefix('\u{feff}') {
        Some(rest) => ("\u{feff}", rest),
        None => ("", old),
    };
    let new = new.strip_prefix('\u{feff}').unwrap_or(new);
    if !old.contains("\r\n") {
        return format!("{mark}{new}");
    }
    let old: Vec<&str> = old.split_inclusive('\n').collect();
    let new: Vec<&str> = new.split_inclusive('\n').collect();
    let text = |line: &str| line.trim_end_matches(['\r', '\n']).to_string();
    let same =
        |(a, b): &(&&str, &&str)| a.ends_with('\n') == b.ends_with('\n') && text(a) == text(b);
    // Lines before and after the change stay as they are. The rest end like most of the file.
    let before = old.iter().zip(&new).take_while(same).count();
    let (old_rest, new_rest) = (&old[before..], &new[before..]);
    let after = old_rest.iter().rev().zip(new_rest.iter().rev());
    let after = after.take_while(same).count();
    let windows = old.iter().filter(|l| l.ends_with("\r\n")).count() * 2 >= old.len();
    let changed = new_rest[..new_rest.len() - after].iter().map(|line| {
        let end = match (line.ends_with('\n'), windows) {
            (false, _) => "",
            (true, true) => "\r\n",
            (true, false) => "\n",
        };
        text(line) + end
    });
    let mut out = format!("{mark}{}", old[..before].concat());
    out.extend(changed);
    out + &old[old.len() - after..].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXAMPLE: &str = r#"
type = "novel"
target = 90000

pieces = [
  "01-arrival.adoc",
  "02-the-house.adoc",
  "03-cut-dream.adoc",
  "99-acknowledgements.adoc",   # back matter: just a piece
]

exclude = ["03-cut-dream.adoc"]

[front]
title = "The Salt Year"
author = "A. Writer"
toc = true

[front.attributes]
doctype = "book"
"#;

    #[test]
    fn line_endings_are_kept_around_a_change() {
        let set = |text: &str| with_value(text, "status", "done").unwrap();
        assert_eq!(
            set("a = 1\r\nstatus = \"x\"\r\nb = 2\nc = 3\r\n"),
            "a = 1\r\nstatus = \"done\"\r\nb = 2\nc = 3\r\n"
        );
        // No line break at the end.
        assert_eq!(
            set("a = 1\r\nb = 2"),
            "a = 1\r\nb = 2\r\nstatus = \"done\"\r\n"
        );
        assert_eq!(set("\u{feff}a = 1\n"), "\u{feff}a = 1\nstatus = \"done\"\n");
        let same = "a = 1\r\nstatus = \"done\"\r\n";
        assert_eq!(set(same), same);
    }

    #[test]
    fn parses_example() {
        let m = Manifest::parse(EXAMPLE, "_book.toml").unwrap();
        assert_eq!(m.kind.as_deref(), Some("novel"));
        assert_eq!(m.target, Some(90000));
        assert_eq!(m.pieces.len(), 4);
        assert!(m.is_excluded("03-cut-dream.adoc"));
        assert!(!m.is_excluded("01-arrival.adoc"));
        assert_eq!(m.title.as_deref(), Some("The Salt Year"));
        assert_eq!(m.author.as_deref(), Some("A. Writer"));
    }

    #[test]
    fn attributes_are_set_and_unset() {
        let src =
            "[front.attributes]\nplace = \"Rome\"\nyear = 1999\ntoc = true\nsectids = false\n";
        let m = Manifest::parse(src, "x").unwrap();
        let expected = [
            ("place", "Rome"),
            ("year", "1999"),
            ("toc", ""),
            ("sectids!", ""),
        ];
        assert_eq!(
            m.attributes,
            expected.map(|(n, v)| (n.to_string(), v.to_string()))
        );
    }

    #[test]
    fn novels_and_collections_are_books_unless_they_say_otherwise() {
        let doctype = |src: &str| {
            let attributes = Manifest::parse(src, "x").unwrap().build_attributes();
            let mut found = attributes
                .into_iter()
                .filter(|(n, _)| n.contains("doctype"));
            let first = found.next();
            assert_eq!(found.next(), None);
            first.map(|(n, v)| format!("{n}={v}"))
        };
        let own =
            |value: &str| format!("type = \"novel\"\n[front.attributes]\ndoctype = {value}\n");
        for kind in crate::init::TYPES {
            let expected = (!["chapbook", "generic"].contains(&kind)).then_some("doctype=book");
            let found = doctype(&format!("type = \"{kind}\"\n"));
            assert_eq!(found.as_deref(), expected, "{kind}");
        }
        assert_eq!(
            doctype(&own("\"article\"")).as_deref(),
            Some("doctype=article")
        );
        assert_eq!(doctype(&own("false")).as_deref(), Some("doctype!="));
        assert_eq!(doctype("pieces = []\n"), None);
    }

    #[test]
    fn front_and_back_matter_are_lists_of_their_own() {
        let src =
            "front_matter = [\"ded.adoc\"]\npieces = [\"a.adoc\"]\n\n[front]\ntitle = \"T\"\n";
        let m = Manifest::parse(src, "x").unwrap();
        assert_eq!(m.files().collect::<Vec<_>>(), ["ded.adoc", "a.adoc"]);
        assert_eq!(m.part_of("ded.adoc"), Some(Part::Front));

        // A new list goes above the tables, and a neighbor says which list is meant.
        let out = with_piece(src, "ack.adoc", Place::At(usize::MAX), Part::Back).unwrap();
        let out = with_piece(&out, "epi.adoc", Place::After("ded.adoc"), Part::Body).unwrap();
        let m = Manifest::parse(&out, "x").unwrap();
        assert_eq!(m.front_matter, ["ded.adoc", "epi.adoc"]);
        assert_eq!(m.pieces, ["a.adoc"]);
        assert_eq!(m.back_matter, ["ack.adoc"]);
        assert!(with_piece(&out, "epi.adoc", Place::At(0), Part::Body).is_err());

        // The rest find a piece wherever it is, and stay in its list.
        let moved = reordered(&out, "epi.adoc", Place::At(0)).unwrap();
        let moved = renamed(&moved, "ded.adoc", "for.adoc").unwrap();
        let moved = with_excluded(&moved, "for.adoc", true).unwrap();
        let m = Manifest::parse(&moved, "x").unwrap();
        assert_eq!(m.front_matter, ["epi.adoc", "for.adoc"]);
        assert!(m.is_excluded("for.adoc"));
        assert!(reordered(&moved, "epi.adoc", Place::After("a.adoc")).is_err());
        let gone = without_piece(&moved, "for.adoc").unwrap();
        let m = Manifest::parse(&gone, "x").unwrap();
        assert_eq!(m.front_matter, ["epi.adoc"]);
        assert!(m.exclude.is_empty());
    }

    #[test]
    fn front_matter_under_a_table_is_an_error() {
        let src = "pieces = []\n[front]\ntitle = \"T\"\nfront_matter = [\"ded.adoc\"]\n";
        let error = Manifest::parse(src, "x").unwrap_err().to_string();
        assert!(error.contains("above the first [table]"), "{error}");
    }

    #[test]
    fn exclude_appends_and_keeps_layout() {
        let out = with_excluded(EXAMPLE, "01-arrival.adoc", true).unwrap();
        assert_eq!(
            out,
            EXAMPLE.replace(
                r#"exclude = ["03-cut-dream.adoc"]"#,
                r#"exclude = ["03-cut-dream.adoc", "01-arrival.adoc"]"#
            )
        );
        let m = Manifest::parse(&out, "x").unwrap();
        assert!(m.is_excluded("01-arrival.adoc") && m.is_excluded("03-cut-dream.adoc"));
    }

    #[test]
    fn setting_a_value_keeps_everything_else() {
        let src = "# Mine.\ntype = \"novel\"\n# Now:\nstatus = \"hold\"  # for a bit\n\n[front]\ntitle = \"T\"\n";
        let out = with_value(src, "status", "done").unwrap();
        assert_eq!(out, src.replace("hold", "done"));
        let out = with_value(&out, "description", "A \"quoted\" line.").unwrap();
        let m = Manifest::parse(&out, "x").unwrap();
        assert_eq!(m.status.as_deref(), Some("done"));
        assert_eq!(m.description.as_deref(), Some("A \"quoted\" line."));
        assert_eq!(m.title.as_deref(), Some("T"));
        let out = with_value(&out, "description", "").unwrap();
        assert_eq!(Manifest::parse(&out, "x").unwrap().description, None);
    }

    #[test]
    fn reads_whether_its_a_dead_letter() {
        let dead = |text: &str| Manifest::parse(text, "x").map(|m| m.dead_letter);
        assert!(!dead("").unwrap());
        assert!(dead("dead_letter = true\n").unwrap());
        assert!(!dead("dead_letter = false\n").unwrap());
        assert!(dead("dead_letter = \"yes\"\n").is_err());
    }

    #[test]
    fn a_description_can_span_lines_in_the_file() {
        let src = "description = \"\"\"\nOne\ntwo.\n\"\"\"\n";
        let m = Manifest::parse(src, "x").unwrap();
        assert_eq!(m.description.as_deref(), Some("One two."));
        assert!(Manifest::parse("status = 1\n", "x").is_err());
    }

    #[test]
    fn exclude_is_idempotent() {
        assert_eq!(
            with_excluded(EXAMPLE, "03-cut-dream.adoc", true).unwrap(),
            EXAMPLE
        );
        assert_eq!(
            with_excluded(EXAMPLE, "01-arrival.adoc", false).unwrap(),
            EXAMPLE
        );
    }

    #[test]
    fn include_removes_only_that_entry() {
        let out = with_excluded(EXAMPLE, "03-cut-dream.adoc", false).unwrap();
        assert_eq!(out, EXAMPLE.replace(r#"["03-cut-dream.adoc"]"#, "[]"));
        let two = with_excluded(EXAMPLE, "01-arrival.adoc", true).unwrap();
        let back = with_excluded(&two, "01-arrival.adoc", false).unwrap();
        assert_eq!(back, EXAMPLE);
    }

    #[test]
    fn exclude_creates_the_list_before_tables() {
        let src = "type = \"novel\"\n\npieces = [\"a.adoc\", \"b.adoc\"]\n\n# front matter\n[front]\ntitle = \"T\"\n";
        let out = with_excluded(src, "b.adoc", true).unwrap();
        let m = Manifest::parse(&out, "x").unwrap();
        assert!(m.is_excluded("b.adoc"));
        assert_eq!(m.title.as_deref(), Some("T"));
        assert!(out.contains("# front matter\n[front]"));
        assert!(out.find("exclude").unwrap() < out.find("[front]").unwrap());
    }

    #[test]
    fn exclude_follows_a_multiline_list() {
        let src = "pieces = [\"a.adoc\", \"b.adoc\"]\nexclude = [\n  \"a.adoc\",   # old\n]\n";
        let out = with_excluded(src, "b.adoc", true).unwrap();
        assert_eq!(
            out,
            "pieces = [\"a.adoc\", \"b.adoc\"]\nexclude = [\n  \"a.adoc\",   # old\n  \"b.adoc\",\n]\n"
        );
    }

    #[test]
    fn without_piece_drops_it_from_both_lists() {
        let out = without_piece(EXAMPLE, "03-cut-dream.adoc").unwrap();
        let m = Manifest::parse(&out, "x").unwrap();
        assert_eq!(m.pieces.len(), 3);
        assert!(m.exclude.is_empty());
        assert!(out.contains("# back matter: just a piece"));
        assert!(out.contains("title = \"The Salt Year\""));
        assert!(without_piece(EXAMPLE, "nope.adoc").is_err());
    }

    const COMMENTED: &str = "pieces = [ # in order\n  \"a\", # first\n  # part two\n  \"b\",\n  \"c\", # last\n  # more to come\n]\n";

    #[test]
    fn reordering_takes_comments_along() {
        let out = reordered(COMMENTED, "c", Place::At(0)).unwrap();
        assert_eq!(
            out,
            "pieces = [ # in order\n  \"c\", # last\n  \"a\", # first\n  # part two\n  \"b\",\n  # more to come\n]\n"
        );
        let back = reordered(&out, "c", Place::At(9)).unwrap();
        assert_eq!(back, COMMENTED);
        assert_eq!(
            reordered(COMMENTED, "a", Place::After("b")).unwrap(),
            "pieces = [ # in order\n  # part two\n  \"b\",\n  \"a\", # first\n  \"c\", # last\n  # more to come\n]\n"
        );
    }

    #[test]
    fn reordering_without_a_trailing_comma() {
        let out = reordered(
            "pieces = [\n  \"a\",\n  \"b\" # end\n]\n",
            "b",
            Place::Before("a"),
        )
        .unwrap();
        assert_eq!(out, "pieces = [\n  \"b\", # end\n  \"a\",\n]\n");
    }

    #[test]
    fn reordering_a_single_line_list_keeps_its_spacing() {
        let src = "pieces = [\"a\", \"b\", \"c\"]\n";
        assert_eq!(
            reordered(src, "c", Place::Before("b")).unwrap(),
            "pieces = [\"a\", \"c\", \"b\"]\n"
        );
        for place in [Place::At(0), Place::Before("b"), Place::Before("a")] {
            assert_eq!(reordered(src, "a", place).unwrap(), src);
        }
        assert!(reordered(src, "x", Place::At(0)).is_err());
        assert!(reordered(src, "a", Place::After("x")).is_err());
    }

    #[test]
    fn adding_follows_the_list_layout() {
        let last = Place::At(usize::MAX);
        assert_eq!(
            with_piece(COMMENTED, "d", last, Part::Body).unwrap(),
            COMMENTED.replace("  # more to come", "  \"d\",\n  # more to come")
        );
        assert_eq!(
            with_piece("pieces = [\n  \"a\" # end\n]\n", "b", last, Part::Body).unwrap(),
            "pieces = [\n  \"a\", # end\n  \"b\",\n]\n"
        );
        assert_eq!(
            with_piece("pieces = [\"a\"]\n", "b", Place::Before("a"), Part::Body).unwrap(),
            "pieces = [\"b\", \"a\"]\n"
        );
        for empty in ["pieces = []\n", "pieces = [\n]\n"] {
            assert_eq!(
                with_piece(empty, "a", last, Part::Body).unwrap(),
                "pieces = [\n  \"a\",\n]\n"
            );
        }
        let out = with_piece(
            "type = \"novel\"\n\n[front]\ntitle = \"T\"\n",
            "a",
            last,
            Part::Body,
        )
        .unwrap();
        let m = Manifest::parse(&out, "x").unwrap();
        assert_eq!(m.pieces, ["a"]);
        assert_eq!(m.title.as_deref(), Some("T"));
        assert!(with_piece("pieces = [\"a\"]\n", "a", last, Part::Body).is_err());
    }

    #[test]
    fn renaming_changes_both_lists_and_keeps_comments() {
        let out = renamed(EXAMPLE, "03-cut-dream.adoc", "cut/dream.adoc").unwrap();
        assert_eq!(out, EXAMPLE.replace("03-cut-dream.adoc", "cut/dream.adoc"));
    }

    #[test]
    fn removing_keeps_the_other_comments() {
        let out = |file| without_piece(COMMENTED, file).unwrap();
        assert_eq!(out("a"), COMMENTED.replace("\n  \"a\", # first", ""));
        assert_eq!(out("b"), COMMENTED.replace("\n  \"b\",", ""));
        assert_eq!(out("c"), COMMENTED.replace("\n  \"c\", # last", ""));
        let without = |src: &str, file| without_piece(src, file).unwrap();
        assert_eq!(
            without("pieces = [\n  \"a\", # one\n  \"b\" # two\n]\n", "b"),
            "pieces = [\n  \"a\", # one\n]\n"
        );
        assert_eq!(
            without("pieces = [\"a\", \"b\"]\n", "a"),
            "pieces = [\"b\"]\n"
        );
        assert_eq!(
            without("pieces = [\"a\", \"b\"]\n", "b"),
            "pieces = [\"a\"]\n"
        );
        for only in ["pieces = [\"a\"]\n", "pieces = [\n  \"a\",\n]\n"] {
            let out = without(only, "a");
            assert!(
                Manifest::parse(&out, "x").unwrap().pieces.is_empty(),
                "{out}"
            );
        }
    }

    #[test]
    fn exclude_rejects_unlisted_files() {
        assert!(with_excluded(EXAMPLE, "nope.adoc", true).is_err());
        assert!(with_excluded("pieces = [\"a\"]\nexclude = 3\n", "a", true).is_err());
    }

    #[test]
    fn empty_manifest_is_valid() {
        assert_eq!(Manifest::parse("", "x").unwrap(), Manifest::default());
    }

    #[test]
    fn reads_statuses() {
        let m = Manifest::parse("statuses = [\"idea\", \"sent\"]", "x").unwrap();
        assert_eq!(m.statuses.iter().collect::<Vec<_>>(), ["idea", "sent"]);
        assert!(Manifest::parse("statuses = \"idea\"", "x").is_err());
        assert!(Manifest::parse("statuses = [1]", "x").is_err());
        assert!(Manifest::parse("statuses = []", "x").is_err());
    }

    #[test]
    fn reads_a_deadline() {
        for text in ["deadline = 2027-06-01", "deadline = \"2027-06-01\""] {
            let m = Manifest::parse(text, "x").unwrap();
            assert_eq!(m.deadline.unwrap().to_string(), "2027-06-01");
        }
        for bad in [
            "deadline = \"June\"",
            "deadline = 3",
            "deadline = 2027-13-01",
        ] {
            assert!(Manifest::parse(bad, "x").is_err(), "{bad}");
        }
    }

    #[test]
    fn rejects_bad_types() {
        assert!(Manifest::parse("target = \"lots\"", "x").is_err());
        assert!(Manifest::parse("pieces = \"a.adoc\"", "x").is_err());
        assert!(Manifest::parse("pieces = [1]", "x").is_err());
        assert!(Manifest::parse("front = 3", "x").is_err());
        assert!(Manifest::parse("this is not toml", "x").is_err());
    }
}
