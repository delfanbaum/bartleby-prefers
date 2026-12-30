//! Building a project's pieces into one output, and the outline of the project.
//!
//! The source format renders the document, using a temp folder for anything it has to write on
//! the way (never among the pieces), and the result is written atomically into the output folder.

use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Serialize;

use crate::config::ResolvedBuild;
use crate::format::{BuildFront, OutlineRow, Rendered};
use crate::manifest::Part;
use crate::project::{Project, part_number};
use crate::volksbuch::{self, Flip, Job};
use crate::write;

/// What to build.
#[derive(Debug, Clone)]
pub struct BuildRequest<'a> {
    /// Pieces to build, as the user named them. Empty means every piece the build includes.
    pub pieces: &'a [String],
    /// Where relative piece names are resolved from.
    pub cwd: &'a Path,
    /// Leave out the title and author header, and the front matter unless it's asked for by
    /// name. Document attributes still apply.
    pub no_front: bool,
    /// Leave out the back matter, unless it's asked for by name.
    pub no_back: bool,
    /// Build excluded pieces too.
    pub include_excluded: bool,
    pub config: ResolvedBuild,
    /// The edge the printer flips on, if the command line says.
    pub flip: Option<Flip>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildOutput {
    pub path: PathBuf,
    /// The files of the pieces in it, as the manifest lists them.
    pub pieces: Vec<String>,
    pub warnings: Vec<String>,
}

/// Builds the project, or the pieces asked for, in manifest order. A single piece asked for by
/// name is built as an article.
pub fn build(project: &Project, request: &BuildRequest) -> Result<BuildOutput> {
    let selected = select(project, request)?;
    let paths = paths(project, &selected)?;
    let paths: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    let format = project.format();
    let output = request.config.format;
    // One piece asked for by name is a document of its own, and part of a project never takes
    // the place of the whole.
    let article = match (selected.as_slice(), paths.as_slice()) {
        (&[i], &[path]) if !request.pieces.is_empty() => Some((&project.pieces[i].file, path)),
        _ => None,
    };
    let front = front(project, request.no_front, article.is_none())?;
    let stem = match article {
        Some((file, _)) => piece_stem(file),
        None if request.pieces.is_empty() => slug(&project.title),
        None => format!("{}-partial", slug(&project.title)),
    };
    let name = output.file_name(&stem);
    let style = project.manifest.volksbuch.clone().unwrap_or_default();
    let job = Job {
        root: &front.root,
        style: &style,
        output,
        flip: volksbuch::flip(request.flip, Some(&style)),
        whole: request.pieces.is_empty(),
        no_front: request.no_front,
        no_back: request.no_back,
    };
    let render = |scratch: &Path| match article {
        Some((_, piece)) => format.article(scratch, &front, piece, output),
        None => format.build(scratch, &front, &paths, output),
    };
    if output.is_pdf() {
        job.check()?;
    }
    let mut rendered = write_output(project, &request.config, &name, |scratch| {
        let rendered = render(scratch).map_err(anyhow::Error::msg)?;
        match output.is_pdf() {
            true => make_pdf(&job, rendered, scratch, &name),
            false => Ok(rendered),
        }
    })?;
    rendered.warnings.extend(text_warnings(project, &selected));
    Ok(BuildOutput {
        pieces: selected
            .iter()
            .map(|&i| project.pieces[i].file.clone())
            .collect(),
        ..rendered
    })
}

/// The files of the pieces `selected`, as absolute paths. Fails if one is missing.
fn paths(project: &Project, selected: &[usize]) -> Result<Vec<PathBuf>> {
    let path = |&i: &usize| {
        let piece = &project.pieces[i];
        if !piece.path.is_file() {
            bail!(
                "{} is listed in the manifest but its file is missing",
                piece.file
            );
        }
        Ok(std::path::absolute(&piece.path)?)
    };
    selected.iter().map(path).collect()
}

/// What goes above the pieces. One piece on its own isn't `whole`, and has no table of contents
/// unless the document attributes say so.
pub(crate) fn front(project: &Project, no_front: bool, whole: bool) -> Result<BuildFront> {
    let named = !no_front;
    let manifest = &project.manifest;
    // The pieces may refer to these, whether or not there's a header.
    let mut attributes = manifest.build_attributes();
    let says = attributes.iter().any(|(n, _)| n.trim_matches('!') == "toc");
    if named && whole && !says {
        attributes.extend(manifest.toc.clone());
    }
    let author = manifest.author.as_deref().filter(|_| named);
    Ok(BuildFront {
        // As written: the build fills it in.
        title: named.then(|| {
            manifest
                .title
                .clone()
                .unwrap_or_else(|| project.title.clone())
        }),
        author: author.map(|a| project.format().fill_in(a, &attributes)),
        attributes,
        root: std::path::absolute(&project.root)?,
    })
}

/// What `check` would say about the pieces' own text, which is worth hearing again in a build.
fn text_warnings(project: &Project, selected: &[usize]) -> Vec<String> {
    let of = |&i: &usize| {
        let piece = &project.pieces[i];
        let source = std::fs::read_to_string(&piece.path).unwrap_or_default();
        let found = project.format().warnings(&source).into_iter();
        found.map(|w| format!("{}: {}", piece.file, w.message))
    };
    selected.iter().flat_map(of).collect()
}

