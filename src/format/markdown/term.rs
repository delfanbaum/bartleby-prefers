//! Markdown laid out to read in a terminal, to look as `asciidocr`'s terminal output does for
//! AsciiDoc: the same colors, and the same shape for each kind of block.
//!
//! Text is kept as one styled character after another, each knowing the source line it came from,
//! until it is wrapped. Escape codes are only written at the end, a line at a time, so that any
//! line can be shown on its own.

use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use unicode_width::UnicodeWidthChar;

use super::{line_of, options, split, verse};

/// The narrowest a page can be; a narrower width is taken as this one.
const MIN_WIDTH: usize = 20;

/// The terminal's own colors, so that its theme applies.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Style {
    color: Option<u8>,
    bold: bool,
    dim: bool,
    italic: bool,
    underline: bool,
    strike: bool,
}

const PLAIN: Style = Style {
    color: None,
    bold: false,
    dim: false,
    italic: false,
    underline: false,
    strike: false,
};
const DIM: Style = Style { dim: true, ..PLAIN };
const RED: u8 = 31;
const GREEN: u8 = 32;
const YELLOW: u8 = 33;
const BLUE: u8 = 34;
const MAGENTA: u8 = 35;
const CYAN: u8 = 36;

impl Style {
    fn color(self, color: u8) -> Style {
        Style {
            color: Some(color),
            ..self
        }
    }

    /// The escape code that starts this style, if it is one.
    fn code(self) -> Option<String> {
        let effects = [
            (self.bold, 1),
            (self.dim, 2),
            (self.italic, 3),
            (self.underline, 4),
            (self.strike, 9),
        ];
        let codes: Vec<String> = effects
            .into_iter()
            .filter_map(|(on, code)| on.then_some(code))
            .chain(self.color)
            .map(|code| code.to_string())
            .collect();
        (!codes.is_empty()).then(|| format!("\x1b[{}m", codes.join(";")))
    }
}

/// A character to show. `line` is 0 if it isn't from the source.
#[derive(Debug, Clone, Copy)]
struct Glyph {
    c: char,
    style: Style,
    line: usize,
}

/// Every piece of text is made here, so that nothing from the document can reach the terminal as
/// an escape sequence.
fn glyphs(text: &str, style: Style, line: usize) -> Vec<Glyph> {
    text.chars()
        .map(|c| if c == '\t' { ' ' } else { c })
        .filter(|c| !c.is_control() || *c == '\n')
        .map(|c| Glyph { c, style, line })
        .collect()
}

/// A line of output.
#[derive(Debug, Clone, Default)]
struct Line {
    glyphs: Vec<Glyph>,
}

impl Line {
    fn width(&self) -> usize {
        width(&self.glyphs)
    }

    fn prefix(&mut self, prefix: &[Glyph]) {
        self.glyphs.splice(0..0, prefix.iter().copied());
    }

    fn source(&self) -> Option<usize> {
        self.glyphs.iter().map(|g| g.line).find(|line| *line > 0)
    }
}

fn width(glyphs: &[Glyph]) -> usize {
    glyphs.iter().map(|g| g.c.width().unwrap_or(0)).sum()
}

/// Lines no wider than `max`, broken at spaces where possible. A `\n` breaks the line.
fn wrap(text: &[Glyph], max: usize) -> Vec<Line> {
    let max = max.max(1);
    let wide = |g: &Glyph| g.c.width() == Some(2) && g.c.is_alphabetic();
    let mut lines = Vec::new();
    let mut current = Line::default();
    let mut space: Option<Glyph> = None;
    let mut at = 0;
    while at < text.len() {
        let g = text[at];
        if g.c == '\n' {
            lines.push(std::mem::take(&mut current));
            space = None;
            at += 1;
            continue;
        }
        if g.c == ' ' {
            space = Some(Glyph { line: 0, ..g });
            at += 1;
            continue;
        }
        // Chinese and Japanese text has no spaces to break at.
        let mut end = at + 1;
        while !wide(&g)
            && end < text.len()
            && !matches!(text[end].c, ' ' | '\n')
            && !wide(&text[end])
        {
            end += 1;
        }
        let word = &text[at..end];
        let gap = usize::from(space.is_some() && !current.glyphs.is_empty());
        if !current.glyphs.is_empty() && current.width() + gap + width(word) > max {
            lines.push(std::mem::take(&mut current));
        } else if gap > 0 {
            current.glyphs.extend(space);
        }
        space = None;
        // A word longer than a line is cut.
        for &g in word {
            if !current.glyphs.is_empty() && current.width() + g.c.width().unwrap_or(0) > max {
                lines.push(std::mem::take(&mut current));
            }
            current.glyphs.push(g);
        }
        at = end;
    }
    if !current.glyphs.is_empty() {
        lines.push(current);
    }
    lines
}

