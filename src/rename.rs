//! Renaming, moving or shelving a piece: the file, the manifest and the `include::` lines that point at it.
//!
//! All the new contents are worked out first. If any file that has to change is open in an
//! editor, nothing is changed: a side file would leave the project pointing at both names. If a
//! write fails part way, what was done is undone.

use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::add::piece_path;
use crate::diff::normalize;
use crate::format::Format;
use crate::history;
use crate::manifest::{manifest_path, manifests_in, renamed, without_piece};
use crate::notes;
use crate::project::Project;
use crate::workspace;
use crate::write::{
    ProjectLock, SIDE_FILE_MARKER, atomic_write, blocking_lock, check_writable, has_side_file,
};

#[derive(Debug)]
pub struct Renamed {
    /// The manifest entries, before and after.
    pub old: String,
    pub new: String,
    /// Files whose `include::` lines or to-dos changed, relative to the project root.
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
    let from = normalize(&root.join(&old)).with_context(|| {
        format!(
            "the {}'s path leaves the file system",
            project.manifest.piece_word.one
        )
    })?;
    if !from.is_file() {
        bail!("{old} is missing, so there is nothing to rename");
    }
    let (to, new) = destination(project, &from, target, cwd)?;
    let (updated, mut warnings) = relocate(project, &old, &from, &to, |manifest| {
        renamed(manifest, &old, &new)
    })?;
    log_rename(&root, &old, &new, &mut warnings);
    *project = Project::load(&root)?;
    Ok(Renamed {
        old,
        new,
        updated,
        warnings,
    })
}

/// Takes piece `index` out of the manifest and moves its file into `sketches/`, keeping the
/// includes that point at it working. Nothing is deleted or overwritten.
pub fn shelve(project: &mut Project, index: usize) -> Result<Renamed> {
    let root = project.root.clone();
    let _lock = ProjectLock::acquire(&root)?;
    let old = project.pieces[index].file.clone();
    let from = normalize(&root.join(&old)).with_context(|| {
        format!(
            "the {}'s path leaves the file system",
            project.manifest.piece_word.one
        )
    })?;
    if !from.is_file() {
        bail!("{old} is missing, so there is nothing to move");
    }
    let name = from.file_name().and_then(|n| n.to_str());
    let name = name.with_context(|| {
        format!(
            "the {}'s name is not valid UTF-8",
            project.manifest.piece_word.one
        )
    })?;
    let sketches = project.manifest.sketches_dir();
    let new = format!("{sketches}/{name}");
    let to = normalize(&root.join(&new)).context("bad project path")?;
    if to == from {
        bail!("{old} is already in {sketches}/");
    }
    if to.symlink_metadata().is_ok() {
        let word = &project.manifest.piece_word.one;
        bail!("{new} already exists; rename the {word} first. Nothing was changed.");
    }
    let (updated, mut warnings) = relocate(project, &old, &from, &to, |manifest| {
        without_piece(manifest, &old)
    })?;
    log_rename(&root, &old, &new, &mut warnings);
    *project = Project::load(&root)?;
    Ok(Renamed {
        old,
        new,
        updated,
        warnings,
    })
}

/// Keeps the piece's history with it. The move stands even if this fails.
fn log_rename(root: &Path, old: &str, new: &str, warnings: &mut Vec<String>) {
    if let Err(e) = history::record_rename(root, old, new) {
        warnings.push(format!("the progress log wasn't updated: {e}"));
    }
}

/// The pieces that pull `file` in with an `include::` of their own.
pub fn included_by(project: &Project, file: &str) -> Vec<String> {
    let Some(wanted) = normalize(&project.root.join(file)) else {
        return Vec::new();
    };
    project
        .pieces
        .iter()
        .filter(|p| p.file != file)
        .filter(|p| {
            let folder = p.path.parent().unwrap_or(&project.root);
            fs::read_to_string(&p.path).is_ok_and(|text| {
                let targets = project.format().includes(&text);
                targets
                    .iter()
                    .any(|target| normalize(&folder.join(target)).is_some_and(|f| f == wanted))
            })
        })
        .map(|p| p.file.clone())
        .collect()
}

