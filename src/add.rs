//! Adding pieces: new files, or ones that are already there.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::diff::normalize;
use crate::history;
use crate::manifest::{Part, Place, manifest_path, manifests_in, with_piece};
use crate::project::Project;
use crate::write::{SIDE_FILE_MARKER, WriteOutcome, find_editor_lock, update_file};

#[derive(Debug)]
pub struct Added {
    /// The pieces, in the order they were given.
    pub pieces: Vec<AddedPiece>,
    /// The write to the manifest.
    pub outcome: WriteOutcome,
    /// Why the progress log couldn't be written, if it couldn't.
    pub warning: Option<String>,
}

#[derive(Debug)]
pub struct AddedPiece {
    /// The manifest entry.
    pub file: String,
    /// Whether the file was made. `false` means it was there, and wasn't changed.
    pub created: bool,
}

/// A piece that can be added, before anything has been written.
struct Planned {
    path: PathBuf,
    file: String,
    /// What to put in the file, if it has to be made.
    contents: Option<String>,
}

/// Lists `targets`, paths as typed in `cwd`, as pieces, one after another from `place`: in the
/// same list as the piece that names, or else in `part`'s. A file that isn't there is created
/// with `title` (or one made from its name) and empty metadata entries. If any of them can't be
/// added, none are.
pub fn add(
    project: &mut Project,
    targets: &[impl AsRef<str>],
    title: Option<&str>,
    place: Place,
    part: Part,
    cwd: &Path,
) -> Result<Added> {
    let mut planned: Vec<Planned> = Vec::new();
    for target in targets {
        let piece = plan(project, target.as_ref(), title, cwd)?;
        if planned.iter().any(|p| same_file(&p.path, &piece.path)) {
            bail!("{} is given more than once", piece.file);
        }
        planned.push(piece);
    }

    let mut made: Vec<&Path> = Vec::new();
    let outcome = write_all(project, &planned, place, part, &mut made);
    let outcome = match outcome {
        Ok(outcome) => outcome,
        Err(e) => {
            // Take back the files made a moment ago, so the command can simply be run again.
            for path in made {
                let _ = fs::remove_file(path);
            }
            return Err(e);
        }
    };
    *project = Project::load(&project.root)?;
    // So that what gets written from here on counts as progress. The pieces are added either way.
    let warning = history::record(project).err().map(|e| e.to_string());
    let pieces = planned
        .into_iter()
        .map(|p| AddedPiece {
            created: p.contents.is_some(),
            file: p.file,
        })
        .collect();
    Ok(Added {
        pieces,
        outcome,
        warning,
    })
}

/// Checks that `target` can be added, without writing anything.
fn plan(project: &Project, target: &str, title: Option<&str>, cwd: &Path) -> Result<Planned> {
    let format = project.format();
    let extension = format.extensions()[0];
    let (path, file) = piece_path(project, target, cwd, extension)?;
    let notes = project.manifest.notes_file();
    if path.file_name().is_some_and(|n| n == notes) {
        bail!(
            "{notes} is the project's notes file, not {}",
            project.manifest.piece_word.a()
        );
    }
    let listed = project.pieces.iter().any(|p| same_file(&p.path, &path));
    if listed || project.manifest.lists(&file) {
        bail!("{file} is already {}", project.manifest.piece_word.a());
    }

    if path.symlink_metadata().is_ok() {
        if !path.is_file() {
            bail!("{file} is not a file");
        }
        if title.is_some() {
            bail!("{file} already exists, so --title would mean editing it");
        }
        return Ok(Planned {
            path,
            file,
            contents: None,
        });
    }
    // `bart add notes.txt` shouldn't make `notes.txt.adoc` beside the file that was meant.
    if cwd.join(target).is_file() {
        bail!("{target} is not an {} file", format.label());
    }
    if let Some(lock) = find_editor_lock(&path) {
        bail!(
            "{file} is open in an editor ({}). Save it or close it, then add it again.",
            lock.display()
        );
    }
    let title = match title.map(str::trim) {
        Some(t) if t.contains(char::is_control) => bail!("a title is a single line"),
        Some(t) if !t.is_empty() => t.to_string(),
        _ => title_from(&path),
    };
    let contents = Some(format.new_piece(&title));
    Ok(Planned {
        path,
        file,
        contents,
    })
}

