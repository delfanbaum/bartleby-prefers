//! Ideas: things to write that aren't projects or pieces yet, one file each, in the folder named
//! by `ideas` in the global config.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use jiff::civil::Date;
use serde::Serialize;

use crate::add;
use crate::format::{self, Format, MetaKey};
use crate::manifest::{Part, Place};
use crate::project::Project;
use crate::settings;
use crate::write::{
    ProjectLock, SIDE_FILE_MARKER, WriteOutcome, atomic_write, find_editor_lock, update_file,
};

/// Where retired ideas go, inside the ideas folder.
const RETIRED: &str = "dead-letters";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Idea {
    /// The file's path inside the ideas folder.
    pub file: String,
    #[serde(skip)]
    pub path: PathBuf,
    pub title: String,
    /// The day `bart` last changed it, if it says.
    #[serde(serialize_with = "as_text")]
    pub updated: Option<Date>,
    pub retired: bool,
}

fn as_text<S: serde::Serializer>(day: &Option<Date>, serializer: S) -> Result<S::Ok, S::Error> {
    day.map(|d| d.to_string()).serialize(serializer)
}

/// What an idea becomes in a project.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Becomes {
    /// A piece, listed last.
    Piece,
    /// Raw material, in the sketches folder.
    Sketch,
}

/// An idea that's now part of a project.
#[derive(Debug)]
pub struct Started {
    /// Where it is, relative to the project.
    pub file: String,
    /// The write to the manifest, for a piece.
    pub manifest: Option<WriteOutcome>,
}

/// The ideas folder, which needn't exist yet.
pub fn folder() -> Result<PathBuf> {
    if let Some(folder) = &settings::get().ideas {
        return Ok(folder.clone());
    }
    let config = match &settings::get().path {
        Some(path) => path.display().to_string(),
        None => "your config".to_string(),
    };
    bail!("there's no ideas folder: add a line such as `ideas = \"~/writing/ideas\"` to {config}")
}

/// The format new ideas are written in.
fn new_format() -> Result<&'static dyn Format> {
    format::by_name(settings::get().format.as_deref()).map_err(anyhow::Error::msg)
}

/// The format of an idea, by its file's extension.
pub fn format_of(path: &Path) -> Option<&'static dyn Format> {
    let name = path.file_name()?.to_str()?;
    format::ALL
        .into_iter()
        .find(|f| format::is_source(*f, name))
}

/// `Tide tables!` → `tide-tables`
fn slug(title: &str) -> String {
    title
        .to_lowercase()
        .replace(['\'', '’'], "")
        .split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

/// Writes a new idea, and says where.
pub fn create(title: &str, text: &str, today: Date) -> Result<PathBuf> {
    let folder = folder()?;
    let title = title.trim();
    if title.contains(char::is_control) {
        bail!("a title is a single line");
    }
    let name = slug(title);
    if name.is_empty() {
        bail!("an idea needs a title with a letter or number in it");
    }
    let format = new_format()?;
    let path = folder.join(format!("{name}.{}", format.extensions()[0]));
    fs::create_dir_all(&folder).with_context(|| format!("cannot create {}", folder.display()))?;
    if path.symlink_metadata().is_ok() {
        bail!(
            "there's already an idea in {}; `bart idea add {name} \"...\"` adds to it",
            path.display()
        );
    }
    write_new(
        &path,
        &format.new_idea(title, &today.to_string(), text.trim()),
    )?;
    Ok(path)
}

fn write_new(path: &Path, contents: &str) -> Result<()> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut file| file.write_all(contents.as_bytes()))
        .with_context(|| format!("cannot create {}", path.display()))
}

/// Every idea, the most recently updated first. Those without a date come last.
pub fn list(with_retired: bool) -> Result<Vec<Idea>> {
    let folder = folder()?;
    let mut ideas = Vec::new();
    read_folder(&folder, "", false, &mut ideas)?;
    if with_retired {
        read_folder(&folder.join(RETIRED), RETIRED, true, &mut ideas)?;
    }
    ideas.sort_by(|a, b| {
        (a.retired, b.updated, a.title.to_lowercase()).cmp(&(
            b.retired,
            a.updated,
            b.title.to_lowercase(),
        ))
    });
    Ok(ideas)
}

