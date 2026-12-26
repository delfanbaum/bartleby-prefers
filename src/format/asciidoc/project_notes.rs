//! The project notes file (`== Notes`, `== To-dos` and `== Next time` sections) and inline `// TODO:` markers.
//!
//! Like the rest of the AsciiDoc editing, this works line by line, so that a change touches
//! only the lines it has to.

use super::{content, is_blank, is_line_comment, plain_lines, split_lines, terminator};
use crate::format::{NextNote, ProjectNotes, Todo, TodoMarker, after_marker};

const NOTES_HEADING: &str = "Notes";
const TODOS_HEADING: &str = "To-dos";
const NEXT_HEADING: &str = "Next time";

/// The lines of a section: its heading, and one past its last line.
struct Section {
    heading: usize,
    end: usize,
}

fn heading_level(line: &str) -> Option<usize> {
    let level = line.bytes().take_while(|&b| b == b'=').count();
    (level > 0 && line[level..].starts_with(' ')).then_some(level)
}

fn find_section(lines: &[&str], title: &str) -> Option<Section> {
    let (plain, _) = plain_lines(lines);
    let heading = plain.iter().copied().find(|&i| {
        let line = content(lines[i]);
        heading_level(line) == Some(2) && line[2..].trim().eq_ignore_ascii_case(title)
    })?;
    let end = plain
        .into_iter()
        .find(|&i| i > heading && heading_level(content(lines[i])).is_some_and(|l| l <= 2))
        .unwrap_or(lines.len());
    Some(Section { heading, end })
}

/// Splits `* [ ] text` into its box (checked or not) and what follows.
fn checklist_item(line: &str) -> Option<(bool, &str)> {
    let line = content(line).trim_start();
    let marker = line.bytes().take_while(|&b| b == b'*').count();
    let rest = if marker > 0 {
        &line[marker..]
    } else {
        line.strip_prefix('-')?
    };
    let rest = rest.strip_prefix(' ')?.trim_start();
    [("[ ]", false), ("[x]", true), ("[*]", true)]
        .into_iter()
        .find_map(|(mark, done)| Some((done, rest.strip_prefix(mark)?.strip_prefix(' ')?.trim())))
}

fn is_list_item(line: &str) -> bool {
    let line = content(line).trim_start();
    let stars = line.trim_start_matches('*');
    (stars.len() < line.len() && stars.starts_with(' '))
        || line.starts_with("- ")
        || line.starts_with(". ")
}

/// The text of a `* text` or `- text` item.
fn bullet_item(line: &str) -> Option<&str> {
    let line = content(line).trim_start();
    let stars = line.trim_start_matches('*');
    let rest = if stars.len() < line.len() {
        stars
    } else {
        line.strip_prefix('-')?
    };
    Some(rest.strip_prefix(' ')?.trim())
}

/// The items of the section `title` that `item` accepts: what it makes of the first line, the
/// whole text, and the line number.
fn items<'a, T>(
    lines: &[&'a str],
    title: &str,
    item: impl Fn(&'a str) -> Option<(T, &'a str)>,
) -> Vec<(T, String, usize)> {
    let Some(section) = find_section(lines, title) else {
        return Vec::new();
    };
    plain_lines(lines)
        .0
        .into_iter()
        .filter(|&i| i > section.heading && i < section.end)
        .filter_map(|i| {
            let (kind, first) = item(lines[i])?;
            let mut text = first.to_string();
            for more in lines[i + 1..section.end]
                .iter()
                .take_while(|l| continues_item(l))
            {
                text.push(' ');
                text.push_str(content(more).trim());
            }
            Some((kind, text, i + 1))
        })
        .collect()
}

/// Whether `line` carries on the text of the list item above it.
fn continues_item(line: &str) -> bool {
    let text = content(line).trim();
    !is_blank(line)
        && !is_list_item(line)
        && !is_line_comment(line)
        && heading_level(text).is_none()
        && text != "+"
        && !text.starts_with('[')
}

