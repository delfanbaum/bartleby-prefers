//! Markdown built as HTMLBook, structured as `asciidocr` structures AsciiDoc: sections inside
//! sections, notes where they're referred to, and a figure for an image by itself.

use std::collections::HashMap;
use std::path::Path;

use pulldown_cmark::{CowStr, Event, HeadingLevel, Options, Tag, TagEnd, html};

use super::contents::{self, Contents};
use super::html::{Piece, escape, language, parse, read, render, verse_markup};
use crate::format::{BuildFront, Rendered};
use crate::volksbuch::locate_images;

/// The document being put together.
struct Page<'a> {
    front: &'a BuildFront,
    book: bool,
    /// How far a heading's level is above its section's: 1 where a first-level heading is a
    /// chapter or the document's title, not a section.
    offset: usize,
    body: String,
    /// The levels of the headings whose sections are open.
    open: Vec<usize>,
    /// Whether the title page is open. What comes before the first section goes on it.
    title_page: bool,
    contents: Option<Contents>,
    warnings: Vec<String>,
}

/// The pieces, in order. Images get their full paths if `locate` says so.
pub(super) fn book(front: &BuildFront, pieces: &[&Path], locate: bool) -> Result<Rendered, String> {
    let doctype = front.attributes.iter().find(|(name, _)| name == "doctype");
    let book = doctype.is_some_and(|(_, value)| value == "book");
    let mut page = Page::new(front, book, usize::from(book));
    page.contents = Contents::wanted(front);
    let title = front.title.as_deref().filter(|t| !t.is_empty());
    if let Some(title) = title {
        page.header(&escape(title));
    }
    // After a title page, it has to wait until that's closed.
    if page.contents.is_some() && !page.title_page {
        page.body.push_str(contents::PLACE);
    }
    for path in pieces {
        let (name, source) = read(path)?;
        let piece = page.parse(&name, &source);
        page.add(piece, path, &name, locate);
    }
    Ok(page.finish(title.unwrap_or_default()))
}

/// One piece as a document of its own. Its title, if it has one, is the document's.
pub(super) fn article(front: &BuildFront, path: &Path, locate: bool) -> Result<Rendered, String> {
    let (name, source) = read(path)?;
    let mut page = Page::new(front, false, 1);
    let mut piece = page.parse(&name, &source);
    let mut title = String::new();
    if let Some(Event::Start(Tag::Heading {
        level: HeadingLevel::H1,
        ..
    })) = piece.events.first()
        && let Some(end) = piece.events.iter().position(is_heading_end)
    {
        let heading: Vec<Event> = piece.events.drain(..=end).collect();
        title = plain(&heading);
        page.header(&render(heading[1..end].to_vec()));
    }
    page.add(piece, path, &name, locate);
    Ok(page.finish(&title))
}

impl<'a> Page<'a> {
    fn new(front: &'a BuildFront, book: bool, offset: usize) -> Page<'a> {
        Page {
            front,
            book,
            offset,
            body: String::new(),
            open: Vec::new(),
            title_page: false,
            contents: None,
            warnings: Vec::new(),
        }
    }

    fn author(&self) -> Option<&'a str> {
        self.front.author.as_deref().filter(|a| !a.is_empty())
    }

    /// The document's title, as HTML, and its author. What follows the last colon is the
    /// subtitle, as in AsciiDoc.
    fn header(&mut self, title: &str) {
        let (title, subtitle) = match title.rsplit_once(": ") {
            // Not one inside markup, such as an emphasized title with a colon in it.
            Some((title, rest)) if !rest.contains('<') => (title, Some(rest)),
            _ => (title, None),
        };
        let mut lines = format!("<h1>{title}</h1>\n");
        if let Some(subtitle) = subtitle {
            lines.push_str(&format!("<p data-type=\"subtitle\">{subtitle}</p>\n"));
        }
        if let Some(author) = self.author() {
            lines.push_str(&format!("<p data-type=\"author\">{}</p>\n", escape(author)));
        }
        if self.book {
            self.title_page = true;
            self.body = format!("<section data-type=\"titlepage\">\n{lines}");
        } else {
            self.body = format!("<header>\n{lines}</header>\n");
        }
    }

