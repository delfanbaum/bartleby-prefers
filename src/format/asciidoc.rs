//! AsciiDoc support.
//!
//! Metadata lives in the document header as plain attribute entries:
//!
//! ```asciidoc
//! = The House
//! :status: revision
//! :description: Mara finds the letters.
//! :target: 4000
//! ```
//!
//! The header is read and edited line by line, so that reads and writes follow the same rules
//! and nothing outside the edited entry changes. Counting and titles come from `asciidocr`.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use asciidocr::backends::Backends;
use asciidocr::backends::asciidoctor::render_asciidoctor_html;
use asciidocr::backends::docx::{DocxOptions, render_docx_to_bytes};
use asciidocr::backends::htmlbook::render_htmlbook;
#[cfg(feature = "tui")]
use asciidocr::backends::term::{TermOptions, render_term};
use asciidocr::graph::asg::Asg;
use asciidocr::graph::blocks::Block;
use asciidocr::graph::inlines::Inline;
use asciidocr::parser::{Parser, UnresolvedInclude};
use asciidocr::scanner::Scanner;

#[cfg(feature = "tui")]
use super::Section;
use super::{
    Analysis, BuildFront, Format, Issue, MetaKey, Metadata, OutlineRow, ProjectNotes, Rendered,
    TodoMarker, is_source,
};
use crate::config::OutputFormat;
use crate::logged;

mod images;
mod project_notes;
mod references;
#[cfg(feature = "tui")]
mod sections;

/// The entry that dates an idea.
const UPDATED: &str = "updated";

pub struct AsciiDoc;