/// Code, as written: only lines that are too long are cut.
fn verbatim(text: &[Glyph], max: usize) -> Vec<Line> {
    let mut lines = Vec::new();
    let mut current = Line::default();
    for &g in text {
        if g.c == '\n' {
            lines.push(std::mem::take(&mut current));
            continue;
        }
        if !current.glyphs.is_empty() && current.width() + g.c.width().unwrap_or(0) > max.max(1) {
            lines.push(std::mem::take(&mut current));
        }
        current.glyphs.push(g);
    }
    if !current.glyphs.is_empty() {
        lines.push(current);
    }
    lines
}

/// Lines of verse, spaces and all. One too long for the page carries on, indented.
fn verse_lines(text: &[Glyph], max: usize) -> Vec<Line> {
    const HANG: usize = 4;
    let mut lines = Vec::new();
    for source in text.split(|g| g.c == '\n') {
        let mut rest = source;
        let mut hang = 0;
        loop {
            let room = max.saturating_sub(hang).max(1);
            let mut used = 0;
            let fits = rest
                .iter()
                .take_while(|g| {
                    used += g.c.width().unwrap_or(0);
                    used <= room
                })
                .count()
                .max(1)
                .min(rest.len());
            let mut end = fits;
            if fits < rest.len() {
                // Break at the last space that has words before it.
                let words = rest.iter().position(|g| g.c != ' ').unwrap_or(0);
                if let Some(space) = (words + 1..=fits).rev().find(|&i| rest[i].c == ' ') {
                    end = space;
                }
            }
            let mut glyphs = glyphs(&" ".repeat(hang), PLAIN, 0);
            glyphs.extend_from_slice(&rest[..end]);
            lines.push(Line { glyphs });
            rest = &rest[end..];
            rest = &rest[rest.iter().take_while(|g| g.c == ' ').count()..];
            if rest.is_empty() {
                break;
            }
            hang = HANG;
        }
    }
    lines
}

/// Something that holds blocks.
enum Kind {
    Page,
    Quote,
    /// The next number, for a numbered list.
    List(Option<u64>),
    Item(String),
    Footnote(String),
}

struct Frame {
    kind: Kind,
    lines: Vec<Line>,
    /// A list whose items have blank lines between them, or an item with paragraphs.
    loose: bool,
}

#[derive(Default)]
struct Table {
    rows: Vec<Vec<Vec<Glyph>>>,
}

struct Renderer {
    width: usize,
    frames: Vec<Frame>,
    /// The text of the block being read.
    text: Vec<Glyph>,
    styles: Vec<Style>,
    /// Footnote labels in the order they are first referred to, which numbers them.
    labels: Vec<String>,
    notes: Vec<(usize, Vec<Line>)>,
    table: Option<Table>,
    links: Vec<(String, usize)>,
    /// How deep in unordered lists, for the bullet.
    bullets: usize,
}

impl Renderer {
    fn style(&self) -> Style {
        self.styles.last().copied().unwrap_or(PLAIN)
    }

    fn push(&mut self, text: &str, style: Style, line: usize) {
        self.text.extend(glyphs(text, style, line));
    }

    /// How much room the blocks in the innermost frame have.
    fn room(&self) -> usize {
        let taken: usize = self
            .frames
            .iter()
            .map(|f| match &f.kind {
                Kind::Quote => 4,
                Kind::Item(marker) => marker.chars().count() + 1,
                Kind::Footnote(_) => 4,
                _ => 0,
            })
            .sum();
        self.width.saturating_sub(taken).max(1)
    }

