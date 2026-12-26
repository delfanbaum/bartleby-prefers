//! Safe file writes.
//!
//! - Every write is atomic: a temp file in the same folder, synced, then renamed over the target.
//! - Before replacing a piece, editor lock/swap files are checked. If the piece is open, the new
//!   version goes to a side file (`name.bart.swap.ext`) and the original is left alone. A side
//!   file already waiting there is never overwritten: the next one is `name.bart.swap.2.ext`.
//! - A project-level lock (`.bart.lock`, an OS advisory lock) keeps two `bart` processes from
//!   writing the same project at once. The OS releases it if the process dies, so it never
//!   goes stale.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use crate::manifest::notes_file_in;

pub const PROJECT_LOCK_NAME: &str = ".bart.lock";
pub const SIDE_FILE_MARKER: &str = "bart.swap";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WriteOutcome {
    /// The file was replaced.
    Written(PathBuf),
    /// The file was open in an editor; the new version went to `side`.
    SideFile {
        original: PathBuf,
        side: PathBuf,
        editor_lock: PathBuf,
    },
    /// The change produced identical contents; nothing was written.
    Unchanged(PathBuf),
}

#[derive(Debug, thiserror::Error)]
pub enum WriteError {
    #[error("another bart process is writing to this project; try again in a moment")]
    ProjectLocked,
    #[error("{path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{0}")]
    Transform(String),
    #[error("{0} is a link to another file, so bart won't change it; edit the file it points to")]
    Link(PathBuf),
    #[error("{0} is in a folder that leads outside the project, so bart won't change it")]
    Outside(PathBuf),
}

fn io_err(path: &Path) -> impl FnOnce(std::io::Error) -> WriteError + '_ {
    move |source| WriteError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// Held for the duration of a write to a project.
pub struct ProjectLock {
    _file: File,
}

impl Drop for ProjectLock {
    /// Unlocks rather than leaving it to the close: a process being started at this moment holds
    /// a copy of the file for an instant, which would keep the project locked.
    fn drop(&mut self) {
        let _ = self._file.unlock();
    }
}

impl ProjectLock {
    pub fn acquire(project_root: &Path) -> Result<ProjectLock, WriteError> {
        let path = project_root.join(PROJECT_LOCK_NAME);
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(io_err(&path))?;
        match file.try_lock() {
            Ok(()) => Ok(ProjectLock { _file: file }),
            Err(fs::TryLockError::WouldBlock) => Err(WriteError::ProjectLocked),
            // WASI has no file locks, so writes there go ahead without one.
            Err(fs::TryLockError::Error(e))
                if cfg!(target_family = "wasm") && e.kind() == std::io::ErrorKind::Unsupported =>
            {
                Ok(ProjectLock { _file: file })
            }
            Err(fs::TryLockError::Error(e)) => Err(io_err(&path)(e)),
        }
    }
}

/// Whether `bart` may rewrite `path`, a file of the project at `root`. A link would be replaced
/// by a copy, leaving the file it points to behind, and a linked folder could put the write
/// anywhere.
pub fn check_writable(root: &Path, path: &Path) -> Result<(), WriteError> {
    if fs::symlink_metadata(path).is_ok_and(|m| m.is_symlink()) {
        return Err(WriteError::Link(path.to_path_buf()));
    }
    let folder = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    // A folder that can't be resolved isn't there, and the write will say so.
    if let (Ok(folder), Ok(root)) = (folder.canonicalize(), root.canonicalize())
        && !folder.starts_with(&root)
    {
        return Err(WriteError::Outside(path.to_path_buf()));
    }
    Ok(())
}