impl Format for AsciiDoc {
    fn name(&self) -> &'static str {
        "asciidoc"
    }

    fn label(&self) -> &'static str {
        "AsciiDoc"
    }

    fn notes_file(&self) -> &'static str {
        "_notes.adoc"
    }

    fn notes_template(&self) -> &'static str {
        "= Project notes\n\n== Notes\n\n== To-dos\n"
    }

    fn includes(&self, source: &str) -> Vec<String> {
        source
            .lines()
            .filter_map(include_target)
            .map(|(target, _)| target.to_string())
            .collect()
    }

    fn retarget_includes(
        &self,
        source: &str,
        replace: &mut dyn FnMut(&str) -> Option<String>,
    ) -> String {
        source
            .split_inclusive('\n')
            .map(|line| {
                include_target(line)
                    .and_then(|(target, rest)| {
                        Some(format!("include::{}[{rest}", replace(target)?))
                    })
                    .unwrap_or_else(|| line.to_string())
            })
            .collect()
    }

    fn attributes(&self, source: &str) -> Vec<(String, String)> {
        // Only the header of the whole document can set these two, so a piece's own do nothing.
        const HEADER_ONLY: [&str; 2] = ["doctype", "lang"];
        let lines = split_lines(source);
        plain_lines(&lines)
            .0
            .into_iter()
            .filter_map(|i| read_entry(&lines, i))
            .map(|entry| (entry.name, entry.value))
            .filter(|(name, _)| {
                let name = name.trim_matches('!');
                !HEADER_ONLY.contains(&name) && MetaKey::ALL.iter().all(|key| key.name() != name)
            })
            .collect()
    }

    fn unresolved_references(
        &self,
        front: &BuildFront,
        pieces: &[(&Path, &str)],
    ) -> Vec<(Option<usize>, Issue)> {
        references::unresolved(front, pieces)
    }

    fn fill_in(&self, text: &str, attributes: &[(String, String)]) -> String {
        let header: String = attributes
            .iter()
            .map(|(name, value)| attribute_line(name, value))
            .collect();
        references::fill_in(text, &header)
    }

    fn extensions(&self) -> &'static [&'static str] {
        &["adoc", "asciidoc"]
    }

    fn read_metadata(&self, source: &str) -> Metadata {
        let lines = split_lines(source);
        let header = scan_header(&lines);
        let get = |key| header.entry(key).map(|e| e.value.clone());
        Metadata {
            status: get(MetaKey::Status),
            description: get(MetaKey::Description),
            target: get(MetaKey::Target),
        }
    }

    fn metadata_line(&self, source: &str, key: MetaKey) -> Option<usize> {
        let header = scan_header(&split_lines(source));
        header.entry(key).map(|e| e.start + 1)
    }

    fn set_metadata(&self, source: &str, key: MetaKey, value: &str) -> Result<String, String> {
        Ok(set_attribute(source, key.name(), value))
    }

    fn scaffold_metadata(&self, source: &str, keys: &[MetaKey]) -> String {
        keys.iter().fold(source.to_string(), |acc, key| {
            let lines = split_lines(&acc);
            let present = scan_header(&lines)
                .entries
                .iter()
                .any(|e| e.name == key.name());
            if present {
                acc
            } else {
                set_attribute(&acc, key.name(), "")
            }
        })
    }

    fn new_piece(&self, title: &str) -> String {
        let header = self.scaffold_metadata(&format!("= {title}\n"), &MetaKey::ALL);
        // A blank line ends the header, ready for the first words.
        format!("{header}\n")
    }

    fn new_idea(&self, title: &str, updated: &str, text: &str) -> String {
        let header = format!("= {title}\n:{UPDATED}: {updated}\n\n");
        if text.is_empty() {
            header
        } else {
            format!("{header}{text}\n")
        }
    }

    fn updated(&self, source: &str) -> Option<String> {
        let header = scan_header(&split_lines(source));
        let entry = header.entries.iter().rev().find(|e| e.name == UPDATED);
        entry.map(|e| e.value.clone())
    }

    fn set_updated(&self, source: &str, day: &str) -> Result<String, String> {
        Ok(set_attribute(source, UPDATED, day))
    }

    fn remove_updated(&self, source: &str) -> String {
        let lines = split_lines(source);
        let header = scan_header(&lines);
        let dropped = |i: usize| {
            let mut dates = header.entries.iter().filter(|e| e.name == UPDATED);
            dates.any(|e| (e.start..e.end).contains(&i))
        };
        lines
            .iter()
            .enumerate()
            .filter(|(i, _)| !dropped(*i))
            .map(|(_, line)| *line)
            .collect()
    }

    fn notes(&self, source: &str) -> Vec<String> {
        scan_notes(&split_lines(source))
    }

    fn project_notes(&self, source: &str) -> ProjectNotes {
        project_notes::read(source)
    }

    fn add_project_note(&self, source: &str, note: &str) -> Result<String, String> {
        project_notes::add_note(source, note)
    }

    fn add_next_note(&self, source: &str, entry: &str) -> Result<String, String> {
        project_notes::add_next_note(source, entry)
    }

    fn add_todo(&self, source: &str, text: &str) -> Result<String, String> {
        project_notes::add_todo(source, text)
    }

    fn complete_todo(&self, source: &str, line: usize) -> String {
        project_notes::complete_todo(source, line)
    }

    fn todo_markers(&self, source: &str, marker: &str) -> Vec<TodoMarker> {
        project_notes::todo_markers(source, marker)
    }

    fn analyze(
        &self,
        path: &Path,
        source: &str,
        attributes: &[(String, String)],
    ) -> Result<Analysis, String> {
        // asciidocr is young; a panic on one piece must not take down the whole view.
        let parsed = catch_unwind(AssertUnwindSafe(|| {
            parse_piece(path, source, attributes, None)
        }));
        let (graph, unresolved) = match parsed {
            Ok(result) => result?,
            Err(_) => return Err("the AsciiDoc parser crashed on this file".to_string()),
        };
        let title = graph
            .header
            .as_ref()
            .and_then(|h| plain_text(&h.title()))
            .or_else(|| {
                graph.blocks.iter().find_map(|b| match b {
                    Block::Section(section) => plain_text(&section.title()),
                    _ => None,
                })
            });
        Ok(Analysis {
            title,
            words: graph.word_count(),
            problems: unresolved
                .iter()
                .map(|include| unresolved_issue(path, include))
                .collect(),
            missing_includes: unresolved.iter().map(unresolved_path).collect(),
        })
    }

    #[cfg(feature = "tui")]
    fn preview(
        &self,
        path: &Path,
        source: &str,
        attributes: &[(String, String)],
        width: usize,
        line_numbers: bool,
    ) -> Result<String, String> {
        let rendered = catch_unwind(AssertUnwindSafe(|| {
            let (graph, _) = parse_piece(path, source, attributes, Some(Backends::Term))?;
            let mut options = TermOptions::default();
            options.width = width;
            options.line_numbers = line_numbers;
            // A project's `toc` is for the whole book, not for each of its pieces.
            options.toc = false;
            render_term(&graph, &options).map_err(|e| e.to_string())
        }));
        rendered.unwrap_or_else(|_| Err("the AsciiDoc parser crashed on this file".to_string()))
    }

    #[cfg(feature = "tui")]
    fn sections(&self, path: &Path, source: &str, attributes: &[(String, String)]) -> Vec<Section> {
        sections::split(path, source, attributes)
    }

    fn quick_title(&self, source: &str) -> Option<String> {
        first_heading(source)
    }

    fn outputs(&self) -> &'static [OutputFormat] {
        &OutputFormat::ALL
    }

    fn build(
        &self,
        scratch: &Path,
        front: &BuildFront,
        pieces: &[&Path],
        output: OutputFormat,
    ) -> Result<Rendered, String> {
        can_include()?;
        let text = assemble(front, pieces);
        render(
            &scratch.join("combined.adoc"),
            &text,
            output,
            front.title.is_some(),
            &front.root,
        )
    }

    fn article(
        &self,
        scratch: &Path,
        front: &BuildFront,
        piece: &Path,
        output: OutputFormat,
    ) -> Result<Rendered, String> {
        can_include()?;
        let text = assemble_article(front, piece);
        render(
            &scratch.join("article.adoc"),
            &text,
            output,
            false,
            &front.root,
        )
    }

    fn outline(
        &self,
        scratch: &Path,
        title: &str,
        rows: &[OutlineRow],
        output: OutputFormat,
    ) -> Result<Rendered, String> {
        let mut text = format!("= {title}: outline\n\n");
        text.push_str("[cols=\"1,4,6,2,2\"]\n|===\n|# |Title |Description |Status |Words\n\n");
        for row in rows {
            for cell in row {
                text.push_str(&format!("|{}\n", cell.replace('|', "\\|")));
            }
            text.push('\n');
        }
        text.push_str("|===\n");
        render(&scratch.join("outline.adoc"), &text, output, false, scratch)
    }
}

/// Pieces are built with `include::`, and asciidocr can't resolve includes under WASI: it would
/// write a document with the text missing.
fn can_include() -> Result<(), String> {
    if cfg!(target_family = "wasm") {
        return Err("bart build doesn't work under WASI yet for AsciiDoc".to_string());
    }
    Ok(())
}