    /// Adds a block's lines to the innermost frame, after a blank line unless it follows
    /// closely.
    fn append(&mut self, block: Vec<Line>, close: bool) {
        let Some(frame) = self.frames.last_mut() else {
            return;
        };
        if block.is_empty() {
            return;
        }
        if !frame.lines.is_empty() && !close {
            frame.lines.push(Line::default());
        }
        frame.lines.extend(block);
    }

    /// Wraps the text read so far into a block.
    /// Adds the styled text of a poem's inline markup to the block being read, counting lines
    /// from `line`.
    fn verse_text(&mut self, text: &str, style: Style, mut line: usize, parse: Options) {
        self.styles.push(style);
        for event in verse::events(text, parse) {
            match event {
                Event::Text(t) if &*t == "\n" => {
                    self.push("\n", self.style(), 0);
                    line += 1;
                }
                Event::Text(t) => self.push(&t, self.style(), line),
                Event::Code(t) => self.push(&t, self.style().color(RED), line),
                Event::Start(tag) => self.start(tag, line),
                Event::End(tag) => self.end(tag),
                _ => {}
            }
        }
        self.styles.pop();
    }

    /// A poem: who it's by, then its lines as they were written.
    fn poem(&mut self, text: &str, by: &str, first: usize, parse: Options) {
        if !by.is_empty() {
            let italic = Style {
                italic: true,
                ..PLAIN
            };
            self.push("(", italic, 0);
            self.verse_text(by, italic, 0, parse);
            self.push(")", italic, 0);
            self.flush();
        }
        // Blank lines at the top are dropped, and the line numbers have to allow for them.
        let skipped = text.lines().take_while(|l| l.trim().is_empty()).count();
        self.verse_text(text, PLAIN.color(YELLOW), first + skipped, parse);
        let text = std::mem::take(&mut self.text);
        let lines = verse_lines(&text, self.room());
        self.append(lines, false);
    }

    fn flush(&mut self) {
        let text = std::mem::take(&mut self.text);
        let lines = wrap(&text, self.room());
        self.append(lines, false);
    }

    fn open(&mut self, kind: Kind) {
        self.frames.push(Frame {
            kind,
            lines: Vec::new(),
            loose: false,
        });
    }

    fn close(&mut self) {
        let Some(mut frame) = self.frames.pop() else {
            return;
        };
        match frame.kind {
            Kind::Page => self.frames.push(frame),
            Kind::Quote => {
                let indent = glyphs("    ", PLAIN, 0);
                frame.lines.iter_mut().for_each(|l| l.prefix(&indent));
                self.append(frame.lines, false);
            }
            Kind::Item(marker) => {
                if frame.lines.is_empty() {
                    frame.lines.push(Line::default());
                }
                let column = marker.chars().count() + 1;
                for (i, line) in frame.lines.iter_mut().enumerate() {
                    if i == 0 {
                        let mut lead = glyphs(&marker, PLAIN.color(YELLOW), 0);
                        lead.extend(glyphs(" ", PLAIN, 0));
                        line.prefix(&lead);
                    } else if !line.glyphs.is_empty() {
                        line.prefix(&glyphs(&" ".repeat(column), PLAIN, 0));
                    }
                }
                let loose = frame.loose;
                if let Some(list) = self.frames.last_mut() {
                    list.loose |= loose;
                }
                let close = !self.frames.last().is_some_and(|f| f.loose);
                self.append(frame.lines, close);
            }
            Kind::List(_) => {
                // A list within an item follows its text directly.
                let nested = matches!(
                    self.frames.last(),
                    Some(Frame {
                        kind: Kind::Item(_),
                        ..
                    })
                );
                self.append(frame.lines, nested);
            }
            Kind::Footnote(label) => {
                let number = self.number(&label);
                let lead = glyphs(&format!("[{number}] "), PLAIN.color(CYAN), 0);
                for (i, line) in frame.lines.iter_mut().enumerate() {
                    if i == 0 {
                        line.prefix(&lead);
                    } else {
                        line.prefix(&glyphs("    ", PLAIN, 0));
                    }
                }
                self.notes.push((number, frame.lines));
            }
        }
    }

