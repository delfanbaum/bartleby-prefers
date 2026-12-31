# Build

`bart build` combines the pieces, in manifest order and without the excluded ones, into one
document under `build/`, named after the project title. The header comes from the manifest's
`[front]` table, and each piece's title becomes a chapter heading. Metadata and comments never
reach the output, and nothing is written among your pieces.

```
bart build                                  # the whole project
bart build 01-arrival.adoc                  # one piece, as an article
bart build 01-arrival.adoc 04-tide.adoc     # chosen pieces (output keeps manifest order)
bart build --format docx --output dist      # another format and folder
bart build --no-front                       # leave out the title, author and front_matter (attributes still apply)
bart build --no-back                        # leave out back_matter
bart build --include-excluded               # build excluded pieces too
bart build --todos                          # then list the to-dos still open in it
```

One piece named on its own is built as an article, in `build/01-arrival.html` (or, for
`scenes/letters.adoc`, `build/scenes-letters.html`). There's no title
page, and nothing of the project's but its author and document attributes (other than
`doctype`). The piece's own title is the document's, with the author under it. A piece without a
title gets neither. Several named pieces are built like the whole project, in
`build/<title>-partial.html`, so neither replaces the full build.

Front or back matter that you name is built whatever `--no-front` and `--no-back` say.

Naming an excluded piece is an error unless `--include-excluded` is given. The HTML has no
styling of its own.

| Source | Builds to |
| --- | --- |
| AsciiDoc | `html`, `htmlbook`, `docx`, and `pdf` or `print` (see [Chapbooks](chapbooks.md)) |
| Markdown | `html`, `htmlbook`, `pdf` and `print`, with curly quotes and dashes filled in. For DOCX, convert it with `pandoc`. |

`htmlbook` is [HTMLBook](https://oreillymedia.github.io/HTMLBook/): HTML that marks the title page,
chapters, poems and footnotes for tools that lay out pages. It's written to
`build/<title>.htmlbook.html`, beside any plain HTML.

`bart outline` takes `--format` and `--output` as well, and writes `<title>-outline.<ext>` with
the included pieces in a table. `bart outline --json` prints the same facts instead of writing a
file.

Format, folder and the to-do reminder can be set once per project, or for all of them in your
[own config](configuration.md), and the command line wins:

```toml
[build]
format = "docx"
output = "dist"
todos = true
```

With `todos = true` (or `--todos`), a build ends with how many [to-dos](notes.md) are still
open and what they are, as `bart todo` lists them, so you don't send out something with gaps you
knew about:

```
Wrote build/the-salt-year.html (4 pieces).

2 open to-dos:

  1. [ ] 02-the-house.adoc: check the dates
  -  [ ] 01-arrival.adoc:6: who is on the dock?
```

It leaves out to-dos about pieces that aren't in the build. When you build chosen pieces, it also
leaves out the ones about the project as a whole. `--no-todos` skips the list once.
