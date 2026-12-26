//! Markdown: front matter, then a CommonMark body.
//!
//! Only reading is built. `read_only` keeps everything that would change a file away from the
//! methods that would do it.
//!
//! The front matter is split off here and never given to the parser. `pulldown-cmark`'s own
//! option for it can take the text between two `---` scene breaks for metadata and drop it.

use std::ops::Range;
use std::path::Path;

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use toml_edit::DocumentMut;

use super::{Analysis, BuildFront, Format, MetaKey, Metadata, ProjectNotes, Rendered, TodoMarker};
use crate::config::OutputFormat;

pub struct Markdown;

const NOT_YET: &str = "bart can't change or build Markdown projects yet";

impl Format for Markdown {
    fn name(&self) -> &'static str {
        "markdown"
    }

    fn label(&self) -> &'static str {
        "Markdown"
    }

    fn read_only(&self) -> Option<&'static str> {
        Some(NOT_YET)
    }

    fn notes_file(&self) -> &'static str {
        "_notes.md"
    }

    fn notes_template(&self) -> &'static str {
        "# Project notes\n\n## Notes\n\n## To-dos\n"
    }

    fn includes(&self, _source: &str) -> Vec<String> {
        Vec::new()
    }

    fn retarget_includes(
        &self,
        source: &str,
        _replace: &mut dyn FnMut(&str) -> Option<String>,
    ) -> String {
        source.to_string()
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["md", "markdown"]
    }

    fn read_metadata(&self, source: &str) -> Metadata {
        let front = split(source).0;
        let get = |key: MetaKey| front.as_ref().and_then(|f| f.get(key.name()));
        Metadata {
            status: get(MetaKey::Status),
            description: get(MetaKey::Description),
            target: get(MetaKey::Target),
        }
    }

    fn set_metadata(&self, source: &str, _key: MetaKey, _value: &str) -> String {
        source.to_string()
    }

    fn scaffold_metadata(&self, source: &str, _keys: &[MetaKey]) -> String {
        source.to_string()
    }

    fn new_piece(&self, title: &str) -> String {
        format!("# {title}\n")
    }

    fn notes(&self, source: &str) -> Vec<String> {
        comments(source)
            .into_iter()
            .filter_map(|(_, text)| {
                let note = text.strip_prefix("bart-next:")?.trim();
                (!note.is_empty()).then(|| note.to_string())
            })
            .collect()
    }

    fn project_notes(&self, _source: &str) -> ProjectNotes {
        ProjectNotes::default()
    }

    fn add_project_note(&self, _source: &str, _note: &str) -> Result<String, String> {
        Err(NOT_YET.to_string())
    }

    fn add_todo(&self, _source: &str, _text: &str) -> Result<String, String> {
        Err(NOT_YET.to_string())
    }

    fn add_next_note(&self, _source: &str, _entry: &str) -> Result<String, String> {
        Err(NOT_YET.to_string())
    }

    fn complete_todo(&self, source: &str, _line: usize) -> String {
        source.to_string()
    }

    fn todo_markers(&self, source: &str, marker: &str) -> Vec<TodoMarker> {
        comments(source)
            .into_iter()
            .filter_map(|(line, text)| {
                Some(TodoMarker {
                    text: text.strip_prefix(marker)?.trim().to_string(),
                    line,
                })
            })
            .collect()
    }

    fn warnings(&self, source: &str) -> Vec<String> {
        let (_, start) = split(source);
        let body = &source[start..];
        Parser::new_ext(body, options())
            .into_offset_iter()
            .filter(|(event, range)| {
                matches!(
                    event,
                    Event::Start(Tag::Heading {
                        level: HeadingLevel::H2,
                        ..
                    })
                ) && body[range.clone()]
                    .trim_end()
                    .lines()
                    .last()
                    .is_some_and(|l| l.trim().len() >= 3 && l.trim().chars().all(|c| c == '-'))
            })
            .map(|(_, range)| {
                let under = start + range.start + body[range].trim_end().len();
                format!(
                    "line {}: `---` makes the text above it a heading; for a scene break, leave a \
                     blank line before it",
                    line_of(source, under.saturating_sub(1))
                )
            })
            .collect()
    }

    fn analyze(&self, _path: &Path, source: &str) -> Result<Analysis, String> {
        let (front, start) = split(source);
        let mut text = String::new();
        let mut heading: Option<String> = None;
        let mut first_heading = None;
        // An image shows no text; its alt text only stands in for it.
        let mut images = 0;
        for event in Parser::new_ext(&source[start..], options()) {
            match event {
                Event::Start(Tag::Image { .. }) => images += 1,
                Event::End(TagEnd::Image) => images -= 1,
                Event::Text(t) | Event::Code(t) if images == 0 => {
                    text.push_str(&t);
                    if let Some(heading) = heading.as_mut() {
                        heading.push_str(&t);
                    }
                }
                Event::Start(Tag::Heading { .. }) => {
                    text.push(' ');
                    heading = Some(String::new());
                }
                Event::End(TagEnd::Heading(_)) => {
                    text.push(' ');
                    let done = heading.take().filter(|h| !h.trim().is_empty());
                    first_heading = first_heading.or(done);
                }
                // Markup inside a line doesn't break a word in two.
                Event::Start(
                    Tag::Emphasis | Tag::Strong | Tag::Strikethrough | Tag::Link { .. },
                )
                | Event::End(
                    TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough | TagEnd::Link,
                )
                | Event::InlineHtml(_)
                | Event::Html(_)
                | Event::Text(_)
                | Event::Code(_) => {}
                _ => text.push(' '),
            }
        }
        let title = front
            .and_then(|f| f.get("title"))
            .filter(|t| !t.is_empty())
            .or_else(|| first_heading.map(|h| h.trim().to_string()));
        Ok(Analysis {
            title,
            words: count_words(&text),
            ..Analysis::default()
        })
    }

    fn assemble(&self, _front: Option<&BuildFront>, _pieces: &[&Path]) -> String {
        String::new()
    }

    fn render(
        &self,
        _origin: &Path,
        _text: &str,
        _output: OutputFormat,
        _title_page: bool,
    ) -> Result<Rendered, String> {
        Err(NOT_YET.to_string())
    }

    #[cfg(feature = "tui")]
    fn preview(
        &self,
        _path: &Path,
        _source: &str,
        _width: usize,
        _line_numbers: bool,
    ) -> Result<String, String> {
        Err("Markdown previews aren't built yet".to_string())
    }

    fn quick_title(&self, source: &str) -> Option<String> {
        self.analyze(Path::new(""), source).ok()?.title
    }
}

fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
}

/// The metadata at the top of a file.
enum FrontMatter<'a> {
    Yaml(&'a str),
    Toml(DocumentMut),
}

impl FrontMatter<'_> {
    /// The value of a top-level key, as text.
    fn get(&self, key: &str) -> Option<String> {
        match self {
            FrontMatter::Yaml(text) => text
                .lines()
                .rev()
                .filter_map(yaml_entry)
                .find(|(k, _)| *k == key)
                .map(|(_, v)| yaml_value(v)),
            FrontMatter::Toml(doc) => {
                let item = doc.get(key)?;
                match item.as_str() {
                    Some(text) => Some(text.to_string()),
                    None => item.as_value().map(|v| v.to_string().trim().to_string()),
                }
            }
        }
    }
}

/// `key: value` at the start of a line.
fn yaml_entry(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.split_once(':')?;
    let named = !key.is_empty()
        && key
            .chars()
            .all(|c| c.is_alphanumeric() || c == '_' || c == '-');
    (named && (value.is_empty() || value.starts_with([' ', '\t']))).then_some((key, value.trim()))
}

/// A plain or quoted scalar. Anything more YAML can do is left as written.
fn yaml_value(written: &str) -> String {
    if let Some(inner) = written.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
        return inner.replace("\\\"", "\"").replace("\\\\", "\\");
    }
    if let Some(inner) = written
        .strip_prefix('\'')
        .and_then(|v| v.strip_suffix('\''))
    {
        return inner.replace("''", "'");
    }
    if written.starts_with('#') {
        return String::new();
    }
    written
        .split_once(" #")
        .map_or(written, |(value, _)| value.trim_end())
        .to_string()
}

/// The front matter, if the file starts with any, and where the body begins.
///
/// A file may also start with a scene break, so what lies between two `---` lines only counts
/// if it reads as metadata.
fn split(source: &str) -> (Option<FrontMatter<'_>>, usize) {
    let bom = source.len() - source.trim_start_matches('\u{feff}').len();
    let none = (None, bom);
    let mut lines = source[bom..].split_inclusive('\n');
    let Some(first) = lines.next() else {
        return none;
    };
    let fence = first.trim_end();
    if fence != "---" && fence != "+++" {
        return none;
    }
    let start = bom + first.len();
    let mut at = start;
    for line in lines {
        let closes = line.trim_end() == fence || (fence == "---" && line.trim_end() == "...");
        if closes {
            let inside = &source[start..at];
            let front = if fence == "+++" {
                inside.parse().ok().map(FrontMatter::Toml)
            } else {
                is_yaml(inside).then_some(FrontMatter::Yaml(inside))
            };
            return match front {
                Some(front) => (Some(front), at + line.len()),
                None => none,
            };
        }
        at += line.len();
    }
    none
}

/// Whether the text between two `---` lines is metadata rather than prose.
fn is_yaml(text: &str) -> bool {
    if text.trim().is_empty() {
        return true;
    }
    let starts_blank = text.lines().next().is_some_and(|l| l.trim().is_empty());
    let all_fit = text.lines().all(|l| {
        l.trim().is_empty()
            || l.starts_with([' ', '\t', '#'])
            || l.starts_with("- ")
            || yaml_entry(l).is_some()
    });
    !starts_blank && all_fit && text.lines().any(|l| yaml_entry(l).is_some())
}