    fn number(&mut self, label: &str) -> usize {
        let known = self.labels.iter().position(|l| l == label);
        known.unwrap_or_else(|| {
            self.labels.push(label.to_string());
            self.labels.len() - 1
        }) + 1
    }

    /// The document's title: green, with a rule under it.
    fn title(&mut self, text: Vec<Glyph>) {
        let mut lines = wrap(&text, self.width);
        lines.push(Line {
            glyphs: glyphs(&"─".repeat(self.width), DIM, 0),
        });
        self.append(lines, false);
    }

    fn table(&mut self, table: Table) {
        let columns = table.rows.iter().map(Vec::len).max().unwrap_or(0);
        if columns == 0 {
            return;
        }
        let mut widths = vec![1; columns];
        for row in &table.rows {
            for (at, cell) in row.iter().enumerate() {
                widths[at] = widths[at].max(width(cell));
            }
        }
        // Narrow the widest column until the table fits.
        let room = self.room().saturating_sub(3 * (columns - 1));
        while widths.iter().sum::<usize>() > room {
            let Some(widest) = widths.iter_mut().max().filter(|w| **w > 1) else {
                break;
            };
            *widest -= 1;
        }
        let mut lines = Vec::new();
        for (n, row) in table.rows.iter().enumerate() {
            let cells: Vec<Vec<Line>> = widths
                .iter()
                .enumerate()
                .map(|(at, &w)| wrap(row.get(at).map_or(&[][..], Vec::as_slice), w))
                .collect();
            let height = cells.iter().map(Vec::len).max().unwrap_or(0).max(1);
            for y in 0..height {
                let mut line = Line::default();
                for (at, cell) in cells.iter().enumerate() {
                    if at > 0 {
                        line.glyphs.extend(glyphs(" │ ", DIM, 0));
                    }
                    let part = cell.get(y).cloned().unwrap_or_default();
                    let pad = widths[at].saturating_sub(part.width());
                    line.glyphs.extend(part.glyphs);
                    line.glyphs.extend(glyphs(&" ".repeat(pad), PLAIN, 0));
                }
                lines.push(line);
            }
            if n == 0 {
                let rule: Vec<String> = widths.iter().map(|&w| "─".repeat(w)).collect();
                lines.push(Line {
                    glyphs: glyphs(&rule.join("─┼─"), DIM, 0),
                });
            }
        }
        self.append(lines, false);
    }

