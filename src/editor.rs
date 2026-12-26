//! Running the person's editor.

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
    let status = command(editor)
        .arg(path)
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

/// Through the shell, as git does, so that quoting in the variable works.
#[cfg(unix)]
fn command(editor: &str) -> Command {
    let mut command = Command::new("sh");
    command
        .arg("-c")
        .arg(format!("{editor} \"$@\""))
        .arg(editor);
    command
}

#[cfg(not(unix))]
fn command(editor: &str) -> Command {
    let mut words = editor.split_whitespace();
    let mut command = Command::new(words.next().unwrap_or(editor));
    command.args(words);
    command
}
