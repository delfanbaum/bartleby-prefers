//! `{name}` references to document attributes that a build would leave as written.
//!
//! Whether a name is filled in is asked of `asciidocr`, so the answer follows its rules.

use std::collections::HashSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use asciidocr::graph::blocks::Block;
use asciidocr::parser::Parser;
use asciidocr::scanner::Scanner;

use super::{
    INCLUDE_DEPTH, assemble, attribute_line, included, is_line_comment, plain_lines, plain_text,
    read_entry, split_lines,
};
use crate::format::{BuildFront, Issue};

/// Why a name isn't filled in.
const UNSET: &str = "no such attribute is set by then";

/// What's wrong, with the index of the piece it's in (`None` for the manifest), in order. Each
/// name is reported once in a piece.
pub(super) fn unresolved(
    front: &BuildFront,
    pieces: &[(&Path, &str)],
) -> Vec<(Option<usize>, Issue)> {
    let mut found = Vec::new();
    let in_manifest = |message| {
        let issue = Issue {
            message,
            ..Issue::default()
        };
        (None, issue)
    };
    // An attribute can use the ones above it, and the title and author can use them all.
    let mut header = String::new();
    let mut check = |place: String, text: &str, header: &str| {
        for name in names(text).into_iter().filter(|n| !resolves(header, n)) {
            let message = format!("`{{{name}}}` in {place} stays as written: {UNSET}");
            found.push(in_manifest(message));
        }
    };
    for (key, value) in &front.attributes {
        check(format!("the attribute `{key}`"), value, &header);
        header.push_str(&attribute_line(key, value));
    }
    let title = front.title.as_deref().unwrap_or_default();
    check("the [front] title".to_string(), title, &header);
    let author = front.author.as_deref().unwrap_or_default();
    check("the [front] author".to_string(), author, &header);

    let mut walk = Walk {
        header: assemble(front, &[]),
        resolved: HashSet::new(),
        reported: HashSet::new(),
        issues: Vec::new(),
    };
    for (index, (path, source)) in pieces.iter().enumerate() {
        walk.reported.clear();
        walk.read(path, source, None, 0);
        found.extend(walk.issues.drain(..).map(|i| (Some(index), i)));
    }
    found
}

/// The state of a build as it goes through the pieces.
struct Walk {
    /// The build's header, and every attribute entry since.
    header: String,
    /// Names known to be filled in, until the next entry.
    resolved: HashSet<String>,
    /// Names already reported in this piece.
    reported: HashSet<String>,
    issues: Vec<Issue>,
}

impl Walk {
    /// `file` is what an included file is called where it's included.
    fn read(&mut self, path: &Path, source: &str, file: Option<&str>, depth: usize) {
        let lines = split_lines(source);
        // The end of the last entry, which may take several lines.
        let mut entry_end = 0;
        for i in plain_lines(&lines).0 {
            if i < entry_end || is_line_comment(lines[i]) {
                continue;
            }
            if let Some(entry) = read_entry(&lines, i) {
                entry_end = entry.end;
                self.header.push_str(&lines[i..entry.end].concat());
                self.resolved.clear();
                continue;
            }
            if depth < INCLUDE_DEPTH
                && let Some((target, inner, text)) = included(path, lines[i])
            {
                self.read(&inner, &text, Some(&target), depth + 1);
                continue;
            }
            for name in names(lines[i]) {
                self.check(name, i + 1, file.map(|name| (name, path)));
            }
        }
    }

    fn check(&mut self, name: &str, line: usize, file: Option<(&str, &Path)>) {
        if self.resolved.contains(name) || self.reported.contains(name) {
            return;
        }
        if resolves(&self.header, name) {
            self.resolved.insert(name.to_string());
            return;
        }
        self.reported.insert(name.to_string());
        let place = match file {
            Some((file, _)) => format!("line {line} of {file}"),
            None => format!("line {line}"),
        };
        self.issues.push(Issue {
            message: format!("`{{{name}}}` stays as written in a build: {UNSET} ({place})"),
            file: file.map(|(_, path)| path.to_path_buf()),
            line: Some(line),
        });
    }
}

/// Whether `{name}` is filled in below `header`. If the parser fails, it gets the benefit of the
/// doubt: that's reported on its own.
fn resolves(header: &str, name: &str) -> bool {
    match below(header, name) {
        Some(text) => !text.contains(&format!("{{{name}}}")),
        None => true,
    }
}

/// What `{name}` comes out as below `header`, as plain text.
fn below(header: &str, name: &str) -> Option<String> {
    // The `x`s make it a heading even if there's nothing to fill in, and keep spaces at its ends.
    let text = format!("{}\n\n== x{{{name}}}x\n", header.trim_end());
    let title = catch_unwind(AssertUnwindSafe(move || {
        let graph = Parser::new(PathBuf::new())
            .parse(Scanner::new(&text))
            .ok()?;
        graph.blocks.iter().find_map(|block| match block {
            Block::Section(section) => plain_text(&section.title()),
            _ => None,
        })
    }));
    let title = title.ok()??;
    Some(title.strip_prefix('x')?.strip_suffix('x')?.to_string())
}

/// Returns `text` with the references that `header` has something for filled in.
pub(super) fn fill_in(text: &str, header: &str) -> String {
    let mut out = String::new();
    let mut done = 0;
    for name in names(text) {
        // `name` is a part of `text`, so this is where it is, and its braces are around it.
        let at = name.as_ptr() as usize - text.as_ptr() as usize;
        if let Some(value) = below(header, name) {
            out.push_str(&text[done..at - 1]);
            out.push_str(&value);
            done = at + name.len() + 1;
        }
    }
    out + &text[done..]
}

