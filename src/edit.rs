//! Changes to pieces and projects. Every change goes through `write::update_file`.

use anyhow::Result as AnyResult;

use crate::format::MetaKey;
use crate::manifest::{Place, manifest_path, reordered, with_excluded, with_value, without_piece};
use crate::notes::{self, Note};
use crate::project::Project;
use crate::status::Statuses;
use crate::workspace;
use crate::write::{WriteError, WriteOutcome, update_file};

/// Validates and normalizes a value for `key`.
pub fn normalize(key: MetaKey, value: &str, statuses: &Statuses) -> Result<String, String> {
    let v = value.trim();
    match key {
        MetaKey::Status => statuses
            .parse(v)
            .map(str::to_string)
            .ok_or_else(|| format!("`{v}` is not a status (use {})", statuses.choices())),
        MetaKey::Target => v
            .replace([',', '_'], "")
            .parse::<u64>()
            .map(|n| n.to_string())
            .map_err(|_| format!("`{v}` is not a whole number")),
        MetaKey::Description => Ok(v.to_string()),
    }
}

/// Sets metadata keys on piece `index` in a single write, then reloads that piece. All values
/// are validated before anything is written.
pub fn set_meta(
    project: &mut Project,
    index: usize,
    changes: &[(MetaKey, &str)],
) -> Result<WriteOutcome, WriteError> {
    set_meta_scaffolded(project, index, false, changes)
}

/// Like `set_meta`; with `scaffold`, first adds any of the piece's keys that are missing, with
/// no value, so the values that follow overwrite them.
pub fn set_meta_scaffolded(
    project: &mut Project,
    index: usize,
    scaffold: bool,
    changes: &[(MetaKey, &str)],
) -> Result<WriteOutcome, WriteError> {
    let change = meta_change(project, scaffold, changes).map_err(WriteError::Transform)?;
    let path = project.pieces[index].path.clone();
    let outcome = update_file(&project.root, &path, change)?;
    project.reload_piece(index);
    Ok(outcome)
}

/// What `set_meta_scaffolded` does to a piece's text, for text that isn't in a file. All values
/// are validated here, before there's any text to change.
pub fn meta_change(
    project: &Project,
    scaffold: bool,
    changes: &[(MetaKey, &str)],
) -> Result<impl Fn(&str) -> Result<String, String> + use<>, String> {
    let changes = changes
        .iter()
        .map(|(k, v)| normalize(*k, v, &project.manifest.statuses).map(|v| (*k, v)))
        .collect::<Result<Vec<_>, _>>()?;
    let fmt = project.format();
    Ok(move |src: &str| {
        let start = if scaffold {
            fmt.scaffold_metadata(src, &MetaKey::ALL)
        } else {
            src.to_string()
        };
        changes
            .iter()
            .try_fold(start, |acc, (k, v)| fmt.set_metadata(&acc, *k, v))
    })
}

/// Adds a "next time" note about piece `index` to the project notes file, then
/// reloads that piece.
pub fn add_note(project: &mut Project, index: usize, note: &str) -> AnyResult<WriteOutcome> {
    let file = project.pieces[index].file.clone();
    let outcome = notes::add_next_note(project, Some(&file), note)?;
    project.reload_piece(index);
    Ok(outcome)
}

/// What came of clearing a note.
#[derive(Debug)]
pub enum Cleared {
    Written(WriteOutcome),
    /// There was no current note.
    Nothing,
    /// The note on disk isn't the one the writer was shown, so it was left as it is.
    Changed,
}

/// Clears the current note about piece `index`, keeping the earlier ones. The piece is read
/// again first, so that a note added elsewhere isn't cleared unseen.
pub fn clear_note(project: &mut Project, index: usize) -> AnyResult<Cleared> {
    notes::check_readable(project)?;
    let seen = Note::current(&project.pieces[index].notes).cloned();
    project.reload_piece(index);
    let now = Note::current(&project.pieces[index].notes);
    if now.is_none() {
        return Ok(Cleared::Nothing);
    }
    if now != seen.as_ref() {
        return Ok(Cleared::Changed);
    }
    add_note(project, index, Note::DONE).map(Cleared::Written)
}

/// Clears the project's current note. `project` is freshly loaded, and `seen` is the note the
/// writer was shown.
pub fn clear_project_note(project: &mut Project, seen: Option<&Note>) -> AnyResult<Cleared> {
    notes::check_readable(project)?;
    let now = Note::current(&project.notes);
    if now.is_none() {
        return Ok(Cleared::Nothing);
    }
    if now != seen {
        return Ok(Cleared::Changed);
    }
    add_project_note(project, Note::DONE).map(Cleared::Written)
}

/// Adds a dated note about the project as a whole to its notes file, then reloads the project.
pub fn add_project_note(project: &mut Project, note: &str) -> AnyResult<WriteOutcome> {
    let outcome = notes::add_next_note(project, None, note)?;
    *project = Project::load(&project.root)?;
    Ok(outcome)
}