    fn start(&mut self, tag: Tag, line: usize) {
        let inline = |r: &mut Renderer, change: fn(Style) -> Style| {
            let style = change(r.style());
            r.styles.push(style);
        };
        match tag {
            Tag::Paragraph => {
                if let Some(frame) = self.frames.last_mut() {
                    frame.loose |= matches!(frame.kind, Kind::Item(_));
                }
            }
            Tag::Heading { level, .. } => {
                self.flush();
                let style = Style {
                    bold: true,
                    ..PLAIN.color(GREEN)
                };
                self.styles.push(style);
                if level != HeadingLevel::H1 {
                    let marker = format!("{} ", "#".repeat(level as usize));
                    self.push(&marker, style, line);
                }
            }
            Tag::BlockQuote(_) => {
                self.flush();
                self.open(Kind::Quote);
                self.styles.push(self.style().color(BLUE));
            }
            Tag::CodeBlock(_) => {
                self.flush();
                self.styles.push(PLAIN.color(RED));
            }
            Tag::HtmlBlock => self.flush(),
            Tag::List(start) => {
                self.flush();
                self.bullets += usize::from(start.is_none());
                self.open(Kind::List(start));
            }
            Tag::Item => {
                let depth = self.bullets;
                let marker = match self.frames.last_mut() {
                    Some(Frame {
                        kind: Kind::List(Some(next)),
                        ..
                    }) => {
                        *next += 1;
                        format!("{}.", *next - 1)
                    }
                    _ => ["•", "◦", "▪"][depth.saturating_sub(1) % 3].to_string(),
                };
                self.open(Kind::Item(marker));
            }
            Tag::FootnoteDefinition(label) => {
                self.flush();
                self.open(Kind::Footnote(label.to_string()));
            }
            Tag::Table(_) => {
                self.flush();
                self.table = Some(Table::default());
            }
            Tag::TableHead => {
                if let Some(table) = self.table.as_mut() {
                    table.rows.push(Vec::new());
                }
                self.styles.push(Style {
                    bold: true,
                    ..self.style()
                });
            }
            Tag::TableRow => {
                if let Some(table) = self.table.as_mut() {
                    table.rows.push(Vec::new());
                }
            }
            Tag::Emphasis => inline(self, |s| Style {
                italic: true,
                ..s.color(MAGENTA)
            }),
            Tag::Strong => inline(self, |s| Style {
                bold: true,
                ..s.color(BLUE)
            }),
            Tag::Strikethrough => inline(self, |s| Style { strike: true, ..s }),
            Tag::Link { dest_url, .. } => {
                inline(self, |s| Style {
                    underline: true,
                    ..s.color(CYAN)
                });
                self.links.push((dest_url.to_string(), self.text.len()));
            }
            Tag::Image { dest_url, .. } => {
                self.push("[image: ", DIM, line);
                self.styles.push(DIM);
                self.links.push((dest_url.to_string(), self.text.len()));
            }
            _ => {}
        }
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Paragraph => self.flush(),
            TagEnd::Heading(level) => {
                self.styles.pop();
                let text = std::mem::take(&mut self.text);
                if level == HeadingLevel::H1 && self.frames.len() == 1 {
                    self.title(text);
                } else {
                    let lines = wrap(&text, self.room());
                    self.append(lines, false);
                }
            }
            TagEnd::BlockQuote(_) => {
                self.flush();
                self.styles.pop();
                self.close();
            }
            TagEnd::CodeBlock => {
                self.styles.pop();
                let text = std::mem::take(&mut self.text);
                let mut lines = verbatim(&text, self.room().saturating_sub(2));
                let bar = glyphs("│ ", DIM, 0);
                lines.iter_mut().for_each(|l| l.prefix(&bar));
                self.append(lines, false);
            }
            TagEnd::HtmlBlock => self.flush(),
            TagEnd::List(numbered) => {
                self.bullets = self.bullets.saturating_sub(usize::from(!numbered));
                self.close();
            }
            TagEnd::Item | TagEnd::FootnoteDefinition => {
                self.flush();
                self.close();
            }
            TagEnd::TableCell => {
                let text = std::mem::take(&mut self.text);
                if let Some(row) = self.table.as_mut().and_then(|t| t.rows.last_mut()) {
                    row.push(text);
                }
            }
            TagEnd::TableHead => {
                self.styles.pop();
            }
            TagEnd::Table => {
                if let Some(table) = self.table.take() {
                    self.table(table);
                }
            }
            TagEnd::Emphasis | TagEnd::Strong | TagEnd::Strikethrough => {
                self.styles.pop();
            }
            TagEnd::Link => {
                self.styles.pop();
                // The address follows the text, unless it is the text.
                if let Some((address, from)) = self.links.pop() {
                    let shown: String = self.text[from..].iter().map(|g| g.c).collect();
                    if shown != address && !address.starts_with('#') {
                        self.push(&format!(" ({address})"), DIM, 0);
                    }
                }
            }
            TagEnd::Image => {
                self.styles.pop();
                if let Some((address, _)) = self.links.pop() {
                    self.push(&format!("] ({address})"), DIM, 0);
                }
            }
            _ => {}
        }
    }
}

/// `html` without comments and tags; a `<br>` is a line break.
fn html_text(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let tag = &rest[open..];
        let close = if tag.starts_with("<!--") { "-->" } else { ">" };
        let Some(end) = tag.find(close) else {
            return out;
        };
        if tag.to_ascii_lowercase().starts_with("<br") {
            out.push('\n');
        }
        rest = &tag[end + close.len()..];
    }
    out.push_str(rest);
    out
}