/// Makes the files that aren't there, noting each in `made`, then lists every piece in one
/// write to the manifest.
fn write_all<'a>(
    project: &Project,
    planned: &'a [Planned],
    place: Place,
    part: Part,
    made: &mut Vec<&'a Path>,
) -> Result<WriteOutcome> {
    for piece in planned {
        if let Some(contents) = &piece.contents {
            create(&piece.path, contents)?;
            made.push(&piece.path);
        }
    }
    let manifest = manifest_path(&project.root);
    let outcome = update_file(&project.root, &manifest, |src| {
        let mut text = src.to_string();
        let mut place = place;
        for piece in planned {
            text = with_piece(&text, &piece.file, place, part)?;
            place = Place::After(&piece.file);
        }
        Ok(text)
    })?;
    Ok(outcome)
}

/// Whether two paths are the same, or lead to the same existing file.
fn same_file(a: &Path, b: &Path) -> bool {
    a == b
        || a.canonicalize()
            .is_ok_and(|a| b.canonicalize().is_ok_and(|b| a == b))
}

/// Where `target`, as typed in `cwd`, puts a piece: its absolute path and manifest entry. A name
/// without a source extension gets `extension`.
pub(crate) fn piece_path(
    project: &Project,
    target: &str,
    cwd: &Path,
    extension: &str,
) -> Result<(PathBuf, String)> {
    let root = normalize(&project.root).context("bad project path")?;
    let target = target.trim();
    if target.is_empty() {
        bail!("the file name is empty");
    }
    let mut path = normalize(&cwd.join(target)).context("the path leaves the file system")?;
    let known = project.format().extensions();
    if path
        .extension()
        .is_none_or(|e| !known.iter().any(|k| e == *k))
    {
        // `02.the-house` is a name with a dot in it, not an extension.
        let mut name = path
            .file_name()
            .context("there is no file name")?
            .to_owned();
        name.push(".");
        name.push(extension);
        path.set_file_name(name);
    }
    let Ok(inside) = path.strip_prefix(&root) else {
        bail!("{} is outside the project", path.display());
    };
    let parts: Vec<_> = inside
        .components()
        .map(|c| match c {
            Component::Normal(part) => part.to_str().context("the name is not valid UTF-8"),
            _ => bail!("{} is not a path inside the project", inside.display()),
        })
        .collect::<Result<_>>()?;
    let entry = parts.join("/");
    if parts.iter().any(|p| p.starts_with('.') || *p == "build")
        || entry.contains(&format!(".{SIDE_FILE_MARKER}."))
    {
        bail!(
            "{entry} is somewhere bart doesn't keep {}",
            project.manifest.piece_word.many
        );
    }
    let mut folder = path.parent();
    while let Some(dir) = folder.filter(|d| *d != root) {
        if !manifests_in(dir).is_empty() {
            bail!("{entry} is inside another project");
        }
        folder = dir.parent();
    }
    Ok((path, entry))
}

/// `05-the-flood.adoc` → `The flood`
fn title_from(path: &Path) -> String {
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    // A leading number is there to sort the files, unless it's the whole name.
    let name = stem.trim_start_matches(|c: char| c.is_ascii_digit() || "-_. ".contains(c));
    let name = if name.is_empty() { &stem } else { name };
    let words = name.replace(['-', '_'], " ");
    let mut chars = words.trim().chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => stem.into_owned(),
    }
}

/// Creates `path` and any folders above it, failing if it exists.
fn create(path: &Path, contents: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .and_then(|mut f| f.write_all(contents.as_bytes()))
        .with_context(|| format!("cannot create {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_come_from_the_file_name() {
        let title = |name: &str| title_from(Path::new(name));
        assert_eq!(title("05-the-flood.adoc"), "The flood");
        assert_eq!(title("parts/low_tide.adoc"), "Low tide");
        assert_eq!(title("1984.adoc"), "1984");
    }
}