/// Reads `path`, applies `transform`, and writes the result back safely, all under the project
/// lock.
pub fn update_file(
    project_root: &Path,
    path: &Path,
    transform: impl FnOnce(&str) -> Result<String, String>,
) -> Result<WriteOutcome, WriteError> {
    let _lock = ProjectLock::acquire(project_root)?;
    let original = fs::read_to_string(path).map_err(io_err(path))?;
    let updated = transform(&original).map_err(WriteError::Transform)?;
    if updated == original {
        return Ok(WriteOutcome::Unchanged(path.to_path_buf()));
    }
    check_writable(project_root, path)?;
    if let Some(editor_lock) = blocking_lock(path) {
        let (side, waiting) = choose_side_file(path, updated.as_bytes())?;
        if !waiting {
            atomic_write(&side, updated.as_bytes(), Some(path))?;
        }
        return Ok(WriteOutcome::SideFile {
            original: path.to_path_buf(),
            side,
            editor_lock,
        });
    }
    atomic_write(path, updated.as_bytes(), Some(path))?;
    Ok(WriteOutcome::Written(path.to_path_buf()))
}

/// Where to put `contents`, a new version of `path` that can't be written to it. Side files
/// already there hold changes nobody has reconciled, so the new one is numbered after the
/// latest of them. `true` means the latest already holds exactly `contents`.
fn choose_side_file(path: &Path, contents: &[u8]) -> Result<(PathBuf, bool), WriteError> {
    let first = side_file_path(path, 1);
    let dir = first
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mut latest = 0;
    for entry in fs::read_dir(dir).map_err(io_err(dir))? {
        let name = entry.map_err(io_err(dir))?.file_name();
        if let Some(n) = side_file_number(path, &name.to_string_lossy()) {
            latest = latest.max(n);
        }
    }
    if latest > 0 {
        let side = side_file_path(path, latest);
        if fs::read(&side).is_ok_and(|held| held == contents) {
            return Ok((side, true));
        }
    }
    Ok((side_file_path(path, latest.saturating_add(1)), false))
}

/// Whether a side file of `path` is waiting to be reconciled.
pub fn has_side_file(path: &Path) -> bool {
    let dir = path
        .parent()
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::read_dir(dir).is_ok_and(|entries| {
        entries
            .filter_map(|e| e.ok())
            .any(|e| side_file_number(path, &e.file_name().to_string_lossy()).is_some())
    })
}

/// The number of the side file of `path` called `name`, if it is one.
fn side_file_number(path: &Path, name: &str) -> Option<u32> {
    let file_name = |n| {
        side_file_path(path, n)
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
    };
    if file_name(1)? == name {
        return Some(1);
    }
    // The number sits where `file_name(2)` has its `2`.
    let n = name
        .split('.')
        .rev()
        .find_map(|part| part.parse::<u32>().ok())?;
    (n > 1 && file_name(n)? == name).then_some(n)
}

/// `02-the-house.adoc` → `02-the-house.bart.swap.adoc`, then `02-the-house.bart.swap.2.adoc`
pub fn side_file_path(path: &Path, number: u32) -> PathBuf {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy())
        .unwrap_or_default();
    let marker = match number {
        0 | 1 => SIDE_FILE_MARKER.to_string(),
        n => format!("{SIDE_FILE_MARKER}.{n}"),
    };
    let name = match path.extension() {
        Some(ext) => format!("{stem}.{marker}.{}", ext.to_string_lossy()),
        None => format!("{stem}.{marker}"),
    };
    path.with_file_name(name)
}

/// Writes `contents` to `path` atomically. Permissions are copied from `perms_from` if it exists.
pub fn atomic_write(
    path: &Path,
    contents: &[u8],
    perms_from: Option<&Path>,
) -> Result<(), WriteError> {
    let dir = match path.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    let mut tmp = tempfile::Builder::new()
        .prefix(".bart-tmp-")
        .tempfile_in(dir)
        .map_err(io_err(dir))?;
    tmp.write_all(contents).map_err(io_err(path))?;
    if let Some(src) = perms_from
        && let Ok(meta) = fs::metadata(src)
    {
        match tmp.as_file().set_permissions(meta.permissions()) {
            // WASI has no file permissions to carry over.
            Err(e)
                if cfg!(target_family = "wasm") && e.kind() == std::io::ErrorKind::Unsupported => {}
            other => other.map_err(io_err(path))?,
        }
    }
    tmp.as_file().sync_all().map_err(io_err(path))?;
    tmp.persist(path).map_err(|e| io_err(path)(e.error))?;
    // Make the rename itself durable.
    if let Ok(d) = File::open(dir) {
        let _ = d.sync_all();
    }
    Ok(())
}