/// Moves `from` to `to`, rewriting the includes affected and the manifest. Returns the files
/// whose includes changed, and any warnings.
fn relocate(
    project: &Project,
    old: &str,
    from: &Path,
    to: &Path,
    edit_manifest: impl FnOnce(&str) -> Result<String, String>,
) -> Result<(Vec<String>, Vec<String>)> {
    let root = &project.root;
    let mut changes = Vec::new();
    let mut warnings = Vec::new();
    let moved_folder = from.parent() != to.parent();
    let mut sources = Vec::new();
    find_sources(root, project.format().extensions(), &mut sources);
    if !sources.iter().any(|s| s == from) {
        sources.push(from.to_path_buf());
    }
    for path in sources {
        let is_piece = path == from;
        let shown = relative(root, &path);
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if !is_piece => {
                warnings.push(format!("{shown} could not be read, so wasn't checked: {e}"));
                continue;
            }
            Err(e) => return Err(e).with_context(|| format!("cannot read {shown}")),
        };
        let mut after = retarget(
            project.format(),
            &text,
            &Move {
                from,
                to,
                file: &path,
                moved_folder,
            },
            &mut warnings,
            &shown,
        );
        if path == root.join(project.manifest.notes_file()) {
            let new = relative(root, to).replace('\\', "/");
            after = notes::retarget_todos(project, &after, old, &new);
        }
        if after != text {
            changes.push(Change {
                path: if is_piece { to.to_path_buf() } else { path },
                before: text,
                after,
            });
        }
    }
    let updated = changes.iter().map(|c| relative(root, &c.path)).collect();

    let manifest = manifest_path(root);
    let before = fs::read_to_string(&manifest).context("cannot read the manifest")?;
    let after = edit_manifest(&before).map_err(anyhow::Error::msg)?;
    changes.push(Change {
        path: manifest,
        before,
        after,
    });

    // Refuse before touching anything.
    let touched = changes
        .iter()
        .map(|c| if c.path == to { from } else { &c.path })
        .chain([from]);
    for path in touched.clone().filter(|path| *path != from) {
        check_writable(root, path)?;
    }
    // Moving a link is fine; rewriting what's in it isn't.
    if changes.iter().any(|c| c.path == to) {
        check_writable(root, from)?;
    }
    for path in touched {
        if let Some(lock) = blocking_lock(path) {
            bail!(
                "{} is open in an editor ({}). Close it and try again; nothing was changed.",
                relative(root, path),
                lock.display()
            );
        }
    }
    if has_side_file(from) {
        bail!("{old} has a side file waiting; reconcile it first. Nothing was changed.");
    }

    apply(from, to, &changes)?;
    Ok((updated, warnings))
}

/// The new absolute path and manifest entry.
fn destination(
    project: &Project,
    from: &Path,
    target: &str,
    cwd: &Path,
) -> Result<(PathBuf, String)> {
    let mut target = target.trim().to_string();
    if target.is_empty() {
        bail!("the new name is empty");
    }
    // A folder keeps the file name.
    if cwd.join(&target).is_dir() || target.ends_with('/') {
        let name = from.file_name().and_then(|n| n.to_str());
        let name = name.with_context(|| {
            format!(
                "the {}'s name is not valid UTF-8",
                project.manifest.piece_word.one
            )
        })?;
        target = format!("{}/{name}", target.trim_end_matches('/'));
    }
    let extension = from.extension().and_then(|e| e.to_str());
    let extension = extension.unwrap_or(project.format().extensions()[0]);
    let (to, entry) = piece_path(project, &target, cwd, extension)?;
    if to == from {
        bail!("{entry} is already its name");
    }
    // A change of case only finds the piece itself on a file system that ignores case.
    let same_file = to
        .canonicalize()
        .is_ok_and(|found| from.canonicalize().is_ok_and(|piece| found == piece));
    if to.symlink_metadata().is_ok() && !same_file {
        bail!("{entry} already exists");
    }
    if project.manifest.lists(&entry) {
        bail!("{entry} is already listed in the manifest");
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
        if manifests_in(&sub).is_empty() {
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
fn retarget(
    format: &dyn Format,
    text: &str,
    mv: &Move,
    warnings: &mut Vec<String>,
    shown: &str,
) -> String {
    let is_piece = mv.file == mv.from;
    let old_dir = mv.file.parent().unwrap_or(mv.file);
    let new_dir = if is_piece {
        mv.to.parent().unwrap_or(mv.to)
    } else {
        old_dir
    };
    let old_name = mv.from.file_name().unwrap_or_default().to_string_lossy();
    format.retarget_includes(text, &mut |target| {
        if target.contains("://") {
            return None;
        }
        if target.contains('{') {
            // Attributes aren't resolved here.
            if target.ends_with(&*old_name) || (is_piece && mv.moved_folder) {
                warnings.push(format!("{shown}: check `include::{target}[]` by hand"));
            }
            return None;
        }
        let found = normalize(&old_dir.join(target))?;
        let points_at_piece = found == mv.from;
        if !(points_at_piece || is_piece && mv.moved_folder) {
            return None;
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
        Some(new_target)
    })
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
    use crate::format::asciidoc::AsciiDoc;

    fn run(text: &str, from: &str, to: &str, file: &str) -> (String, Vec<String>) {
        let mut warnings = Vec::new();
        let (from, to, file) = (Path::new(from), Path::new(to), Path::new(file));
        let mv = Move {
            from,
            to,
            file,
            moved_folder: from.parent() != to.parent(),
        };
        (retarget(&AsciiDoc, text, &mv, &mut warnings, "x"), warnings)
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
