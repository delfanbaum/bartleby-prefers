//! The project notes file in Markdown: `## Notes`, `## To-dos` and `## Next time` sections.
//!
//! The parser says where the headings and code are. Everything else works line by line, so that
//! a change touches only the lines it has to.

use std::ops::Range;

use pulldown_cmark::{Event, HeadingLevel, Parser, Tag};

use super::{options, split};
use crate::format::{NextNote, ProjectNotes, Todo};

const NOTES_HEADING: &str = "Notes";
const TODOS_HEADING: &str = "To-dos";
const NEXT_HEADING: &str = "Next time";

/// The file as lines, and what the parser makes of them.
struct Page<'a> {
    lines: Vec<&'a str>,
    /// Whether each line is prose or markup, not front matter, code or a comment.
    plain: Vec<bool>,
    /// Level 1 and 2 headings: their lines, level and text.
    headings: Vec<(Range<usize>, u8, String)>,
}

/// The lines of a section: its heading, and one past its last line.
struct Section {
    body: usize,
    end: usize,
}

fn content(line: &str) -> &str {
    line.trim_end_matches(['\n', '\r'])
}

fn is_blank(line: &str) -> bool {
    content(line).trim().is_empty()
}

impl<'a> Page<'a> {
    fn new(source: &'a str) -> Self {
        let lines: Vec<&str> = source.split_inclusive('\n').collect();
        let body = split(source).1;
        let mut starts = Vec::with_capacity(lines.len());
        let mut at = 0;
        for line in &lines {
            starts.push(at);
            at += line.len();
        }
        let line_at = |byte: usize| starts.partition_point(|&s| s <= byte).saturating_sub(1);
        let mut plain: Vec<bool> = starts.iter().map(|&s| s >= body).collect();
        let mut headings = Vec::new();
        for (event, range) in Parser::new_ext(&source[body..], options()).into_offset_iter() {
            let first = line_at(body + range.start);
            let last = line_at(body + range.end.saturating_sub(1));
            match event {
                Event::Start(Tag::CodeBlock(_) | Tag::HtmlBlock) => {
                    plain[first..=last].fill(false);
                }
                Event::Start(Tag::Heading { level, .. }) => {
                    let level = match level {
                        HeadingLevel::H1 => 1,
                        HeadingLevel::H2 => 2,
                        _ => continue,
                    };
                    // `## Name ##`, or a name underlined on the next line.
                    let name = content(lines[first]).trim().trim_matches('#').trim();
                    headings.push((first..last + 1, level, name.to_string()));
                }
                _ => {}
            }
        }
        Page {
            lines,
            plain,
            headings,
        }
    }

    fn section(&self, title: &str) -> Option<Section> {
        let i = self
            .headings
            .iter()
            .position(|(_, level, name)| *level == 2 && name.eq_ignore_ascii_case(title))?;
        let end = self
            .headings
            .get(i + 1)
            .map_or(self.lines.len(), |(at, ..)| at.start);
        Some(Section {
            body: self.headings[i].0.end,
            end,
        })
    }

    /// Whether `line` carries on the text of the list item above it.
    fn continues_item(&self, i: usize) -> bool {
        let line = content(self.lines[i]).trim();
        self.plain[i] && !line.is_empty() && after_bullet(line).is_none() && !line.starts_with('#')
    }

    /// The items of the section `title` that `item` accepts: what it makes of the first line,
    /// the whole text, and the line number.
    fn items<T>(
        &self,
        title: &str,
        item: impl Fn(&'a str) -> Option<(T, &'a str)>,
    ) -> Vec<(T, String, usize)> {
        let Some(section) = self.section(title) else {
            return Vec::new();
        };
        (section.body..section.end)
            .filter(|&i| self.plain[i])
            .filter_map(|i| {
                let (kind, first) = item(after_bullet(self.lines[i])?)?;
                let mut text = first.to_string();
                for more in (i + 1..section.end).take_while(|&j| self.continues_item(j)) {
                    text.push(' ');
                    text.push_str(content(self.lines[more]).trim());
                }
                Some((kind, text, i + 1))
            })
            .collect()
    }
}