/// `source` laid out `width` columns wide, as text with color codes.
pub(super) fn render(source: &str, width: usize, line_numbers: bool) -> String {
    let (front, start) = split(source);
    let body = &source[start..];
    // The gutter takes its columns from the page.
    let digits = line_numbers.then(|| source.lines().count().to_string().len().max(3));
    let width = width.max(MIN_WIDTH);
    let width = digits.map_or(width, |d| width.saturating_sub(d + 1));
    let parse = options() | Options::ENABLE_SMART_PUNCTUATION;

    let mut r = Renderer {
        width,
        frames: Vec::new(),
        text: Vec::new(),
        styles: Vec::new(),
        labels: Vec::new(),
        notes: Vec::new(),
        table: None,
        links: Vec::new(),
        bullets: 0,
    };
    r.open(Kind::Page);
    let titled = front.and_then(|f| f.get("title")).filter(|t| !t.is_empty());
    let top_heading = Parser::new_ext(body, options()).any(|e| {
        matches!(
            e,
            Event::Start(Tag::Heading {
                level: HeadingLevel::H1,
                ..
            })
        )
    });
    if let Some(title) = titled.filter(|_| !top_heading) {
        let style = Style {
            bold: true,
            ..PLAIN.color(GREEN)
        };
        r.title(glyphs(&title, style, 0));
    }

    let mut html = None;
    // A poem being read: its text, who it's by, and its first line.
    let mut poem: Option<(String, String, usize)> = None;
    for (event, range) in Parser::new_ext(body, parse).into_offset_iter() {
        let line = line_of(source, start + range.start);
        match event {
            Event::Start(Tag::CodeBlock(ref kind)) if verse::attribution(kind).is_some() => {
                r.flush();
                let by = verse::attribution(kind).unwrap_or_default().to_string();
                poem = Some((String::new(), by, line + 1));
            }
            Event::Text(text) if poem.is_some() => {
                poem.iter_mut().for_each(|p| p.0.push_str(&text));
            }
            Event::End(TagEnd::CodeBlock) if poem.is_some() => {
                let (text, by, first) = poem.take().unwrap_or_default();
                r.poem(&text, &by, first, parse);
            }
            Event::Start(Tag::HtmlBlock) => {
                r.start(Tag::HtmlBlock, line);
                html = Some((String::new(), line));
            }
            Event::End(TagEnd::HtmlBlock) => {
                if let Some((block, line)) = html.take() {
                    let shown = html_text(&block);
                    r.push(shown.trim(), PLAIN, line);
                }
                r.end(TagEnd::HtmlBlock);
            }
            Event::Html(text) | Event::InlineHtml(text) => match html.as_mut() {
                Some((block, _)) => block.push_str(&text),
                None => {
                    let shown = html_text(&text);
                    r.push(&shown, r.style(), line);
                }
            },
            Event::Start(tag) => r.start(tag, line),
            Event::End(tag) => r.end(tag),
            Event::Text(text) => r.push(&text, r.style(), line),
            Event::Code(text) => r.push(&text, r.style().color(RED), line),
            Event::SoftBreak => r.push(" ", r.style(), 0),
            Event::HardBreak => r.push("\n", r.style(), 0),
            Event::FootnoteReference(label) => {
                let number = r.number(&label);
                r.push(&format!("[{number}]"), PLAIN.color(CYAN), line);
            }
            Event::TaskListMarker(done) => {
                let mark = if done { "[x] " } else { "[ ] " };
                r.push(mark, PLAIN.color(YELLOW), line);
            }
            Event::Rule => {
                r.flush();
                let pad = r.room().saturating_sub(1) / 2;
                let mut mark = glyphs(&" ".repeat(pad), PLAIN, 0);
                mark.extend(glyphs("#", PLAIN, line));
                r.append(vec![Line { glyphs: mark }], false);
            }
            _ => {}
        }
    }
    r.flush();
    while r.frames.len() > 1 {
        r.close();
    }
    let mut notes = std::mem::take(&mut r.notes);
    notes.sort_by_key(|(number, _)| *number);
    let notes: Vec<Line> = notes.into_iter().flat_map(|(_, lines)| lines).collect();
    r.append(notes, false);
    let lines = r.frames.pop().map(|f| f.lines).unwrap_or_default();
    emit(&lines, digits)
}

