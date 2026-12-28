//! Word counts on disk compared with the last commit.
//!
//! Only the manifest, the pieces being compared and the files they include are read from `HEAD`,
//! into a temp folder. Both sides are then counted the same way, and each side's includes
//! resolve against its own files.

use std::collections::BTreeSet;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, bail};
use serde::Serialize;

use crate::format::{self, Format};
use crate::manifest::{Manifest, Part, manifest_path};
use crate::project::{Piece, ProblemKind, Project, load_piece};
use crate::status::Statuses;

#[derive(Debug, Serialize)]
pub struct DiffReport {
    pub pieces: Vec<PieceDiff>,
    /// Net change over the included pieces listed.
    pub change: i64,
    /// `false` when some piece couldn't be counted, so `change` leaves it out.
    pub complete: bool,
    #[serde(skip)]
    pub warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct PieceDiff {
    pub file: String,
    /// `None` when the piece isn't there, or couldn't be counted (see `change`).
    pub head: Option<usize>,
    pub now: Option<usize>,
    /// Change in what counts toward the project, so an excluded side counts as nothing.
    /// `None` when either side couldn't be counted.
    pub change: Option<i64>,
    pub state: State,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum State {
    Kept,
    New,
    Removed,
    Excluded,
    NewlyExcluded,
    NewlyIncluded,
    /// Front or back matter, which doesn't count toward the change.
    Matter,
}

/// Compares `project` with `HEAD`. With no `selected` pieces (indexes into `project.pieces`),
/// lists every piece that changed; otherwise just those, changed or not.
pub fn diff(project: &Project, selected: &[usize]) -> Result<DiffReport> {
    let mut head = Head::open(&project.root)?;
    let manifest = head.manifest(&manifest_path(&project.root))?;

    let files: Vec<&str> = if selected.is_empty() {
        let mut seen = BTreeSet::new();
        project
            .pieces
            .iter()
            .map(|p| p.file.as_str())
            .chain(manifest.iter().flat_map(|m| m.files()).map(String::as_str))
            .filter(|f| seen.insert(*f))
            .collect()
    } else {
        let indexes: BTreeSet<usize> = selected.iter().copied().collect();
        indexes
            .into_iter()
            .map(|i| project.pieces[i].file.as_str())
            .collect()
    };

    let before: Vec<Piece> = match &manifest {
        None => Vec::new(),
        Some(manifest) => {
            let fmt = format::by_name(manifest.format.as_deref()).map_err(anyhow::Error::msg)?;
            files
                .iter()
                .filter_map(|file| Some((file, manifest.part_of(file)?)))
                .map(|(file, part)| {
                    let piece = head.piece(file, manifest, fmt)?;
                    Ok(Piece { part, ..piece })
                })
                .collect::<Result<_>>()?
        }
    };

    let mut report = DiffReport {
        pieces: Vec::new(),
        change: 0,
        complete: true,
        warnings: Vec::new(),
    };
    for file in files {
        // A listed piece with no file is the same as no piece.
        let find = |pieces: &[Piece]| {
            pieces
                .iter()
                .find(|p| p.file == file)
                .filter(|p| !p.problems.iter().any(|x| x.kind == ProblemKind::Missing))
                .cloned()
        };
        let (old, new) = (find(&before), find(&project.pieces));
        for (side, piece) in [("HEAD", &old), ("now", &new)] {
            for problem in piece.iter().flat_map(|p| &p.problems) {
                if matches!(
                    problem.kind,
                    ProblemKind::Include | ProblemKind::Parse | ProblemKind::Unreadable
                ) {
                    report.warnings.push(format!("{file} ({side}): {problem}"));
                }
            }
        }

        let state = match (&old, &new) {
            (None, None) => continue,
            (None, Some(n)) if !n.excluded => State::New,
            (Some(o), None) if !o.excluded => State::Removed,
            (Some(o), Some(n)) if o.excluded != n.excluded => {
                if n.excluded {
                    State::NewlyExcluded
                } else {
                    State::NewlyIncluded
                }
            }
            (o, n) if n.as_ref().or(o.as_ref()).is_some_and(|p| p.excluded) => State::Excluded,
            (Some(_), Some(n)) if n.part != Part::Body => State::Matter,
            (Some(o), Some(_)) if o.part != Part::Body => State::NewlyIncluded,
            _ => State::Kept,
        };
        let counted = |piece: &Option<Piece>| match piece {
            Some(p) if p.counted() => p.words.map(|w| w as i64),
            _ => Some(0),
        };
        let change = counted(&old).zip(counted(&new)).map(|(o, n)| n - o);
        let head = old.as_ref().and_then(|p| p.words);
        let now = new.as_ref().and_then(|p| p.words);

        let unchanged = head == now
            && change == Some(0)
            && matches!(state, State::Kept | State::Excluded | State::Matter);
        if selected.is_empty() && unchanged {
            continue;
        }
        match change {
            Some(c) => report.change += c,
            None => report.complete = false,
        }
        report.pieces.push(PieceDiff {
            file: file.to_string(),
            head,
            now,
            change,
            state,
        });
    }
    Ok(report)
}

/// The project as last committed. Files are copied out of `HEAD` one at a time, as needed, so
/// the cost doesn't grow with the rest of the repository.
struct Head {
    top: PathBuf,
    /// Where the project sits in the repository; empty at the top.
    prefix: PathBuf,
    tmp: tempfile::TempDir,
    /// Paths in the repository already asked for.
    fetched: BTreeSet<PathBuf>,
}

impl Head {
    fn open(root: &Path) -> Result<Head> {
        let top = line(git(root).args(["rev-parse", "--show-toplevel"]))
            .context("cannot compare with the last commit")?;
        let prefix = line(git(root).args(["rev-parse", "--show-prefix"]))?;
        if run(git(root).args(["rev-parse", "--verify", "--quiet", "HEAD"])).is_err() {
            bail!("nothing to compare with: the repository has no commits yet");
        }
        Ok(Head {
            top: top.into(),
            prefix: prefix.into(),
            tmp: tempfile::tempdir().context("cannot create a temporary folder")?,
            fetched: BTreeSet::new(),
        })
    }

    fn tree(&self) -> PathBuf {
        self.tmp.path().join("tree")
    }

    /// `None` if the project wasn't committed yet.
    fn manifest(&mut self, current: &Path) -> Result<Option<Manifest>> {
        let name = current.file_name().context("the manifest has no name")?;
        let path = self.prefix.join(name);
        self.fetch(&path)?;
        let copy = self.tree().join(path);
        if !copy.is_file() {
            return Ok(None);
        }
        Manifest::load(&copy)
            .map(Some)
            .context("cannot load the project as last committed")
    }

    /// Loads a piece, fetching includes until the parser finds no more that `HEAD` can supply.
    /// Includes show up a level at a time, so this can take a few passes.
    fn piece(&mut self, file: &str, manifest: &Manifest, fmt: &dyn Format) -> Result<Piece> {
        let relative = self.prefix.join(file);
        self.fetch(&relative)?;
        let root = self.tree().join(&self.prefix);
        let path = root.join(file);
        let folder = path.parent().unwrap_or(&root);
        while let Ok(source) = std::fs::read_to_string(&path) {
            let Ok(analysis) = fmt.analyze(&path, &source, &manifest.attributes) else {
                break;
            };
            let mut found = false;
            for missing in analysis.missing_includes {
                let wanted = folder.join(missing);
                let tree = self.tree();
                let Some(inside) = normalize(&wanted)
                    .and_then(|p| p.strip_prefix(&tree).ok().map(Path::to_path_buf))
                else {
                    continue;
                };
                if self.fetch(&inside)? {
                    found = true;
                    // `a/../b` only resolves if `a` exists too.
                    if let Some(parent) = wanted.parent() {
                        std::fs::create_dir_all(parent)?;
                    }
                }
            }
            if !found {
                break;
            }
        }
        // A diff only looks at counts, so which statuses the project has doesn't matter.
        Ok(load_piece(
            &root,
            file,
            manifest.is_excluded(file),
            fmt,
            &Statuses::default(),
            &manifest.attributes,
        ))
    }

    /// Copies one file out of `HEAD`, following symlinks. `true` if this call added it.
    fn fetch(&mut self, path: &Path) -> Result<bool> {
        let Some(path) = normalize(path) else {
            return Ok(false);
        };
        if !self.fetched.insert(path.clone()) {
            return Ok(false);
        }
        let entry = run(git(&self.top)
            .args(["--literal-pathspecs", "ls-tree", "HEAD", "--"])
            .arg(&path))?;
        // An entry starts `<mode> <type>`; anything but a blob (or nothing at all) is skipped.
        let entry = String::from_utf8_lossy(&entry);
        let mut fields = entry.split_whitespace();
        let (Some(mode), Some("blob")) = (fields.next(), fields.next()) else {
            return Ok(false);
        };

        let mut object = std::ffi::OsString::from("HEAD:");
        object.push(&path);
        let copy = self.tree().join(&path);
        if let Some(parent) = copy.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if mode == "120000" {
            let target = line(git(&self.top).args(["cat-file", "blob"]).arg(&object))?;
            let target = path.parent().unwrap_or(Path::new("")).join(target);
            self.fetch(&target)?;
            let real = self.tree().join(normalize(&target).unwrap_or_default());
            if !real.is_file() {
                return Ok(false);
            }
            std::fs::copy(real, copy)?;
        } else {
            let contents = run(git(&self.top).args(["cat-file", "--filters"]).arg(&object))?;
            std::fs::write(copy, contents)?;
        }
        Ok(true)
    }
}

/// Removes `.` and `..` without touching the disk. `None` if the path climbs above its start.
pub(crate) fn normalize(path: &Path) -> Option<PathBuf> {
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    return None;
                }
            }
            other => out.push(other),
        }
    }
    Some(out)
}

fn git(dir: &Path) -> Command {
    let mut cmd = Command::new("git");
    cmd.current_dir(dir);
    cmd
}

fn run(cmd: &mut Command) -> Result<Vec<u8>> {
    let out = cmd.output().context("cannot run git")?;
    if !out.status.success() {
        bail!("git: {}", String::from_utf8_lossy(&out.stderr).trim());
    }
    Ok(out.stdout)
}

fn line(cmd: &mut Command) -> Result<String> {
    let out = String::from_utf8(run(cmd)?).context("git printed a path that isn't UTF-8")?;
    Ok(out.trim_end_matches(['\n', '\r']).to_string())
}
