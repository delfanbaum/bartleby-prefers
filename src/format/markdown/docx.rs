//! Markdown built as a DOCX manuscript: `asciidocr-markdown` makes `asciidocr`'s document graph of
//! the pieces, and `asciidocr` writes it as it writes AsciiDoc.

use std::path::Path;

use asciidocr::backends::docx::{DocxOptions, render_docx_to_bytes};
use asciidocr::graph::build::{Block, DocumentBuilder, HorizontalAlignment, Inline, TableRow};
use asciidocr_markdown::pulldown_cmark::{Event, HeadingLevel, Tag, TagEnd};
use asciidocr_markdown::{
    CodeBlock, Converted, Options, convert_events, events, inlines_of_events, use_github_ids,
};

use super::html::{read, strip_comments};
use super::{line_of, split, verse};
use crate::format::{BuildFront, OutlineRow, Rendered};
use crate::logged;

/// The pieces, in order, each starting its chapter with its `#` heading.
pub(super) fn book(front: &BuildFront, pieces: &[&Path]) -> Result<Rendered, String> {
    let mut document = document(front, &front.attributes);
    let title = front.title.as_deref().filter(|t| !t.is_empty());
    if let Some(title) = title {
        document.title([Inline::text(title)]);
        authors(&mut document, front);
    }
    let mut warnings = Vec::new();
    for path in pieces {
        let converted = piece(front, path, false, &mut warnings)?;
        for block in converted.blocks {
            document.push(block);
        }
    }
    render(document, title.is_some(), warnings)
}

/// One piece as a document of its own. Its title, if it has one, is the document's.
pub(super) fn article(front: &BuildFront, path: &Path) -> Result<Rendered, String> {
    // The project may be a book, but this isn't.
    let attributes: Vec<_> = front
        .attributes
        .iter()
        .filter(|(name, _)| name.trim_matches('!') != "doctype")
        .cloned()
        .collect();
    let mut document = document(front, &attributes);
    let mut warnings = Vec::new();
    let converted = piece(front, path, true, &mut warnings)?;
    if let Some(title) = converted.title {
        document.title(title);
        authors(&mut document, front);
    }
    for block in converted.blocks {
        document.push(block);
    }
    render(document, false, warnings)
}

/// A table of the pieces.
pub(super) fn outline(title: &str, rows: &[OutlineRow]) -> Result<Rendered, String> {
    let mut document = DocumentBuilder::new();
    document.title([Inline::text(&format!("{title}: outline"))]);
    let row = |cells: &[&str]| TableRow::new(cells.iter().map(|c| [Inline::text(c)]));
    let head = row(&["#", "Title", "Description", "Status", "Words"]);
    let body = rows.iter().map(|r| row(&r.each_ref().map(String::as_str)));
    let table = Block::table([HorizontalAlignment::Left; 5], Some(head), body)
        .map_err(|e| e.to_string())?;
    document.push(table);
    render(document, false, Vec::new())
}

fn document(front: &BuildFront, attributes: &[(String, String)]) -> DocumentBuilder {
    let mut document = DocumentBuilder::new();
    use_github_ids(&mut document);
    // Images' paths are made whole as each piece is read.
    document.base_directory(&front.root);
    for (name, value) in attributes {
        if name.trim_matches('!') == name {
            document.attribute(name, value);
        } else {
            document.unset_attribute(name.trim_matches('!'));
        }
    }
    document
}

/// The authors, written as on an AsciiDoc author line: `Name <email>; Name`.
fn authors(document: &mut DocumentBuilder, front: &BuildFront) {
    let line = front.author.as_deref().unwrap_or_default();
    for author in line.split(';').map(str::trim).filter(|a| !a.is_empty()) {
        match author.strip_suffix('>').and_then(|a| a.split_once('<')) {
            Some((name, email)) => document.author(name.trim(), Some(email)),
            None => document.author(author, None),
        };
    }
}

