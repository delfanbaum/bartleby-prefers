//! Markdown: front matter, then a CommonMark body.
//!
//! Builds are HTML only.
//!
//! The front matter is split off here and never given to the parser. `pulldown-cmark`'s own
//! option for it can take the text between two `---` scene breaks for metadata and drop it.

use std::ops::Range;
use std::path::Path;

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use toml_edit::DocumentMut;

#[cfg(feature = "tui")]
use super::Section;
use super::{
    Analysis, BuildFront, Format, Issue, MetaKey, Metadata, OutlineRow, ProjectNotes, Rendered,
    TodoMarker, after_marker,
};
use crate::config::OutputFormat;

mod contents;
mod html;
mod htmlbook;
mod project_notes;
#[cfg(feature = "tui")]
mod sections;
#[cfg(feature = "tui")]
mod term;
mod verse;

/// The entry that dates an idea.
const UPDATED: &str = "updated";

pub struct Markdown;

impl Format for Markdown {
    fn name(&self) -> &'static str {
        "markdown"
    }

    fn label(&self) -> &'static str {
        "Markdown"
    }

    fn outputs(&self) -> &'static [OutputFormat] {
        &[
            OutputFormat::Html,
            OutputFormat::Htmlbook,
            OutputFormat::Pdf,
            OutputFormat::Print,
        ]
    }

    /// A `README.md` is about the folder, not part of the work.
    fn ignores(&self, name: &str) -> bool {
        Path::new(name)
            .file_stem()
            .is_some_and(|stem| stem.eq_ignore_ascii_case("readme"))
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

    fn metadata_line(&self, source: &str, key: MetaKey) -> Option<usize> {
        let (front, end) = split(source);
        // Past the opening fence.
        let start = source.find('\n')? + 1;
        match front? {
            FrontMatter::Yaml(text) => {
                let named = |line| yaml_entry(line).is_some_and(|(k, _)| k == key.name());
                let last = text.lines().enumerate().filter(|(_, l)| named(l)).last();
                last.map(|(i, _)| line_of(source, start) + i)
            }
            FrontMatter::Toml(_) => {
                let inside = &source[start..end];
                let inside = &inside[..inside.rfind("+++")?];
                // Only this kind of document knows where its keys are.
                let doc = toml_edit::Document::parse(inside).ok()?;
                let at = doc.get_key_value(key.name())?.0.span()?.start;
                Some(line_of(source, start + at))
            }
        }
    }

    fn set_metadata(&self, source: &str, key: MetaKey, value: &str) -> Result<String, String> {
        set(source, key, value)
    }

    fn scaffold_metadata(&self, source: &str, keys: &[MetaKey]) -> String {
        let mut out = source.to_string();
        for &key in keys {
            let there = split(&out).0.is_some_and(|f| f.get(key.name()).is_some());
            // A file whose front matter can't be read is left as it is.
            if !there && let Ok(added) = set(&out, key, "") {
                out = added;
            }
        }
        out
    }

    fn new_piece(&self, title: &str) -> String {
        let header = self.scaffold_metadata("", &MetaKey::ALL);
        // The blank line at the end is ready for the first words.
        format!("{header}# {title}\n\n")
    }

    fn new_idea(&self, title: &str, updated: &str, text: &str) -> String {
        let header = format!("---\n{UPDATED}: {updated}\n---\n\n# {title}\n\n");
        if text.is_empty() {
            header
        } else {
            format!("{header}{text}\n")
        }
    }

    fn updated(&self, source: &str) -> Option<String> {
        split(source).0.and_then(|f| f.get(UPDATED))
    }

    fn set_updated(&self, source: &str, day: &str) -> Result<String, String> {
        set_named(source, UPDATED, day, false)
    }

    fn remove_updated(&self, source: &str) -> String {
        let (front, body) = split(source);
        if front.is_none() {
            return source.to_string();
        }
        let dated = |line: &str| {
            line.strip_prefix(UPDATED)
                .is_some_and(|rest| rest.trim_start().starts_with([':', '=']))
        };
        let top: String = source[..body]
            .split_inclusive('\n')
            .filter(|line| !dated(line))
            .collect();
        format!("{top}{}", &source[body..])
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

    fn project_notes(&self, source: &str) -> ProjectNotes {
        project_notes::read(source)
    }

    fn add_project_note(&self, source: &str, note: &str) -> Result<String, String> {
        project_notes::add_note(source, note)
    }

    fn add_todo(&self, source: &str, text: &str) -> Result<String, String> {
        project_notes::add_todo(source, text)
    }

    fn add_next_note(&self, source: &str, entry: &str) -> Result<String, String> {
        project_notes::add_next_note(source, entry)
    }

    fn complete_todo(&self, source: &str, line: usize) -> String {
        project_notes::complete_todo(source, line)
    }

    fn todo_markers(&self, source: &str, marker: &str) -> Vec<TodoMarker> {
        comments(source)
            .into_iter()
            .filter_map(|(line, text)| {
                Some(TodoMarker {
                    text: after_marker(&text, marker)?.to_string(),
                    line,
                })
            })
            .collect()
    }

    fn warnings(&self, source: &str) -> Vec<Issue> {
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
                let line = line_of(source, under.saturating_sub(1));
                Issue {
                    message: format!(
                        "line {line}: `---` makes the text above it a heading; for a scene break, \
                         leave a blank line before it"
                    ),
                    file: None,
                    line: Some(line),
                }
            })
            .collect()
    }

    fn analyze(
        &self,
        _path: &Path,
        source: &str,
        _attributes: &[(String, String)],
    ) -> Result<Analysis, String> {
        let (front, start) = split(source);
        let mut text = String::new();
        let mut heading: Option<String> = None;
        let mut first_heading = None;
        // An image shows no text; its alt text only stands in for it.
        let mut images = 0;
        let mut poem: Option<String> = None;
        // A block of HTML comes a line at a time, and a tag or comment may run over several.
        let mut block: Option<String> = None;
        for event in Parser::new_ext(&source[start..], options()) {
            match event {
                Event::Start(Tag::CodeBlock(ref kind)) if verse::attribution(kind).is_some() => {
                    text.push(' ');
                    poem = Some(String::new());
                }
                Event::Text(t) if poem.is_some() => poem.iter_mut().for_each(|p| p.push_str(&t)),
                Event::End(TagEnd::CodeBlock) if poem.is_some() => {
                    for event in verse::events(&poem.take().unwrap_or_default(), options()) {
                        if let Event::Text(t) | Event::Code(t) = event {
                            text.push_str(&t);
                        }
                    }
                    text.push(' ');
                }
                Event::Start(Tag::HtmlBlock) => block = Some(String::new()),
                Event::Html(t) if block.is_some() => block.iter_mut().for_each(|b| b.push_str(&t)),
                Event::End(TagEnd::HtmlBlock) => {
                    text.push(' ');
                    text.push_str(&html_text(&block.take().unwrap_or_default()));
                    text.push(' ');
                }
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

    fn build(
        &self,
        _scratch: &Path,
        front: &BuildFront,
        pieces: &[&Path],
        output: OutputFormat,
    ) -> Result<Rendered, String> {
        no_docx(output)?;
        match output {
            OutputFormat::Html => html::book(front, pieces),
            _ => htmlbook::book(front, pieces, output.is_pdf()),
        }
    }

    fn article(
        &self,
        _scratch: &Path,
        front: &BuildFront,
        piece: &Path,
        output: OutputFormat,
    ) -> Result<Rendered, String> {
        no_docx(output)?;
        match output {
            OutputFormat::Html => html::article(front, piece),
            _ => htmlbook::article(front, piece, output.is_pdf()),
        }
    }

    fn outline(
        &self,
        _scratch: &Path,
        title: &str,
        rows: &[OutlineRow],
        output: OutputFormat,
    ) -> Result<Rendered, String> {
        no_docx(output)?;
        Ok(html::outline(title, rows))
    }

    #[cfg(feature = "tui")]
    fn preview(
        &self,
        _path: &Path,
        source: &str,
        _attributes: &[(String, String)],
        width: usize,
        line_numbers: bool,
    ) -> Result<String, String> {
        Ok(term::render(source, width, line_numbers))
    }

    #[cfg(feature = "tui")]
    fn sections(
        &self,
        _path: &Path,
        source: &str,
        _attributes: &[(String, String)],
    ) -> Vec<Section> {
        sections::split(source)
    }

    fn quick_title(&self, source: &str) -> Option<String> {
        self.analyze(Path::new(""), source, &[]).ok()?.title
    }
}

fn no_docx(output: OutputFormat) -> Result<(), String> {
    if output == OutputFormat::Docx {
        let instead = "bart doesn't build Markdown to DOCX; build HTML and convert it with pandoc";
        return Err(instead.to_string());
    }
    Ok(())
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
            FrontMatter::Yaml(text) => yaml_value(text, key),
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

/// The value of the last `key` entry, including what carries on over the indented lines below it,
/// as one line.
fn yaml_value(text: &str, key: &str) -> Option<String> {
    let lines: Vec<&str> = text.lines().collect();
    let named = |line: &&str| yaml_entry(line).is_some_and(|(k, _)| k == key);
    let at = lines.iter().rposition(named)?;
    let value = yaml_entry(lines[at])?.1;
    // In a `|` or `>` block, a `#` is text rather than a comment.
    let block = value.starts_with(['|', '>']);
    let more = lines[at + 1..]
        .iter()
        .take_while(|l| l.trim().is_empty() || l.starts_with([' ', '\t']))
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && (block || !l.starts_with('#')));
    let first = Some(value).filter(|v| !block && !v.is_empty());
    let whole = first.into_iter().chain(more).collect::<Vec<_>>().join(" ");
    Some(if block { whole } else { scalar(&whole).0 })
}

/// A plain or quoted scalar, and what follows it on its line: space and a comment. Anything more
/// YAML can do is left as written.
fn scalar(written: &str) -> (String, &str) {
    let quote = written.chars().next().filter(|c| matches!(c, '"' | '\''));
    if let Some(quote) = quote {
        let mut value = String::new();
        let mut chars = written.char_indices().skip(1).peekable();
        while let Some((at, c)) = chars.next() {
            if c == '\\' && quote == '"' {
                value.extend(chars.next().map(|(_, c)| c));
            } else if c != quote {
                value.push(c);
            } else if quote == '\'' && chars.next_if(|(_, c)| *c == '\'').is_some() {
                value.push('\'');
            } else {
                return (value, &written[at + 1..]);
            }
        }
    }
    if written.starts_with('#') {
        return (String::new(), written);
    }
    let end = written.find(" #").map_or(written.len(), |at| {
        written[..at].trim_end_matches([' ', '\t']).len()
    });
    (written[..end].to_string(), &written[end..])
}

/// `value` as YAML, quoted if written plain it would mean something else.
fn yaml(value: &str, number: bool) -> String {
    let reserved = ["true", "false", "null", "yes", "no", "on", "off"];
    let plain = value == value.trim()
        && value.starts_with(char::is_alphanumeric)
        && !value.contains(": ")
        && !value.contains(" #")
        && !value.ends_with(':')
        && !reserved.iter().any(|r| value.eq_ignore_ascii_case(r))
        && (number || value.parse::<f64>().is_err());
    if plain || value.is_empty() {
        value.to_string()
    } else {
        let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
        format!("\"{escaped}\"")
    }
}

/// `source` with one metadata key set, by changing or adding that line of the front matter.
fn set(source: &str, key: MetaKey, value: &str) -> Result<String, String> {
    set_named(source, key.name(), value, key == MetaKey::Target)
}

/// `set` for any key. A `number` is written as one where the front matter has them.
fn set_named(source: &str, name: &str, value: &str, number: bool) -> Result<String, String> {
    if value.contains(['\n', '\r']) {
        return Err(format!("the {name} has to be one line"));
    }
    let (front, body) = split(source);
    let bom = source.len() - source.trim_start_matches('\u{feff}').len();
    let first = source[bom..]
        .split_inclusive('\n')
        .next()
        .unwrap_or_default();
    let newline = if first.ends_with("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let toml = first.trim_end() == "+++";
    let written = match (toml, value.parse::<i64>()) {
        (true, Ok(n)) if number => n.to_string(),
        (true, _) => toml_edit::value(value).to_string().trim().to_string(),
        (false, _) => yaml(value, number),
    };
    let entry = |tail: &str| match (toml, written.is_empty()) {
        (true, _) => format!("{name} = {written}{tail}"),
        (false, true) => format!("{name}:{tail}"),
        (false, false) => format!("{name}: {written}{tail}"),
    };

    let out = if front.is_none() {
        // Something that looks like front matter but can't be read mustn't get a second block.
        let meant = first.trim_end() == "---"
            && source[bom + first.len()..]
                .lines()
                .next()
                .and_then(yaml_entry)
                .is_some_and(|(k, _)| k == "title" || MetaKey::ALL.iter().any(|m| m.name() == k));
        if toml || meant {
            return Err("the front matter at the top can't be read; fix it by hand".to_string());
        }
        let rest = &source[bom..];
        format!(
            "{}---{newline}{}{newline}---{newline}{newline}{rest}",
            &source[..bom],
            entry("")
        )
    } else {
        let start = bom + first.len();
        // The closing line is the last one before the body.
        let closing = source[..body].trim_end_matches(['\n', '\r']).rfind('\n');
        let end = closing.map_or(start, |at| at + 1).max(start);
        let mut lines = Vec::new();
        let mut at = start;
        for line in source[start..end].split_inclusive('\n') {
            lines.push((at, line.trim_end_matches(['\n', '\r'])));
            at += line.len();
        }
        let is_key = |line: &str| {
            if toml {
                line.strip_prefix(name)
                    .is_some_and(|rest| rest.trim_start().starts_with('='))
            } else {
                yaml_entry(line).is_some_and(|(k, _)| k == name)
            }
        };
        // Only the top of a TOML block: what follows a `[table]` belongs to the table.
        let top = if toml {
            lines
                .iter()
                .position(|(_, l)| l.starts_with('['))
                .unwrap_or(lines.len())
        } else {
            lines.len()
        };
        match lines[..top].iter().rposition(|(_, l)| is_key(l)) {
            Some(i) => {
                let (at, line) = lines[i];
                let old = line.split_once(if toml { '=' } else { ':' });
                let old = old.map_or("", |(_, v)| v.trim());
                let spread = old.starts_with(['|', '>'])
                    || old.starts_with("\"\"\"")
                    || old.starts_with("'''")
                    || !toml
                        && lines.get(i + 1).is_some_and(|(_, next)| {
                            !next.trim().is_empty()
                                && (next.starts_with([' ', '\t']) || next.starts_with("- "))
                        });
                if spread {
                    return Err(format!(
                        "`{name}` is written over several lines; edit it by hand"
                    ));
                }
                let tail = scalar(old).1;
                let space = if tail.starts_with('#') { " " } else { "" };
                let new = entry(&format!("{space}{tail}"));
                format!("{}{new}{}", &source[..at], &source[at + line.len()..])
            }
            None => {
                let at = lines.get(top).map_or(end, |(at, _)| *at);
                format!("{}{}{newline}{}", &source[..at], entry(""), &source[at..])
            }
        }
    };

    // Better to say no than to write something that reads back differently.
    let reads_back = split(&out).0.and_then(|f| f.get(name)).as_deref() == Some(value);
    if !reads_back || !out.ends_with(&source[body..]) {
        return Err(format!(
            "bart can't set `{name}` safely here; edit the front matter by hand"
        ));
    }
    Ok(out)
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
        .filter(|(event, _)| match event {
            Event::Code(_) => true,
            // A poem may carry a comment, as other text may.
            Event::Start(Tag::CodeBlock(kind)) => verse::attribution(kind).is_none(),
            _ => false,
        })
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

/// The text of some HTML: no comments, tags, scripts or styles. A `<br>` breaks the line, and a
/// tag that starts or ends a block keeps the words on either side apart.
fn html_text(html: &str) -> String {
    const BLOCKS: [&str; 22] = [
        "address",
        "article",
        "aside",
        "blockquote",
        "dd",
        "div",
        "dt",
        "figcaption",
        "figure",
        "footer",
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "header",
        "li",
        "p",
        "section",
        "td",
        "th",
    ];
    // Lowercased byte for byte, so that a position in one is the same in the other.
    let lower = html.to_ascii_lowercase();
    let mut out = String::new();
    let mut done = 0;
    let mut from = 0;
    while let Some(open) = lower[from..].find('<').map(|i| from + i) {
        let tag = &lower[open + 1..];
        // Any other `<` is text, as in `2 < 3`.
        if !tag.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?')) {
            from = open + 1;
            continue;
        }
        out.push_str(&html[done..open]);
        let close = if tag.starts_with("!--") { "-->" } else { ">" };
        let Some(mut end) = lower[open..].find(close).map(|i| open + i + close.len()) else {
            return out;
        };
        let name = tag.trim_start_matches('/');
        let name = name.split(|c: char| !c.is_ascii_alphanumeric()).next();
        match name.unwrap_or_default() {
            "br" => out.push('\n'),
            name @ ("script" | "style") if !tag.starts_with('/') => {
                let closing = format!("</{name}");
                end = lower[end..].find(&closing).map_or(lower.len(), |i| end + i);
            }
            name if BLOCKS.contains(&name) => out.push(' '),
            _ => {}
        }
        done = end;
        from = end;
    }
    out.push_str(&html[done..]);
    out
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
        Markdown
            .analyze(Path::new("p.md"), source, &[])
            .unwrap()
            .words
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
            let analysis = Markdown.analyze(Path::new("p.md"), source, &[]).unwrap();
            assert_eq!(analysis.title.as_deref(), Some("The House"));
            assert_eq!(analysis.words, 4);
        }
    }

    #[test]
    fn a_value_over_several_lines_is_read_as_one() {
        for written in [
            ">\n  A folded\n\n  description.",
            "|-\n  A folded\n  description.",
            "\n  A folded\n  description.",
            "A folded\n  description.",
            "\"A folded\n  description.\"",
        ] {
            let source = format!("---\ndescription: {written}\ntags:\n  - a\n---\n");
            let read = Markdown.read_metadata(&source).description;
            assert_eq!(read.as_deref(), Some("A folded description."), "{source}");
        }
    }

    #[test]
    fn metadata_lines_are_found() {
        let line = |source, key| Markdown.metadata_line(source, key);
        // The last of a repeated YAML key is the one that counts.
        let yaml = "\u{feff}---\r\nstatus: a\r\ntitle: T\r\nstatus: b\r\n---\r\n\r\ntarget: 1\r\n";
        assert_eq!(line(yaml, MetaKey::Status), Some(4));
        assert_eq!(line(yaml, MetaKey::Target), None);
        let toml =
            "+++\ntitle = \"\"\"\nstatus = 1\n\"\"\"\n\nstatus = 'b'\n[x]\ntarget = 1\n+++\n";
        assert_eq!(line(toml, MetaKey::Status), Some(6));
        assert_eq!(line(toml, MetaKey::Target), None);
        assert_eq!(line("status: a\n", MetaKey::Status), None);
        assert_eq!(line("", MetaKey::Status), None);
    }

    fn set_to(source: &str, key: MetaKey, value: &str) -> String {
        Markdown.set_metadata(source, key, value).unwrap()
    }

    #[test]
    fn setting_a_value_changes_only_its_line() {
        let source = "---\r\ntitle: T\r\nstatus: drafting # for now\r\ntags:\r\n  - a\r\n---\r\n\r\nProse.\r\n";
        assert_eq!(
            set_to(source, MetaKey::Status, "done"),
            source.replace("drafting", "done")
        );
        assert_eq!(
            set_to(source, MetaKey::Target, "900"),
            source.replace("  - a\r\n", "  - a\r\ntarget: 900\r\n")
        );
        let toml = "+++\nstatus = 'drafting' # for now\n[extra]\nstatus = 1\n+++\nProse.";
        assert_eq!(
            set_to(toml, MetaKey::Status, "done"),
            toml.replace("'drafting'", "\"done\"")
        );
        assert_eq!(
            set_to(toml, MetaKey::Target, "900"),
            toml.replace("[extra]", "target = 900\n[extra]")
        );
    }

    #[test]
    fn awkward_values_read_back_as_written() {
        for value in [
            "yes",
            "1984",
            "a: b # c",
            "\"quoted\" \\ back",
            "- dash",
            "it's",
        ] {
            for source in ["# T\n", "---\ndescription: old\n---\n", "+++\n+++\n"] {
                let out = set_to(source, MetaKey::Description, value);
                let read = Markdown.read_metadata(&out).description;
                assert_eq!(read.as_deref(), Some(value), "{out}");
            }
        }
    }

    #[test]
    fn front_matter_is_added_above_a_leading_scene_break() {
        let source = "---\n\nProse.\n";
        let out = set_to(source, MetaKey::Status, "done");
        assert_eq!(out, format!("---\nstatus: done\n---\n\n{source}"));
        assert_eq!(
            Markdown.new_piece("Rain"),
            "---\nstatus:\ndescription:\ntarget:\n---\n\n# Rain\n\n"
        );
    }

    #[test]
    fn what_cannot_be_changed_safely_is_refused() {
        for source in [
            "---\nstatus: done\nProse, never closed.\n",
            "+++\nstatus = \n+++\n",
            "---\ndescription: |\n  Two\n  lines\n---\n",
            "---\ndescription: one\n  and more\n---\n",
        ] {
            let result = Markdown.set_metadata(source, MetaKey::Description, "new");
            assert!(result.is_err(), "{source:?} -> {result:?}");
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
    fn text_in_a_block_of_html_is_counted() {
        for (source, count) in [
            ("<div>\nraw block words\n</div>\n", 3),
            ("<ul><li>one</li><li>two</li></ul>\n", 2),
            ("<p>un<em>believ</em>able<br>2 < 3</p>\n", 4),
            (
                "<div\n  class=\"a b\">\nOne <!-- not\nthis --> two\n</div>\n",
                2,
            ),
            (
                "<style>\np { color: red }\n</style>\n\n<script>let a = 1;</script>\n",
                0,
            ),
        ] {
            assert_eq!(words(source), count, "{source:?}");
        }
    }

    #[test]
    fn comments_give_todos_and_notes_outside_code() {
        let source = "---\nstatus: done\n---\nText <!-- TODO: fix this -->\n\n\
                      `<!-- TODO: code -->`\n\n```\n<!-- TODO: block -->\n```\n\n\
                      <!--\nTODO: spread\nover lines -->\n<!-- bart-next: the stairs --> <!-- todo: lower -->\n";
        let todos = Markdown.todo_markers(source, "TODO:");
        let found: Vec<_> = todos.iter().map(|t| (t.line, t.text.as_str())).collect();
        assert_eq!(
            found,
            [(4, "fix this"), (12, "spread over lines"), (15, "lower")]
        );
        assert_eq!(Markdown.notes(source), ["the stairs"]);
    }

    #[test]
    fn a_dashed_line_under_text_is_warned_about() {
        let warnings = Markdown.warnings("---\nstatus: done\n---\n\nOne.\n---\n\nTwo.\n\n---\n");
        assert_eq!(warnings.len(), 1, "{warnings:?}");
        assert!(warnings[0].message.starts_with("line 6:"), "{warnings:?}");
        assert_eq!(warnings[0].line, Some(6));
        assert!(Markdown.warnings("## A heading\n\nText.\n").is_empty());
    }
}
