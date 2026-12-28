//! Running the person's editor.

use std::ffi::OsString;
use std::path::Path;
use std::process::{Command, ExitStatus};

use anyhow::{Context, Result, bail};

use crate::settings;

/// The editor to use: the one in the global config, or else `$VISUAL`, or else `$EDITOR`.
pub fn configured() -> Result<String> {
    match &settings::get().editor {
        Some(editor) => Ok(editor.clone()),
        None => from_env(),
    }
}

fn from_env() -> Result<String> {
    let set = ["VISUAL", "EDITOR"]
        .into_iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|value| !value.trim().is_empty());
    match set {
        Some(editor) => Ok(editor),
        None => bail!(
            "no editor is set: put your editor's command in $EDITOR, or `editor` in the config"
        ),
    }
}

/// Opens `path` and waits for the editor to exit. `editor` may carry arguments, as in
/// `code --wait`.
pub fn open(editor: &str, path: &Path) -> Result<ExitStatus> {
    open_at(editor, path, None)
}

/// Like `open`, with the cursor on `line` (from 1) where the editor is one known to take it.
pub fn open_at(editor: &str, path: &Path, line: Option<usize>) -> Result<ExitStatus> {
    let status = shell(editor)
        .args(arguments(editor, path, line))
        .status()
        .with_context(|| format!("cannot start the editor `{editor}`"))?;
    if !status.success() {
        std::thread::sleep(SETTLE);
    }
    Ok(status)
}

/// How long to leave the terminal alone after an editor fails. On `server-edit-abort`,
/// `emacsclient` exits while the Emacs server is still resetting the terminal, which would undo
/// whatever is done with it straight away.
const SETTLE: std::time::Duration = std::time::Duration::from_millis(300);

fn arguments(editor: &str, path: &Path, line: Option<usize>) -> Vec<OsString> {
    let program = editor
        .split_whitespace()
        .next()
        .and_then(|word| Path::new(word).file_name())
        .and_then(|name| name.to_str())
        .unwrap_or_default();
    match (line, program) {
        (Some(line), "vi" | "vim" | "nvim" | "emacs" | "emacsclient" | "nano") => {
            vec![format!("+{line}").into(), path.into()]
        }
        (Some(line), "hx" | "helix") => {
            let mut at = path.as_os_str().to_owned();
            at.push(format!(":{line}"));
            vec![at]
        }
        _ => vec![path.into()],
    }
}

/// A command as typed in a shell, ready for more arguments. Run through the shell, as git does, so that quoting in the variable works.
#[cfg(unix)]
pub(crate) fn shell(editor: &str) -> Command {
    let mut command = Command::new("sh");
    command
        .arg("-c")
        .arg(format!("{editor} \"$@\""))
        .arg(editor);
    command
}

#[cfg(not(unix))]
pub(crate) fn shell(editor: &str) -> Command {
    let mut words = editor.split_whitespace();
    let mut command = Command::new(words.next().unwrap_or(editor));
    command.args(words);
    command
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_passed_the_way_the_editor_takes_it() {
        let given = |editor, line| arguments(editor, Path::new("a.adoc"), line);
        assert_eq!(given("nvim", Some(3)), ["+3", "a.adoc"]);
        assert_eq!(given("/usr/bin/emacsclient -t", Some(3)), ["+3", "a.adoc"]);
        assert_eq!(given("hx", Some(3)), ["a.adoc:3"]);
        assert_eq!(given("code --wait", Some(3)), ["a.adoc"]);
        assert_eq!(given("nvim", None), ["a.adoc"]);
    }
}