/// `:name: value`, or `:name:` for an empty value.
fn attribute_line(name: &str, value: &str) -> String {
    if value.is_empty() {
        format!(":{name}:\n")
    } else {
        format!(":{name}: {value}\n")
    }
}

/// The lines that set a project's `attributes` for one piece on its own.
fn article_attributes(attributes: &[(String, String)]) -> String {
    attributes
        .iter()
        // The project may be a book, but this isn't.
        .filter(|(name, _)| name.trim_matches('!') != "doctype")
        .map(|(name, value)| attribute_line(name, value))
        .collect()
}

/// Parses a piece on its own under the project's `attributes`, skipping the includes that can't be
/// found, which are returned too. `backend` is what it's to be rendered as, if it is, for the
/// conditionals that ask.
fn parse_piece(
    path: &Path,
    source: &str,
    attributes: &[(String, String)],
    backend: Option<Backends>,
) -> Result<(Asg, Vec<UnresolvedInclude>), String> {
    let mut parser = Parser::new(path.to_path_buf());
    parser.skip_unresolved_includes = true;
    if let Some(backend) = backend {
        parser.set_backend(&backend);
    }
    // Entries, not `Parser::set_attribute`, which would leave a `{name}` in a value as written.
    // They're scanned apart from the piece, so that the piece's line numbers stay its own.
    let above = format!("{}\n", article_attributes(attributes));
    let mut above: Vec<_> = Scanner::new(&above).collect();
    // The last token is the end of the text, which this isn't.
    above.pop();
    let graph = parser
        .parse(above.into_iter().chain(Scanner::new(source)))
        .map_err(|e| e.to_string())?;
    Ok((graph, parser.unresolved_includes().to_vec()))
}

/// A throwaway document that is `piece` with the attributes of `front` set above it. Whatever
/// the piece sets itself comes later, and so wins.
fn assemble_article(front: &BuildFront, piece: &Path) -> String {
    let mut out = String::new();
    // This shows only under a title, so a piece without one has no header at all.
    if let Some(author) = front.author.as_deref().filter(|a| !a.is_empty()) {
        out.push_str(&attribute_line("author", author));
    }
    out.push_str(&article_attributes(&front.attributes));
    out.push_str(&format!("\ninclude::{}[]\n", piece.display()));
    out
}

/// A throwaway document that includes `pieces` under a header made from `front`.
fn assemble(front: &BuildFront, pieces: &[&Path]) -> String {
    let mut out = String::new();
    // Above the title, so that it can use them.
    for (name, value) in &front.attributes {
        out.push_str(&attribute_line(name, value));
    }
    if let Some(title) = front.title.as_deref().filter(|t| !t.is_empty()) {
        out.push_str(&format!("= {title}\n"));
        if let Some(author) = front.author.as_deref().filter(|a| !a.is_empty()) {
            out.push_str(&format!("{author}\n"));
        }
    }
    out.push('\n');
    for piece in pieces {
        out.push_str(&format!("include::{}[leveloffset=+1]\n\n", piece.display()));
    }
    out
}

fn render(
    origin: &Path,
    text: &str,
    output: OutputFormat,
    title_page: bool,
    root: &Path,
) -> Result<Rendered, String> {
    let origin = PathBuf::from(origin);
    let text = text.to_string();
    let root = root.to_path_buf();
    // `asciidocr` logs what it had to leave out.
    let (result, logged) = logged::warnings(|| {
        catch_unwind(AssertUnwindSafe(move || {
            let mut parser = Parser::new(origin);
            parser.skip_unresolved_includes = true;
            // It would look for images from the scratch folder. They're looked for below.
            parser.resolve_targets = false;
            parser.set_backend(&match output {
                OutputFormat::Html => Backends::Asciidoctor,
                OutputFormat::Htmlbook | OutputFormat::Pdf | OutputFormat::Print => {
                    Backends::Htmlbook
                }
                OutputFormat::Docx => Backends::Docx,
            });
            let mut graph = parser
                .parse(Scanner::new(&text))
                .map_err(|e| e.to_string())?;
            let mut warnings: Vec<String> = parser
                .unresolved_includes()
                .iter()
                .map(describe_unresolved)
                .collect();
            // HTML is left to find its images from wherever it ends up.
            let form = match output {
                OutputFormat::Docx => Some(images::As::Path),
                _ if output.is_pdf() => Some(images::As::Url),
                _ => None,
            };
            if let Some(form) = form {
                images::locate(&mut graph.blocks, &root, form, &mut warnings);
            }
            let bytes = match output {
                OutputFormat::Html => render_asciidoctor_html(&graph)
                    .map_err(|e| e.to_string())?
                    .into_bytes(),
                OutputFormat::Htmlbook | OutputFormat::Pdf | OutputFormat::Print => {
                    render_htmlbook(&graph)
                        .map_err(|e| e.to_string())?
                        .into_bytes()
                }
                OutputFormat::Docx => {
                    let mut options = DocxOptions::default();
                    options.title_page = title_page && graph.header.is_some();
                    render_docx_to_bytes(&graph, &options).map_err(|e| e.to_string())?
                }
            };
            Ok::<_, String>(Rendered { bytes, warnings })
        }))
    });
    match result {
        Ok(r) => r.map(|mut rendered| {
            add_logged(&mut rendered.warnings, logged);
            rendered
        }),
        Err(_) => Err("the AsciiDoc renderer crashed on this document".to_string()),
    }
}

