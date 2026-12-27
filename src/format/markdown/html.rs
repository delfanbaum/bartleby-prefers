//! Markdown built as HTML.
//!
//! Each piece is parsed on its own, so that reference links and footnote labels never reach from
//! one piece into another, and the results are put one after another in one page.

use std::path::Path;

use pulldown_cmark::{CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd, html};

use super::{options, split, verse};
use crate::format::{BuildFront, OutlineRow, Rendered};

/// The page holding the pieces, in order.
pub(super) fn book(front: Option<&BuildFront>, pieces: &[&Path]) -> Result<Rendered, String> {
    let title = front
        .and_then(|f| f.title.as_deref())
        .filter(|t| !t.is_empty());
    let mut body = String::new();
    if let Some(title) = title {
        body.push_str(&format!("<header>\n<h1>{}</h1>\n", escape(title)));
        let author = front.and_then(|f| f.author.as_deref());
        if let Some(author) = author.filter(|a| !a.is_empty()) {
            body.push_str(&format!("<p class=\"author\">{}</p>\n", escape(author)));
        }
        body.push_str("</header>\n");
    }
    let mut warnings = Vec::new();
    for (n, path) in pieces.iter().enumerate() {
        let name = path.file_name().unwrap_or(path.as_os_str());
        let name = name.to_string_lossy();
        let source =
            std::fs::read_to_string(path).map_err(|e| format!("cannot read {name}: {e}"))?;
        let (section, problems) = section(&source, n + 1);
        body.push_str(&format!("<section>\n{section}</section>\n"));
        warnings.extend(problems.into_iter().map(|p| format!("{name}: {p}")));
    }
    let language = front.and_then(|f| {
        let lang = f.attributes.iter().find(|(name, _)| name == "lang");
        lang.map(|(_, value)| value.as_str())
    });
    Ok(Rendered {
        bytes: page(title.unwrap_or_default(), language, &body).into_bytes(),
        warnings,
    })
}

/// A table of the pieces.
pub(super) fn outline(title: &str, rows: &[OutlineRow]) -> Rendered {
    let title = format!("{title}: outline");
    let mut body = format!("<h1>{}</h1>\n<table>\n<thead>\n<tr>", escape(&title));
    for head in ["#", "Title", "Description", "Status", "Words"] {
        body.push_str(&format!("<th>{head}</th>"));
    }
    body.push_str("</tr>\n</thead>\n<tbody>\n");
    for row in rows {
        body.push_str("<tr>");
        for cell in row {
            body.push_str(&format!("<td>{}</td>", escape(cell)));
        }
        body.push_str("</tr>\n");
    }
    body.push_str("</tbody>\n</table>\n");
    Rendered {
        bytes: page(&title, None, &body).into_bytes(),
        warnings: Vec::new(),
    }
}