    fn parse<'s>(&mut self, name: &str, source: &'s str) -> Piece<'s> {
        // Notes are put where they're referred to, so their labels don't show.
        let mut piece = parse(source, 0, verse_block);
        let problems = piece.problems.drain(..);
        self.warnings
            .extend(problems.map(|p| format!("{name}: {p}")));
        piece
    }

    fn add(&mut self, mut piece: Piece, path: &Path, name: &str, locate: bool) {
        if let Some(contents) = &mut self.contents {
            contents.add(&mut piece.events);
        }
        let events = inline_notes(piece.events);
        let events = self.sections(figures(events));
        let mut out = render(events);
        if locate {
            let folder = path.parent().unwrap_or(&self.front.root);
            let name = path
                .strip_prefix(&self.front.root)
                .map_or_else(|_| name.to_string(), |inside| inside.display().to_string());
            out = locate_images(&out, &name, folder, &self.front.root, &mut self.warnings);
        }
        self.body.push_str(&out);
    }

    /// Puts a section around each heading and what is under it. The last ones stay open, so that
    /// a piece without a title follows on from the one before.
    fn sections<'e>(&mut self, events: Vec<Event<'e>>) -> Vec<Event<'e>> {
        let mut out = Vec::new();
        // Headings inside quotations and lists don't start sections.
        let mut depth = 0;
        let mut heading = None;
        for event in events {
            match event {
                Event::Start(Tag::Heading { level, id, .. }) if depth == 0 => {
                    depth += 1;
                    let level = level as usize;
                    let section = level.saturating_sub(self.offset);
                    // A second first-level heading in an article can't be a title too.
                    let section = if self.book { section } else { section.max(1) };
                    let mut html = self.close(level);
                    let kind = match section {
                        0 => "chapter".to_string(),
                        n => format!("sect{n}"),
                    };
                    let tag = section.max(1);
                    let id = id.map_or(String::new(), |id| format!(" id=\"{id}\""));
                    html.push_str(&format!("<section data-type=\"{kind}\"{id}>\n<h{tag}>"));
                    self.open.push(level);
                    heading = Some(tag);
                    out.push(Event::Html(html.into()));
                }
                Event::End(TagEnd::Heading(_)) if depth == 1 && heading.is_some() => {
                    depth -= 1;
                    let tag = heading.take().unwrap_or(1);
                    out.push(Event::Html(format!("</h{tag}>\n").into()));
                }
                event => {
                    match event {
                        Event::Start(_) => depth += 1,
                        Event::End(_) => depth -= 1,
                        _ => {}
                    }
                    out.push(event);
                }
            }
        }
        out
    }

    /// Ends the open sections that a heading of `level` can't be inside.
    fn close(&mut self, level: usize) -> String {
        let mut html = String::new();
        if std::mem::take(&mut self.title_page) {
            html.push_str("</section>\n");
            if self.contents.is_some() {
                html.push_str(contents::PLACE);
            }
        }
        while self.open.pop_if(|open| *open >= level).is_some() {
            html.push_str("</section>\n");
        }
        html
    }

    fn finish(mut self, title: &str) -> Rendered {
        let end = self.close(0);
        self.body.push_str(&end);
        if let Some(contents) = &self.contents {
            self.body = contents.put_in(&self.body, self.front, "data-type=\"toc\"", 1);
        }
        let author = self
            .author()
            .map(|author| format!("<meta name=\"author\" content=\"{}\"/>\n", escape(author)));
        let html = format!(
            "<!DOCTYPE html>\n<html xmlns=\"http://www.w3.org/1999/xhtml\" lang=\"{}\">\n<head>\n\
             <title>{}</title>\n<meta charset=\"UTF-8\"/>\n{}</head>\n<body data-type=\"{}\">\n\
             {}</body>\n</html>\n",
            escape(language(self.front).unwrap_or("en")),
            escape(title),
            author.unwrap_or_default(),
            if self.book { "book" } else { "article" },
            self.body,
        );
        Rendered {
            bytes: html.into_bytes(),
            warnings: self.warnings,
        }
    }
}

fn is_heading_end(event: &Event) -> bool {
    matches!(event, Event::End(TagEnd::Heading(_)))
}

/// The text of some events, without markup.
fn plain(events: &[Event]) -> String {
    let text = events.iter().filter_map(|event| match event {
        Event::Text(text) | Event::Code(text) => Some(text.as_ref()),
        Event::SoftBreak | Event::HardBreak => Some(" "),
        _ => None,
    });
    text.collect()
}