pub(super) fn read(source: &str) -> ProjectNotes {
    let lines = split_lines(source);
    let notes = find_section(&lines, NOTES_HEADING)
        .map(|s| lines[s.heading + 1..s.end].concat().trim().to_string())
        .unwrap_or_default();
    let todos = items(&lines, TODOS_HEADING, checklist_item)
        .into_iter()
        .map(|(done, text, line)| Todo { done, text, line })
        .collect();
    let next = items(&lines, NEXT_HEADING, |l| Some(((), bullet_item(l)?)))
        .into_iter()
        .map(|((), text, line)| NextNote { text, line })
        .collect();
    ProjectNotes { notes, todos, next }
}

pub(super) fn todo_markers(source: &str, marker: &str) -> Vec<TodoMarker> {
    let lines = split_lines(source);
    let marked = |line: &str| {
        let comment = content(line).strip_prefix("// ")?;
        after_marker(comment, marker).map(str::to_string)
    };
    let mut found: Vec<TodoMarker> = Vec::new();
    // The line that would carry on the last to-do, if it's a comment.
    let mut next = None;
    for i in plain_lines(&lines).0 {
        if let Some(text) = marked(lines[i]) {
            found.push(TodoMarker { text, line: i + 1 });
            next = Some(i + 1);
            continue;
        }
        // A comment that wraps carries on through the comment lines directly below it.
        let more = content(lines[i])
            .strip_prefix("//")
            .filter(|rest| !rest.starts_with("//"))
            .map(str::trim)
            .filter(|text| !text.is_empty() && !text.starts_with("bart-next:"));
        match (more, found.last_mut()) {
            (Some(more), Some(todo)) if next == Some(i) => {
                if !todo.text.is_empty() {
                    todo.text.push(' ');
                }
                todo.text.push_str(more);
                next = Some(i + 1);
            }
            _ => next = None,
        }
    }
    found
}

fn check_closed(lines: &[&str]) -> Result<(), String> {
    match plain_lines(lines).1 {
        Some(line) => Err(format!(
            "the block opened on line {line} is never closed, so an addition could end up \
             inside it"
        )),
        None => Ok(()),
    }
}

/// Adds `entry` (whole lines, without terminators) at the end of the section `title`, creating
/// the section at the end of the file if there is none. A list item joins a list already there.
fn append_to_section(source: &str, title: &str, entry: &[&str]) -> Result<String, String> {
    let lines = split_lines(source);
    check_closed(&lines)?;
    // Headings and block delimiters would change what the rest of the file means.
    if entry.iter().any(|l| heading_level(l).is_some()) || plain_lines(entry).0.len() != entry.len()
    {
        return Err("the text can't contain headings or block delimiters".to_string());
    }
    let newline = match lines.first().map(|l| terminator(l)) {
        Some("\r\n") => "\r\n",
        _ => "\n",
    };
    let section = find_section(&lines, title);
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
        push(&format!("== {title}"));
        push("");
    } else {
        let joins_list = entry.first().is_some_and(|l| is_list_item(l))
            && lines[..at]
                .iter()
                .rev()
                .take_while(|l| !is_blank(l))
                .any(|l| is_list_item(l));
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
    Ok(out)
}

pub(super) fn add_note(source: &str, note: &str) -> Result<String, String> {
    let lines: Vec<&str> = note.trim().lines().map(str::trim_end).collect();
    append_to_section(source, NOTES_HEADING, &lines)
}

pub(super) fn add_todo(source: &str, text: &str) -> Result<String, String> {
    append_to_section(source, TODOS_HEADING, &[&format!("* [ ] {text}")])
}

pub(super) fn add_next_note(source: &str, entry: &str) -> Result<String, String> {
    append_to_section(source, NEXT_HEADING, &[&format!("* {entry}")])
}