/// Adds what was logged to `warnings`, leaving out what they say already.
fn add_logged(warnings: &mut Vec<String>, logged: Vec<String>) {
    // A missing image has been reported with the name of its piece.
    let told: Vec<String> = warnings
        .iter()
        .filter_map(|w| w.split_once("there's no image "))
        .map(|(_, target)| format!("Unable to read image {target:?}"))
        .collect();
    for warning in logged {
        if !told.iter().any(|t| warning.contains(t)) && !warnings.contains(&warning) {
            warnings.push(warning);
        }
    }
}

/// What starts a "next time" note, at the beginning of a line.
const NOTE_MARKER: &str = "// bart-next:";

fn parse_note(line: &str) -> Option<&str> {
    content(line).strip_prefix(NOTE_MARKER).map(str::trim)
}

/// Whether `line` opens a block whose contents are taken as they are (listing, literal,
/// passthrough, comment or fenced code).
fn opens_verbatim_block(line: &str) -> bool {
    let repeated = |c: char| line.len() >= 4 && line.chars().all(|ch| ch == c);
    ['-', '.', '+', '/'].into_iter().any(repeated) || line.starts_with("```")
}

/// The indexes of the lines that are outside verbatim blocks (delimiters excluded), and the
/// line (from 1) of a block still open at the end.
fn plain_lines(lines: &[&str]) -> (Vec<usize>, Option<usize>) {
    let mut plain = Vec::new();
    // The open block's closing line, and where it started.
    let mut block: Option<(&str, usize)> = None;
    for (i, line) in lines.iter().enumerate() {
        let text = content(line).trim_end();
        match block {
            Some((close, _)) => {
                if text == close {
                    block = None;
                }
            }
            None if opens_verbatim_block(text) => {
                // A fence closes without the language that may follow its opening.
                let close = if text.starts_with("```") { "```" } else { text };
                block = Some((close, i + 1));
            }
            None => plain.push(i),
        }
    }
    (plain, block.map(|(_, line)| line))
}

/// Finds the notes. A marker inside a verbatim block is text, not a note.
fn scan_notes(lines: &[&str]) -> Vec<String> {
    plain_lines(lines)
        .0
        .into_iter()
        .filter_map(|i| parse_note(lines[i]).filter(|n| !n.is_empty()))
        .map(str::to_string)
        .collect()
}

/// The text of a title, or `None` if it is empty.
fn plain_text(inlines: &[Inline]) -> Option<String> {
    let text: String = inlines
        .iter()
        .map(|i| i.extract_values_to_string())
        .collect();
    let text = with_characters(&text);
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}

/// Returns `text` with its character references (`&#8212;`) as the characters. The parser makes
/// them of plain punctuation, so an apostrophe goes back to the one that was typed.
fn with_characters(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let found = rest.split_once(';').and_then(|(reference, after)| {
            let character = match &reference[1..] {
                "amp" => '&',
                "lt" => '<',
                "gt" => '>',
                "quot" => '"',
                "apos" => '\'',
                "nbsp" => '\u{a0}',
                number => {
                    let number = number.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16),
                        None => number.parse(),
                    };
                    char::from_u32(code.ok()?).filter(|c| !c.is_control())?
                }
            };
            Some((character, after))
        });
        match found {
            Some((character, after)) => {
                match character {
                    '\u{2019}' => out.push('\''),
                    // Only there to let a line break.
                    '\u{200b}' => {}
                    c => out.push(c),
                }
                rest = after;
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out + rest
}

fn describe_unresolved(include: &UnresolvedInclude) -> String {
    let place = match include.files.last() {
        Some(file) => format!("line {} of {file}", include.line),
        None => format!("line {}", include.line),
    };
    format!("include not found: {} ({place})", include.target)
}

/// A missing include somewhere in the piece at `path`.
fn unresolved_issue(path: &Path, include: &UnresolvedInclude) -> Issue {
    let file = include.files.split_last().map(|(file, outer)| {
        let folder = path.parent().unwrap_or(Path::new(""));
        folder.join(folder_of(outer)).join(file)
    });
    Issue {
        message: describe_unresolved(include),
        file,
        line: Some(include.line),
    }
}

/// The folder, relative to the piece's, of the last of `files`, each included by the one before.
fn folder_of(files: &[String]) -> PathBuf {
    let folders = files.iter().filter_map(|file| Path::new(file).parent());
    folders.collect()
}

/// Where the parser looked: each target is relative to the folder of the file that has it.
fn unresolved_path(include: &UnresolvedInclude) -> PathBuf {
    let mut path = folder_of(&include.files);
    path.push(&include.target);
    path
}

/// Splits into lines, each keeping its own terminator, so joining them returns the input exactly.
fn split_lines(source: &str) -> Vec<&str> {
    source.split_inclusive('\n').collect()
}

fn content(line: &str) -> &str {
    line.trim_end_matches(['\n', '\r'])
}

fn terminator(line: &str) -> &str {
    &line[content(line).len()..]
}

fn is_blank(line: &str) -> bool {
    content(line).trim().is_empty()
}

fn is_line_comment(line: &str) -> bool {
    let c = content(line);
    c.starts_with("//") && !c.starts_with("////")
}

#[derive(Debug)]
struct Entry {
    /// Lowercased attribute name.
    name: String,
    value: String,
    /// First line of the entry.
    start: usize,
    /// One past the last line (continuation lines included).
    end: usize,
}

#[derive(Debug)]
struct Header {
    entries: Vec<Entry>,
    /// Where a new entry goes, or `None` if the file has no header.
    insert_at: Option<usize>,
}

impl Header {
    /// The entry that counts for `key`: the last one.
    fn entry(&self, key: MetaKey) -> Option<&Entry> {
        self.entries.iter().rev().find(|e| e.name == key.name())
    }
}

/// Parses `:name: value`. Returns the name and the raw value text after it.
fn parse_entry(line: &str) -> Option<(&str, &str)> {
    let c = content(line);
    let rest = c.strip_prefix(':')?;
    let idx = rest.find(':')?;
    let name = &rest[..idx];
    let valid = !name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_alphanumeric() || ch == '_' || ch == '-' || ch == '!');
    let after = &rest[idx + 1..];
    if !valid || !(after.is_empty() || after.starts_with([' ', '\t'])) {
        return None;
    }
    Some((name, after))
}