fn read_folder(folder: &Path, prefix: &str, retired: bool, ideas: &mut Vec<Idea>) -> Result<()> {
    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", folder.display())),
    };
    for entry in entries {
        let path = entry?.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let skip = name.starts_with(['.', '_'])
            || name.contains(&format!(".{SIDE_FILE_MARKER}."))
            || !path.is_file();
        let Some(format) = format_of(&path).filter(|_| !skip) else {
            continue;
        };
        // One that can't be read is still listed, under its file name.
        let source = fs::read_to_string(&path).unwrap_or_default();
        let title = format.quick_title(&source).unwrap_or_else(|| {
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        });
        let file = match prefix {
            "" => name.to_string(),
            _ => format!("{prefix}/{name}"),
        };
        ideas.push(Idea {
            file,
            title,
            updated: format.updated(&source).and_then(|d| d.parse().ok()),
            retired,
            path,
        });
    }
    Ok(())
}

/// The idea called `name`: by its file name, with or without the extension, or its title.
pub fn find(name: &str) -> Result<Idea> {
    let ideas = list(false)?;
    let stem = |idea: &Idea| {
        idea.path
            .file_stem()
            .is_some_and(|s| s.to_string_lossy() == name)
    };
    let mut found: Vec<&Idea> = ideas.iter().filter(|i| i.file == name).collect();
    if found.is_empty() {
        found = ideas.iter().filter(|i| stem(i)).collect();
    }
    if found.is_empty() {
        let wanted = name.to_lowercase();
        found = ideas
            .iter()
            .filter(|i| i.title.to_lowercase() == wanted)
            .collect();
    }
    match found[..] {
        [idea] => Ok(idea.clone()),
        [] => bail!("there's no idea called {name}; `bart idea list` shows them"),
        _ => {
            let files: Vec<&str> = found.iter().map(|i| i.file.as_str()).collect();
            bail!("{name} could be {}", files.join(" or "))
        }
    }
}

/// Adds a paragraph to an idea.
pub fn append(idea: &Idea, text: &str, today: Date) -> Result<WriteOutcome> {
    let text = text.trim();
    if text.is_empty() {
        bail!("there's nothing to add");
    }
    let format = format_of(&idea.path).context("that isn't an idea")?;
    let outcome = update_file(&folder()?, &idea.path, |source| {
        let source = format.set_updated(source, &today.to_string())?;
        let newline = if source.contains("\r\n") {
            "\r\n"
        } else {
            "\n"
        };
        Ok(format!(
            "{}{newline}{newline}{text}{newline}",
            source.trim_end()
        ))
    })?;
    Ok(outcome)
}

/// Whether `path` is an idea, retired or not.
pub fn contains(path: &Path) -> bool {
    let Ok(folder) = folder().and_then(|f| Ok(f.canonicalize()?)) else {
        return false;
    };
    format_of(path).is_some() && path.canonicalize().is_ok_and(|p| p.starts_with(folder))
}

/// Dates an idea that was changed in the editor.
pub fn touch(path: &Path, today: Date) -> Result<()> {
    let format = format_of(path).context("that isn't an idea")?;
    let source =
        fs::read_to_string(path).with_context(|| format!("cannot read {}", path.display()))?;
    let dated = format
        .set_updated(&source, &today.to_string())
        .map_err(anyhow::Error::msg)?;
    // An editor that's still open elsewhere keeps its say.
    if dated != source && find_editor_lock(path).is_none() {
        let _lock = ProjectLock::acquire(&folder()?)?;
        atomic_write(path, dated.as_bytes(), Some(path))?;
    }
    Ok(())
}

/// Fails if moving the idea would leave an editor holding the file that's gone.
pub fn check_closed(idea: &Idea) -> Result<()> {
    if let Some(lock) = find_editor_lock(&idea.path) {
        bail!(
            "{} is open in an editor ({}). Save it and close it first.",
            idea.file,
            lock.display()
        );
    }
    Ok(())
}