/// Checks the box of the item on `line` (from 1).
pub(super) fn complete_todo(source: &str, line: usize) -> String {
    split_lines(source)
        .into_iter()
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

    const EMPTY: &str = "= Project notes\n\n== Notes\n\n== To-dos\n";

    #[test]
    fn adds_to_each_section() {
        let one = add_note(EMPTY, "An idea.").unwrap();
        assert_eq!(
            one,
            "= Project notes\n\n== Notes\n\nAn idea.\n\n== To-dos\n"
        );
        let two = add_note(&one, "Another.").unwrap();
        assert_eq!(
            two,
            "= Project notes\n\n== Notes\n\nAn idea.\n\nAnother.\n\n== To-dos\n"
        );
        let todo = add_todo(&two, "first").unwrap();
        assert_eq!(todo, format!("{two}\n* [ ] first\n"));
        assert_eq!(
            add_todo(&todo, "second").unwrap(),
            format!("{todo}* [ ] second\n")
        );
        assert_eq!(read(&todo).notes, "An idea.\n\nAnother.");
    }

    #[test]
    fn creates_a_missing_section_and_keeps_line_endings() {
        assert_eq!(add_todo("", "x").unwrap(), "== To-dos\n\n* [ ] x\n");
        assert_eq!(
            add_todo("= N\r\n", "x").unwrap(),
            "= N\r\n\r\n== To-dos\r\n\r\n* [ ] x\r\n"
        );
    }

    #[test]
    fn refuses_text_that_would_reshape_the_file() {
        assert!(add_note(EMPTY, "== Other").is_err());
        assert!(add_note(EMPTY, "----").is_err());
        assert!(add_note("== Notes\n\n----\n", "x").is_err());
    }

    #[test]
    fn reads_checklists_only_in_their_section() {
        let src = "== Notes\n\n* [ ] not a to-do\n\n== To-dos\n\n* [ ] one\n  carried on\n\
                   * [x] two\n- [*] three\n* plain\n\n----\n* [ ] code\n----\n\n=== Later\n\n\
                   ** [ ] four\n\n== Other\n\n* [ ] elsewhere\n";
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
        let done = complete_todo(src, todos[0].line);
        assert_eq!(done, src.replace("* [ ] one", "* [x] one"));
    }

    #[test]
    fn next_time_entries_get_their_own_section() {
        let one = add_next_note(EMPTY, "a.adoc: first").unwrap();
        assert_eq!(one, format!("{EMPTY}\n== Next time\n\n* a.adoc: first\n"));
        let two = add_next_note(&one, "a.adoc: second").unwrap();
        assert_eq!(two, format!("{one}* a.adoc: second\n"));
        let read = read(&two);
        let texts: Vec<_> = read.next.iter().map(|n| n.text.as_str()).collect();
        assert_eq!(texts, ["a.adoc: first", "a.adoc: second"]);
        assert!(read.todos.is_empty());
    }

    #[test]
    fn finds_inline_markers_outside_blocks() {
        let src = "// TODO: fix\n////\n// TODO: hidden\n////\n  // TODO: indented\n// TODO:\n";
        let found: Vec<_> = todo_markers(src, "TODO:")
            .into_iter()
            .map(|m| (m.line, m.text))
            .collect();
        assert_eq!(found, [(1, "fix".to_string()), (6, String::new())]);
    }

    #[test]
    fn a_wrapped_todo_carries_on_to_the_next_comment_lines() {
        let source = "// todo: check whether the tide tables\r\n// would have been printed\r\n\
                      //by then\r\n// Todo:\r\n// second\r\n\r\n// unrelated\r\n\
                      // TODO: third\r\n// bart-next: no\r\n// TODO: fourth\r\nProse.\r\n// no\r\n";
        let found: Vec<_> = todo_markers(source, "TODO:")
            .into_iter()
            .map(|t| (t.line, t.text))
            .collect();
        let expected = [
            (
                1,
                "check whether the tide tables would have been printed by then",
            ),
            (4, "second"),
            (8, "third"),
            (10, "fourth"),
        ];
        assert_eq!(found, expected.map(|(line, text)| (line, text.to_string())));
    }
}