/// The first line at or after `i` that isn't blank or part of a comment.
fn skip_blanks_and_comments(lines: &[&str], mut i: usize) -> usize {
    while i < lines.len() {
        let line = content(lines[i]).trim_end();
        if line.len() >= 4 && line.bytes().all(|b| b == b'/') {
            // A comment block; unclosed, it runs to the end.
            let close = lines[i + 1..]
                .iter()
                .position(|l| content(l).trim_end() == line);
            i = close.map_or(lines.len(), |at| i + at + 2);
        } else if is_blank(lines[i]) || is_line_comment(lines[i]) {
            i += 1;
        } else {
            break;
        }
    }
    i
}

fn is_block_attributes(line: &str) -> bool {
    let line = content(line).trim_end();
    line.starts_with('[') && line.ends_with(']')
}

/// The attribute entry starting at line `start`, if there is one.
fn read_entry(lines: &[&str], start: usize) -> Option<Entry> {
    let (name, raw) = parse_entry(lines[start])?;
    let mut value = String::new();
    let mut part = raw.trim();
    let mut i = start + 1;
    // A value ending in ` \` continues on the next line.
    while let Some(stripped) = part.strip_suffix('\\').filter(|_| i < lines.len()) {
        let stripped = stripped.trim_end();
        let stripped = stripped.strip_suffix(" +").unwrap_or(stripped);
        value.push_str(stripped.trim_end());
        value.push(' ');
        part = content(lines[i]).trim();
        i += 1;
    }
    value.push_str(part);
    Some(Entry {
        name: name.to_ascii_lowercase(),
        value: value.trim().to_string(),
        start,
        end: i,
    })
}

fn scan_header(lines: &[&str]) -> Header {
    let n = lines.len();
    // What can sit above a title: blank lines, comments, block attributes such as
    // `[dedication]` or `[[an-anchor]]`, and attribute entries.
    let mut entries = Vec::new();
    let mut i = skip_blanks_and_comments(lines, 0);
    let start = i;
    while i < n && !content(lines[i]).starts_with("= ") {
        if is_block_attributes(lines[i]) {
            i += 1;
        } else if let Some(entry) = read_entry(lines, i) {
            i = entry.end;
            entries.push(entry);
        } else {
            break;
        }
        i = skip_blanks_and_comments(lines, i);
    }
    // With no title after them, those lines are not a title's preamble.
    if !(i < n && content(lines[i]).starts_with("= ")) {
        i = start;
        entries.clear();
    }

    let mut has_title = false;
    if i < n && content(lines[i]).starts_with("= ") {
        has_title = true;
        i += 1;
        // Optional author and revision lines directly under the title.
        for _ in 0..2 {
            if i < n
                && !is_blank(lines[i])
                && !is_line_comment(lines[i])
                && !content(lines[i]).starts_with(':')
            {
                i += 1;
            } else {
                break;
            }
        }
    }
    let after_title = i;

    let preamble = entries.len();
    while i < n {
        if is_blank(lines[i]) {
            break;
        }
        if is_line_comment(lines[i]) {
            i += 1;
            continue;
        }
        let Some(entry) = read_entry(lines, i) else {
            break;
        };
        i = entry.end;
        entries.push(entry);
    }

    // New entries go below the title, never above it.
    let below_title = if has_title { preamble } else { 0 };
    let insert_at = match entries[below_title..].last() {
        Some(last) => Some(last.end),
        None if has_title => Some(after_title),
        None => None,
    };
    Header { entries, insert_at }
}