/// What follows the bullet or number of a list item.
fn after_bullet(line: &str) -> Option<&str> {
    let line = content(line).trim_start();
    let rest = match line.strip_prefix(['-', '*', '+']) {
        Some(rest) => rest,
        None => line
            .trim_start_matches(|c: char| c.is_ascii_digit())
            .strip_prefix(['.', ')'])
            .filter(|_| line.starts_with(|c: char| c.is_ascii_digit()))?,
    };
    Some(rest.strip_prefix(' ')?.trim())
}

/// Splits `[ ] text` into its box (checked or not) and what follows.
fn checkbox(item: &str) -> Option<(bool, &str)> {
    [("[ ]", false), ("[x]", true), ("[X]", true)]
        .into_iter()
        .find_map(|(mark, done)| Some((done, item.strip_prefix(mark)?.strip_prefix(' ')?.trim())))
}

pub(super) fn read(source: &str) -> ProjectNotes {
    let page = Page::new(source);
    let notes = page
        .section(NOTES_HEADING)
        .map(|s| page.lines[s.body..s.end].concat().trim().to_string())
        .unwrap_or_default();
    let todos = page
        .items(TODOS_HEADING, checkbox)
        .into_iter()
        .map(|(done, text, line)| Todo { done, text, line })
        .collect();
    let next = page
        .items(NEXT_HEADING, |item| Some(((), item)))
        .into_iter()
        .map(|((), text, line)| NextNote { text, line })
        .collect();
    ProjectNotes { notes, todos, next }
}

/// Adds `entry` (whole lines, without terminators) at the end of the section `title`, creating
/// the section at the end of the file if there is none. A list item joins a list already there.
fn append_to_section(source: &str, title: &str, entry: &[&str]) -> Result<String, String> {
    let page = Page::new(source);
    let lines = &page.lines;
    let newline = match lines.first() {
        Some(line) if line.ends_with("\r\n") => "\r\n",
        _ => "\n",
    };
    let section = page.section(title);
    let end = section.as_ref().map_or(lines.len(), |s| s.end);
    // Just after the last line with something on it.
    let at = lines[..end]
        .iter()
        .rposition(|l| !is_blank(l))
        .map_or(0, |i| i + 1);

    let mut out: String = lines[..at].concat();
    if !out.is_empty() && !out.ends_with('\n') {
        out.push_str(newline);
    }
    let mut push = |line: &str| {
        out.push_str(line);
        out.push_str(newline);
    };
    if section.is_none() {
        if at > 0 {
            push("");
        }
        push(&format!("## {title}"));
        push("");
    } else {
        let joins_list = entry.first().is_some_and(|l| after_bullet(l).is_some())
            && lines[..at]
                .iter()
                .rev()
                .take_while(|l| !is_blank(l))
                .any(|l| after_bullet(l).is_some());
        if !joins_list {
            push("");
        }
    }
    for line in entry {
        push(line);
    }
    // Keep a blank line before whatever comes next.
    if lines.get(at).is_some_and(|l| !is_blank(l)) {
        push("");
    }
    out.push_str(&lines[at..].concat());

    // The entry must have landed where it will be read, not in an unclosed block.
    let added = Page::new(&out);
    let landed = added.section(title).is_some_and(|s| {
        (s.body..s.end).any(|i| added.plain[i] && content(added.lines[i]) == entry[0])
    });
    let count = |p: &Page| p.headings.len() + usize::from(section.is_none());
    if !landed || added.headings.len() != count(&page) {
        return Err(
            "bart can't add that safely: is a code block or comment left open in the notes file?"
                .to_string(),
        );
    }
    Ok(out)
}

