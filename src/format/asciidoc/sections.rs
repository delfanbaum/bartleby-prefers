//! A piece split at its headings and scene breaks. Each stretch is counted on its own, so that
//! the counts follow the same rules as the piece's.

use std::path::{Path, PathBuf};

use super::{AsciiDoc, content, is_blank, plain_lines, split_lines};
use crate::format::{Format, Section, is_source};

/// Includes nested deeper than this are counted where they are and not split.
const DEPTH: usize = 5;

pub(super) fn split(path: &Path, source: &str) -> Vec<Section> {
    let mut sections = Vec::new();
    walk(path, source, None, "", 0, &mut sections);
    sections
}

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

/// Adds the sections of `source`, which is `name`d if it was included, after `before`.
fn walk(
    path: &Path,
    source: &str,
    name: Option<&str>,
    before: &str,
    depth: usize,
    sections: &mut Vec<Section>,
) {
    let lines = split_lines(source);
    let (plain, _) = plain_lines(&lines);
    // An included file's own title is a heading where it lands.
    let body = if name.is_some() {
        0
    } else {
        after_header(&lines)
    };
    let heading = |i: usize| {
        let line = content(lines[i]);
        let level = line.bytes().take_while(|&b| b == b'=').count();
        (level > 0 && line[level..].starts_with(' ')).then(|| line[level..].trim().to_string())
    };
    // Where each stretch starts, the heading it has, and where its text starts. An include is a
    // stretch of its own with no text here.
    let mut starts = vec![(body, None, body, None)];
    for &i in plain.iter().filter(|&&i| i >= body) {
        if matches!(content(lines[i]).trim_end(), "'''" | "---" | "***") {
            starts.push((i, None, i + 1, None));
        } else if let Some(title) = heading(i) {
            starts.push((i, Some(title), i + 1, None));
        } else if depth < DEPTH
            && let Some(file) = included(path, lines[i])
        {
            starts.push((i, None, i + 1, Some(file)));
        }
    }
    for (n, (start, title, from, include)) in starts.iter().enumerate() {
        if let Some((target, file, text)) = include {
            let before = format!("{before}{}", lines[..*start].concat());
            walk(file, text, Some(target), &before, depth + 1, sections);
        }
        let end = starts.get(n + 1).map_or(lines.len(), |next| next.0);
        let text = lines[*from..end.max(*from)].concat();
        let own = AsciiDoc.analyze(path, &text).map_or(0, |a| a.words);
        let words = own + title.as_deref().map_or(0, |t| t.split_whitespace().count());
        if words == 0 {
            continue;
        }
        let first = plain
            .iter()
            .copied()
            .filter(|&i| i >= *from && i < end)
            .find(|&i| is_prose(content(lines[i])));
        let line = match title {
            Some(_) => *start,
            None => first.unwrap_or(*from),
        };
        let opening = first.map(|i| content(lines[i]).replace(['*', '_', '`', '#'], ""));
        sections.push(Section {
            file: name.map(str::to_string),
            before: format!("{before}{}", lines[..line].concat()),
            line: line + 1,
            title: title.clone(),
            opening: opening.unwrap_or_default().trim().to_string(),
            words,
        });
    }
}

/// The first line after the document's header.
fn after_header(lines: &[&str]) -> usize {
    let preamble = |line: &str| {
        is_blank(line) || line.starts_with("//") || line.starts_with(':') || line.starts_with('[')
    };
    let first = lines.iter().position(|l| !preamble(content(l)));
    match first {
        Some(at) if content(lines[at]).starts_with("= ") => {
            let blank = lines[at..].iter().position(|l| is_blank(l));
            blank.map_or(lines.len(), |b| at + b)
        }
        _ => 0,
    }
}

/// Whether a line outside verbatim blocks holds text rather than markup about it.
fn is_prose(line: &str) -> bool {
    let line = line.trim();
    let markup = line.starts_with("//")
        || line.starts_with(':')
        || (line.starts_with('[') && line.ends_with(']'))
        || line.starts_with("include::")
        || line.chars().all(|c| "=_*-+.|'".contains(c));
    !line.is_empty() && !markup
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_start_at_breaks_and_headings() {
        let source = "= The House\n:status: done\n\n// note\nOne *two* three.\n\n'''\n\nFour five.\n\n\
                      ----\n'''\n----\n\n== Upstairs\n\nSix.\n\n'''\n";
        let found: Vec<_> = split(Path::new("p.adoc"), source)
            .into_iter()
            .map(|s| (s.line, s.title, s.opening, s.words))
            .collect();
        assert_eq!(found[0], (5, None, "One two three.".to_string(), 3));
        assert_eq!((found[1].0, found[1].2.as_str()), (9, "Four five."));
        assert_eq!(found[2], (15, Some("Upstairs".into()), "Six.".into(), 2));
        assert_eq!(found.len(), 3, "{found:?}");
    }

    #[test]
    fn included_files_are_split_too() {
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("part.adoc");
        std::fs::write(
            &part,
            "== Part\n:status: done\n\nTwo words.\n\n'''\n\nMore.\n",
        )
        .unwrap();
        let source = "= Book\n\nBefore.\n\ninclude::part.adoc[leveloffset=+1]\n\nAfter it.\n";
        let found: Vec<_> = split(&dir.path().join("book.adoc"), source)
            .into_iter()
            .map(|s| (s.file, s.line, s.title, s.words))
            .collect();
        let part = Some("part.adoc".to_string());
        assert_eq!(found[0], (None, 3, None, 1));
        assert_eq!(found[1], (part.clone(), 1, Some("Part".into()), 3));
        assert_eq!(found[2], (part, 8, None, 1));
        assert_eq!(found[3], (None, 7, None, 2));
        assert_eq!(found.len(), 4);
    }
}
