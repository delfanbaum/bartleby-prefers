//! Poems: a fenced block marked `verse`, then who it's by, if anyone.
//!
//! ````text
//! ```verse A. Poet, Some Book
//! One line of verse,
//!     and another, *indented*
//! ```
//! ````
//!
//! Every line break and space is kept, and markup within the lines works as it does in prose.

use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag, TagEnd};

/// Put before each line so that none can start a list, heading or other block. It has to be
/// punctuation, so that emphasis and curly quotes still work at the start of a line.
const GUARD: char = ';';

/// Who a code block that is a poem is by (perhaps nobody), or `None` if it is code.
pub(super) fn attribution<'a>(kind: &'a CodeBlockKind) -> Option<&'a str> {
    let CodeBlockKind::Fenced(info) = kind else {
        return None;
    };
    let info = info.trim();
    let (language, by) = info.split_once(char::is_whitespace).unwrap_or((info, ""));
    (language == "verse").then(|| by.trim())
}

/// The inside of a poem as inline markup. Each line break is a `Text("\n")`, and comments are
/// left out.
pub(super) fn events(block: &str, options: Options) -> Vec<Event<'static>> {
    let lines: Vec<&str> = block.trim_end().lines().collect();
    let first = lines.iter().position(|l| !l.trim().is_empty()).unwrap_or(0);
    let guarded: Vec<String> = lines[first..]
        .iter()
        .map(|l| format!("{GUARD}{}", l.replace('\t', "    ")))
        .collect();
    let mut events = Vec::new();
    let mut guard = true;
    let mut comment = false;
    for event in Parser::new_ext(&guarded.join("\n"), options) {
        match event {
            Event::Start(Tag::Paragraph) | Event::End(TagEnd::Paragraph) => {}
            Event::SoftBreak | Event::HardBreak => {
                guard = true;
                events.push(Event::Text("\n".into()));
            }
            Event::InlineHtml(html) if html.starts_with("<!--") => comment = true,
            Event::Text(text) => {
                let text = match text.strip_prefix(GUARD) {
                    Some(rest) if guard => rest.to_string(),
                    _ => text.to_string(),
                };
                guard = false;
                // The space before a comment goes with it.
                if !text.is_empty() {
                    events.push(Event::Text(text.into()));
                }
            }
            other => events.push(other.into_static()),
        }
    }
    if comment {
        trim_lines(&mut events);
    }
    events
}

/// Takes off the spaces that a comment at the end of a line leaves behind.
fn trim_lines(events: &mut [Event]) {
    let mut at_end = true;
    for event in events.iter_mut().rev() {
        match event {
            Event::Text(text) if &**text == "\n" => at_end = true,
            Event::Text(text) if at_end => {
                let trimmed = text.trim_end().to_string();
                at_end = trimmed.is_empty();
                *text = trimmed.into();
            }
            Event::End(_) => {}
            _ => at_end = false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pulldown_cmark::html;

    fn marked_up(block: &str) -> String {
        let mut out = String::new();
        let options = Options::ENABLE_SMART_PUNCTUATION | Options::ENABLE_TABLES;
        html::push_html(&mut out, events(block, options).into_iter());
        out
    }

    #[test]
    fn lines_and_indents_are_kept_and_nothing_becomes_a_block() {
        let poem = "\n# not a heading\n- not a list\n\n    indented   wide\n---\n1. one\n";
        // Dashes are set as they are anywhere else.
        assert_eq!(marked_up(poem), poem.trim().replace("---", "\u{2014}"));
    }

    #[test]
    fn markup_works_at_the_start_of_a_line() {
        assert_eq!(
            marked_up("_so_ it *goes*\n\"Now,\" **she**\nsaid; <!-- TODO: x -->\n; so"),
            "<em>so</em> it <em>goes</em>\n\u{201c}Now,\u{201d} <strong>she</strong>\nsaid;\n; so"
        );
    }
}
