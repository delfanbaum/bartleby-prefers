//! Renaming or moving a piece: the file, the manifest and the `include::` lines that point at it.
//!
//! All the new contents are worked out first. If any file that has to change is open in an
//! editor, nothing is changed: a side file would leave the project pointing at both names. If a
//! write fails part way, what was done is undone.

use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::diff::normalize;
use crate::manifest::{MANIFEST_NAME, renamed};
use crate::project::Project;
use crate::workspace;
use crate::write::{ProjectLock, SIDE_FILE_MARKER, atomic_write, find_editor_lock, has_side_file};

#[derive(Debug)]
pub struct Renamed {
    /// The manifest entries, before and after.
    pub old: String,
    pub new: String,
    /// Files whose `include::` lines changed, relative to the project root.
    pub updated: Vec<String>,
    /// Includes that may need changing by hand.
    pub warnings: Vec<String>,
}

/// A file to rewrite: where it is once the piece has moved, and its text before and after.
struct Change {
    path: PathBuf,
    before: String,
    after: String,
}

/// Renames piece `index` to `target`, a path as typed in `cwd`. A folder keeps the file name,
/// and a name with no extension keeps the old one.
pub fn rename(project: &mut Project, index: usize, target: &str, cwd: &Path) -> Result<Renamed> {
    let root = project.root.clone();
    let _lock = ProjectLock::acquire(&root)?;
    let old = project.pieces[index].file.clone();
    let from = normalize(&root.join(&old)).context("the piece's path leaves the file system")?;
    if !from.is_file() {
        bail!("{old} is missing, so there is nothing to rename");
    }
    let (to, new) = destination(project, &from, target, cwd)?;

    let mut changes = Vec::new();
    let mut warnings = Vec::new();
    let moved_folder = from.parent() != to.parent();
    let mut sources = Vec::new();
    find_sources(&root, project.format().extensions(), &mut sources);
    if !sources.contains(&from) {
        sources.push(from.clone());
    }
    for path in sources {
        let is_piece = path == from;
        let shown = relative(&root, &path);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if !is_piece => {
                warnings.push(format!("{shown} could not be read, so wasn't checked: {e}"));
                continue;
            }
            Err(e) => return Err(e).with_context(|| format!("cannot read {shown}")),
        };
        let after = retarget(
            &text,
            &Move {
                from: &from,
                to: &to,
                file: &path,
                moved_folder,
            },
            &mut warnings,
            &shown,
        );
        if after != text {
            changes.push(Change {
                path: if is_piece { to.clone() } else { path },
                before: text,
                after,
            });
        }
    }

    let manifest = root.join(MANIFEST_NAME);
    let before = fs::read_to_string(&manifest).context("cannot read the manifest")?;
    let after = renamed(&before, &old, &new).map_err(anyhow::Error::msg)?;
    changes.push(Change {
        path: manifest,
        before,
        after,
    });

    // Refuse before touching anything.
    let touched = changes
        .iter()
        .map(|c| if c.path == to { &from } else { &c.path })
        .chain([&from]);
    for path in touched {
        if let Some(lock) = find_editor_lock(path) {
            bail!(
                "{} is open in an editor ({}). Close it and rename again; nothing was changed.",
                relative(&root, path),
                lock.display()
            );
        }
    }
    if has_side_file(&from) {
        bail!("{old} has a side file waiting; reconcile it first. Nothing was changed.");
    }

    apply(&from, &to, &changes)?;

    let updated = changes
        .iter()
        .filter(|c| c.path.file_name().is_none_or(|n| n != MANIFEST_NAME))
        .map(|c| relative(&root, &c.path))
        .collect();
    *project = Project::load(&root)?;
    Ok(Renamed {
        old,
        new,
        updated,
        warnings,
    })
}