/// The whole project as `volksbuch` is given it, covers and all, for `job`.
pub fn pages(project: &Project, job: &Job, scratch: &Path) -> Result<Rendered> {
    let selected: Vec<usize> = (0..project.pieces.len())
        .filter(|&i| !project.pieces[i].excluded)
        .collect();
    if selected.is_empty() {
        bail!("there are no {} to show", project.manifest.piece_word.many);
    }
    let paths = paths(project, &selected)?;
    let paths: Vec<&Path> = paths.iter().map(PathBuf::as_path).collect();
    let front = front(project, false, true)?;
    let rendered = project
        .format()
        .build(scratch, &front, &paths, job.output)
        .map_err(anyhow::Error::msg)?;
    let mut rendered = with_covers(job, rendered)?;
    rendered.warnings.extend(text_warnings(project, &selected));
    Ok(rendered)
}

fn with_covers(job: &Job, mut rendered: Rendered) -> Result<Rendered> {
    let html = std::str::from_utf8(&rendered.bytes).context("the document isn't UTF-8")?;
    let (html, warnings) = job.add_covers(html)?;
    rendered.bytes = html.into_bytes();
    rendered.warnings.extend(warnings);
    Ok(rendered)
}

/// What an outline says about a project: its included pieces, in order.
#[derive(Debug, Serialize)]
pub struct Outline<'a> {
    pub title: &'a str,
    pub pieces: Vec<OutlinePiece<'a>>,
}

#[derive(Debug, Serialize)]
pub struct OutlinePiece<'a> {
    /// Its number among the pieces of its part.
    pub number: usize,
    pub part: Part,
    pub file: &'a str,
    pub title: &'a str,
    pub description: Option<&'a str>,
    pub status: &'a str,
    pub words: Option<usize>,
}

/// With `all`, the outline takes in the front and back matter.
pub fn outline_report(project: &Project, all: bool) -> Outline<'_> {
    let parts = Part::ALL.into_iter().filter(|p| all || *p == Part::Body);
    let pieces = parts.flat_map(|part| {
        let pieces = project.pieces[project.range(part)].iter();
        pieces.filter(|p| !p.excluded).enumerate()
    });
    let pieces = pieces.map(|(n, piece)| OutlinePiece {
        number: n + 1,
        part: piece.part,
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
pub fn outline(project: &Project, config: &ResolvedBuild, all: bool) -> Result<BuildOutput> {
    let report = outline_report(project, all);
    let rows: Vec<OutlineRow> = report
        .pieces
        .iter()
        .map(|piece| {
            [
                part_number(piece.part, piece.number),
                piece.title.to_string(),
                piece.description.unwrap_or_default().to_string(),
                piece.status.to_string(),
                piece.words.map(|w| w.to_string()).unwrap_or_default(),
            ]
        })
        .collect();
    let name = config
        .format
        .file_name(&format!("{}-outline", slug(&project.title)));
    let out = write_output(project, config, &name, |scratch| {
        project
            .format()
            .outline(scratch, &project.title, &rows, config.format)
            .map_err(anyhow::Error::msg)
    })?;
    Ok(BuildOutput {
        pieces: report.pieces.iter().map(|p| p.file.to_string()).collect(),
        ..out
    })
}

/// Turns the HTMLBook in `rendered` into the PDF `name`. If the cover is apart, its PDF goes
/// straight into the output folder, which holds `scratch`.
fn make_pdf(job: &Job, rendered: Rendered, scratch: &Path, name: &str) -> Result<Rendered> {
    let Rendered { bytes, warnings } = with_covers(job, rendered)?;
    job.run(&bytes, scratch, name)?;
    let read = |name: &str| {
        let path = scratch.join(name);
        std::fs::read(&path).with_context(|| format!("volksbuch made no {name}"))
    };
    let bytes = read(name)?;
    let cover = volksbuch::cover_name(name);
    if scratch.join(&cover).is_file()
        && let Some(dir) = scratch.parent()
    {
        write::atomic_write(&dir.join(&cover), &read(&cover)?, None)?;
    }
    Ok(Rendered { bytes, warnings })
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
                .filter(|(_, p)| match p.part {
                    Part::Front => !request.no_front,
                    Part::Body => true,
                    Part::Back => !request.no_back,
                })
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
        bail!("there are no {} to build", project.manifest.piece_word.many);
    }
    Ok(chosen)
}

fn write_output(
    project: &Project,
    config: &ResolvedBuild,
    name: &str,
    render: impl FnOnce(&Path) -> Result<Rendered>,
) -> Result<BuildOutput> {
    let dir = project.root.join(&config.output);
    std::fs::create_dir_all(&dir).with_context(|| format!("cannot create {}", dir.display()))?;
    // Working files go in a temp folder, so they never land among the pieces. The folder goes
    // inside the output folder because WASI has no system temp folder.
    let scratch = tempfile::tempdir_in(&dir).context("cannot make a temporary folder")?;
    let Rendered { bytes, warnings } = render(scratch.path())?;
    let path = dir.join(name);
    write::atomic_write(&path, &bytes, None)?;
    Ok(BuildOutput {
        path,
        pieces: Vec::new(),
        warnings,
    })
}

/// What a build of the piece `file` is called: `scenes/letters.adoc` gives `scenes-letters`, so
/// that pieces with the same name in different folders are kept apart.
fn piece_stem(file: &str) -> String {
    let path = Path::new(file).with_extension("");
    let parts = path.components().filter_map(|c| match c {
        Component::Normal(part) => Some(part.to_string_lossy()),
        _ => None,
    });
    parts.collect::<Vec<_>>().join("-")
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
    fn a_piece_in_a_folder_is_named_for_both() {
        assert_eq!(piece_stem("letters.adoc"), "letters");
        assert_eq!(piece_stem("./scenes/letters.adoc"), "scenes-letters");
        assert_eq!(piece_stem("a/b/part.1.adoc"), "a-b-part.1");
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("The Salt Year"), "the-salt-year");
        assert_eq!(slug("  Hello, World!  "), "hello-world");
        assert_eq!(slug("???"), "book");
    }
}