/// Writes lines out, with a gutter of line numbers this many digits wide if asked for.
fn emit(lines: &[Line], gutter: Option<usize>) -> String {
    let mut out = String::new();
    for line in lines {
        if let Some(digits) = gutter {
            match line.source() {
                Some(number) => out.push_str(&format!("\x1b[2m{number:>digits$} \x1b[0m")),
                None => out.push_str(&" ".repeat(digits + 1)),
            }
        }
        let mut style = PLAIN;
        for g in &line.glyphs {
            if g.style != style {
                if style != PLAIN {
                    out.push_str("\x1b[0m");
                }
                style = g.style;
                out.extend(style.code());
            }
            out.push(g.c);
        }
        if style != PLAIN {
            out.push_str("\x1b[0m");
        }
        while out.ends_with(' ') {
            out.pop();
        }
        out.push('\n');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text without its escape codes.
    fn plain(source: &str, width: usize, numbers: bool) -> String {
        let mut out = String::new();
        let mut code = false;
        for c in render(source, width, numbers).chars() {
            match c {
                '\x1b' => code = true,
                'm' if code => code = false,
                c if !code => out.push(c),
                _ => {}
            }
        }
        out
    }

    #[test]
    fn a_poem_keeps_its_lines_and_spaces() {
        let source = "# Tide\n\n```verse A. Poet\n\nThe  water *comes*\n    and takes its \
                      own slow time.\n\nNobody.\n```\n";
        let rule = "─".repeat(20);
        let expected = format!(
            "Tide\n{rule}\n\n(A. Poet)\n\nThe  water comes\n    and takes its\n    own slow \
             time.\n\nNobody.\n"
        );
        assert_eq!(plain(source, 20, false), expected);
        // Each line knows where it came from.
        let numbered = plain(source, 30, true);
        assert!(numbered.contains("  5 The  water"), "{numbered}");
        assert!(numbered.contains("  8 Nobody."), "{numbered}");
    }

    #[test]
    fn a_piece_reads_like_a_page() {
        let source = "---\nstatus: done\n---\n\n# Rain\n\nIt \"rained\" <!-- TODO: a --> all\n\
                      day.\n\n<!-- bart-next: b -->\n\n---\n\n## Later\n\n> Quoted.\n\n\
                      - one\n- two\n  - inner\n\n3. three\n";
        let rule = "─".repeat(20);
        let expected = format!(
            "Rain\n{rule}\n\nIt “rained” all day.\n\n         #\n\n## Later\n\n    Quoted.\n\n\
             • one\n• two\n  ◦ inner\n\n3. three\n"
        );
        assert_eq!(plain(source, 20, false), expected);
    }

    #[test]
    fn long_lines_wrap_and_keep_their_source_numbers() {
        let source = "One two three four five six\nseven eight.\n\nNine.\n";
        assert_eq!(
            plain(source, 24, true),
            "  1 One two three four\n  1 five six seven\n  2 eight.\n\n  4 Nine.\n"
        );
    }

    #[test]
    fn links_footnotes_code_and_tables() {
        let source = "A [site](http://x.example)[^n].\n\n```\n  let a;\n```\n\n\
                      | A | B |\n|---|---|\n| 1 | 2 |\n\n[^n]: Note.\n";
        assert_eq!(
            plain(source, 40, false),
            "A site (http://x.example)[1].\n\n│   let a;\n\nA │ B\n──┼──\n1 │ 2\n\n[1] Note.\n"
        );
    }

    #[test]
    fn control_characters_never_reach_the_terminal() {
        let out = render("a\u{1b}]0;x\u{7}b `\u{1b}[2J`\n", 40, false);
        assert!(
            !out.contains("\u{1b}]") && !out.contains("\u{1b}[2J"),
            "{out:?}"
        );
    }
}
