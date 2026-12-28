//! `bart preview`: the laid-out book in a browser, kept up to date as its files change.
//!
//! `volksbuch preview` shows one document and watches it and its stylesheets. This makes that
//! document from the project, and makes it again whenever a piece, a file that one includes, a
//! cover or the manifest changes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result, bail};

use crate::build;
use crate::config::OutputFormat;
use crate::format::Rendered;
use crate::manifest::manifest_path;
use crate::project::Project;
use crate::volksbuch::{self, Job, Volksbuch};
use crate::{warn_line, write};

/// How often to look for changes.
const POLL: Duration = Duration::from_millis(200);
/// How long `volksbuch` has to stop by itself before it's told to, and then before it's killed.
const GRACE: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// The port to serve on, or `volksbuch`'s own choice. 0 picks a free one.
    pub port: Option<u16>,
    /// Whether to leave the browser alone.
    pub no_open: bool,
}

/// Shows the project until Ctrl-C. `output` is its build folder, which holds the document while
/// this runs.
pub fn run(project: Project, output: &Path, options: Options) -> Result<()> {
    let root = std::path::absolute(&project.root)?;
    let style = project.manifest.volksbuch.clone().unwrap_or_default();
    if !project.format().outputs().contains(&OutputFormat::Pdf) {
        bail!(
            "bart can't preview a {} project yet",
            project.format().label()
        );
    }
    let job = Job::whole(&root, &style, OutputFormat::Pdf);
    job.check()?;

    let dir = root.join(output);
    std::fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    let scratch = tempfile::tempdir_in(&dir).context("cannot make a temporary folder")?;
    let document = scratch
        .path()
        .join(OutputFormat::Html.file_name(&build::slug(&project.title)));

    let mut files = watched(&project, &style);
    let mut seen = stamps(&files);
    let Rendered { bytes, warnings } = build::pages(&project, &job, scratch.path())?;
    let mut said = warnings;
    warn(&said);
    write::atomic_write(&document, &bytes, None)?;

    // Registered first, so that Ctrl-C always leaves time to clean up.
    let stop = stop_flag()?;
    let settings = job.preview_arguments(&document, options.port, options.no_open);
    let mut child = job.preview(&settings)?;
    let mut restart = false;
    loop {
        if stop.load(Ordering::Relaxed) {
            return end(&mut child);
        }
        if let Some(status) = child.try_wait().context("cannot run volksbuch")? {
            return volksbuch::finished(status, "volksbuch stopped the preview");
        }
        std::thread::sleep(POLL);
        let mut now = stamps(&files);
        if now == seen {
            continue;
        }
        // An editor may still be saving.
        loop {
            std::thread::sleep(POLL / 2);
            let later = stamps(&files);
            if later == now {
                break;
            }
            now = later;
        }
        seen = now;
        // A mistake leaves the last good pages up until it's put right.
        let project = match Project::load(&root) {
            Ok(project) => project,
            Err(e) => {
                warn_line!("bart: {e}");
                continue;
            }
        };
        let style = project.manifest.volksbuch.clone().unwrap_or_default();
        files = watched(&project, &style);
        for file in &files {
            seen.entry(file.clone()).or_insert_with(|| stamp(file));
        }
        seen.retain(|file, _| files.contains(file));

        let job = Job::whole(&root, &style, OutputFormat::Pdf);
        // `volksbuch` was told these when it started.
        let changed = job.preview_arguments(&document, options.port, options.no_open) != settings;
        if changed && !restart {
            warn_line!(
                "bart: to see the new [volksbuch] settings, stop the preview and run it again"
            );
        }
        restart = changed;
        match build::pages(&project, &job, scratch.path()) {
            Ok(Rendered { bytes, warnings }) => {
                if warnings != said {
                    warn(&warnings);
                }
                said = warnings;
                write::atomic_write(&document, &bytes, None)?;
            }
            Err(e) => warn_line!("bart: {e:#}"),
        }
    }
}

fn warn(warnings: &[String]) {
    for warning in warnings {
        warn_line!("warning: {warning}");
    }
}

/// The files that the document is made from. `volksbuch` watches the stylesheets itself.
fn watched(project: &Project, style: &Volksbuch) -> Vec<PathBuf> {
    let includes = project.pieces.iter().flat_map(|p| &p.includes);
    let covers = style.covers.iter().map(|c| &c.file);
    let named = includes.chain(covers).map(|file| project.root.join(file));
    let pieces = project.pieces.iter().map(|p| p.path.clone());
    let mut files = vec![manifest_path(&project.root)];
    files.extend(pieces.chain(named));
    files
}

type Stamp = Option<(SystemTime, u64)>;

fn stamps(files: &[PathBuf]) -> HashMap<PathBuf, Stamp> {
    files.iter().map(|f| (f.clone(), stamp(f))).collect()
}

/// What changes when a file is saved. `None` if it isn't there.
fn stamp(file: &Path) -> Stamp {
    let data = std::fs::metadata(file).ok()?;
    Some((data.modified().ok()?, data.len()))
}

/// A flag that Ctrl-C sets, in place of stopping `bart` there and then.
#[cfg(unix)]
fn stop_flag() -> Result<Arc<AtomicBool>> {
    use signal_hook::consts::{SIGINT, SIGTERM};
    let flag = Arc::new(AtomicBool::new(false));
    for signal in [SIGINT, SIGTERM] {
        signal_hook::flag::register(signal, Arc::clone(&flag)).context("cannot catch Ctrl-C")?;
    }
    Ok(flag)
}

#[cfg(not(unix))]
fn stop_flag() -> Result<Arc<AtomicBool>> {
    Ok(Arc::default())
}

/// Waits for `volksbuch` to stop. Ctrl-C in a terminal reaches it too, but a signal sent to
/// `bart` alone doesn't.
fn end(child: &mut Child) -> Result<()> {
    let id = child.id().to_string();
    let mut wait = || -> Result<bool> {
        let start = Instant::now();
        while start.elapsed() < GRACE {
            if child.try_wait()?.is_some() {
                return Ok(true);
            }
            std::thread::sleep(POLL / 4);
        }
        Ok(false)
    };
    if wait()? {
        return Ok(());
    }
    // Asked, not killed, so that a wrapper such as `uv run` can pass it on.
    let _ = std::process::Command::new("kill").arg(id).status();
    if !wait()? {
        child.kill()?;
        child.wait()?;
    }
    Ok(())
}