/// An editor whose open-file markers `bart` can recognize.
pub trait EditorLockDetector {
    fn editor(&self) -> &'static str;
    /// Every lock or swap file showing `path` is open.
    fn find_all(&self, path: &Path) -> Vec<PathBuf>;
    /// One of them, if there are any.
    fn find(&self, path: &Path) -> Option<PathBuf> {
        self.find_all(path).pop()
    }
}

/// Vim (and Neovim with `directory` set to `.`): `.name.swp`, `.name.swo`, … beside the file.
pub struct VimSameDir;

impl EditorLockDetector for VimSameDir {
    fn editor(&self) -> &'static str {
        "vim"
    }

    fn find_all(&self, path: &Path) -> Vec<PathBuf> {
        let Some(name) = path.file_name().map(|n| n.to_string_lossy()) else {
            return Vec::new();
        };
        let dir = path
            .parent()
            .filter(|d| !d.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        find_swap_in(dir, &format!(".{name}.sw"))
    }
}

/// Neovim's default swap folder (`$XDG_STATE_HOME/nvim/swap/`), where swap files are named after
/// the full path with `/` replaced by `%`.
pub struct NeovimStateDir {
    pub swap_dir: Option<PathBuf>,
}

impl NeovimStateDir {
    pub fn from_env() -> Self {
        let state = std::env::var_os("XDG_STATE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")));
        NeovimStateDir {
            swap_dir: state.map(|s| s.join("nvim/swap")),
        }
    }
}

impl EditorLockDetector for NeovimStateDir {
    fn editor(&self) -> &'static str {
        "neovim"
    }

    fn find_all(&self, path: &Path) -> Vec<PathBuf> {
        let (Some(dir), Ok(full)) = (self.swap_dir.as_ref(), path.canonicalize()) else {
            return Vec::new();
        };
        let encoded = full.to_string_lossy().replace('/', "%");
        find_swap_in(dir, &format!("{encoded}.sw"))
    }
}

/// Emacs: `.#name` beside the file, from the first unsaved change until it's saved. A buffer
/// with no changes leaves no sign that it's open.
pub struct EmacsLock;

impl EditorLockDetector for EmacsLock {
    fn editor(&self) -> &'static str {
        "emacs"
    }

    fn find_all(&self, path: &Path) -> Vec<PathBuf> {
        let Some(name) = path.file_name() else {
            return Vec::new();
        };
        let lock = path.with_file_name(format!(".#{}", name.to_string_lossy()));
        // Usually a link to nothing, which `exists` would call missing.
        match lock.symlink_metadata() {
            Ok(_) => vec![lock],
            Err(_) => Vec::new(),
        }
    }
}

/// Looks in `dir` for `{prefix}X` where `X` is one letter (`.swp`, `.swo`, … `.swa`).
fn find_swap_in(dir: &Path, prefix: &str) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut hits: Vec<PathBuf> = entries
        .filter_map(|e| e.ok())
        .filter(|e| {
            let n = e.file_name();
            let n = n.to_string_lossy();
            n.strip_prefix(prefix)
                .map(|rest| rest.len() == 1 && rest.chars().all(|c| c.is_ascii_lowercase()))
                .unwrap_or(false)
        })
        .map(|e| e.path())
        .collect();
    hits.sort();
    hits
}

pub fn default_detectors() -> Vec<Box<dyn EditorLockDetector>> {
    vec![
        Box::new(VimSameDir),
        Box::new(NeovimStateDir::from_env()),
        Box::new(EmacsLock),
    ]
}

pub fn find_editor_lock(path: &Path) -> Option<PathBuf> {
    default_detectors().iter().find_map(|d| d.find(path))
}

