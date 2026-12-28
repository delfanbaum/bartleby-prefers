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
    INCLUDE_DEPTH, assemble, included, is_line_comment, parse_entry, plain_lines, plain_text,
    read_entry, split_lines,
};
use crate::format::BuildFront;

/// What's wrong, with the index of the piece it's in (`None` for the manifest), in order. Each
/// name is reported once in a piece.
pub(super) fn unresolved(
    front: &BuildFront,
    pieces: &[(&Path, &str)],
) -> Vec<(Option<usize>, String)> {
    let mut found = Vec::new();
    // The title and author come before the attributes, and values are taken as they are.
    let named = [("title", &front.title), ("author", &front.author)];
    for (key, text) in named {
        for name in names(text.as_deref().unwrap_or_default()) {
            let message = format!(
                "`{{{name}}}` in the [front] {key} stays as written; attributes don't work there"
            );
            found.push((None, message));
        }
    }
    for (key, value) in &front.attributes {
        for name in names(value) {
            let message = format!(
                "`{{{name}}}` in the attribute `{key}` stays as written; one attribute can't use \
                 another"
            );
            found.push((None, message));
        }
    }

    let set = front.attributes.iter().map(|(name, _)| name);
    let mut walk = Walk {
        header: assemble(front, &[]),
        set: set.filter(|n| !n.contains('!')).cloned().collect(),
        resolved: HashSet::new(),
        reported: HashSet::new(),
        messages: Vec::new(),
    };
    for (index, (path, source)) in pieces.iter().enumerate() {
        walk.reported.clear();
        walk.read(path, source, None, 0);
        found.extend(walk.messages.drain(..).map(|m| (Some(index), m)));
    }
    found
}

/// The state of a build as it goes through the pieces.
struct Walk {
    /// The build's header, and every attribute entry since.
    header: String,
    /// The names set so far, as written.
    set: Vec<String>,
    /// Names known to be filled in, until the next entry.
    resolved: HashSet<String>,
    /// Names already reported in this piece.
    reported: HashSet<String>,
    messages: Vec<String>,
}

impl Walk {
    fn read(&mut self, path: &Path, source: &str, file: Option<&str>, depth: usize) {
        let lines = split_lines(source);
        // The end of the last entry, which may take several lines.
        let mut entry_end = 0;
        for i in plain_lines(&lines).0 {
            if i < entry_end || is_line_comment(lines[i]) {
                continue;
            }
            if let (Some(entry), Some((name, _))) = (read_entry(&lines, i), parse_entry(lines[i])) {
                entry_end = entry.end;
                self.header.push_str(&lines[i..entry.end].concat());
                if !name.contains('!') {
                    self.set.push(name.to_string());
                }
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
                self.check(name, i + 1, file);
            }
        }
    }

    fn check(&mut self, name: &str, line: usize, file: Option<&str>) {
        if self.resolved.contains(name) || self.reported.contains(name) {
            return;
        }
        if resolves(&self.header, name) {
            self.resolved.insert(name.to_string());
            return;
        }
        self.reported.insert(name.to_string());
        let place = match file {
            Some(file) => format!("line {line} of {file}"),
            None => format!("line {line}"),
        };
        let why = match self.set.iter().find(|s| s.eq_ignore_ascii_case(name)) {
            Some(set) if set != name => format!("the attribute is spelled `{set}`"),
            Some(_) if name.contains('_') => {
                "names with `_` don't work yet, but ones with `-` do".to_string()
            }
            Some(_) => "it can't be filled in".to_string(),
            None => "no such attribute is set by then".to_string(),
        };
        self.messages.push(format!(
            "`{{{name}}}` stays as written in a build: {why} ({place})"
        ));
    }
}

/// Whether `{name}` is filled in below `header`. If the parser fails, it gets the benefit of the
/// doubt: that's reported on its own.
fn resolves(header: &str, name: &str) -> bool {
    let reference = format!("{{{name}}}");
    let text = format!("{}\n\n== x{reference}\n", header.trim_end());
    let title = catch_unwind(AssertUnwindSafe(move || {
        let graph = Parser::new(PathBuf::new())
            .parse(Scanner::new(&text))
            .ok()?;
        graph.blocks.iter().find_map(|block| match block {
            Block::Section(section) => plain_text(&section.title()),
            _ => None,
        })
    }));
    !matches!(title, Ok(Some(title)) if title.contains(&reference))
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
            .map(|(i, m)| (i, m.split('`').nth(1).unwrap().to_string()))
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
    fn a_near_miss_says_why() {
        let front = front(&[("Town", "Rome"), ("my_place", "Rome")]);
        let source = "{Town} {town}\n\n{my_place}\n";
        let messages = unresolved(&front, &[(Path::new("p.adoc"), source)]);
        assert_eq!(messages.len(), 2, "{messages:?}");
        assert!(
            messages[0].1.contains("spelled `Town` (line 1)"),
            "{messages:?}"
        );
        assert!(messages[1].1.contains("names with `_`"), "{messages:?}");
    }

    #[test]
    fn the_manifest_cannot_use_its_own_attributes() {
        let mut front = front(&[("place", "Rome"), ("nested", "in {place}")]);
        front.title = Some("To {place}".into());
        let place = (None, "{place}".to_string());
        assert_eq!(found(&front, &[]), [place.clone(), place]);
    }

    #[test]
    fn included_files_are_read_where_they_are() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("in.adoc"), ":inner: x\n\n{gone}\n").unwrap();
        let path = dir.path().join("p.adoc");
        let messages = unresolved(&front(&[]), &[(&path, "include::in.adoc[]\n\n{inner}\n")]);
        assert_eq!(messages.len(), 1, "{messages:?}");
        assert!(
            messages[0].1.contains("(line 3 of in.adoc)"),
            "{messages:?}"
        );
    }
}
