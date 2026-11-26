//! Changes to pieces. Every change goes through `write::update_file`.

use crate::format::MetaKey;
use crate::project::Project;
use crate::status::Status;
use crate::write::{WriteError, WriteOutcome, update_file};

/// Validates and normalizes a value for `key`.
pub fn normalize(key: MetaKey, value: &str) -> Result<String, String> {
    let v = value.trim();
    match key {
        MetaKey::Status => Status::parse(v)
            .map(|s| s.as_str().to_string())
            .ok_or_else(|| format!("`{v}` is not a status (use drafting, revision or done)")),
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
    let changes = changes
        .iter()
        .map(|(k, v)| normalize(*k, v).map(|v| (*k, v)))
        .collect::<Result<Vec<_>, _>>()
        .map_err(WriteError::Transform)?;
    let fmt = project.format();
    let path = project.pieces[index].path.clone();
    let outcome = update_file(&project.root, &path, |src| {
        Ok(changes
            .iter()
            .fold(src.to_string(), |acc, (k, v)| fmt.set_metadata(&acc, *k, v)))
    })?;
    project.reload_piece(index);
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
