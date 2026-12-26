//! Building a project's pieces into one output, and the outline of the project.
//!
//! A build writes a throwaway combined document in a temp folder (never among the pieces), has
//! the source format render it, and writes the result atomically into the output folder.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::config::ResolvedBuild;
use crate::format::{BuildFront, Rendered};
use crate::project::Project;
use crate::write;

/// What to build.
#[derive(Debug, Clone)]
pub struct BuildRequest<'a> {
    /// Pieces to build, as the user named them. Empty means every piece the build includes.
    pub pieces: &'a [String],
    /// Where relative piece names are resolved from.
    pub cwd: &'a Path,
    /// Leave out the header made from the manifest's front matter.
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
    if project.format().notes_and_builds_pending() {
        anyhow::bail!("bart can't build Markdown projects yet");
    }
    // Pieces are combined with `include::`, and asciidocr can't resolve includes under WASI: it
    // would write a document with the text missing.
    if cfg!(target_family = "wasm") {
        bail!("bart build doesn't work under WASI yet");
    }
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

    let front = (!request.no_front).then(|| BuildFront {
        title: Some(project.title.clone()),
        author: project.manifest.author.clone(),
        attributes: project.manifest.attributes.clone(),
    });
    let fmt = project.format();
    let text = fmt.assemble(front.as_ref(), &paths);
    let name = format!(
        "{}.{}",
        slug(&project.title),
        request.config.format.extension()
    );
    let rendered = render_and_write(project, &request.config, &text, front.is_some(), &name)?;
    Ok(BuildOutput {
        pieces: selected.len(),
        ..rendered
    })
}

/// Writes a document listing each included piece's title, description, status and word count.
pub fn outline(project: &Project, config: &ResolvedBuild) -> Result<BuildOutput> {
    if project.format().notes_and_builds_pending() {
        anyhow::bail!("bart can't build Markdown projects yet");
    }
    let included: Vec<_> = project.pieces.iter().filter(|p| !p.excluded).collect();
    let mut text = format!("= {}: outline\n\n", project.title);
    text.push_str("[cols=\"1,4,6,2,2\"]\n|===\n|# |Title |Description |Status |Words\n\n");
    for (n, piece) in included.iter().enumerate() {
        let words = piece.words.map(|w| w.to_string()).unwrap_or_default();
        text.push_str(&format!(
            "|{}\n|{}\n|{}\n|{}\n|{}\n\n",
            n + 1,
            cell(&piece.title),
            cell(piece.description.as_deref().unwrap_or("")),
            cell(&piece.status),
            words
        ));
    }
    text.push_str("|===\n");
    let name = format!(
        "{}-outline.{}",
        slug(&project.title),
        config.format.extension()
    );
    let out = render_and_write(project, config, &text, false, &name)?;
    Ok(BuildOutput {
        pieces: included.len(),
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

fn render_and_write(
    project: &Project,
    config: &ResolvedBuild,
    text: &str,
    title_page: bool,
    name: &str,
) -> Result<BuildOutput> {
    let dir = project.root.join(&config.output);
    std::fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    // The combined document lives in a temp folder, so it never lands among the pieces. The folder
    // goes inside the output folder because WASI has no system temp folder.
    let scratch = tempfile::tempdir_in(&dir).context("cannot make a temporary folder")?;
    let extension = project.format().extensions()[0];
    let origin = scratch.path().join(format!("combined.{extension}"));
    let Rendered { bytes, warnings } = project
        .format()
        .render(&origin, text, config.format, title_page)
        .map_err(anyhow::Error::msg)?;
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

/// Text safe to put in a table cell.
fn cell(text: &str) -> String {
    text.replace('|', "\\|")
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

    #[test]
    fn cells_escape_pipes() {
        assert_eq!(cell("a|b"), "a\\|b");
    }
}