fn verse_block(text: &str, by: &str, options: Options) -> String {
    let poem = format!(
        "<pre data-type=\"verse\">{}</pre>",
        verse_markup(text, options)
    );
    if by.is_empty() {
        return poem + "\n";
    }
    let by = verse_markup(by, options);
    format!("<blockquote>{poem}<p data-type=\"attribution\">{by}</p></blockquote>\n")
}

/// Moves each note to where it's referred to.
fn inline_notes(events: Vec<Event>) -> Vec<Event> {
    let mut notes: HashMap<CowStr, Vec<Event>> = HashMap::new();
    let mut text = Vec::new();
    let mut current = None;
    for event in events {
        match (event, &current) {
            (Event::Start(Tag::FootnoteDefinition(name)), _) => {
                notes.entry(name.clone()).or_default();
                current = Some(name);
            }
            (Event::End(TagEnd::FootnoteDefinition), _) => current = None,
            // A note can't have notes of its own.
            (Event::FootnoteReference(_), Some(_)) => {}
            (event, Some(name)) => notes.entry(name.clone()).or_default().push(event),
            (event, None) => text.push(event),
        }
    }
    let notes: HashMap<_, _> = notes
        .into_iter()
        .map(|(name, events)| (name, note(events)))
        .collect();
    text.into_iter()
        .map(|event| match event {
            Event::FootnoteReference(name) => {
                let note = notes.get(&name).cloned().unwrap_or_default();
                Event::InlineHtml(note.into())
            }
            event => event,
        })
        .collect()
}

/// A note as it goes inside a paragraph, so its own paragraphs become lines.
fn note(events: Vec<Event>) -> String {
    let mut inside = Vec::new();
    for event in events {
        match event {
            Event::Start(Tag::Paragraph) if inside.is_empty() => {}
            Event::Start(Tag::Paragraph) => inside.push(Event::InlineHtml("<br/>".into())),
            Event::End(TagEnd::Paragraph) => {}
            event => inside.push(event),
        }
    }
    let mut out = String::new();
    html::push_html(&mut out, inside.into_iter());
    format!("<span data-type=\"footnote\">{}</span>", out.trim_end())
}