/// Sets the project's own status, description or target in its manifest, in one write, then
/// reloads the project. All values are validated before anything is written.
pub fn set_project_meta(
    project: &mut Project,
    changes: &[(MetaKey, &str)],
) -> AnyResult<WriteOutcome> {
    let statuses = Statuses::of_projects();
    let changes = changes
        .iter()
        .map(|(k, v)| normalize(*k, v, &statuses).map(|v| (*k, v)))
        .collect::<Result<Vec<_>, _>>()
        .map_err(WriteError::Transform)?;
    let path = manifest_path(&project.root);
    let outcome = update_file(&project.root, &path, |src| {
        changes
            .iter()
            .try_fold(src.to_string(), |text, (key, new)| match key {
                MetaKey::Target => {
                    let target: i64 = new
                        .parse()
                        .map_err(|_| format!("`{new}` is too big a target"))?;
                    with_value(&text, key.name(), target)
                }
                MetaKey::Status | MetaKey::Description => {
                    with_value(&text, key.name(), new.as_str())
                }
            })
    })?;
    *project = Project::load(&project.root)?;
    Ok(outcome)
}

/// Why some dead letters can't be redelivered.
pub const IN_DEAD_LETTERS: &str =
    "it's in a dead-letters folder, so move it out of there to redeliver it";

/// Whether the project is a dead letter that `set_dead_letter` can bring back.
pub fn can_redeliver(project: &Project) -> bool {
    project.manifest.dead_letter && !workspace::in_dead_letters(&project.root)
}

/// Makes the project a dead letter, or an ordinary project again, in its manifest, then reloads
/// it.
pub fn set_dead_letter(project: &mut Project, dead: bool) -> AnyResult<WriteOutcome> {
    let path = manifest_path(&project.root);
    let was = project.manifest.dead_letter;
    let outcome = update_file(&project.root, &path, |src| {
        if was == dead {
            Ok(src.to_string())
        } else {
            with_value(src, "dead_letter", dead)
        }
    })?;
    *project = Project::load(&project.root)?;
    Ok(outcome)
}

/// Adds piece `index` to the manifest's `exclude` list, or removes it, in one write. Only the
/// manifest changes, never the piece.
pub fn set_excluded(
    project: &mut Project,
    index: usize,
    excluded: bool,
) -> Result<WriteOutcome, WriteError> {
    let file = project.pieces[index].file.clone();
    let path = manifest_path(&project.root);
    let outcome = update_file(&project.root, &path, |src| {
        with_excluded(src, &file, excluded)
    })?;
    project.pieces[index].excluded = excluded;
    if excluded {
        if !project.manifest.is_excluded(&file) {
            project.manifest.exclude.push(file);
        }
    } else {
        project.manifest.exclude.retain(|e| *e != file);
    }
    Ok(outcome)
}

/// Moves piece `index` to `place` in the manifest's order, then reloads the project. Only the
/// manifest changes. If it's open in an editor, the order on disk (and here) stays as it was.
pub fn reorder(
    project: &mut Project,
    index: usize,
    place: Place,
) -> Result<WriteOutcome, WriteError> {
    let file = project.pieces[index].file.clone();
    let path = manifest_path(&project.root);
    let outcome = update_file(&project.root, &path, |src| reordered(src, &file, place))?;
    if matches!(outcome, WriteOutcome::Written(_)) {
        *project =
            Project::load(&project.root).map_err(|e| WriteError::Transform(e.to_string()))?;
    }
    Ok(outcome)
}

/// Takes piece `index` out of the manifest. The piece's file is never
/// touched.
pub fn remove_piece(project: &mut Project, index: usize) -> Result<WriteOutcome, WriteError> {
    let file = project.pieces[index].file.clone();
    let path = manifest_path(&project.root);
    let outcome = update_file(&project.root, &path, |src| without_piece(src, &file))?;
    project.pieces.retain(|p| p.file != file);
    project.manifest.forget(&file);
    Ok(outcome)
}

/// A one-line, human-readable account of a write.
pub fn describe(outcome: &WriteOutcome, what: &str) -> String {
    match outcome {
        WriteOutcome::Written(p) => format!("Set {what} in {}", p.display()),
        WriteOutcome::Unchanged(p) => format!("{} already had that {what}", p.display()),
        WriteOutcome::SideFile {
            original,
            side,
            editor_lock,
        } => format!(
            "{} is open in an editor ({}). Wrote the change to {} instead; reconcile them by hand.",
            original.display(),
            editor_lock.display(),
            side.display()
        ),
    }
}

/// Like `describe`, but with file names instead of full paths, to fit a status line.
pub fn describe_short(outcome: &WriteOutcome, what: &str) -> String {
    let name = |p: &std::path::Path| {
        p.file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| p.display().to_string())
    };
    match outcome {
        WriteOutcome::SideFile { original, side, .. } => format!(
            "{} is open in an editor: wrote {} instead. Reconcile them by hand.",
            name(original),
            name(side)
        ),
        WriteOutcome::Written(p) => format!("Set {what} in {}", name(p)),
        WriteOutcome::Unchanged(p) => format!("{} already had that {what}", name(p)),
    }
}