/// The attribute entries in `source`, as written.
#[cfg(feature = "tui")]
pub(super) fn entries(source: &str) -> String {
    let lines = split_lines(source);
    let mut out = String::new();
    let mut end = 0;
    for i in plain_lines(&lines).0 {
        if i >= end
            && let Some(entry) = read_entry(&lines, i)
        {
            end = entry.end;
            out.push_str(&lines[i..end].concat());
        }
    }
    out
}

/// The names in the `{name}` references of a line, leaving out escaped ones (`\{name}`) and ones
/// in a `pass:[]`.
fn names(line: &str) -> Vec<&str> {
    let mut found = Vec::new();
    for (at, _) in line.match_indices('{') {
        let before = &line[..at];
        let passed = before
            .rfind("pass:")
            .is_some_and(|p| before[p..].contains('[') && !before[p..].contains(']'));
        if before.ends_with('\\') || passed {
            continue;
        }
        let Some((name, _)) = line[at + 1..].split_once('}') else {
            break;
        };
        let word = |c: char| c.is_alphanumeric() || c == '_';
        if name.starts_with(word) && name.chars().all(|c| word(c) || c == '-') {
            found.push(name);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn front(attributes: &[(&str, &str)]) -> BuildFront {
        BuildFront {
            title: Some("T".into()),
            author: Some("A. Writer".into()),
            attributes: attributes
                .iter()
                .map(|(n, v)| (n.to_string(), v.to_string()))
                .collect(),
            ..BuildFront::default()
        }
    }

    /// The index and reference of each message.
    fn found(front: &BuildFront, sources: &[&str]) -> Vec<(Option<usize>, String)> {
        let pieces: Vec<_> = sources.iter().map(|s| (Path::new("p.adoc"), *s)).collect();
        unresolved(front, &pieces)
            .into_iter()
            .map(|(i, m)| (i, m.message.split('`').nth(1).unwrap().to_string()))
            .collect()
    }

    #[test]
    fn what_a_build_fills_in_is_fine() {
        let front = front(&[("the-foo", "bar")]);
        let first = "= One {the-foo}\n:own: x\n\n{the-foo}, {own} and *{the-foo}* by {author}.\n";
        assert_eq!(found(&front, &[first, "Still {own}.\n"]), []);
    }

    #[test]
    fn what_is_not_text_is_left_alone() {
        let source =
            "// {a}\n\n----\n{b}\n----\n\n\\{c} pass:[{d}] {} {e f} {set:g:h}\n\n:i: {j}\n";
        assert_eq!(found(&front(&[]), &[source]), []);
    }

    #[test]
    fn unset_names_are_found_once_a_piece() {
        let sources = [
            "{nope} and {nope}\n\n{late}\n\n:late: x\n\n{late}\n",
            "{nope}\n",
        ];
        let expected = [(0, "{nope}"), (0, "{late}"), (1, "{nope}")];
        assert_eq!(
            found(&front(&[]), &sources),
            expected.map(|(i, name)| (Some(i), name.to_string()))
        );
    }

    #[test]
    fn case_and_underscores_do_not_matter() {
        let front = front(&[("Town", "Rome"), ("my_place", "Rome")]);
        assert_eq!(found(&front, &["{Town} {town}\n\n{my_place}\n"]), []);
    }

    #[test]
    fn a_name_is_unset_from_where_a_piece_unsets_it() {
        let front = front(&[("place", "Rome")]);
        let source = "In {place}.\n\n:place!:\n\nIn {place}.\n";
        let messages = unresolved(&front, &[(Path::new("p.adoc"), source)]);
        assert_eq!(messages.len(), 1, "{messages:?}");
        assert!(messages[0].1.message.contains("(line 5)"), "{messages:?}");
    }

    #[test]
    fn the_manifest_can_use_the_attributes_above() {
        let mut front = front(&[
            ("early", "{place}"),
            ("place", "Rome"),
            ("nested", "in {place}"),
        ]);
        front.title = Some("To {place}, {nope}".into());
        front.author = Some("{place} {gone}".into());
        let messages: Vec<_> = unresolved(&front, &[])
            .into_iter()
            .map(|(_, m)| m.message)
            .collect();
        assert_eq!(messages.len(), 3, "{messages:?}");
        for (message, start) in messages.iter().zip([
            "`{place}` in the attribute `early`",
            "`{nope}` in the [front] title",
            "`{gone}` in the [front] author",
        ]) {
            assert!(message.starts_with(start), "{messages:?}");
        }
    }

    #[test]
    fn fills_in_what_is_set() {
        let header = ":place: Rome\n:trip: to {place}\n:empty:\n:who: O'Brien\n:what: R&D -- (C)\n";
        for (text, filled) in [
            ("In {place}, {place}", "In Rome, Rome"),
            ("Going {trip}", "Going to Rome"),
            ("a{empty}b", "ab"),
            ("{nope} \\{place} {place}", "{nope} \\{place} Rome"),
            ("é {place} é", "é Rome é"),
            ("plain", "plain"),
            ("to{sp}{place}", "to Rome"),
            ("{who}'s {what}", "O'Brien's R&D — ©"),
        ] {
            assert_eq!(fill_in(text, header), filled);
        }
    }

    #[test]
    fn included_files_are_read_where_they_are() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("in.adoc"), ":inner: x\n\n{gone}\n").unwrap();
        let path = dir.path().join("p.adoc");
        let messages = unresolved(&front(&[]), &[(&path, "include::in.adoc[]\n\n{inner}\n")]);
        assert_eq!(messages.len(), 1, "{messages:?}");
        assert!(
            messages[0].1.message.contains("(line 3 of in.adoc)"),
            "{messages:?}"
        );
        assert_eq!(messages[0].1.file, Some(dir.path().join("in.adoc")));
        assert_eq!(messages[0].1.line, Some(3));
    }
}