/// Makes a figure of each image that is a paragraph of its own. Its title is the caption.
fn figures(events: Vec<Event>) -> Vec<Event> {
    let mut out: Vec<Event> = Vec::new();
    let mut rest = events.into_iter().peekable();
    while let Some(event) = rest.next() {
        let starts = matches!(event, Event::Start(Tag::Paragraph))
            && matches!(rest.peek(), Some(Event::Start(Tag::Image { .. })));
        if !starts {
            out.push(event);
            continue;
        }
        let mut paragraph = vec![event];
        for event in rest.by_ref() {
            let end = matches!(event, Event::End(TagEnd::Paragraph));
            paragraph.push(event);
            if end {
                break;
            }
        }
        let image_end = paragraph
            .iter()
            .position(|e| matches!(e, Event::End(TagEnd::Image)));
        if image_end != Some(paragraph.len() - 2) {
            out.extend(paragraph);
            continue;
        }
        let mut caption = String::new();
        if let Some(Event::Start(Tag::Image { title, .. })) = paragraph.get_mut(1) {
            caption = escape(&std::mem::replace(title, "".into()));
        }
        if !caption.is_empty() {
            caption = format!("<figcaption>{caption}</figcaption>");
        }
        let last = paragraph.len() - 1;
        paragraph[0] = Event::Html("<figure>".into());
        paragraph[last] = Event::Html(format!("{caption}</figure>\n").into());
        out.extend(paragraph);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Builds pieces in a folder with one image, `poems/a b.png`.
    fn built(pieces: &[(&str, &str)], doctype: &str, locate: bool) -> (String, Vec<String>) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("poems")).unwrap();
        std::fs::write(dir.path().join("poems/a b.png"), "").unwrap();
        let mut paths = Vec::new();
        for (name, text) in pieces {
            paths.push(dir.path().join(name));
            std::fs::write(dir.path().join(name), text).unwrap();
        }
        let paths: Vec<&Path> = paths.iter().map(|p| p.as_path()).collect();
        let front = BuildFront {
            title: Some("Tides: Poems & Such".into()),
            author: Some("A. Poet".into()),
            attributes: vec![("doctype".into(), doctype.into())],
            root: dir.path().into(),
        };
        let out = match doctype {
            "alone" => article(&front, paths[0], locate),
            _ => book(&front, &paths, locate),
        }
        .unwrap();
        (String::from_utf8(out.bytes).unwrap(), out.warnings)
    }

    fn body(html: &str) -> &str {
        let start = html.find("<body").unwrap();
        &html[start..html.find("\n</html>").unwrap()]
    }

    const PIECES: [(&str, &str); 3] = [
        ("a.md", "For *M.*\n"),
        (
            "b.md",
            "# Ebb\n\nOne.\n\n## Low\n\n### Lower\n\n> # Quoted\n",
        ),
        ("c.md", "---\ntitle: Flow\n---\n\nTwo.\n"),
    ];

    #[test]
    fn a_book_has_a_title_page_and_chapters() {
        let (html, _) = built(&PIECES, "book", false);
        assert_eq!(
            body(&html),
            "<body data-type=\"book\">\n<section data-type=\"titlepage\">\n<h1>Tides</h1>\n\
             <p data-type=\"subtitle\">Poems &amp; Such</p>\n<p data-type=\"author\">A. Poet</p>\n\
             <p>For <em>M.</em></p>\n</section>\n\
             <section data-type=\"chapter\">\n<h1>Ebb</h1>\n<p>One.</p>\n\
             <section data-type=\"sect1\">\n<h1>Low</h1>\n\
             <section data-type=\"sect2\">\n<h2>Lower</h2>\n\
             <blockquote>\n<h1>Quoted</h1>\n</blockquote>\n</section>\n</section>\n</section>\n\
             <section data-type=\"chapter\">\n<h1>Flow</h1>\n<p>Two.</p>\n</section>\n</body>"
        );
    }

    #[test]
    fn an_article_has_a_header_and_sections() {
        let (html, _) = built(&PIECES, "article", false);
        let html = body(&html);
        assert!(html.contains("<p data-type=\"author\">A. Poet</p>\n</header>\n<p>For"));
        for part in [
            "<section data-type=\"sect1\">\n<h1>Ebb</h1>",
            "<section data-type=\"sect2\">\n<h2>Low</h2>",
            "<section data-type=\"sect3\">\n<h3>Lower</h3>",
        ] {
            assert!(html.contains(part), "no {part} in {html}");
        }
        assert_eq!(
            html.matches("<section").count(),
            html.matches("</section>").count()
        );
    }

    #[test]
    fn a_piece_alone_has_its_own_title() {
        let (html, _) = built(&[("a.md", "# The *Ebb*\n\n## Low\n")], "alone", false);
        assert!(html.contains("<title>The Ebb</title>"), "{html}");
        assert!(
            html.contains("<header>\n<h1>The <em>Ebb</em></h1>\n<p data-type=\"author\">"),
            "{html}"
        );
        assert!(html.contains("<section data-type=\"sect1\">\n<h1>Low</h1>"));
        assert!(!html.contains("Tides"), "{html}");
    }

    #[test]
    fn poems_notes_and_figures() {
        let text = "# A\n\n```verse B. Poet\nOne\n  *two*\n```\n\nSo[^1] it goes[^x].\n\n\
                    [^1]: A *note*.\n\n    More.\n\n[^x]: Other.\n\n\
                    ![Alt](p.png \"A \\\"cap\\\"\")\n\nSee ![x](q.png) here.\n";
        let (html, _) = built(&[("a.md", text)], "article", false);
        for part in [
            "<blockquote><pre data-type=\"verse\">One\n  <em>two</em></pre>\
             <p data-type=\"attribution\">B. Poet</p></blockquote>",
            "<p>So<span data-type=\"footnote\">A <em>note</em>.<br/>More.</span> it goes\
             <span data-type=\"footnote\">Other.</span>.</p>",
            "<figure><img src=\"p.png\" alt=\"Alt\" /><figcaption>A &quot;cap&quot;</figcaption></figure>",
            "<p>See <img src=\"q.png\" alt=\"x\" /> here.</p>",
        ] {
            assert!(html.contains(part), "no {part} in {html}");
        }
    }

    #[test]
    fn images_are_found_beside_their_piece() {
        let text = "Even ![in](<a b.png>) a line, or ![not](gone.png).\n";
        let (html, warnings) = built(&[("poems/a.md", text)], "article", true);
        assert!(html.contains("src=\"file:///"), "{html}");
        assert!(html.contains("/poems/a%20b.png\""), "{html}");
        assert_eq!(warnings, ["poems/a.md: there's no image gone.png"]);
    }
}
