# Bartleby Prefers, or `bart`

A deeply idiosyncratic tool for people who want to manage their writing projects inside a terminal rather than with some heavyweight GUI app, a piece of paper vulnerable to fire, loss, water damage, etc. In particular, this is meant to facilitate easier project management for text- and git-based writing workflows.

The name (perhaps obviously) comes from a certain Bartleby, after whom a different writing app is named, which this project is in many ways a response to.

`bart` shows what a writing project contains and what state each piece is in, keeps them in
order, counts words, holds your notes and to-dos, and builds the project (novel, collection, whatever) into a document. If you want it to do more or different things, please [open an issue](https://github.com/delfanbaum/bartleby-prefers/issues/new).

The idea is that you already have an editor you like to write in, and so you keep writing in that editor. Right now we support AsciiDoc (via [`asciidocr`](https://github.com/delfanbaum/asciidocr)) and Markdown (via [`pulldown-cmark`](https://github.com/pulldown-cmark/pulldown-cmark)).
Everything lives in easily diff-able text files: a manifest per project, plus a
few metadata lines in each piece.

Since the project designer (one cannot say "author" anymore, as one no longer writes the code by hand, preferring instead to offload this work to an LLM such that the project designer can spend more time and mental energy on his (middling) prose) uses Neovim, a Neovim plugin is provided as well (see below). Since the project designer's friend uses Emacs, well, there may someday be a plugin (do they use plugins?) for that as well.

It's still early (0.2.x), and things will, undoubtedly, change. But it feels in a good-enough shape, it's been play-tested about enough, to share out, and so we shall share it out.

What docs follow have been written by the LLM.

- [Install](#install)
- [Quick start](#quick-start)
- [Writing a piece](#writing-a-piece)
- [Commands](#commands)
- [The TUI](#the-tui)
- [Projects](#projects)
- [Working with pieces](#working-with-pieces)
- [Writing sessions](#writing-sessions)
- [Notes and to-dos](#notes-and-to-dos)
- [Counting and progress](#counting-and-progress)
- [Checking and building](#checking-and-building)
- [Configuration](#configuration)
- [Neovim](#neovim)
- [Safe writes and open files](#safe-writes-and-open-files)
- [Smaller builds](#smaller-builds)

## Install

You need Rust, which [rustup](https://rustup.rs) installs. Then:

```
cargo install bartleby-prefers
```

That puts `bart` in `~/.cargo/bin`, which rustup adds to your `PATH`. To update, run it again. The
[changelog](CHANGELOG.md) says what's new.

To install the latest from this repository instead:

```
cargo install --git https://github.com/delfanbaum/bartleby-prefers
```

### Shell completions

Completions for bash, zsh and fish know your commands, pieces and statuses. They're an optional
feature, because the part of `clap_complete` they use isn't stable yet:

```
cargo install bartleby-prefers --features completions
```

Then add the line for your shell:

```
eval "$(BART_COMPLETE=bash bart)"              # in ~/.bashrc
source <(BART_COMPLETE=zsh bart)               # in ~/.zshrc, after `compinit`
BART_COMPLETE=fish bart | source               # in ~/.config/fish/completions/bart.fish
```

After updating `bart`, use the same install command and start a new shell.

## Quick start

A **project** is one book or collection: a folder of files, one per **piece** (a chapter, story,
essay or poem), and a `_book.toml` that keeps them in order.

To start a new one:

```
bart new my-book                     # asks for a title, author, type and target
cd my-book
bart add 01-arrival                  # creates 01-arrival.adoc
bart edit 01-arrival.adoc            # opens your editor, then asks how it went
```

For Markdown, use `bart new my-book --format markdown`, and the piece is `01-arrival.md`.

To adopt a folder you already have:

```
cd my-book
bart init                            # lists the .adoc or .md files it finds
bart check                           # anything that needs fixing?
```

`init` adds empty metadata entries to the top of each piece. It overwrites nothing, but try it
on a copy (or commit first) if you want to see what it does before trusting it.

Then:

```
bart                                 # the TUI: every piece, its status and count
bart status                          # the same summary, printed
bart build                           # one HTML document in build/
```

`bart edit` uses `$VISUAL` or `$EDITOR`, or the `editor` in your [config](#configuration).
Writing in your editor directly is fine too: `bart` reads the files each time.

## Writing a piece

A project is all AsciiDoc or all Markdown. A piece has a title, some optional metadata at the
top, and your text.

**AsciiDoc**: metadata goes in the document header as attribute entries.

```asciidoc
= The House
:status: revision
:description: Mara finds the letters.
:target: 4000

The body starts after the first blank line.

// TODO: what year is this?

'''

A new scene.
```

**Markdown**: metadata goes in front matter, YAML between `---` lines or TOML between `+++`.

```markdown
---
status: revision
description: Mara finds the letters.
target: 4000
---

# The House

The body.

<!-- TODO: what year is this? -->

---

A new scene.
```

- `status` is `drafting`, `revision` or `done`, unless the project has [its own](#statuses). A
  piece with no status counts as the first one.
- `target` is a word count.
- The title is the document title (in Markdown, a `title` in the front matter), then the first
  heading, then the filename.
- All entries are optional, and you can write them by hand. When `bart` sets a value, it changes
  only that one line, or adds it. Nothing else in the file changes, byte for byte.
- `TODO:` comments show up with your [to-dos](#notes-and-to-dos). No comment is ever built or
  previewed.

In Markdown, leave a blank line before a `---` scene break: directly under a line of text, it
makes that line a heading (`bart check` warns you). In a sentence, `--` prints as an en dash and
`---` as an em dash. In AsciiDoc, `--` is an em dash.

For a poem in Markdown, use a code block marked `verse`, with who it's by after it if you like:

````markdown
```verse A. Poet, Some Book
One line of verse,
    and another, *indented*
```
````

Line breaks and spaces are kept, and italics and the like work inside it. It builds and previews
as a `[verse]` block does in AsciiDoc. Footnotes and reference links don't work inside a poem.

## Commands

```
bart                 # open the TUI (workspace overview, or the project you're in)

bart new <folder>    # create a project in a new folder
bart init            # make the current folder a project
bart config          # show your settings; --init creates your global config

bart status          # workspace tree, or a summary of the current project (or `bart st`)
bart list            # the current project's pieces (--all for front and back matter)
bart check           # what is wrong with a project (or every project below)
bart progress        # words today and this week, and the pace for a deadline (or `bart p`)
bart diff            # how counts have changed since the last git commit

bart edit <piece>    # open it in your editor, then count and note (or `bart e`)
bart set <piece> --status revision --description "Mara finds the letters." --target 4000
bart note <piece> "the letters need a date"   # leave off where you can pick up again
bart note <piece>    # read its notes
bart set --project --status hold --description "Mara goes home."   # the project's own
bart note --project "with Sam for a read"     # a dated note about the whole project
bart notes           # project notes and to-dos; `bart notes "..."` adds a note
bart todo            # open to-dos
bart todo add "check the dates" --piece <piece>
bart todo done 1     # check off the first

bart add 05-the-flood                   # create a piece, or list an existing file
bart add 06-ebb 07-silt 08-salt         # or several at once
bart remove <piece>                     # take it out of the project; --sketch moves the file too
bart reorder <piece> --before <other>   # or --after <other>, or --to 3
bart rename <piece> <new-name>          # or into a folder: part-one/
bart exclude <piece>                    # leave it out of counts and builds
bart include <piece>                    # put it back

bart dead-letter                        # put the project out of sight (see Dead letters)
bart redeliver                          # bring it back

bart build           # build the project into build/ (html by default)
bart preview         # show a chapbook in the browser as you write (see Chapbooks)
bart outline         # a document listing each piece's title, description, status and count
```

`<piece>` is its file name, extension included, or a path to it. `bart help <command>` lists a
command's options. `-C <dir>` runs as if started in `<dir>`. The commands that report something
take `--json`, which gives the project's full path as `root`. Files are relative to it.

## The TUI

In the TUI, `j`/`k` move, `enter` opens a project and `esc` goes back.

The workspace view shows each project's [status, description and newest note](#what-a-projects-up-to),
with its counts, and the words you've written today and this week across all of them (not a lifetime
total: if you'd like one, [open an issue](https://github.com/delfanbaum/bartleby-prefers/issues/new)).
It comes as rows, as cards or on a [board](#the-board). `v` switches between them, and
`projects_view = "cards"` (or `"board"`) in your config starts there. For the selected project, `s` opens a list of statuses (number
keys set one directly), `d` edits the description and `o` adds a dated note. `x` makes it a
[dead letter](#dead-letters), and `D` shows or hides those. `?` lists the keys, and the
statuses by number.

The project view is a grid of cards with each piece's description and newest note, a
[board](#the-board) or a table. `v` switches between them, and `view = "board"` (or `"table"`) in
your config starts there. In cards,
`h j k l` move around the grid. `?` lists the keys:

- `e` opens the piece in your editor. When you quit it, a dialog shows the words you added and
  takes a new status (`tab` or a number) and a "next time" note. `enter` saves and `esc` skips
  both, as does quitting the editor with an error. `E` opens the notes file.
- `p` previews the piece, laid out to read, without comments. `ctrl-f`/`ctrl-b` move a page and
  `ctrl-d`/`ctrl-u` half a page, as in Vim (in the notes view too). `#` shows source line
  numbers, `←`/`→` move between pieces and `esc` goes back.
- `enter` opens the same preview with a panel of details on the left, and `i` shows or hides it.
  The panel has the description, the piece's sections, its newest "next time" note and its open
  to-dos. `enter` on the line below the note shows the older ones. A section starts at each
  heading or scene break, and is numbered, with its starting line and word count. Files the
  piece includes are split the same way and listed, so `enter` opens one in your editor. `tab`
  moves between the panel and the text. In the panel, `enter` jumps to a section or opens your
  editor at a to-do, and `space` ticks a to-do.
- `n` shows the notes and each piece's newest "next time" note beside the to-dos, including
  `TODO:` comments. `tab` switches sides, `space` ticks a to-do, `a` adds one, `o` adds a note,
  `enter` opens your editor at the item, `f` narrows to the selected piece and `d` shows done ones.
- `a` adds a piece after the selected one, and `x` excludes it or includes it again.
- `m` shows or hides the front and back matter.
- `J`/`K` reorder, `s` opens a list of statuses (number keys set one directly), `d` edits the description,
  `t` edits the target, `r` reloads and `q` quits.

### The board

Both views have a board: a column for each status, with a small card for each piece or project.
`h`/`l` move between columns and `j`/`k` within one. `H`/`L` move the selected card to the previous
or next status. Pieces stay in the book's order in each column, and `J`/`K` don't reorder them here.

As in the summary at the top, a project's column counts leave out excluded pieces and front and back
matter, even when their cards are showing. A column with more cards than fit says how many are out of
sight, and `‹` and `›` mean there are more columns that way.

### Typing

Anything you type goes in a dialog. The arrow keys, `home` and `end` move the cursor, `ctrl-w`
deletes a word and `ctrl-u` clears the text. `enter` saves, so the text is always one paragraph.

## Projects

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

# statuses = ["idea", "drafting", "revision", "submitted", "done"]   # see below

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

### Front and back matter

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

In a build, a piece without a title follows straight on from the one before it. In AsciiDoc, put
`<<<` (a page break) at the top of the piece to start it on a new page.

### Creating one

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

### Statuses

A project can replace the three default statuses with its own, in order:

```toml
statuses = ["idea", "drafting", "revision", "submitted", "done"]
```

The list replaces the defaults, so include any of them you want to keep. Put it above the first
`[table]` in the manifest. Names can contain spaces, and case doesn't matter when matching.

- The first status is what a piece with no status counts as.
- A status that isn't in the list is flagged (`check` reports it) and counts as the first.
- Breakdowns follow the list's order, and so does the list `s` opens in the TUI. Number keys set the
  first nine.

Removing or renaming a status doesn't change any piece: `bart check` shows which ones to update.

### Calling pieces something else

If "piece" isn't the word for what's in your project, choose another, above the first `[table]` in
the manifest:

```toml
piece_word = "file"     # or "chapter", "poem", "essay"...
```

`bart` then says "12 files", "add a file" and so on, in the TUI, in what it prints and in Neovim. Give
the word for one, and `bart` makes the plural, or give both: `["opus", "opera"]`. Set it in your
[config](#configuration) for every project that doesn't have its own.

It only changes what's shown. The manifest's `pieces` list, the commands, their help and `--json`
keep their names.

### What a project's up to

A project can have a status and a description of its own, in the manifest above the first
`[table]`:

```toml
status = "hold"         # active, hold, review or done
description = "Mara goes home to sell the house."
```

A project with no status counts as active. This is separate from `statuses`, the list for its
pieces. Notes about the project as a whole are dated, and go in the
[notes file](#next-time-notes). The workspace view shows all three, with the newest note, and so
does `bart status` in a project. Set them in the TUI's workspace view, or with
`bart set --project` (which takes `--target` too) and `bart note --project "..."`.

### Dead letters

Finished, abandoned, or best not thought about: a project you don't want to see any more can be a
dead letter. It leaves the workspace view, `bart status` and `bart check`, and its words leave the
workspace's totals. No file moves, its status stays as it was, and everything still works in it.
`bart` never makes one by itself.

Press `x` in the workspace view, or run `bart dead-letter` in the project. Either sets this in its
manifest:

```toml
dead_letter = true
```

`D` shows the dead letters, dimmed, among the rest, and hides them again.
`bart status --with-dead-letters` and `bart check --with-dead-letters` take them in too.
`bart status --json` always lists them, with `"dead_letter": true`.

To bring one back, press `x` again or run `bart redeliver`. After you edit a piece of one, `bart`
asks whether you'd like to redeliver it, or would prefer not to.

If you'd rather keep them in a folder, any project inside one called `dead-letters`, at any depth in
the workspace, is a dead letter too. Move it out to bring it back.

## Working with pieces

### Adding pieces

`bart add <file>` puts a piece in the manifest, last unless you say `--before`, `--after` or
`--to`. If there's no such file, it is created with a title and empty `status`, `description`
and `target` entries. The title is `--title`, or else comes from the file name (`05-the-flood`
becomes "The flood"). A file that's already there is only listed, never changed.

Name several files to scaffold a project in one go: `bart add 01-arrival 02-the-house 03-tide`.
They're listed together in the order given, and any options apply to all of them. If one can't be
added, none are.

### Removing pieces

`bart remove <piece>` takes a piece out of the manifest. It never deletes the file. In a
terminal it asks whether to move the file into `sketches/` as well; `--sketch` and `--keep`
answer in advance, and without a terminal the file stays put. Moving updates the `include::`
lines that point at it, as `rename` does, and never overwrites a sketch of the same name. A file
left at the top of the project is reported by `bart check` until you move it.

### Reordering and renaming

`bart reorder` changes only the order of `pieces` in the manifest; comments move with the entry
they're on or above. In the TUI, `J` and `K` move the selected piece.

`bart rename` renames or moves a piece within its project. It updates the manifest and the
piece's name in the notes file. It never overwrites a file. If anything it would change is open
in an editor, it changes nothing and says which file to close.

In AsciiDoc it also updates every `include::` that points at the piece, in any AsciiDoc file in
the project, and if the piece changes folder, the includes inside it. Includes whose path uses an
attribute, such as `include::{parts}/a.adoc[]`, are reported for you to check. Cross references
(`xref:`), links, image paths and includes from outside the project are not updated. Markdown has
no includes.

### Excluding pieces

`bart exclude <piece>` leaves a piece out of counts and builds (it stays listed), and
`bart include <piece>` puts it back. Both edit only the `exclude` list in the manifest,
keeping your comments and layout.

### Included files (AsciiDoc)

A file pulled in with `include::` belongs to the piece that includes it, unless it's listed as a
piece itself. Its words count toward that piece, and `bart list` shows it underneath.

### Setting metadata

`bart set <piece>` sets `--status`, `--description` or `--target`. `--scaffold` adds whichever of
the three entries the piece lacks, with no value, ready to fill in by hand.

`--stdin` is for editor plugins: it reads the piece's text from stdin and prints it with the change
made, writing no files. An editor can use it on a piece that's open, unsaved changes included.

## Writing sessions

`bart edit <piece>` opens the piece in `$VISUAL` or `$EDITOR`. When the editor exits, `bart`
shows how many words you added, records the counts in the progress log, and asks for a new
status and a "next time" note. Press Enter to skip either. `--no-prompt` skips both, and
nothing is asked without a terminal. Quitting with an error (`:cq` in vim) also skips them.

The editor has to stay open until you're done, so an editor that returns at once needs its wait
flag, as in `EDITOR="code --wait"`. Any file that isn't a piece just opens. `bart edit` doesn't
work under WASI, which can't start other programs.

For Emacs, set `EDITOR="emacs -nw"`, or `EDITOR="emacsclient -t"` with a server running. With
`emacsclient`, `C-x #` finishes and `M-x server-edit-abort` skips the questions, like `:cq`. An
aborted buffer stays unsaved in the server, so `bart` writes side files for that piece until you
save or kill it.

## Notes and to-dos

Each project has a notes file, `_notes.adoc` or `_notes.md`, with sections for notes, to-dos and
"next time" notes:

```asciidoc
= Project notes

== Notes

Anything, in any shape.

== To-dos

* [ ] 02-the-house.adoc: check the dates
* [x] decide on a title

== Next time

* 02-the-house.adoc: [2026-12-27] the letters need a date
```

```markdown
# Project notes

## Notes

Anything, in any shape.

## To-dos

- [ ] 02-the-house.md: check the dates
- [x] decide on a title

## Next time

- 02-the-house.md: [2026-12-27] the letters need a date
```

To-dos are checklist items. One that starts with a piece's file name and `: ` is about that
piece, and `bart rename` keeps the name current. `bart` also collects `TODO:` comments from the
pieces (`// TODO:` at the start of a line in AsciiDoc, including in included files;
`<!-- TODO: -->` anywhere in Markdown) and shows them with their file and line. The word `TODO:`
can be changed with `todo_marker`, and is matched in any case, so `todo:` counts too. A to-do
that wraps in AsciiDoc carries on through the `//` lines directly below it, so leave a blank line
before an unrelated comment:

```asciidoc
// TODO: check whether the tide tables
// would have been printed by then
```

`bart todo` lists open to-dos (`--all` for finished ones too, `--piece` for one piece's), and
`bart notes` shows them under your notes. Numbers follow the file's order, including finished
items, and are what `todo done` takes. Inline comments have no number: delete the comment when
you've dealt with it. `bart` only ever adds to the notes file or ticks a box there.

### "Next time" notes

`bart note <piece> "..."` adds a line to the Next time section of the notes file, naming the
piece and dated today. The last one for a piece is its current note: `bart list` shows it, as
does the TUI. `bart note <piece>` prints them all, oldest first. `bart` never removes a note, so
prune them by hand when you like, or write your own, with or without a date. The piece itself is
never changed. To mark an exact spot in a piece, write a `TODO:` comment there.

An entry that names no piece is about the project as a whole. `bart note --project "..."` adds one,
as does `o` in the TUI's workspace view, and `bart note --project` prints them:

```asciidoc
* [2026-12-28] Part two is drafted. Next is the flood.
```

(Older `bart-next:` comments at the end of a piece are still read, as older than any in the notes
file.)

## Counting and progress

Counts are made on the rendered text: titles and headings count, and comments, front matter and
markup are left out. AsciiDoc is counted by
[asciidocr](https://github.com/delfanbaum/asciidocr), with `include::` directives resolved. If an
included file is missing, the rest of the piece is still counted and the missing include is
reported. Markdown is counted by the same rules.

`bart diff` shows how counts have changed since the last git commit, whether or not the changes
are staged. It is a net figure: cutting 300 words and writing 300 new ones shows no change. Name
pieces to compare only those, or add `--json`. It works inside a project and needs `git`. Only
the pieces and the files they include are read from the commit, and those includes have to be in
the repository to be counted on the committed side.

### Progress

`bart` keeps a log of word counts in `.project.log`, a plain-text file in the project that is
safe to commit. A count is added when it has changed: at `bart init`, when a piece is added, before
and after `bart edit`, and each time you run `bart progress`.

`bart progress` shows the net words written today and this week (from Monday), and since
`--since YYYY-MM-DD`. It compares the counts now with the last ones recorded before the period,
so anything written since that record is included, even if some of it is older than the period.
If you write outside `bart edit`, run it at the end of a session to keep the days apart.
Renaming a piece keeps its history.

`bart status` also shows each project's words this week, and in a workspace the words today and this
week across all of them, without adding to the log.

Add a deadline to the manifest, beside `target`, to see the words a day it takes:

```toml
target = 90000
deadline = 2027-06-01
```

## Checking and building

### Check

`bart check` reports problems and exits 1 if there are any errors. In a workspace folder it
checks every project below. It looks for:

- manifest entries whose file is missing, listed twice, or unreadable;
- an unknown status, a target that isn't a whole number, or a broken `include::`;
- source files in the project folder that the manifest doesn't list (names starting with `_` or
  `.` are ignored, as is a Markdown project's `README`);
- a missing notes file, a project nested inside the project, and leftover `*.bart.swap.*` files.

It also notes, without failing, a Markdown `---` that turns text into a heading, a piece that
changes one of the manifest's document attributes, a `{name}` that a build would leave as written, a
key in `[front]` that isn't used, and a second manifest that's being ignored.

With `--json`, a finding about one place in a piece has its `file` and `line`. The file can be one
that the piece includes.

Excluded pieces are not checked, so bad metadata in them is fine. The one note about an excluded
piece is a missing file. In a terminal, `check` asks whether to remove that piece from the
manifest, which is the only change it ever makes (`--no-input` skips the question). Empty
`status` and `target` entries are fine.

### Build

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
| AsciiDoc | `html`, `htmlbook`, `docx`, and `pdf` or `print` (see [Chapbooks](#chapbooks)) |
| Markdown | `html`, `htmlbook`, `pdf` and `print`, with curly quotes and dashes filled in. For DOCX, convert it with `pandoc`. |

`htmlbook` is [HTMLBook](https://oreillymedia.github.io/HTMLBook/): HTML that marks the title page,
chapters, poems and footnotes for tools that lay out pages. It's written to
`build/<title>.htmlbook.html`, beside any plain HTML.

`bart outline` takes `--format` and `--output` as well, and writes `<title>-outline.<ext>` with
the included pieces in a table. `bart outline --json` prints the same facts instead of writing a
file.

Format, folder and the to-do reminder can be set once per project, or for all of them in your
[own config](#configuration), and the command line wins:

```toml
[build]
format = "docx"
output = "dist"
todos = true
```

With `todos = true` (or `--todos`), a build ends with how many [to-dos](#notes-and-to-dos) are still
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

### Chapbooks

`bart` can make a project into a small book to print at home, fold and staple, using
[volksbuch](https://github.com/delfanbaum/volksbuch), which you install separately:

```
bart build --format pdf       # build/<title>.pdf, to read
bart build --format print     # build/<title>-print.pdf, arranged to print two-sided
```

Any `type` of project can do this. How the book looks goes in its manifest, where everything is
optional:

```toml
[volksbuch]
css = ["style/book.css"]           # over volksbuch's own style; later files win
default_css = true                 # false: start from nothing
paper = "letter"                   # letter, legal or a4; a page is half a sheet
cover = "inline"                   # inline, separate (a PDF of its own, with print) or none
front_cover = "cover/front.html"   # and inside_front_cover, inside_back_cover, back_cover
make_cover = true                  # make a front cover from the title, if there isn't one
flip = "long"                      # long or short: the edge your printer flips on
```

- A cover file is HTML, and holds only what goes on the page: no `<html>` or `<body>`. Style it in
  your CSS as `.front-cover`, `.back-cover` and so on. A cover can also be a block in a piece, such
  as `[.back-cover]` in AsciiDoc, but not both.
- Images are looked for beside the piece (or cover) that names them, then from the project's folder.
  In AsciiDoc, one inside a paragraph (`image:x.png[]`) is only looked for from the project's folder.
  If one is missing, `bart` warns you and makes the PDF without it.
- In Markdown, an image that is a paragraph of its own is a figure, and its title is the caption:
  `![Alt](x.png "Caption")`. For a dedication on its own page, put the text between
  `<section data-type="dedication">` and `</section>`, with blank lines around it.
- Pieces built by name are for proofing, so they get the style but no covers. `--no-front` leaves
  out the front cover too, and `--no-back` the back one.
- `flip` can go under `[volksbuch]` in your own config too, since it's about your printer. The
  project's wins, and `bart build --flip` wins over both. If `volksbuch` isn't on your `PATH`, set
  `command` there as well. A project can't set that one.

`bart preview` shows the book in your browser as it will look on paper, and updates it when you save
a piece, a file it includes, a cover, a stylesheet or the manifest. If something can't be built, the
last good pages stay up and the terminal says what's wrong. Ctrl-C stops it.

- To pick up a change to an image, save the piece that uses it.
- After changing `css`, `paper` or the like in `[volksbuch]`, stop it and run it again. (Changes
  inside a stylesheet show at once.)
- `--port` picks the port, and `--no-open` leaves the browser alone.

CSS can load any file you can read, as `include::` can, so look over someone else's project before
you build it.

## Configuration

Your own settings go in `~/.config/bart/config.toml` (or under `$XDG_CONFIG_HOME`, or wherever
`$BART_CONFIG` points). Everything is optional. `bart config --init` creates this global file (not
a project's, which is `bart init`), commented, to
start from (the same as [config.example.toml](config.example.toml)), and `bart config` shows each
setting and where it comes from.

It sets your editor, the format new projects start in, the TUI's starting views (cards,
board or table for a project; rows, cards or board for a workspace),
the author for new projects, the statuses, what to call a piece, build defaults, the names a project file can have,
the notes file, the sketches and reference folders and the to-do marker. The command line wins
over a project's own file, which wins over this one. A project can't set the editor or the
`volksbuch` command, since that would let a downloaded project run any command.

Changing your statuses also changes existing projects that don't list their own. `bart init`
writes a list that isn't the default into the project, so it reads the same for everyone.

## Neovim

This repository is also a Neovim plugin, which needs Neovim 0.10 or later and `bart` on your
`PATH`. With [lazy.nvim](https://lazy.folke.io):

```lua
{ "delfanbaum/bartleby-prefers" }
```

- `:Bart pieces` picks a piece to open, and `:Bart todo` lists the open to-dos.
- `:Bart status <value>` sets the current piece's status, and `:Bart note <text>` adds a "next time"
  note about it.
- `:Bart project` shows the project's status, description and notes, and `:Bart project note`,
  `status` and `description` change them. `:Bart projects` picks from every project in a workspace.
- `:Bart diff` shows how a piece's word count has changed since the last commit (`:Bart! diff` for every
  piece), and `:Bart check` shows what's wrong as diagnostics.

`:help bart` has the rest, including a word count for your statusline. The plugin and `bart` are
released together, so update both at once.

## Safe writes and open files

- Every write is atomic: a temp file is written and then renamed into place.
- Before changing a piece, `bart` checks whether it is open in an editor. If it
  is, `bart` leaves the piece alone and writes its version next to it, as
  `name.bart.swap.adoc` (or `.md`). It tells you both paths so you can reconcile them by
  hand. From the CLI, this exits with code 3.
  A side file still waiting there is never overwritten: the next one is
  `name.bart.swap.2.adoc`, then `.3`, and so on. Each holds the piece as it was
  when written, plus that one change, so reconcile all of them.
- The notes file is the exception, so you can keep it open beside your work. If Vim or Neovim
  has it open with **no unsaved changes**, `bart` writes it directly. Your editor picks up the
  change when it next checks (`:checktime`, or returning to the pane if focus events reach it:
  tmux needs `set -g focus-events on`), and warns you if you save before it has. Classic Vim asks
  before reloading unless you `set autoread`; Neovim has it on already.
- A hidden `.bart.lock` in the project root keeps two `bart` processes from
  writing at once. You can safely ignore it in git.

Editors detected so far:

| Editor | Detected by | Needs |
| --- | --- | --- |
| Vim | `.name.swp` (`.swo`, …) beside the file | `swapfile` on, `directory` including `.` (the default) |
| Neovim | its swap folder, `$XDG_STATE_HOME/nvim/swap/` (default `~/.local/state/nvim/swap/`), or a `.name.swp` beside the file | `swapfile` on (the default) |
| Emacs | the `.#name` lock beside the file, which is only there while there are unsaved changes | `create-lockfiles` on and lock files left beside the file (the defaults) |
| nano | the `.name.swp` lock beside the file | `set locking` in `.nanorc` (or `-G`), which is off by default |

Emacs gives no sign of a file that's open with no changes, so `bart` writes it. Turn on
`global-auto-revert-mode` to have Emacs pick those writes up. A lock left behind by a crash
counts until you delete it.

Helix has no swap or lock files that `bart` knows of
([helix#4257](https://github.com/helix-editor/helix/issues/4257) asks for them), so it can't tell
that a file is open there. Save before letting `bart` change a piece, and reload after. The same
goes for any editor not listed.

More editors are planned. Pull requests that add one are welcome.

## Smaller builds

The TUI is the `tui` feature, on by default. Leave it out for a smaller, command-line only
`bart`, where running it with no command shows the status:

```
cargo build --release --no-default-features
```

That is also how to build for [a-Shell](https://holzschu.github.io/a-Shell_iOS/) on iOS:

```
rustup target add wasm32-wasip1
cargo build --release --no-default-features --target wasm32-wasip1
```

Under WASI, AsciiDoc builds, `bart diff` and `bart edit` don't work, `include::` directives
aren't resolved (so included text isn't counted), and writes are made without the project lock.
