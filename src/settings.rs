//! The global config, `~/.config/bart/config.toml`: the person's own settings, under whatever a
//! project says.
//!
//! The binary loads it once, at startup, and [`install`]s it. Everything else asks [`get`],
//! which has the built-in defaults until then.

use std::path::{Component, Path, PathBuf};
use std::sync::{LazyLock, OnceLock};

use anyhow::{Context, Result, anyhow};
use toml_edit::{DocumentMut, TableLike};

use crate::config::{BuildConfig, OutputFormat};
use crate::format;
use crate::status::Statuses;
use crate::volksbuch::Personal;
use crate::word::Word;

/// What `bart config --init` writes.
pub const EXAMPLE: &str = include_str!("../config.example.toml");

/// How the TUI shows a project when it opens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    Table,
    #[default]
    Cards,
    Board,
}

impl View {
    pub fn name(self) -> &'static str {
        match self {
            View::Table => "table",
            View::Cards => "cards",
            View::Board => "board",
        }
    }

    /// The one that `v` switches to.
    pub fn next(self) -> View {
        match self {
            View::Cards => View::Board,
            View::Board => View::Table,
            View::Table => View::Cards,
        }
    }
}

/// How the TUI shows the projects of a workspace when it opens.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ProjectsView {
    #[default]
    Rows,
    Cards,
    Board,
}

impl ProjectsView {
    pub fn name(self) -> &'static str {
        match self {
            ProjectsView::Rows => "rows",
            ProjectsView::Cards => "cards",
            ProjectsView::Board => "board",
        }
    }

    /// The one that `v` switches to.
    pub fn next(self) -> ProjectsView {
        match self {
            ProjectsView::Rows => ProjectsView::Cards,
            ProjectsView::Cards => ProjectsView::Board,
            ProjectsView::Board => ProjectsView::Rows,
        }
    }
}

/// The global config. A field of `None` means the file doesn't say.
#[derive(Debug, Clone, Default)]
pub struct Settings {
    /// Where the file is looked for, if there's anywhere to look.
    pub path: Option<PathBuf>,
    /// Whether it was there.
    pub found: bool,
    pub editor: Option<String>,
    pub view: Option<View>,
    pub projects_view: Option<ProjectsView>,
    pub author: Option<String>,
    /// The folder ideas are kept in. Only this file can say.
    pub ideas: Option<PathBuf>,
    /// What to call pieces, in projects that don't say.
    pub piece_word: Option<Word>,
    /// The format new projects start in, by name.
    pub format: Option<String>,
    pub statuses: Option<Statuses>,
    pub manifests: Option<Vec<String>>,
    pub notes_file: Option<String>,
    pub sketches_dir: Option<String>,
    pub reference_dir: Option<String>,
    pub todo_marker: Option<String>,
    pub build: BuildConfig,
    pub volksbuch: Personal,
    /// Things in the file that were ignored.
    pub warnings: Vec<String>,
}

static INSTALLED: OnceLock<Settings> = OnceLock::new();
static DEFAULTS: LazyLock<Settings> = LazyLock::new(Settings::default);

/// Makes `settings` the ones [`get`] returns. Only the first call counts.
pub fn install(settings: Settings) {
    let _ = INSTALLED.set(settings);
}

pub fn get() -> &'static Settings {
    INSTALLED.get().unwrap_or_else(|| &DEFAULTS)
}

/// `$BART_CONFIG`, or else `bart/config.toml` in `$XDG_CONFIG_HOME` or `~/.config`.
pub fn config_path() -> Option<PathBuf> {
    let var = |name| std::env::var_os(name).filter(|v| !v.is_empty());
    if let Some(path) = var("BART_CONFIG") {
        return Some(path.into());
    }
    let base = var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| var("HOME").map(|home| Path::new(&home).join(".config")))?;
    Some(base.join("bart").join("config.toml"))
}

/// Reads the global config. A missing file is an empty one.
pub fn load() -> Result<Settings> {
    let Some(path) = config_path() else {
        return Ok(Settings::default());
    };
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => Some(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
    };
    let mut settings = match &text {
        Some(text) => parse(text).with_context(|| format!("in {}", path.display()))?,
        None => Settings::default(),
    };
    settings.found = text.is_some();
    settings.path = Some(path);
    Ok(settings)
}

pub(crate) fn text(table: &dyn TableLike, key: &str) -> Result<Option<String>> {
    let Some(item) = table.get(key) else {
        return Ok(None);
    };
    let value = item
        .as_str()
        .ok_or_else(|| anyhow!("`{key}` must be a string"))?
        .trim();
    if value.is_empty() || value.contains(char::is_control) {
        return Err(anyhow!("`{key}` must be one line, and not empty"));
    }
    Ok(Some(value.to_string()))
}