/// Sets `name` to `value` in the header, preserving every other byte.
fn set_attribute(source: &str, name: &str, value: &str) -> String {
    let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
    let entry_line = if value.is_empty() {
        format!(":{name}:")
    } else {
        format!(":{name}: {value}")
    };

    let lines = split_lines(source);
    let nl = lines
        .first()
        .map(|l| terminator(l))
        .filter(|t| !t.is_empty())
        .unwrap_or("\n");
    let header = scan_header(&lines);

    let mut out = String::with_capacity(source.len() + entry_line.len() + 2);
    if let Some(e) = header.entries.iter().rev().find(|e| e.name == name) {
        // Replace the entry (and any continuation lines), keeping its final terminator.
        let term = terminator(lines[e.end - 1]);
        lines[..e.start].iter().for_each(|l| out.push_str(l));
        out.push_str(&entry_line);
        out.push_str(term);
        lines[e.end..].iter().for_each(|l| out.push_str(l));
    } else if let Some(at) = header.insert_at {
        lines[..at].iter().for_each(|l| out.push_str(l));
        if at == lines.len() && terminator(lines[at - 1]).is_empty() {
            // Appending after a final line with no newline: keep the file without one.
            out.push_str(nl);
            out.push_str(&entry_line);
        } else {
            out.push_str(&entry_line);
            out.push_str(nl);
        }
        lines[at..].iter().for_each(|l| out.push_str(l));
    } else if source.is_empty() {
        out.push_str(&entry_line);
        out.push_str(nl);
    } else {
        // No header: start one at the top, separated from the body by a blank line.
        out.push_str(&entry_line);
        out.push_str(nl);
        out.push_str(nl);
        out.push_str(source);
    }
    out
}

/// The target of an `include::` line, and what follows its `[`.
fn include_target(line: &str) -> Option<(&str, &str)> {
    line.strip_prefix("include::")?.split_once('[')
}

/// Includes nested deeper than this aren't followed.
const INCLUDE_DEPTH: usize = 5;

/// The file a line includes whole, if it's one that can be split in turn.
fn included(path: &Path, line: &str) -> Option<(String, PathBuf, String)> {
    let (target, options) = content(line).strip_prefix("include::")?.split_once('[')?;
    // Picked lines or tags aren't the whole file.
    let options = options.trim_end().strip_suffix(']')?;
    if !(options.is_empty() || options.starts_with("leveloffset=")) {
        return None;
    }
    if !is_source(&AsciiDoc, target) {
        return None;
    }
    let file = path.parent()?.join(target);
    let source = std::fs::read_to_string(&file).ok()?;
    Some((target.to_string(), file, source))
}

/// The first title or heading outside delimited blocks, for pieces the parser rejects.
fn first_heading(source: &str) -> Option<String> {
    let mut open: Option<&str> = None;
    for line in source.lines() {
        let line = line.trim_end();
        if is_delimiter(line) {
            match open {
                Some(d) if d == line => open = None,
                None => open = Some(line),
                _ => {}
            }
            continue;
        }
        if open.is_some() {
            continue;
        }
        let level = line.chars().take_while(|&c| c == '=').count();
        if (1..=6).contains(&level) && line[level..].starts_with(' ') {
            let title = line[level..].trim();
            if !title.is_empty() {
                return Some(title.to_string());
            }
        }
    }
    None
}