/// Puts an idea out of sight.
pub fn retire(idea: &Idea) -> Result<PathBuf> {
    check_closed(idea)?;
    let folder = folder()?;
    let _lock = ProjectLock::acquire(&folder)?;
    let retired = folder.join(RETIRED);
    fs::create_dir_all(&retired).with_context(|| format!("cannot create {}", retired.display()))?;
    let to = retired.join(&idea.file);
    if to.symlink_metadata().is_ok() {
        bail!("there's already a {}", to.display());
    }
    fs::rename(&idea.path, &to).with_context(|| format!("cannot move {}", idea.file))?;
    Ok(to)
}

/// Brings a retired idea back among the rest.
pub fn revive(idea: &Idea) -> Result<PathBuf> {
    check_closed(idea)?;
    let folder = folder()?;
    let _lock = ProjectLock::acquire(&folder)?;
    let name = idea.path.file_name().context("there is no file name")?;
    let to = folder.join(name);
    if to.symlink_metadata().is_ok() {
        bail!("there's already a {}", to.display());
    }
    fs::rename(&idea.path, &to).with_context(|| format!("cannot move {}", idea.file))?;
    Ok(to)
}

/// Moves an idea into `project`. Its date stays behind.
pub fn start(project: &mut Project, idea: &Idea, becomes: Becomes) -> Result<Started> {
    check_closed(idea)?;
    let format = format_of(&idea.path).context("that isn't an idea")?;
    let source = fs::read_to_string(&idea.path)
        .with_context(|| format!("cannot read {}", idea.path.display()))?;
    let mut contents = format.remove_updated(&source);
    let name = idea.path.file_name().context("there is no file name")?;
    let dir = match becomes {
        Becomes::Piece => {
            if format.name() != project.format().name() {
                bail!(
                    "{} is {}, and the project is {}; it can go into the sketches instead",
                    idea.file,
                    format.label(),
                    project.format().label()
                );
            }
            contents = format.scaffold_metadata(&contents, &MetaKey::ALL);
            project.root.clone()
        }
        Becomes::Sketch => project.root.join(project.manifest.sketches_dir()),
    };
    fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let to = dir.join(name);
    if to.symlink_metadata().is_ok() {
        bail!("there's already a {}", to.display());
    }
    let file = to
        .strip_prefix(&project.root)
        .unwrap_or(&to)
        .display()
        .to_string();
    write_new(&to, &contents)?;
    let manifest = match becomes {
        Becomes::Sketch => None,
        Becomes::Piece => {
            let target = to.display().to_string();
            let root = project.root.clone();
            let end = Place::At(project.range(Part::Body).len());
            match add::add(project, &[target], None, end, Part::Body, &root) {
                Ok(added) => Some(added.outcome),
                Err(e) => {
                    let _ = fs::remove_file(&to);
                    return Err(e);
                }
            }
        }
    };
    fs::remove_file(&idea.path)
        .with_context(|| format!("{file} is made, but {} is still there", idea.file))?;
    Ok(Started { file, manifest })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_named_from_the_title() {
        assert_eq!(slug("Tide tables!"), "tide-tables");
        assert_eq!(slug("  The ferryman's  wife "), "the-ferrymans-wife");
        assert_eq!(slug("Été, 1984"), "été-1984");
        assert_eq!(slug("../.."), "");
    }

    #[test]
    fn the_date_goes_in_and_comes_out() {
        for format in format::ALL {
            let idea = format.new_idea("Tides", "2026-12-31", "Who printed them?");
            assert_eq!(format.quick_title(&idea).as_deref(), Some("Tides"));
            assert_eq!(format.updated(&idea).as_deref(), Some("2026-12-31"));
            let later = format.set_updated(&idea, "2027-01-02").unwrap();
            assert_eq!(format.updated(&later).as_deref(), Some("2027-01-02"));
            let without = format.remove_updated(&later);
            assert_eq!(format.updated(&without), None, "{without}");
            assert!(without.contains("Who printed them?"), "{without}");
        }
    }
}