pub(super) fn add_note(source: &str, note: &str) -> Result<String, String> {
    let lines: Vec<&str> = note.trim().lines().map(str::trim_end).collect();
    // These would change what the rest of the file means.
    let reshapes = |line: &&str| {
        let line = line.trim_start();
        ["#", "```", "~~~", "<", "==", "--"]
            .iter()
            .any(|start| line.starts_with(start))
    };
    if lines.is_empty() || lines.iter().any(reshapes) {
        return Err("the text can't contain headings, code fences or HTML".to_string());
    }
    append_to_section(source, NOTES_HEADING, &lines)
}

pub(super) fn add_todo(source: &str, text: &str) -> Result<String, String> {
    append_to_section(source, TODOS_HEADING, &[&format!("- [ ] {text}")])
}

pub(super) fn add_next_note(source: &str, entry: &str) -> Result<String, String> {
    append_to_section(source, NEXT_HEADING, &[&format!("- {entry}")])
}

/// Checks the box of the item on `line` (from 1).
pub(super) fn complete_todo(source: &str, line: usize) -> String {
    source
        .split_inclusive('\n')
        .enumerate()
        .map(|(i, l)| {
            if i + 1 == line {
                l.replacen("[ ]", "[x]", 1)
            } else {
                l.to_string()
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const EMPTY: &str = "# Project notes\n\n## Notes\n\n## To-dos\n";

    #[test]
    fn adds_to_each_section() {
        let one = add_note(EMPTY, "An idea.").unwrap();
        assert_eq!(
            one,
            "# Project notes\n\n## Notes\n\nAn idea.\n\n## To-dos\n"
        );
        let todo = add_todo(&one, "first").unwrap();
        assert_eq!(todo, format!("{one}\n- [ ] first\n"));
        let todo = add_todo(&todo, "second").unwrap();
        assert!(todo.ends_with("- [ ] first\n- [ ] second\n"), "{todo}");
        let next = add_next_note(&todo, "a.md: the stairs").unwrap();
        assert_eq!(
            next,
            format!("{todo}\n## Next time\n\n- a.md: the stairs\n")
        );
        let read = read(&next);
        assert_eq!(read.notes, "An idea.");
        assert_eq!(read.todos.len(), 2);
        assert_eq!(read.next[0].text, "a.md: the stairs");
    }

    #[test]
    fn reads_checklists_only_in_their_section() {
        let src = "---\ntags: x\n---\n## Notes\n\n- [ ] not a to-do\n\n## To-dos ##\n\n- [ ] one\n  \
                   carried on\n* [x] two\n1. [X] three\n- plain\n\n```\n## Next time\n- [ ] code\n```\n\n\
                   <!--\n- [ ] hidden\n-->\n\n### Later\n\n  - [ ] four\n\nOther\n-----\n\n- [ ] elsewhere\n";
        let todos = read(src).todos;
        let seen: Vec<_> = todos.iter().map(|t| (t.done, t.text.as_str())).collect();
        assert_eq!(
            seen,
            [
                (false, "one carried on"),
                (true, "two"),
                (true, "three"),
                (false, "four")
            ]
        );
        assert!(read(src).next.is_empty());
        let done = complete_todo(src, todos[0].line);
        assert_eq!(done, src.replace("- [ ] one", "- [x] one"));
    }

    #[test]
    fn keeps_line_endings_and_refuses_what_would_reshape_the_file() {
        assert_eq!(
            add_todo("# N\r\n", "x").unwrap(),
            "# N\r\n\r\n## To-dos\r\n\r\n- [ ] x\r\n"
        );
        assert!(add_note(EMPTY, "## Other").is_err());
        assert!(add_note(EMPTY, "```").is_err());
        assert!(add_note("## Notes\n\n```\n", "x").is_err());
        assert!(add_todo("## Notes\n\n<!-- open\n", "x").is_err());
    }
}