/// The new absolute path and manifest entry.
fn destination(
    project: &Project,
    from: &Path,
    target: &str,
    cwd: &Path,
) -> Result<(PathBuf, String)> {
    let root = normalize(&project.root).context("bad project path")?;
    let target = target.trim();
    if target.is_empty() {
        bail!("the new name is empty");
    }
    let mut to = normalize(&cwd.join(target)).context("the new path leaves the file system")?;
    if to.is_dir() || target.ends_with('/') {
        to.push(from.file_name().context("the piece has no file name")?);
    } else if to.extension().is_none_or(|e| {
        !project
            .format()
            .extensions()
            .iter()
            .any(|known| e == *known)
    }) {
        // `02.the-house` is a name with a dot in it, not an extension.
        if let Some(ext) = from.extension() {
            let mut name = to
                .file_name()
                .context("the new name has no file name")?
                .to_owned();
            name.push(".");
            name.push(ext);
            to.set_file_name(name);
        }
    }
    let Ok(inside) = to.strip_prefix(&root) else {
        bail!("{} is outside the project", to.display());
    };
    let parts: Vec<_> = inside
        .components()
        .map(|c| match c {
            Component::Normal(part) => part.to_str().context("the new name is not valid UTF-8"),
            _ => bail!("{} is not a path inside the project", inside.display()),
        })
        .collect::<Result<_>>()?;
    let entry = parts.join("/");
    if to == from {
        bail!("{entry} is already its name");
    }
    if parts.iter().any(|p| p.starts_with('.') || *p == "build")
        || entry.contains(&format!(".{SIDE_FILE_MARKER}."))
    {
        bail!("{entry} is somewhere bart doesn't keep pieces");
    }
    let mut folder = to.parent();
    while let Some(dir) = folder.filter(|d| *d != root) {
        if dir.join(MANIFEST_NAME).is_file() {
            bail!("{entry} is inside another project");
        }
        folder = dir.parent();
    }
    // A change of case only finds the piece itself on a file system that ignores case.
    let same_file = to
        .canonicalize()
        .is_ok_and(|found| from.canonicalize().is_ok_and(|piece| found == piece));
    if to.symlink_metadata().is_ok() && !same_file {
        bail!("{entry} already exists");
    }
    if project.manifest.pieces.contains(&entry) {
        bail!("{entry} is already listed under `pieces`");
    }
    Ok((to, entry))
}

/// Source files in the project, including `sketches/` and the like, but not side files, hidden
/// folders, `build/` or other projects.
fn find_sources(dir: &Path, extensions: &[&str], found: &mut Vec<PathBuf>) {
    let marker = format!(".{SIDE_FILE_MARKER}.");
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().unwrap_or_default().to_string_lossy();
            !name.starts_with('.') && !name.contains(&marker) && p.is_file()
        })
        .filter(|p| {
            p.extension()
                .is_some_and(|e| extensions.iter().any(|known| e == *known))
        })
        .collect();
    files.sort();
    found.extend(files.iter().filter_map(|p| normalize(p)));
    for sub in workspace::subfolders(dir) {
        if !sub.join(MANIFEST_NAME).is_file() {
            find_sources(&sub, extensions, found);
        }
    }
}

struct Move<'a> {
    from: &'a Path,
    to: &'a Path,
    /// The file whose text is being rewritten, at its old path.
    file: &'a Path,
    moved_folder: bool,
}

/// Returns `text` with its include targets still pointing where they did. Only targets change.
fn retarget(text: &str, mv: &Move, warnings: &mut Vec<String>, shown: &str) -> String {
    let is_piece = mv.file == mv.from;
    let old_dir = mv.file.parent().unwrap_or(mv.file);
    let new_dir = if is_piece {
        mv.to.parent().unwrap_or(mv.to)
    } else {
        old_dir
    };
    let old_name = mv.from.file_name().unwrap_or_default().to_string_lossy();
    text.split_inclusive('\n')
        .map(|line| {
            let Some((target, rest)) = line
                .strip_prefix("include::")
                .and_then(|l| l.split_once('['))
            else {
                return line.to_string();
            };
            if target.contains("://") {
                return line.to_string();
            }
            if target.contains('{') {
                // Attributes aren't resolved here.
                if target.ends_with(&*old_name) || (is_piece && mv.moved_folder) {
                    warnings.push(format!("{shown}: check `include::{target}[]` by hand"));
                }
                return line.to_string();
            }
            let Some(found) = normalize(&old_dir.join(target)) else {
                return line.to_string();
            };
            let points_at_piece = found == mv.from;
            if !(points_at_piece || is_piece && mv.moved_folder) {
                return line.to_string();
            }
            let wanted = if points_at_piece { mv.to } else { &found };
            let new_target = if Path::new(target).is_absolute() {
                wanted.to_path_buf()
            } else {
                relative_from(new_dir, wanted)
            };
            let mut new_target = new_target.to_string_lossy().replace('\\', "/");
            if target.starts_with("./") && !new_target.starts_with("../") {
                new_target.insert_str(0, "./");
            }
            format!("include::{new_target}[{rest}")
        })
        .collect()
}