pub(crate) fn flag(table: &dyn TableLike, key: &str) -> Result<Option<bool>> {
    let read = |item: &toml_edit::Item| item.as_bool();
    match table.get(key) {
        None => Ok(None),
        Some(item) => read(item)
            .map(Some)
            .ok_or_else(|| anyhow!("`{key}` must be true or false")),
    }
}

/// A list of names, as `statuses` is written.
pub(crate) fn names(table: &dyn TableLike, key: &str) -> Result<Option<Vec<String>>> {
    let Some(item) = table.get(key) else {
        return Ok(None);
    };
    let wrong = || anyhow!("`{key}` must be a list of names");
    item.as_array()
        .ok_or_else(wrong)?
        .iter()
        .map(|v| v.as_str().map(str::to_string).ok_or_else(wrong))
        .collect::<Result<Vec<_>>>()
        .map(Some)
}

/// The settings about how a project is laid out, which its manifest can set too.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Names {
    pub notes_file: Option<String>,
    pub sketches_dir: Option<String>,
    pub reference_dir: Option<String>,
    pub todo_marker: Option<String>,
}

pub(crate) const NAME_KEYS: [&str; 4] =
    ["notes_file", "sketches_dir", "reference_dir", "todo_marker"];

/// Reads and checks them from the global config or a manifest.
pub(crate) fn layout(table: &dyn TableLike) -> Result<Names> {
    let names = Names {
        notes_file: text(table, "notes_file")?,
        sketches_dir: text(table, "sketches_dir")?,
        reference_dir: text(table, "reference_dir")?,
        todo_marker: text(table, "todo_marker")?,
    };
    if let Some(name) = &names.notes_file {
        let source = Path::new(name).extension().is_some_and(|e| {
            format::ALL
                .iter()
                .flat_map(|f| f.extensions())
                .any(|known| e == *known)
        });
        if name.contains(['/', '\\']) || name.starts_with('.') || !source {
            return Err(anyhow!(
                "`notes_file` must be a file name ending in .adoc, like _notes.adoc"
            ));
        }
    }
    for (key, folder) in [
        ("sketches_dir", &names.sketches_dir),
        ("reference_dir", &names.reference_dir),
    ] {
        let Some(folder) = folder else {
            continue;
        };
        let inside = Path::new(folder)
            .components()
            .all(|c| matches!(c, Component::Normal(p) if !p.to_string_lossy().starts_with('.')));
        if !inside {
            return Err(anyhow!("`{key}` must be a folder inside the project"));
        }
    }
    Ok(names)
}

/// A full path, which may start with `~` for the home folder.
fn ideas_folder(written: String) -> Result<PathBuf> {
    let home = || std::env::var_os("HOME").filter(|h| !h.is_empty());
    let path = match written.strip_prefix("~/") {
        Some(rest) => home().map(|home| Path::new(&home).join(rest)),
        None => Some(PathBuf::from(&written)),
    };
    path.filter(|p| p.is_absolute()).ok_or_else(|| {
        anyhow!("`ideas` must be a full path, or start with `~/`, like \"~/writing/ideas\"")
    })
}

/// Checks the names a project file can have.
pub fn check_manifests(list: Vec<String>) -> Result<Vec<String>> {
    let bare = |name: &String| {
        name.ends_with(".toml") && !name.starts_with('.') && !name.contains(['/', '\\'])
    };
    if list.is_empty() || !list.iter().all(bare) {
        return Err(anyhow!(
            "project file names must be names ending in .toml, like _book.toml"
        ));
    }
    Ok(list)
}