/// The HTML comments outside code, each with the line it starts on and its text on one line.
fn comments(source: &str) -> Vec<(usize, String)> {
    let (_, start) = split(source);
    let body = &source[start..];
    let code: Vec<Range<usize>> = Parser::new_ext(body, options())
        .into_offset_iter()
        .filter(|(event, _)| matches!(event, Event::Code(_) | Event::Start(Tag::CodeBlock(_))))
        .map(|(_, range)| range)
        .collect();
    let mut found = Vec::new();
    let mut from = 0;
    while let Some(open) = body[from..].find("<!--").map(|i| from + i) {
        if let Some(range) = code.iter().find(|r| r.contains(&open)) {
            from = range.end;
            continue;
        }
        let Some(length) = body[open + 4..].find("-->") else {
            break;
        };
        let text = &body[open + 4..open + 4 + length];
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        found.push((line_of(source, start + open), text));
        from = open + 4 + length + 3;
    }
    found
}

/// The line (from 1) holding byte `at`.
fn line_of(source: &str, at: usize) -> usize {
    source.as_bytes()[..at.min(source.len())]
        .iter()
        .filter(|&&b| b == b'\n')
        .count()
        + 1
}

/// Counts words as `asciidocr` does for AsciiDoc, which is as LibreOffice does: separated by
/// whitespace and by em and en dashes, with each Chinese, Japanese or Korean character a word.
fn count_words(text: &str) -> usize {
    let mut words = 0;
    let mut in_word = false;
    for c in text.chars() {
        if c.is_whitespace() || matches!(c, '\u{2013}' | '\u{2014}') {
            in_word = false;
        } else if matches!(c, '\u{3040}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}')
        {
            words += 1;
            in_word = false;
        } else if c != '\u{200b}' && !in_word {
            words += 1;
            in_word = true;
        }
    }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(source: &str) -> usize {
        Markdown.analyze(Path::new("p.md"), source).unwrap().words
    }

    #[test]
    fn front_matter_is_read_and_not_counted() {
        for source in [
            "---\nstatus: revision\ndescription: \"A \\\"door\\\"\" \ntarget: 4000 # words\n---\n\n# The House\n\nOne two.\n",
            "+++\nstatus = \"revision\"\ndescription = 'A \"door\"'\ntarget = 4000\n+++\n\n# The House\n\nOne two.\n",
        ] {
            let meta = Markdown.read_metadata(source);
            assert_eq!(meta.status.as_deref(), Some("revision"));
            assert_eq!(meta.description.as_deref(), Some("A \"door\""));
            assert_eq!(meta.target.as_deref(), Some("4000"));
            let analysis = Markdown.analyze(Path::new("p.md"), source).unwrap();
            assert_eq!(analysis.title.as_deref(), Some("The House"));
            assert_eq!(analysis.words, 4);
        }
    }

    #[test]
    fn scene_breaks_never_swallow_prose() {
        assert_eq!(words("One.\n\n---\nTwo scene.\n\n---\nThree.\n"), 4);
        // Even at the very top of a file.
        assert_eq!(words("---\nShe said this: go.\n\n---\nThree.\n"), 5);
        assert_eq!(words("---\n\nnote: kept\n---\n"), 2);
    }

    #[test]
    fn markup_and_comments_are_not_words() {
        let source = "un*believ*able, a [link](http://x.example) ![alt text](i.png)\n\n\
                      <!-- TODO: not\ncounted -->\n\nwait\u{2014}there[^1] <!-- nor this -->\n\n\
                      - [ ] item\n\n[^1]: foot\n";
        assert_eq!(words(source), 7);
    }

    #[test]
    fn comments_give_todos_and_notes_outside_code() {
        let source = "---\nstatus: done\n---\nText <!-- TODO: fix this -->\n\n\
                      `<!-- TODO: code -->`\n\n```\n<!-- TODO: block -->\n```\n\n\
                      <!--\nTODO: spread\nover lines -->\n<!-- bart-next: the stairs -->\n";
        let todos = Markdown.todo_markers(source, "TODO:");
        let found: Vec<_> = todos.iter().map(|t| (t.line, t.text.as_str())).collect();
        assert_eq!(found, [(4, "fix this"), (12, "spread over lines")]);
        assert_eq!(Markdown.notes(source), ["the stairs"]);
    }

    #[test]
    fn a_dashed_line_under_text_is_warned_about() {
        let warnings = Markdown.warnings("---\nstatus: done\n---\n\nOne.\n---\n\nTwo.\n\n---\n");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].starts_with("line 6:"), "{warnings:?}");
        assert!(Markdown.warnings("## A heading\n\nText.\n").is_empty());
    }
}