fn is_delimiter(line: &str) -> bool {
    if line.len() < 4 {
        return line == "--";
    }
    let first = line.chars().next().unwrap();
    matches!(first, '-' | '.' | '/' | '=' | '*' | '+' | '_') && line.chars().all(|c| c == first)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(src: &str, key: MetaKey, value: &str) -> String {
        AsciiDoc.set_metadata(src, key, value).unwrap()
    }

    fn read(src: &str) -> Metadata {
        AsciiDoc.read_metadata(src)
    }

    #[test]
    fn character_references_become_characters() {
        for (text, expected) in [
            ("Mara&#8217;s &#8212; &#xe9;&#8230;&#8203;", "Mara's — é…"),
            ("R&amp;D & é &c; &", "R&D & é &c; &"),
            ("&#10; &#99999999; &#; &", "&#10; &#99999999; &#; &"),
            ("&amp;#8212;", "&#8212;"),
        ] {
            assert_eq!(with_characters(text), expected);
        }
    }

    #[cfg(feature = "tui")]
    #[test]
    fn previews_fill_in_attributes_and_keep_line_numbers() {
        let attributes =
            [("the-foo", "bar"), ("doctype", "book")].map(|(n, v)| (n.to_string(), v.to_string()));
        for title in ["= One\n:status: done\n\n", ""] {
            let preview = |body: &str, attributes: &[(String, String)]| {
                let source = format!("{title}{body}\n\nMore.\n");
                AsciiDoc
                    .preview(Path::new("p.adoc"), &source, attributes, 60, true)
                    .unwrap()
            };
            assert_eq!(
                preview("See {the-foo}.", &attributes),
                preview("See bar.", &[])
            );
        }
    }

    #[cfg(feature = "tui")]
    #[test]
    fn previews_nest_and_unset_attributes_and_leave_out_the_contents() {
        let attributes = [("place", "Rome"), ("trip", "to {place}"), ("toc", "")]
            .map(|(n, v)| (n.to_string(), v.to_string()));
        let source = "= One\n\nGo {trip}.\n\n:place!:\n\nNot {place}.\n\n== Two\n\nEnd.\n";
        let text = AsciiDoc
            .preview(Path::new("p.adoc"), source, &attributes, 60, false)
            .unwrap();
        assert!(text.contains("Go to Rome."), "{text}");
        assert!(text.contains("Not {place}."), "{text}");
        assert_eq!(text.matches("Two").count(), 1, "{text}");
    }

    #[test]
    fn counts_and_titles_fill_in_attributes() {
        let attributes = [("place".to_string(), "New York".to_string())];
        let source = "= To {place}\n:status: done\n\nIn {place}.\n";
        let a = AsciiDoc
            .analyze(Path::new("p.adoc"), source, &attributes)
            .unwrap();
        assert_eq!(a.title.as_deref(), Some("To New York"));
        assert_eq!(a.words, 6);
    }

    #[test]
    fn reads_header_attributes() {
        let src = "= The House\n:status: revision\n:description: Mara finds the letters.\n:target: 4000\n\nBody.\n";
        assert_eq!(
            read(src),
            Metadata {
                status: Some("revision".into()),
                description: Some("Mara finds the letters.".into()),
                target: Some("4000".into()),
            }
        );
    }

    #[test]
    fn ignores_attributes_in_body() {
        let src = "= T\n\n:status: done\n";
        assert_eq!(read(src).status, None);
    }

    #[test]
    fn reads_with_author_line_and_comments() {
        let src = "// leading comment\n= T\nA. Writer\n// note\n:status: done\n\nBody\n";
        assert_eq!(read(src).status.as_deref(), Some("done"));
    }

    #[test]
    fn reads_headerless_attributes() {
        assert_eq!(
            read(":status: done\n\nBody\n").status.as_deref(),
            Some("done")
        );
    }

    #[test]
    fn reads_continuation() {
        let src = "= T\n:description: one two \\\n  three\n:status: done\n\nx\n";
        let m = read(src);
        assert_eq!(m.description.as_deref(), Some("one two three"));
        assert_eq!(m.status.as_deref(), Some("done"));
    }

    #[test]
    fn last_duplicate_wins() {
        assert_eq!(
            read("= T\n:status: drafting\n:status: done\n")
                .status
                .as_deref(),
            Some("done")
        );
    }

    #[test]
    fn replaces_in_place() {
        let src = "= T\n:status: drafting\n:target: 10\n\nBody *bold*.\n";
        assert_eq!(
            set(src, MetaKey::Status, "done"),
            "= T\n:status: done\n:target: 10\n\nBody *bold*.\n"
        );
    }

    #[test]
    fn replaces_continued_entry() {
        let src = "= T\n:description: a \\\nb\n:status: done\n\nx\n";
        assert_eq!(
            set(src, MetaKey::Description, "new"),
            "= T\n:description: new\n:status: done\n\nx\n"
        );
    }

    #[test]
    fn inserts_after_last_entry() {
        let src = "= T\n:doctype: book\n\nBody\n";
        assert_eq!(
            set(src, MetaKey::Status, "revision"),
            "= T\n:doctype: book\n:status: revision\n\nBody\n"
        );
    }

    #[test]
    fn inserts_after_title_and_author() {
        let src = "= T\nA. Writer\n\nBody\n";
        assert_eq!(
            set(src, MetaKey::Target, "500"),
            "= T\nA. Writer\n:target: 500\n\nBody\n"
        );
    }

    #[test]
    fn title_only_without_newline() {
        assert_eq!(set("= T", MetaKey::Status, "done"), "= T\n:status: done");
    }

    #[test]
    fn no_header_adds_one_at_top() {
        assert_eq!(
            set("Body\n", MetaKey::Status, "done"),
            ":status: done\n\nBody\n"
        );
        assert_eq!(set("", MetaKey::Status, "done"), ":status: done\n");
    }

    #[test]
    fn preserves_crlf() {
        let src = "= T\r\n:status: drafting\r\n\r\nBody\r\n";
        assert_eq!(
            set(src, MetaKey::Status, "done"),
            "= T\r\n:status: done\r\n\r\nBody\r\n"
        );
        assert_eq!(
            set("= T\r\n\r\nBody\r\n", MetaKey::Target, "5"),
            "= T\r\n:target: 5\r\n\r\nBody\r\n"
        );
    }

    #[test]
    fn preserves_body_bytes_exactly() {
        let body = "\nSome  text\twith odd   spacing.\n\n// TODO: x\n\n:status: not-me\n\n// bart-next: keep going";
        let src = format!("= T\n:status: drafting{body}");
        let out = set(&src, MetaKey::Status, "done");
        assert_eq!(out, format!("= T\n:status: done{body}"));
        // Round trip reads back what was written.
        assert_eq!(read(&out).status.as_deref(), Some("done"));
    }

    #[test]
    fn scaffold_adds_only_missing_keys_in_order() {
        let keys = &MetaKey::ALL;
        assert_eq!(
            AsciiDoc.scaffold_metadata("= T\n:target: 5\n\nBody\n", keys),
            "= T\n:target: 5\n:status:\n:description:\n\nBody\n"
        );
        assert_eq!(
            AsciiDoc.scaffold_metadata("= T\n\nBody\n", keys),
            "= T\n:status:\n:description:\n:target:\n\nBody\n"
        );
        assert_eq!(
            AsciiDoc.scaffold_metadata("Body\n", keys),
            ":status:\n:description:\n:target:\n\nBody\n"
        );
        assert_eq!(
            AsciiDoc.scaffold_metadata("= T", keys),
            "= T\n:status:\n:description:\n:target:"
        );
    }

    #[test]
    fn scaffold_is_a_no_op_when_complete() {
        let src = "= T\n:status: done\n:description:\n:target: 5\n\nBody\n";
        assert_eq!(AsciiDoc.scaffold_metadata(src, &MetaKey::ALL), src);
        // Only the header counts, not look-alike lines in the body.
        assert_eq!(
            AsciiDoc.scaffold_metadata("= T\n\n:status: x\n", &[MetaKey::Status]),
            "= T\n:status:\n\n:status: x\n"
        );
    }

    #[test]
    fn scaffolded_entries_read_as_empty() {
        let out = AsciiDoc.scaffold_metadata("= T\n", &MetaKey::ALL);
        assert_eq!(
            read(&out),
            Metadata {
                status: Some(String::new()),
                description: Some(String::new()),
                target: Some(String::new()),
            }
        );
    }

    #[test]
    fn value_newlines_are_flattened() {
        let out = set("= T\n", MetaKey::Description, "line one\nline  two ");
        assert_eq!(out, "= T\n:description: line one line two\n");
    }

    #[test]
    fn first_heading_skips_blocks() {
        let src = "----\n== Not this\n----\n\n== Chapter One\n";
        assert_eq!(first_heading(src).as_deref(), Some("Chapter One"));
        assert_eq!(first_heading("no headings").as_deref(), None);
    }

    #[test]
    fn analyze_counts_and_titles() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p.adoc");
        let src =
            "= The House\n:status: done\n\n// a comment of several words\nOne two *three* four.\n";
        std::fs::write(&path, src).unwrap();
        let a = AsciiDoc.analyze(&path, src, &[]).unwrap();
        assert_eq!(a.title.as_deref(), Some("The House"));
        assert_eq!(a.words, 6); // the title's two words count
    }

    #[test]
    fn analyze_resolves_includes() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("inc.adoc"), "Five six seven.\n").unwrap();
        let path = dir.path().join("p.adoc");
        let src = "== Heading\n\nOne two.\n\ninclude::inc.adoc[]\n";
        std::fs::write(&path, src).unwrap();
        let a = AsciiDoc.analyze(&path, src, &[]).unwrap();
        assert_eq!(a.title.as_deref(), Some("Heading"));
        assert_eq!(a.words, 6);
    }

    #[test]
    fn analyze_counts_across_blocks_exactly() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p.adoc");
        let src = "Alpha beta.\n\nGamma delta.\n";
        let a = AsciiDoc.analyze(&path, src, &[]).unwrap();
        assert_eq!(a.words, 4);
    }

    #[test]
    fn analyze_reports_missing_include() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p.adoc");
        std::fs::write(dir.path().join("inc.adoc"), "\ninclude::nested.adoc[]\n").unwrap();
        let src = "= T\n\ninclude::missing.adoc[]\n\nHello there.\n\ninclude::inc.adoc[]\n";
        let a = AsciiDoc.analyze(&path, src, &[]).unwrap();
        assert_eq!(a.words, 3); // everything that could be read
        assert_eq!(
            a.problems,
            [
                Issue {
                    message: "include not found: missing.adoc (line 3)".into(),
                    file: None,
                    line: Some(3),
                },
                Issue {
                    message: "include not found: nested.adoc (line 2 of inc.adoc)".into(),
                    file: Some(dir.path().join("inc.adoc")),
                    line: Some(2),
                },
            ]
        );
    }

    #[test]
    fn metadata_goes_below_a_title_with_block_attributes() {
        for above in [
            "[dedication]\n",
            "[[ded]]\n[dedication]\n\n",
            "////\nnote\n////\n[dedication]\n",
            ":toc:\n[dedication]\n",
        ] {
            let source = format!("{above}= Dedication\n\nFor Sam.\n");
            let set = AsciiDoc
                .set_metadata(&source, MetaKey::Status, "done")
                .unwrap();
            assert_eq!(
                set,
                format!("{above}= Dedication\n:status: done\n\nFor Sam.\n")
            );
            assert_eq!(AsciiDoc.read_metadata(&set).status.as_deref(), Some("done"));
        }
    }

    #[test]
    fn a_heading_after_a_block_is_not_a_title() {
        let source = "[quote]\n____\nHope.\n____\n\n= Later\n";
        assert_eq!(
            AsciiDoc
                .set_metadata(source, MetaKey::Status, "done")
                .unwrap(),
            format!(":status: done\n\n{source}")
        );
    }

    #[test]
    fn an_entry_written_above_the_title_is_replaced_in_place() {
        let source = ":status: done\n\n[dedication]\n= Dedication\n";
        assert_eq!(
            AsciiDoc
                .set_metadata(source, MetaKey::Status, "revision")
                .unwrap(),
            source.replace("done", "revision")
        );
    }

    #[test]
    fn markers_inside_verbatim_blocks_are_not_notes() {
        let src = "----\n// bart-next: code\n----\n\n```sh\n// bart-next: fenced\n```\n\n\
                   ////\n// bart-next: commented out\n////\n// bart-next: real\n";
        assert_eq!(AsciiDoc.notes(src), ["real"]);
    }

    #[test]
    fn notes_are_neither_counted_nor_built() {
        for body in ["Some words.", "* one\n* two", "[quote]\n____\nSaid.\n____"] {
            let src = format!("= T\n\n{body}\n");
            let noted =
                format!("{src}\n// bart-next: many more words here\n// bart-next: and more\n");
            let path = Path::new("piece.adoc");
            let words = |s: &str| AsciiDoc.analyze(path, s, &[]).unwrap().words;
            assert_eq!(words(&noted), words(&src), "{body}");
            let html = |s: &str| {
                let out = render(path, s, OutputFormat::Html, false, Path::new(""));
                let page = String::from_utf8(out.unwrap().bytes).unwrap();
                // The footer holds the time of the render, which can differ between the two.
                page.lines()
                    .filter(|l| !l.starts_with("Last updated "))
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            assert_eq!(html(&noted), html(&src), "{body}");
        }
    }
}
