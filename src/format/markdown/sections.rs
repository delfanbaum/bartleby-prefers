//! A piece split at its headings and scene breaks. Each stretch is counted on its own, so that
//! the counts follow the same rules as the piece's.

use std::ops::Range;
use std::path::Path;

use pulldown_cmark::{Event, HeadingLevel, Parser, Tag, TagEnd};

use super::{Markdown, line_of, options, split as front_matter};
use crate::format::{Format, Section};

/// A heading or a scene break, not inside any other block.
struct Divider {
    range: Range<usize>,
    title: Option<String>,
    /// The first level 1 heading names the document rather than a section of it.
    names_document: bool,
}

pub(super) fn split(source: &str) -> Vec<Section> {
    let (_, start) = front_matter(source);
    let body = &source[start..];
    let mut dividers: Vec<Divider> = Vec::new();
    let mut depth = 0;
    let mut heading = false;
    let mut named = false;
    for (event, range) in Parser::new_ext(body, options()).into_offset_iter() {
        match event {
            Event::Start(Tag::Heading { level, .. }) if depth == 0 => {
                let names_document = level == HeadingLevel::H1 && !named;
                named |= names_document;
                dividers.push(Divider {
                    range,
                    title: Some(String::new()),
                    names_document,
                });
                heading = true;
                depth += 1;
            }
            Event::Start(_) => depth += 1,
            Event::End(end) => {
                heading &= !matches!(end, TagEnd::Heading(_));
                depth -= 1;
            }
            Event::Rule if depth == 0 => dividers.push(Divider {
                range,
                title: None,
                names_document: false,
            }),
            Event::Text(t) | Event::Code(t) if heading => {
                if let Some(title) = dividers.last_mut().and_then(|d| d.title.as_mut()) {
                    title.push_str(&t);
                }
            }
            _ => {}
        }
    }

    let mut sections = Vec::new();
    for n in 0..=dividers.len() {
        let before = n.checked_sub(1).map(|i| &dividers[i]);
        let from = before.map_or(0, |d| d.range.end);
        let end = dividers.get(n).map_or(body.len(), |d| d.range.start);
        let text = &body[from..end.max(from)];
        let title = before
            .filter(|d| !d.names_document)
            .and_then(|d| d.title.clone());
        let own = Markdown
            .analyze(Path::new(""), text, &[])
            .map_or(0, |a| a.words);
        let words = own + title.as_deref().map_or(0, |t| t.split_whitespace().count());
        if words == 0 {
            continue;
        }
        let (opening, at) = opening(text);
        let at = match (&title, before) {
            (Some(_), Some(d)) => d.range.start,
            _ => from + at,
        };
        let line = line_of(source, start + at);
        sections.push(Section {
            file: None,
            before: source.split_inclusive('\n').take(line - 1).collect(),
            line,
            title,
            opening,
            words,
        });
    }
    sections
}

/// The first line of text, without its markup, and where it starts.
fn opening(text: &str) -> (String, usize) {
    let mut found = String::new();
    let mut at = 0;
    for (event, range) in Parser::new_ext(text, options()).into_offset_iter() {
        match event {
            Event::Text(t) | Event::Code(t) => {
                if found.is_empty() {
                    at = range.start;
                }
                found.push_str(&t);
            }
            Event::SoftBreak | Event::HardBreak | Event::End(TagEnd::Paragraph | TagEnd::Item)
                if !found.is_empty() =>
            {
                break;
            }
            _ => {}
        }
    }
    (found.trim().to_string(), at)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_start_at_breaks_and_headings() {
        let source = "---\nstatus: done\n---\n\n# The House\n\n<!-- note -->\nOne *two* three.\n\n---\n\n\
                      Four five.\n\n> ---\n\n## Upstairs\n\nSix.\n\n---\n";
        let found: Vec<_> = split(source)
            .into_iter()
            .map(|s| (s.line, s.title, s.opening, s.words))
            .collect();
        assert_eq!(found[0], (8, None, "One two three.".to_string(), 3));
        assert_eq!((found[1].0, found[1].2.as_str()), (12, "Four five."));
        assert_eq!(found[2], (16, Some("Upstairs".into()), "Six.".into(), 2));
        assert_eq!(found.len(), 3, "{found:?}");
    }
}
