# Projects

A **project** is a folder with a `_book.toml` or `_project.toml` manifest (the names are
configurable). A **workspace** is any folder above projects, with no file of its own. Grouping
folders such as `prose/` and `poetry/` are fine at any depth. `bart` skips hidden folders and
`build/` folders, and never looks for projects inside a project. Running `bart` anywhere inside
a project (for example in `sketches/`) acts on that project.

```toml
# _book.toml
# format = "markdown"   # left out for AsciiDoc
type = "novel"          # novel, story collection, essay collection, chapbook, generic
target = 90000          # project word target

pieces = [              # order matters; paths are relative to this file
  "01-arrival.adoc",
  "02-the-house.adoc",
  "03-cut-dream.adoc",
]

exclude = ["03-cut-dream.adoc"]   # listed and shown, but not counted or built

# front_matter = ["dedication.adoc"]        # see "Front and back matter"
# back_matter = ["acknowledgements.adoc"]

# statuses = ["idea", "drafting", "revision", "submitted", "done"]   # see "Statuses and dead letters"

[front]
title = "The Salt Year"
author = "A. Writer"
toc = true              # a table of contents, when the whole project is built
```

Excluded pieces are never counted in project or workspace totals.

A manifest can't reach outside its project: `pieces`, `exclude` and `[build] output` are paths
inside it. (`bart build --output` and your own config can send output anywhere.) `bart` also won't
change a piece that's a symbolic link, or one in a linked folder that leads outside.

An AsciiDoc `include::` can pull in any file you can read, and it will be in what you build. Look
over a project someone else wrote before building it and sending the result on.

`[front]` gives a built document its title and author, and `toc = true` a table of contents: the
pieces' titles, and the headings one level below them. A piece built by itself doesn't get one, and
neither does a build with `--no-front`. In AsciiDoc, `toc` can also say where it goes, as `:toc:` does
(`toc = "left"`).

In an AsciiDoc project,
`[front.attributes]` sets document attributes for the whole build, as `:name: value` lines at the
top of the document would:

```toml
[front.attributes]
doctype = "book"
place = "Rome"        # {place} in any piece becomes Rome
year = 1999
experimental = true   # :experimental:
sectids = false       # :sectids!:
```

A novel, story collection or essay collection (its `type`) gets `doctype = "book"` without asking,
which starts each titled piece on a new page in DOCX. Set `doctype` yourself to change that.

Attributes apply to builds, the preview in the TUI, word counts and the pieces' titles in lists. An
attribute can use the ones above it, and the `[front]` title and author can use any of them. A piece that sets one of them itself changes it for the pieces after it too, so
`bart check` points that out. (A Markdown project only uses `lang`, the document's language, `toc`
and `toc-title`, and `doctype`, which matters to `htmlbook` and PDF builds.)

## Front and back matter

A dedication, an epigraph or acknowledgements can go in lists of their own, above the first
`[table]` in the manifest:

```toml
front_matter = ["dedication.adoc", "epigraph.adoc"]
back_matter = ["acknowledgements.adoc"]
```

They're built before and after the `pieces`, and `check`, `edit`, `rename` and the rest treat them
like any other piece. But they don't count toward the project's words, target or statuses, and
they stay out of the way: `m` shows them in the TUI, and `--all` in `bart list` and
`bart outline`. They're numbered `f1`, `b1` and so on. To have something counted, such as a long
afterword, keep it in `pieces`.

`bart add <files> --front` or `--back` adds to them. To move a piece from one list to another,
edit the manifest.

In a build, a piece without a title follows straight on from the one before it. To start it on a
new page, put a page break at the top of the piece: `<<<` in AsciiDoc, or
[a line of HTML](markdown.md#page-breaks-and-covers) in Markdown.

## Creating one

`bart new <folder>` creates the folder (or uses an empty one) with a `_book.toml`, a notes file
and `sketches/` and `reference/`.

`bart init` writes a `_book.toml` listing the source files already in the folder, in filename
order, skipping names that start with `_` or `.` (and, in Markdown, `README`). It adds empty
`status`, `description` and `target` entries to every piece, and creates the notes file if there
isn't one. Nothing is overwritten: pieces only gain those lines.

In a terminal, both ask for a title and author, a project type (from a list) and a word target.
Enter skips a question. `--title`, `--author`, `--type` and `--target` answer them ahead of time,
and `-y` asks nothing. For `init`, `--exclude <files>` lists pieces under `exclude`.

The format is `--format asciidoc` or `--format markdown`. Without it, `init` goes by the files it
finds, and otherwise the `format` in your config decides, then AsciiDoc.

## Calling pieces something else

If "piece" isn't the word for what's in your project, choose another, above the first `[table]` in
the manifest:

```toml
piece_word = "file"     # or "chapter", "poem", "essay"...
```

`bart` then says "12 files", "add a file" and so on, in the TUI, in what it prints and in Neovim. Give
the word for one, and `bart` makes the plural, or give both: `["opus", "opera"]`. Set it in your
[config](configuration.md) for every project that doesn't have its own.

It only changes what's shown. The manifest's `pieces` list, the commands, their help and `--json`
keep their names.