/// The lock that stops `path` being written, if there is one. For a piece or the manifest, any
/// sign that it's open. The notes file matters less than the work, and may well be left open
/// beside it, so only an editor with unsaved changes to it (or one that can't be read) counts.
pub fn blocking_lock(path: &Path) -> Option<PathBuf> {
    let notes = notes_file_in(path.parent().unwrap_or(Path::new(".")));
    if path.file_name().is_none_or(|n| n != notes.as_str()) {
        return find_editor_lock(path);
    }
    default_detectors()
        .iter()
        .flat_map(|d| d.find_all(path))
        .find(|swap| !is_unmodified(swap))
}

/// Whether a Vim or Neovim swap file says its buffer has no unsaved changes. The first block
/// starts `b0VIM`, and ends its file name field with a flag that is `U` while there are some.
fn is_unmodified(swap: &Path) -> bool {
    const FLAG: usize = 1007;
    let mut block = [0; FLAG + 1];
    File::open(swap)
        .and_then(|mut file| file.read_exact(&mut block))
        .is_ok()
        && block.starts_with(b"b0VIM")
        && block[FLAG] == 0
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOTES_NAME: &str = "_notes.adoc";

    #[test]
    fn side_file_keeps_extension() {
        assert_eq!(
            side_file_path(Path::new("/p/02-the-house.adoc"), 1),
            PathBuf::from("/p/02-the-house.bart.swap.adoc")
        );
        assert_eq!(
            side_file_path(Path::new("x.md"), 2),
            PathBuf::from("x.bart.swap.2.md")
        );
    }

    /// The start of a swap file, as much as is looked at.
    fn swap(modified: bool) -> Vec<u8> {
        let mut block = vec![0; 1024];
        block[..5].copy_from_slice(b"b0VIM");
        block[1007] = if modified { b'U' } else { 0 };
        block
    }

    #[test]
    #[cfg(unix)]
    fn an_emacs_lock_stops_writes_to_pieces_and_notes() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["a.adoc", NOTES_NAME] {
            let file = dir.path().join(name);
            fs::write(&file, "x").unwrap();
            assert_eq!(blocking_lock(&file), None);
            let lock = dir.path().join(format!(".#{name}"));
            std::os::unix::fs::symlink("writer@host.123:456", &lock).unwrap();
            assert_eq!(blocking_lock(&file), Some(lock));
            let outcome = update_file(dir.path(), &file, |s| Ok(format!("{s}y"))).unwrap();
            assert!(matches!(outcome, WriteOutcome::SideFile { .. }));
            assert_eq!(fs::read_to_string(&file).unwrap(), "x");
        }
    }

    #[test]
    fn only_unsaved_changes_keep_the_notes_file_from_being_written() {
        let dir = tempfile::tempdir().unwrap();
        let notes = dir.path().join(NOTES_NAME);
        let piece = dir.path().join("a.adoc");
        let open = |name: &str, contents: &[u8]| {
            fs::write(dir.path().join(name), contents).unwrap();
        };
        fs::write(&notes, "x").unwrap();
        fs::write(&piece, "x").unwrap();

        open("._notes.adoc.swp", &swap(false));
        open(".a.adoc.swp", &swap(false));
        assert_eq!(blocking_lock(&notes), None);
        // A piece is left alone however clean the buffer is.
        assert!(blocking_lock(&piece).is_some());

        // A second editor with changes is enough, and so is a swap file that can't be read.
        open("._notes.adoc.swo", &swap(true));
        assert!(blocking_lock(&notes).is_some());
        open("._notes.adoc.swo", b"");
        assert!(blocking_lock(&notes).is_some());
    }

    #[test]
    fn waiting_side_files_are_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("part.2.adoc");
        fs::write(&p, "text\n").unwrap();
        fs::write(dir.path().join(".part.2.adoc.swp"), "").unwrap();
        let add = |line: &str| {
            let outcome = update_file(dir.path(), &p, |s| Ok(format!("{s}{line}\n"))).unwrap();
            match outcome {
                WriteOutcome::SideFile { side, .. } => {
                    side.file_name().unwrap().to_string_lossy().into_owned()
                }
                other => panic!("{other:?}"),
            }
        };
        let read = |name: &str| fs::read_to_string(dir.path().join(name)).unwrap();

        assert_eq!(add("one"), "part.2.bart.swap.adoc");
        assert_eq!(add("two"), "part.2.bart.swap.2.adoc");
        // The same change again is already waiting.
        assert_eq!(add("two"), "part.2.bart.swap.2.adoc");
        assert_eq!(add("three"), "part.2.bart.swap.3.adoc");
        assert_eq!(read("part.2.bart.swap.adoc"), "text\none\n");
        assert_eq!(read("part.2.bart.swap.2.adoc"), "text\ntwo\n");

        // Numbers keep rising past a gap, so they stay in the order the changes were made.
        fs::remove_file(dir.path().join("part.2.bart.swap.adoc")).unwrap();
        assert_eq!(add("four"), "part.2.bart.swap.4.adoc");
        assert_eq!(read("part.2.adoc"), "text\n");
    }

    #[test]
    fn atomic_write_replaces_and_keeps_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.adoc");
        fs::write(&p, "old").unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o644)).unwrap();
        atomic_write(&p, b"new", Some(&p)).unwrap();
        assert_eq!(fs::read_to_string(&p).unwrap(), "new");
        assert_eq!(
            fs::metadata(&p).unwrap().permissions().mode() & 0o777,
            0o644
        );
        // No temp files left behind.
        let names: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names.len(), 1);
    }

    #[test]
    fn vim_swap_detected() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.adoc");
        fs::write(&p, "x").unwrap();
        assert_eq!(VimSameDir.find(&p), None);
        fs::write(dir.path().join(".a.adoc.swo"), "").unwrap();
        assert_eq!(VimSameDir.find(&p), Some(dir.path().join(".a.adoc.swo")));
        // Unrelated files don't count.
        assert_eq!(VimSameDir.find(&dir.path().join("b.adoc")), None);
    }

    #[test]
    fn neovim_swap_detected() {
        let dir = tempfile::tempdir().unwrap();
        let swap = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.adoc");
        fs::write(&p, "x").unwrap();
        let det = NeovimStateDir {
            swap_dir: Some(swap.path().to_path_buf()),
        };
        assert_eq!(det.find(&p), None);
        let encoded = p
            .canonicalize()
            .unwrap()
            .to_string_lossy()
            .replace('/', "%");
        let swp = swap.path().join(format!("{encoded}.swp"));
        fs::write(&swp, "").unwrap();
        assert_eq!(det.find(&p), Some(swp));
    }

    #[test]
    fn update_writes_side_file_when_open() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.adoc");
        fs::write(&p, "old").unwrap();
        fs::write(dir.path().join(".a.adoc.swp"), "").unwrap();
        let out = update_file(dir.path(), &p, |_| Ok("new".into())).unwrap();
        let side = dir.path().join("a.bart.swap.adoc");
        assert!(matches!(out, WriteOutcome::SideFile { side: ref s, .. } if *s == side));
        assert_eq!(fs::read_to_string(&p).unwrap(), "old");
        assert_eq!(fs::read_to_string(&side).unwrap(), "new");
    }

    #[test]
    fn update_unchanged_writes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a.adoc");
        fs::write(&p, "same").unwrap();
        let out = update_file(dir.path(), &p, |s| Ok(s.to_string())).unwrap();
        assert_eq!(out, WriteOutcome::Unchanged(p));
    }

    #[test]
    fn project_lock_is_exclusive() {
        let dir = tempfile::tempdir().unwrap();
        let first = ProjectLock::acquire(dir.path()).unwrap();
        assert!(matches!(
            ProjectLock::acquire(dir.path()),
            Err(WriteError::ProjectLocked)
        ));
        drop(first);
        assert!(ProjectLock::acquire(dir.path()).is_ok());
    }
}
