//! The table of contents of a built Markdown project: its pieces' titles and the headings one
//! level below them, as in one that `asciidocr` makes.

use pulldown_cmark::{Event, HeadingLevel, Tag, TagEnd};

use super::html::{escape, render};
use crate::format::BuildFront;

/// Where it goes, until every heading is known. No comment of the writer's reaches the output,
/// so this can't be one.
pub(super) const PLACE: &str = "<!-- contents -->\n";

#[derive(Default)]
pub(super) struct Contents {
    /// What each heading links to and says, as HTML, with those under it.
    chapters: Vec<(Heading, Vec<Heading>)>,
    count: usize,
}

struct Heading {
    id: String,
    text: String,
}

impl Contents {
    /// An empty one, if `front` asks for one at all.
    pub fn wanted(front: &BuildFront) -> Option<Contents> {
        let toc = |name: &str| name.trim_matches('!') == "toc";
        let last = front.attributes.iter().rfind(|(name, _)| toc(name));
        last.is_some_and(|(name, _)| name == "toc")
            .then(Contents::default)
    }

    /// Lists the headings in a piece's `events`, and gives each an ID to link to.
    pub fn add(&mut self, events: &mut [Event]) {
        // Headings inside quotations and lists aren't the book's.
        let mut depth = 0;
        for at in 0..events.len() {
            let top = depth == 0;
            match &events[at] {
                Event::Start(_) => depth += 1,
                Event::End(_) => depth -= 1,
                _ => {}
            }
            let level = match &events[at] {
                Event::Start(Tag::Heading { level, .. }) if top => *level,
                _ => continue,
            };
            if !matches!(level, HeadingLevel::H1 | HeadingLevel::H2) {
                continue;
            }
            let inside = events[at + 1..].iter();
            let inside = inside.take_while(|e| !matches!(e, Event::End(TagEnd::Heading(_))));
            // Links and notes belong to the heading itself.
            let text = inside.filter(|e| {
                !matches!(
                    e,
                    Event::Start(Tag::Link { .. } | Tag::Image { .. })
                        | Event::End(TagEnd::Link | TagEnd::Image)
                        | Event::FootnoteReference(_)
                        | Event::InlineHtml(_)
                )
            });
            let text = render(text.cloned().collect());
            self.count += 1;
            let heading = Heading {
                id: format!("section-{}", self.count),
                text: text.trim().to_string(),
            };
            if let Event::Start(Tag::Heading { id, .. }) = &mut events[at] {
                *id = Some(heading.id.clone().into());
            }
            match self.chapters.last_mut() {
                Some((_, under)) if level == HeadingLevel::H2 => under.push(heading),
                _ => self.chapters.push((heading, Vec::new())),
            }
        }
    }

    /// `body` with the list in its place, in a `nav` with this `attribute` and a heading of this
    /// `level`. With nothing to list, there's no `nav`.
    pub fn put_in(&self, body: &str, front: &BuildFront, attribute: &str, level: usize) -> String {
        if self.chapters.is_empty() {
            return body.replacen(PLACE, "", 1);
        }
        let titled = front.attributes.iter().rfind(|(n, _)| n == "toc-title");
        let title = titled.map_or("Table of Contents", |(_, title)| title);
        let link = |h: &Heading| format!("<a href=\"#{}\">{}</a>", h.id, h.text);
        let mut list = String::new();
        for (chapter, under) in &self.chapters {
            list.push_str(&format!("<li>{}", link(chapter)));
            if !under.is_empty() {
                let items: String = under
                    .iter()
                    .map(|h| format!("<li>{}</li>\n", link(h)))
                    .collect();
                list.push_str(&format!("\n<ol>\n{items}</ol>\n"));
            }
            list.push_str("</li>\n");
        }
        let nav = format!(
            "<nav {attribute}>\n<h{level}>{}</h{level}>\n<ol>\n{list}</ol>\n</nav>\n",
            escape(title)
        );
        body.replacen(PLACE, &nav, 1)
    }
}