/// The path that leads from the folder `dir` to `path`. Both are absolute and normalized.
fn relative_from(dir: &Path, path: &Path) -> PathBuf {
    let common = dir
        .components()
        .zip(path.components())
        .take_while(|(a, b)| a == b)
        .count();
    let up = dir.components().skip(common).map(|_| Component::ParentDir);
    up.chain(path.components().skip(common)).collect()
}

/// Moves the piece and writes the changes, undoing all of it if any step fails.
fn apply(from: &Path, to: &Path, changes: &[Change]) -> Result<()> {
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("cannot create {}", parent.display()))?;
    }
    fs::rename(from, to).with_context(|| format!("cannot rename {}", from.display()))?;
    for (done, change) in changes.iter().enumerate() {
        if let Err(e) = atomic_write(&change.path, change.after.as_bytes(), Some(&change.path)) {
            let mut stuck = Vec::new();
            for undo in &changes[..done] {
                if atomic_write(&undo.path, undo.before.as_bytes(), Some(&undo.path)).is_err() {
                    stuck.push(undo.path.display().to_string());
                }
            }
            if fs::rename(to, from).is_err() {
                stuck.push(to.display().to_string());
            }
            if stuck.is_empty() {
                bail!("{e}. Nothing was changed.");
            }
            bail!("{e}. Could not undo the changes to: {}", stuck.join(", "));
        }
    }
    Ok(())
}

fn relative(root: &Path, path: &Path) -> String {
    let root = normalize(root).unwrap_or_else(|| root.to_path_buf());
    path.strip_prefix(&root)
        .unwrap_or(path)
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(text: &str, from: &str, to: &str, file: &str) -> (String, Vec<String>) {
        let mut warnings = Vec::new();
        let (from, to, file) = (Path::new(from), Path::new(to), Path::new(file));
        let mv = Move {
            from,
            to,
            file,
            moved_folder: from.parent() != to.parent(),
        };
        (retarget(text, &mv, &mut warnings, "x"), warnings)
    }

    #[test]
    fn retargets_includes_of_the_piece() {
        let text = "include::../a.adoc[leveloffset=+1]\r\n// include::../a.adoc[]\n\
                    include::other.adoc[]\ninclude::{dir}/a.adoc[]";
        let (out, warnings) = run(text, "/p/a.adoc", "/p/parts/b.adoc", "/p/s/x.adoc");
        assert_eq!(out, text.replacen("../a.adoc", "../parts/b.adoc", 1));
        assert_eq!(warnings.len(), 1);
    }

    #[test]
    fn a_moved_piece_keeps_reaching_what_it_included() {
        let text = "include::./bits/one.adoc[]\ninclude::../shared.adoc[]\n";
        let (out, _) = run(text, "/p/a.adoc", "/p/parts/a.adoc", "/p/a.adoc");
        assert_eq!(
            out,
            "include::../bits/one.adoc[]\ninclude::../../shared.adoc[]\n"
        );
        // Renamed in place, nothing it includes moves.
        let (out, _) = run(text, "/p/a.adoc", "/p/b.adoc", "/p/a.adoc");
        assert_eq!(out, text);
    }
}
