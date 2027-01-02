# Using Markdown

A Markdown project works like an AsciiDoc one: the same commands, TUI, notes, statuses, counts and
Neovim plugin. This page has what's particular to Markdown.

## Starting

```
bart new my-book --format markdown      # a new project
bart init                               # or adopt a folder of .md files
```

To make Markdown the default for new projects and ideas, put `format = "markdown"` in your
[config](configuration.md). A project is all one format. Pieces end in `.md` or `.markdown`, and the
notes file is `_notes.md`. `.mdx` files aren't read.

`init` lists the files at the top of the folder, skipping `README` and names that start with `_` or
`.`. Add files in folders yourself, with `bart add posts/tides/index.md`.

## Front matter

YAML between `---` lines, or TOML between `+++`:

```markdown
---
title: The House
status: revision
description: Mara finds the letters.
target: 4000
tags: [home, letters]
---
```

`bart` reads `title`, `status`, `description` and `target`, all optional. Other keys are left alone,
and none of the front matter is counted or built. When `bart` sets a value, only that line changes.
It won't change a value written over several lines, so edit that one by hand.

`bart init` adds any of `status`, `description` and `target` that a file lacks, with no value.

## What's supported

[CommonMark](https://commonmark.org), plus:

- tables
- footnotes (`[^1]`)
- `~~strikethrough~~`
- task lists (`- [ ]`)
- [poems](writing.md), in a code block marked `verse`
- curly quotes, dashes and ellipses in builds
- raw HTML, which goes into builds as written, except DOCX, which leaves out all
  but `<br>`

Comments (`<!-- -->`) are never built or counted, and those starting `TODO:` show up with your
[to-dos](notes.md).

These are **not** supported, and come out more or less as you typed them:

- definition lists
- heading IDs, such as `## Title {#id}`
- superscript, subscript, highlighting and math
- `> [!NOTE]` callouts
- `[[wiki links]]`
- a bare web address as a link (write `<https://example.com>`)

There are also no includes or document attributes in the text. In the manifest's
`[front.attributes]`, only `lang`, `toc`, `toc-title` and `doctype` do anything in HTML and PDF
builds; DOCX takes the others that `asciidocr` knows.

## DOCX

`bart build --format docx` makes the same manuscript from Markdown as from AsciiDoc, with these
differences:

- raw HTML is left out, with a warning, so the page breaks below don't work; `<br>` is kept, as a
  line break
- a missing image, or one on the web, is left as its alt text, with a warning
- a footnote mark in a poem stays as you typed it
- a poem's attribution is plain text, and what follows its first comma is the work it's from

Markdown inside a raw HTML block is only applied if you leave a blank line after the opening tag and
before the closing one.

## Page breaks and covers

Markdown has no syntax for these, so use HTML. A page break, for PDF builds:

```html
<div style="break-before: page"></div>
```

A back cover for a [chapbook](chapbooks.md) (also `front-cover`, `inside-front-cover` and
`inside-back-cover`):

```markdown
<section class="back-cover">

Words for the back.

</section>
```

volksbuch's `::: back-cover` blocks don't work in `bart`.

## Files from a static site

You can use `bart` on files written for Hugo, Jekyll and the like, but it doesn't know about the
site:

- Template tags and shortcodes (`{{< figure >}}`, `{% include %}`) are printed and counted as text.
- An image path from the site's root, such as `/images/a.png`, isn't found in PDF builds. Use a path
  relative to the piece.
- `draft`, `date` and `weight` do nothing. The manifest sets the order, and `exclude` leaves a piece
  out.
- `description` is shared: what your site shows is what `bart` lists. `status` is `bart`'s, so a
  value it doesn't know is [flagged](statuses.md#statuses).
- `_index.md` files aren't listed as pieces.

`bart` builds documents. It doesn't publish posts or write files for a site.