/// Reads and converts a piece. With `alone`, its first `#` heading is the document's title.
fn piece(
    front: &BuildFront,
    path: &Path,
    alone: bool,
    warnings: &mut Vec<String>,
) -> Result<Converted, String> {
    let (name, source) = read(path)?;
    let name = path
        .strip_prefix(&front.root)
        .map_or(name, |inside| inside.display().to_string());
    let (metadata, start) = split(&source);
    let mut options = Options::default();
    options.first_heading_is_title = alone;
    options.smart_punctuation = true;

    let folder = path.parent().unwrap_or(&front.root);
    let (converted, logged) = logged::warnings(|| {
        let mut events = events(&source[start..], line_of(&source, start), &options);
        let mut unclosed = false;
        let mut html = String::new();
        let mut titled = false;
        for (event, _) in &mut events {
            match event {
                Event::Html(text) => html.push_str(text),
                Event::InlineHtml(text) => unclosed |= strip_comments(text).1,
                Event::End(TagEnd::HtmlBlock) => {
                    unclosed |= strip_comments(&std::mem::take(&mut html)).1;
                }
                Event::Start(Tag::Heading { level, .. }) => titled |= *level == HeadingLevel::H1,
                _ => {}
            }
        }
        let missing = find_images(&mut events, folder, &front.root);
        // A title that is only in the front matter heads the piece.
        let title = metadata.and_then(|m| m.get("title"));
        if let Some(title) = title.filter(|t| !t.is_empty() && !titled) {
            let level = HeadingLevel::H1;
            let heading = Tag::Heading {
                level,
                id: None,
                classes: Vec::new(),
                attrs: Vec::new(),
            };
            let line = 1;
            events.splice(
                ..0,
                [
                    (Event::Start(heading), line),
                    (Event::Text(title.into()), line),
                    (Event::End(TagEnd::Heading(level)), line),
                ],
            );
        }
        let converted = convert_events(events, &options, |code| poem(code, &options));
        (converted, unclosed, missing)
    });
    let (converted, unclosed, missing) = converted;
    warnings.extend(missing.into_iter().map(|m| format!("{name}: {m}")));
    warnings.extend(logged.into_iter().map(|w| format!("{name}: {w}")));
    if unclosed {
        warnings.push(format!(
            "{name}: a comment is never closed, so what follows it is left out"
        ));
    }
    Ok(converted)
}

/// Points each image at its file: the one beside its piece, or failing that the one in the
/// project folder. DOCX can't be built with an image that isn't there, so one that is in neither
/// is left as its alt text, and said to be missing.
fn find_images(events: &mut Vec<(Event, usize)>, folder: &Path, root: &Path) -> Vec<String> {
    let mut missing = Vec::new();
    // Whether each image that is open is being taken out.
    let mut open = Vec::new();
    events.retain_mut(|(event, _)| match event {
        Event::Start(Tag::Image { dest_url, .. }) => {
            let written = dest_url.replace("%20", " ");
            let found = [folder, root]
                .into_iter()
                .map(|from| from.join(&written))
                .find(|path| path.is_file());
            open.push(found.is_none());
            match found {
                // The converter decodes `%`, which here is only part of a name.
                Some(path) => *dest_url = path.display().to_string().replace('%', "%25").into(),
                None => missing.push(format!("there's no image {written}")),
            }
            !open.last().copied().unwrap_or_default()
        }
        Event::End(TagEnd::Image) => !open.pop().unwrap_or_default(),
        _ => true,
    });
    missing
}

/// A poem, if that is what a code block is marked as.
fn poem(code: &CodeBlock, options: &Options) -> Option<Vec<Block>> {
    let info = code.info.trim();
    let (language, by) = info.split_once(char::is_whitespace).unwrap_or((info, ""));
    if language != "verse" {
        return None;
    }
    // Blank lines above the poem are dropped, but still count.
    let blank = code
        .code
        .lines()
        .take_while(|l| l.trim().is_empty())
        .count();
    let mut line = code.line + 1 + blank;
    let parsing = super::options() | super::Options::ENABLE_SMART_PUNCTUATION;
    let events = verse::events(code.code, parsing).into_iter().map(|event| {
        let at = line;
        line += usize::from(matches!(&event, Event::Text(t) if &**t == "\n"));
        (event, at)
    });
    let mut block = Block::verse(inlines_of_events(events, options)).at_line(code.line);
    // An attribution can only be text, so any formatting in it is lost.
    let by: String = verse::events(by, parsing)
        .into_iter()
        .filter_map(|event| match event {
            Event::Text(t) | Event::Code(t) => Some(t.into_string()),
            _ => None,
        })
        .collect();
    // As in AsciiDoc, what follows the first comma is the work it's from.
    let (author, work) = match by.split_once(',') {
        Some((author, work)) => (author.trim(), Some(work.trim())),
        None => (by.as_str(), None),
    };
    if !author.is_empty() {
        block = block.with_attribution(Some(author), work);
    }
    Some(vec![block])
}

fn render(
    document: DocumentBuilder,
    title_page: bool,
    mut warnings: Vec<String>,
) -> Result<Rendered, String> {
    let (bytes, logged) = logged::warnings(|| {
        let graph = document.finish().map_err(|e| e.to_string())?;
        let mut options = DocxOptions::default();
        options.title_page = title_page;
        render_docx_to_bytes(&graph, &options).map_err(|e| e.to_string())
    });
    warnings.extend(logged);
    Ok(Rendered {
        bytes: bytes?,
        warnings,
    })
}