fn page(title: &str, language: Option<&str>, body: &str) -> String {
    format!(
        "<!DOCTYPE html>\n<html lang=\"{}\">\n<head>\n<meta charset=\"UTF-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\">\n\
         <title>{}</title>\n</head>\n<body>\n{body}</body>\n</html>\n",
        escape(language.unwrap_or("en")),
        escape(title),
    )
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// One piece as HTML, and what went wrong with it. `number` keeps its footnotes apart from those
/// of the other pieces.
fn section(source: &str, number: usize) -> (String, Vec<String>) {
    let (front, start) = split(source);
    let body = &source[start..];
    // Curly quotes, dashes and ellipses, as a printed page has them.
    let parse = options() | Options::ENABLE_SMART_PUNCTUATION;
    let mut events = Vec::new();
    let mut block = None;
    let mut unclosed = false;
    let label = |name: CowStr| CowStr::from(format!("p{number}-{name}"));
    let mut top_heading = false;
    let mut poem: Option<(String, String)> = None;
    for event in Parser::new_ext(body, parse) {
        let event = match event {
            Event::Start(Tag::CodeBlock(ref kind)) if verse::attribution(kind).is_some() => {
                let by = verse::attribution(kind).unwrap_or_default().to_string();
                poem = Some((String::new(), by));
                continue;
            }
            Event::Text(text) if poem.is_some() => {
                poem.iter_mut().for_each(|(p, _)| p.push_str(&text));
                continue;
            }
            Event::End(TagEnd::CodeBlock) if poem.is_some() => {
                let (text, by) = poem.take().unwrap_or_default();
                Event::Html(verse_block(&text, &by, parse).into())
            }
            // A block of HTML comes a line at a time, and a comment may run over several.
            Event::Start(Tag::HtmlBlock) => {
                block = Some(String::new());
                continue;
            }
            Event::End(TagEnd::HtmlBlock) => {
                let (kept, open) = strip_comments(&block.take().unwrap_or_default());
                unclosed |= open;
                if kept.trim().is_empty() {
                    continue;
                }
                Event::Html(kept.into())
            }
            Event::Html(text) if block.is_some() => {
                block.iter_mut().for_each(|b| b.push_str(&text));
                continue;
            }
            Event::InlineHtml(text) => {
                let (kept, open) = strip_comments(&text);
                unclosed |= open;
                Event::InlineHtml(kept.into())
            }
            // The book's title is the only first-level heading.
            Event::Start(Tag::Heading {
                level,
                id,
                classes,
                attrs,
            }) => {
                top_heading |= level == HeadingLevel::H1;
                Event::Start(Tag::Heading {
                    level: lower(level),
                    id,
                    classes,
                    attrs,
                })
            }
            Event::End(TagEnd::Heading(level)) => Event::End(TagEnd::Heading(lower(level))),
            Event::FootnoteReference(name) => Event::FootnoteReference(label(name)),
            Event::Start(Tag::FootnoteDefinition(name)) => {
                Event::Start(Tag::FootnoteDefinition(label(name)))
            }
            other => other,
        };
        events.push(event);
    }
    let mut out = String::new();
    // A piece titled only in its front matter still starts with a heading.
    let titled = front.and_then(|f| f.get("title")).filter(|t| !t.is_empty());
    if let Some(title) = titled.filter(|_| !top_heading) {
        out.push_str(&format!("<h2>{}</h2>\n", escape(&title)));
    }
    html::push_html(&mut out, events.into_iter());
    let problems = if unclosed {
        vec!["a comment is never closed, so what follows it is left out".to_string()]
    } else {
        Vec::new()
    };
    (out, problems)
}

/// A poem, marked up as `asciidocr` marks up `[verse]`, so that the two look alike.
fn verse_block(text: &str, by: &str, parse: Options) -> String {
    let inline = |text: &str| {
        let mut out = String::new();
        html::push_html(&mut out, verse::events(text, parse).into_iter());
        out
    };
    let mut out = format!(
        "<div class=\"verseblock\">\n<pre class=\"content\">{}</pre>\n",
        inline(text)
    );
    if !by.is_empty() {
        let by = inline(by);
        out.push_str(&format!(
            "<div class=\"attribution\">\n&#8212; {by}\n</div>\n"
        ));
    }
    out + "</div>\n"
}

fn lower(level: HeadingLevel) -> HeadingLevel {
    HeadingLevel::try_from(level as usize + 1).unwrap_or(HeadingLevel::H6)
}

/// `html` without its comments, and whether one was left open.
fn strip_comments(html: &str) -> (String, bool) {
    let mut kept = String::new();
    let mut rest = html;
    while let Some(open) = rest.find("<!--") {
        kept.push_str(&rest[..open]);
        match rest[open + 4..].find("-->") {
            Some(length) => rest = &rest[open + 4 + length + 3..],
            None => return (kept, true),
        }
    }
    kept.push_str(rest);
    (kept, false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comments_and_front_matter_stay_out() {
        let source = "---\nstatus: drafting\n---\n\n# Rain\n\nOne <!-- TODO: a --> two.\n\n\
                      <!--\nbart-next: b\n-->\n\n<!-- c --> tail\n\n`<!-- code -->`\n";
        let (out, problems) = section(source, 1);
        assert!(problems.is_empty());
        for gone in ["drafting", "TODO", "bart-next", "<!-- c"] {
            assert!(!out.contains(gone), "{out}");
        }
        assert!(out.contains("<h2>Rain</h2>"), "{out}");
        assert!(out.contains("tail"), "{out}");
        assert!(out.contains("&lt;!-- code --&gt;"), "{out}");
    }

    #[test]
    fn an_unclosed_comment_is_reported() {
        let (out, problems) = section("Kept.\n\n<!-- oops\n\nLost.\n", 1);
        assert_eq!(problems.len(), 1);
        assert!(out.contains("Kept.") && !out.contains("Lost."), "{out}");
    }

    #[test]
    fn footnotes_keep_to_their_piece() {
        let (out, _) = section("A[^1].\n\n---\n\n[^1]: note\n", 3);
        assert!(
            out.contains("href=\"#p3-1\"") && out.contains("id=\"p3-1\""),
            "{out}"
        );
        assert!(out.contains("<hr />"), "{out}");
    }

    #[test]
    fn a_front_matter_title_heads_a_piece_without_one() {
        let (out, _) = section("---\ntitle: Ebb & Flow\n---\n\nText.\n", 1);
        assert!(out.starts_with("<h2>Ebb &amp; Flow</h2>"), "{out}");
        let (out, _) = section("---\ntitle: Ebb\n---\n\n# Ebb\n", 1);
        assert_eq!(out.matches("<h2>").count(), 1, "{out}");
    }

    #[test]
    fn a_verse_block_is_a_poem() {
        let source = "```verse A. *Poet*\nOne < two\n    *three*\n```\n\n```sh\n*ls*\n```\n";
        let (out, _) = section(source, 1);
        assert!(
            out.contains("<pre class=\"content\">One &lt; two\n    <em>three</em></pre>"),
            "{out}"
        );
        assert!(out.contains("&#8212; A. <em>Poet</em>"), "{out}");
        assert!(out.contains("*ls*\n</code>"), "{out}");
    }
}