/// Parses the file's text.
pub fn parse(source: &str) -> Result<Settings> {
    let doc: DocumentMut = source
        .parse()
        .map_err(|e: toml_edit::TomlError| anyhow!("not valid TOML: {}", e.message()))?;
    let root: &dyn TableLike = doc.as_table();
    let layout = layout(root)?;
    let mut settings = Settings {
        notes_file: layout.notes_file,
        sketches_dir: layout.sketches_dir,
        reference_dir: layout.reference_dir,
        todo_marker: layout.todo_marker,
        editor: text(root, "editor")?,
        author: text(root, "author")?,
        ..Settings::default()
    };
    settings.ideas = text(root, "ideas")?.map(ideas_folder).transpose()?;
    settings.format = text(root, "format")?
        .map(|name| format::by_name(Some(&name)).map(|f| f.name().to_string()))
        .transpose()
        .map_err(|m| anyhow!("`format`: {m}"))?;
    settings.view = match text(root, "view")?.as_deref() {
        None => None,
        Some("table") => Some(View::Table),
        Some("cards") => Some(View::Cards),
        Some("board") => Some(View::Board),
        Some(other) => return Err(anyhow!("`view` is cards, board or table, not `{other}`")),
    };
    settings.projects_view = match text(root, "projects_view")?.as_deref() {
        None => None,
        Some("rows") => Some(ProjectsView::Rows),
        Some("cards") => Some(ProjectsView::Cards),
        Some("board") => Some(ProjectsView::Board),
        Some(other) => {
            return Err(anyhow!(
                "`projects_view` is rows, cards or board, not `{other}`"
            ));
        }
    };
    settings.statuses = names(root, "statuses")?
        .map(|list| Statuses::new(list).map_err(|m| anyhow!("`statuses` {m}")))
        .transpose()?;
    settings.piece_word = root
        .get("piece_word")
        .map(|item| Word::parse(item).map_err(|m| anyhow!("`piece_word` {m}")))
        .transpose()?;
    settings.manifests = names(root, "manifests")?.map(check_manifests).transpose()?;
    if let Some(item) = root.get("build") {
        let build = item
            .as_table_like()
            .ok_or_else(|| anyhow!("`build` must be a table"))?;
        settings.build = BuildConfig {
            format: text(build, "format")?
                .map(|f| OutputFormat::parse(&f).map_err(|m| anyhow!("`build.format`: {m}")))
                .transpose()?,
            output: text(build, "output")?.map(PathBuf::from),
            todos: flag(build, "todos").context("in [build]")?,
        };
        unknown(
            build,
            "build.",
            &["format", "output", "todos"],
            &mut settings.warnings,
        );
    }
    if let Some(item) = root.get("volksbuch") {
        let table = item
            .as_table_like()
            .ok_or_else(|| anyhow!("`volksbuch` must be a table"))?;
        settings.volksbuch = Personal::parse(table).context("in [volksbuch]")?;
    }
    let mut known = vec![
        "editor",
        "view",
        "projects_view",
        "author",
        "ideas",
        "format",
        "statuses",
        "piece_word",
        "manifests",
        "build",
        "volksbuch",
    ];
    known.extend(NAME_KEYS);
    unknown(root, "", &known, &mut settings.warnings);
    Ok(settings)
}

/// A typo shouldn't pass unnoticed, nor should it stop `bart` working.
fn unknown(table: &dyn TableLike, prefix: &str, known: &[&str], warnings: &mut Vec<String>) {
    for (key, _) in table.iter() {
        if !known.contains(&key) {
            warnings.push(format!("unknown setting `{prefix}{key}` in the config"));
        }
    }
}

/// Writes the example config, unless there's a file already. Returns where.
pub fn create(path: &Path) -> Result<()> {
    if let Some(folder) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(folder)
            .with_context(|| format!("cannot create {}", folder.display()))?;
    }
    use std::io::Write;
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut file| file.write_all(EXAMPLE.as_bytes()))
        .with_context(|| format!("cannot create {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_example_loads_without_warnings() {
        let settings = parse(EXAMPLE).unwrap();
        assert!(settings.warnings.is_empty(), "{:?}", settings.warnings);
        assert_eq!(settings.statuses, Some(Statuses::default()));
    }

    #[test]
    fn reads_each_setting_and_warns_about_typos() {
        let settings = parse(
            "editor = \"emacs -nw\"\nview = \"cards\"\nprojects_view = \"rows\"\nauthor = \"A\"\nedtior = 1\n\
             [build]\nformat = \"docx\"\n",
        )
        .unwrap();
        assert_eq!(settings.editor.as_deref(), Some("emacs -nw"));
        assert_eq!(settings.view, Some(View::Cards));
        assert_eq!(settings.projects_view, Some(ProjectsView::Rows));
        assert_eq!(settings.build.format, Some(OutputFormat::Docx));
        assert_eq!(
            settings.warnings,
            ["unknown setting `edtior` in the config"]
        );
    }

    #[test]
    fn either_view_can_be_a_board() {
        let settings = parse("view = \"board\"\nprojects_view = \"board\"\n").unwrap();
        assert_eq!(settings.view, Some(View::Board));
        assert_eq!(settings.projects_view, Some(ProjectsView::Board));
    }

    #[test]
    fn wrong_values_are_errors() {
        for bad in [
            "editor = 3",
            "editor = \"\"",
            "view = \"grid\"",
            "projects_view = \"table\"",
            "statuses = []",
            "piece_word = \"files\"",
            "manifests = []",
            "ideas = \"writing/ideas\"",
            "manifests = [\"a/b.toml\"]",
            "statuses = \"done\"",
            "notes_file = \"notes/all.adoc\"",
            "notes_file = \"notes.txt\"",
            "sketches_dir = \"../elsewhere\"",
            "[build]\nformat = \"epub\"",
            "[build]\ntodos = \"yes\"",
            "[volksbuch]\ncss = [\"a.css\"]",
            "[volksbuch]\nflip = \"up\"",
            "editor = ",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
    }
}
