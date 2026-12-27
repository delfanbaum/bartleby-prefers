//! Building a project's pieces into one output, and the outline of the project.
//!
//! The source format renders the document, using a temp folder for anything it has to write on
//! the way (never among the pieces), and the result is written atomically into the output folder.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Serialize;

use crate::config::ResolvedBuild;
use crate::format::{BuildFront, OutlineRow, Rendered};
use crate::project::Project;
use crate::write;

/// What to build.
#[derive(Debug, Clone)]
pub struct BuildRequest<'a> {
    /// Pieces to build, as the user named them. Empty means every piece the build includes.
    pub pieces: &'a [String],
    /// Where relative piece names are resolved from.
    pub cwd: &'a Path,
    /// Leave out the title and author header. Document attributes still apply.
    pub no_front: bool,
    /// Build excluded pieces too.
    pub include_excluded: bool,
    pub config: ResolvedBuild,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildOutput {
    pub path: PathBuf,
    pub pieces: usize,
    pub warnings: Vec<String>,
}

/// Builds the project. Pieces always come out in manifest order.
pub fn build(project: &Project, request: &BuildRequest) -> Result<BuildOutput> {
    let selected = select(project, request)?;
    for &i in &selected {
        let piece = &project.pieces[i];
        if !piece.path.is_file() {
            bail!(
                "{} is listed in the manifest but its file is missing",
                piece.file
            );
        }
    }
    let paths: Vec<PathBuf> = selected
        .iter()
        .map(|&i| std::path::absolute(&project.pieces[i].path))
        .collect::<std::io::Result<_>>()?;
    let paths: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();

    let mut front = BuildFront {
        title: None,
        author: None,
        // The pieces may refer to these, whether or not there's a header.
        attributes: project.manifest.attributes.clone(),
    };
    if !request.no_front {
        front.title = Some(project.title.clone());
        front.author = project.manifest.author.clone();
    }
    let format = project.format();
    let name = format!(
        "{}.{}",
        slug(&project.title),
        request.config.format.extension()
    );
    let mut rendered = write_output(project, &request.config, &name, |scratch| {
        format.build(scratch, &front, &paths, request.config.format)
    })?;
    // What `check` would say about the pieces' own text is worth hearing again here.
    for &i in &selected {
        let piece = &project.pieces[i];
        let source = std::fs::read_to_string(&piece.path).unwrap_or_default();
        let found = format.warnings(&source);
        rendered
            .warnings
            .extend(found.into_iter().map(|w| format!("{}: {w}", piece.file)));
    }
    Ok(BuildOutput {
        pieces: selected.len(),
        ..rendered
    })
}

/// What an outline says about a project: its included pieces, in order.
#[derive(Debug, Serialize)]
pub struct Outline<'a> {
    pub title: &'a str,
    pub pieces: Vec<OutlinePiece<'a>>,
}

#[derive(Debug, Serialize)]
pub struct OutlinePiece<'a> {
    pub number: usize,
    pub file: &'a str,
    pub title: &'a str,
    pub description: Option<&'a str>,
    pub status: &'a str,
    pub words: Option<usize>,
}

pub fn outline_report(project: &Project) -> Outline<'_> {
    let included = project.pieces.iter().filter(|p| !p.excluded);
    let pieces = included.enumerate().map(|(n, piece)| OutlinePiece {
        number: n + 1,
        file: &piece.file,
        title: &piece.title,
        description: piece.description.as_deref(),
        status: &piece.status,
        words: piece.words,
    });
    Outline {
        title: &project.title,
        pieces: pieces.collect(),
    }
}

/// Writes a document listing each included piece's title, description, status and word count.
pub fn outline(project: &Project, config: &ResolvedBuild) -> Result<BuildOutput> {
    let report = outline_report(project);
    let rows: Vec<OutlineRow> = report
        .pieces
        .iter()
        .map(|piece| {
            [
                piece.number.to_string(),
                piece.title.to_string(),
                piece.description.unwrap_or_default().to_string(),
                piece.status.to_string(),
                piece.words.map(|w| w.to_string()).unwrap_or_default(),
            ]
        })
        .collect();
    let name = format!(
        "{}-outline.{}",
        slug(&project.title),
        config.format.extension()
    );
    let out = write_output(project, config, &name, |scratch| {
        project
            .format()
            .outline(scratch, &project.title, &rows, config.format)
    })?;
    Ok(BuildOutput {
        pieces: rows.len(),
        ..out
    })
}

/// The indexes of the pieces to build, in manifest order.
fn select(project: &Project, request: &BuildRequest) -> Result<Vec<usize>> {
    let mut chosen = Vec::new();
    if request.pieces.is_empty() {
        chosen.extend(
            project
                .pieces
                .iter()
                .enumerate()
                .filter(|(_, p)| request.include_excluded || !p.excluded)
                .map(|(i, _)| i),
        );
    } else {
        for query in request.pieces {
            let i = project
                .find_piece(query, request.cwd)
                .map_err(anyhow::Error::msg)?;
            let piece = &project.pieces[i];
            if piece.excluded && !request.include_excluded {
                bail!(
                    "{} is excluded; use --include-excluded to build it anyway",
                    piece.file
                );
            }
            chosen.push(i);
        }
        chosen.sort_unstable();
        chosen.dedup();
    }
    if chosen.is_empty() {
        bail!("there are no pieces to build");
    }
    Ok(chosen)
}

fn write_output(
    project: &Project,
    config: &ResolvedBuild,
    name: &str,
    render: impl FnOnce(&Path) -> Result<Rendered, String>,
) -> Result<BuildOutput> {
    let dir = project.root.join(&config.output);
    std::fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    // Working files go in a temp folder, so they never land among the pieces. The folder goes
    // inside the output folder because WASI has no system temp folder.
    let scratch = tempfile::tempdir_in(&dir).context("cannot make a temporary folder")?;
    let Rendered { bytes, warnings } = render(scratch.path()).map_err(anyhow::Error::msg)?;
    let path = dir.join(name);
    write::atomic_write(&path, &bytes, None)?;
    Ok(BuildOutput {
        path,
        pieces: 0,
        warnings,
    })
}

/// A file-name-safe version of a title: lowercase letters and digits, joined by dashes.
pub fn slug(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() {
        "book".to_string()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slug("The Salt Year"), "the-salt-year");
        assert_eq!(slug("  Hello, World!  "), "hello-world");
        assert_eq!(slug("???"), "book");
    }
}
