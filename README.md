# Bart

A tool for terminal people who want to manage their writing projects. The name
comes from a certain Bartleby, after whom a different writing app is named.

`bart` shows what a writing project contains and what state each piece is in.
You keep writing in your own editor. Everything lives in plain files: a
manifest per project, plus a few metadata lines in each piece.

Still early: this is Milestone 1 (overview, status, counts), released as the 0.1.x versions.

## Building without the TUI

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

Under WASI, AsciiDoc builds, `bart diff` and `bart edit` don't work, `include::` directives aren't resolved (so
included text isn't counted), and writes are made without the project lock.

## Usage

```
bart new <folder>    # create a project in a new folder
bart init            # make the current folder a project
bart                 # open the TUI (workspace overview, or the project you're in)
bart check           # what is wrong with a project (or every project below)
bart status          # workspace tree, or a summary of the current project (or `bart st`)
bart edit <piece>    # open it in your editor, then count and note (or `bart e`)
bart progress        # words today and this week, and the pace for a deadline (or `bart p`)
bart list            # the current project's pieces
bart build           # build the project into build/ (html by default)
bart outline         # a document listing each piece's title, description, status and count
bart set <piece> --status revision --description "Mara finds the letters." --target 4000
bart note <piece> "the letters need a date"   # leave off where you can pick up again
bart note <piece>    # read its notes
bart notes           # project notes and to-dos; `bart notes "..."` adds a note
bart todo add "check the dates" --piece <piece>
bart todo done 1     # check off the first
bart add 05-the-flood                   # create a piece, or list an existing file
bart remove <piece>                     # take it out of the project; --sketch moves the file too
bart reorder <piece> --before <other>   # or --after <other>, or --to 3
bart rename <piece> <new-name>          # or into a folder: part-one/
```

Projects are AsciiDoc or Markdown. `init` goes by the files it finds; `--format` or `format` in
your config settles it otherwise. A Markdown project's notes file is `_notes.md`, with `## Notes`,
`## To-dos` and `## Next time` sections. Its pieces have YAML (or TOML) front matter, and `---` with
a blank line before it is a scene break. Previews aren't there yet.

`new` creates the folder (or uses an empty one) with a `_book.toml`, a notes file and
`sketches/` and `reference/`, and asks the same questions as `init`.

`init` writes a `_book.toml` listing the `.adoc` and `.asciidoc` files in the
folder, in filename order, skipping names that start with `_` or `.`. It adds empty
`:status:`, `:description:` and `:target:` entries to every piece, as
`bart set --scaffold` does, and creates `_notes.adoc` for project notes and to-dos if there
isn't one. Nothing is overwritten: pieces only gain those header lines.

When run in a terminal, `init` asks for a title and author (for the `[front]` table), a
project type (from a list) and a word target. Enter skips a question. `--title`, `--author`,
`--type` and `--target` answer them ahead of time, and `-y` asks nothing.
`--exclude <files>` lists pieces under `exclude`.

`bart exclude <piece>` leaves a piece out of counts and builds (it stays listed), and
`bart include <piece>` puts it back. Both edit only the `exclude` list in the manifest,
keeping your comments and layout.

`bart set <piece> --scaffold` adds whichever of `:status:`, `:description:` and
`:target:` the piece lacks, with no value, ready to fill in by hand. Entries the
piece already has are left alone, and you can combine it with the other flags.

`bart check` reports problems and exits 1 if there are any errors. In a workspace folder it
checks every project below. It looks for:

- manifest entries whose file is missing, listed twice, or unreadable;
- an unknown status, a target that isn't a whole number, or a broken `include::`;
- `.adoc` files in the project folder that the manifest doesn't list (names starting with
  `_` or `.` are ignored);
- a missing `_notes.adoc`, a project nested inside the project, and leftover
  `*.bart.swap.*` files.

Excluded pieces are not checked, so bad metadata in them is fine. The one note about an
excluded piece is a missing file. A note doesn't fail the check. In a terminal, `check` asks
whether to remove that piece from the manifest, which is the only change it ever makes
(`--no-input` skips the question). Empty `:status:` and `:target:` entries are fine. `check`
takes `--json`.

`bart build` combines the pieces, in manifest order and without the excluded ones, into one
document under `build/`, named after the project title. The header comes from the manifest's
`[front]` table, and each piece's title becomes a chapter heading. Pieces' `:status:`,
`:description:` and `:target:` lines never reach the output. The combined document is made in a
temp folder, so nothing is written among your pieces.

```
bart build                                  # the whole project
bart build 01-arrival.adoc 04-tide.adoc     # chosen pieces (output keeps manifest order)
bart build --format docx --output dist      # another format and folder
bart build --no-front                       # leave out the title and author header
bart build --include-excluded               # build excluded pieces too
```

Naming an excluded piece is an error unless `--include-excluded` is given. Formats are `html`
and `docx`. Markdown projects build to HTML only, with curly quotes and dashes filled in and HTML
comments left out; for DOCX, convert the HTML with `pandoc`. `bart outline` takes `--format` and `--output` as well, and writes
`<title>-outline.<ext>` with the included pieces in a table.

Format and folder can be set once per project, and the command line wins:

```toml
[build]
format = "docx"
output = "dist"
```

`status` and `list` take `--json`. `-C <dir>` runs as if started in `<dir>`.

In the TUI, `j`/`k` move, `enter` opens a project and `esc` goes back.
The project view is a table, or a grid of cards with each piece's description and newest note;
`v` switches between them. In cards, `h j k l` move around the grid. `?` lists the keys:

- `e` opens the piece in your editor. When you quit it, a dialog shows the words you added and
  takes a new status (`tab` or a number) and a "next time" note. `enter` saves and `esc` skips
  both, as does quitting the editor with an error. `E` opens the notes file.
- `p` previews the piece, laid out to read, without comments. `#` shows source line numbers,
  `←`/`→` move between pieces and `esc` goes back.
- `n` shows the notes and each piece's newest "next time" note beside the to-dos, including
  `// TODO:` comments. `tab` switches sides, `space` ticks a to-do, `a` adds one, `o` adds a note,
  `enter` opens your editor at the item, `f` narrows to the selected piece and `d` shows done ones.
- `a` adds a piece after the selected one, and `x` excludes it or includes it again.
- `J`/`K` reorder, `s` cycles status (number keys set it directly), `d` edits the description,
  `t` edits the target, `r` reloads and `q` quits.

## Configuration

Your own settings go in `~/.config/bart/config.toml` (or under `$XDG_CONFIG_HOME`, or wherever
`$BART_CONFIG` points). Everything is optional. `bart config --init` creates this global file (not
a project's, which is `bart init`), commented, to
start from (the same as [config.example.toml](config.example.toml)), and `bart config` shows each
setting and where it comes from.

It sets your editor, the TUI's starting view (table or cards), the author for new projects, the
statuses, build defaults, the names a project file can have, the notes file, the sketches and reference
folders and the to-do marker. The command line wins over a project's own file, which wins over this one.
A project can't set the editor, since that would let a downloaded project run any command.

Changing your statuses also changes existing projects that don't list their own. `bart init`
writes a list that isn't the default into the project, so it reads the same for everyone.

## Conventions

### Workspaces and projects

A **project** is a folder with a `_book.toml` or `_project.toml` manifest (the names are
configurable). A **workspace** is any
folder above projects, with no file of its own. Grouping folders such as
`prose/` and `poetry/` are fine at any depth. `bart` skips hidden folders and
`build/` folders, and never looks for projects inside a project. Running `bart`
anywhere inside a project (for example in `sketches/`) acts on that project.

```toml
# _book.toml
type = "novel"          # novel, story collection, essay collection, chapbook, generic
target = 90000          # project word target

pieces = [              # order matters; paths are relative to this file
  "01-arrival.adoc",
  "02-the-house.adoc",
  "03-cut-dream.adoc",
]

exclude = ["03-cut-dream.adoc"]   # listed and shown, but not counted or built

# statuses = ["idea", "drafting", "revision", "submitted", "done"]   # see below

[front]
title = "The Salt Year"
author = "A. Writer"
```

Excluded pieces are never counted in project or workspace totals.

### Piece metadata (AsciiDoc)

Metadata goes in the document header as plain attribute entries:

```asciidoc
= The House
:status: revision
:description: Mara finds the letters.
:target: 4000

The body starts after the first blank line.
```

- `status` is `drafting`, `revision` or `done`, unless the project has its own (below). A
  piece with no status counts as the first one.
- `target` is a word count.
- The title is the document title, then the first heading, then the filename.
- All three entries are optional, and you can write them by hand.

When `bart` sets a value, it changes only that one header line, or adds it.
Nothing else in the file changes, byte for byte.

### Statuses

A project can replace the three default statuses with its own, in order:

```toml
statuses = ["idea", "drafting", "revision", "submitted", "done"]
```

The list replaces the defaults, so include any of them you want to keep. Put it above the first
`[table]` in the manifest. Names can contain spaces, and case doesn't matter when matching.

- The first status is what a piece with no status counts as.
- A status that isn't in the list is flagged (`check` reports it) and counts as the first.
- Breakdowns follow the list's order, and so does `s` in the TUI. Number keys set the first
  nine.

Removing or renaming a status doesn't change any piece: `bart check` shows which ones to update.

### The edit loop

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

### Progress

`bart` keeps a log of word counts in `.project.log`, a plain-text file in the project that is
safe to commit. A count is added when it has changed: at `bart init`, when a piece is added, before
and after `bart edit`, and each time you run `bart progress`.

`bart progress` shows the net words written today and this week (from Monday), and since
`--since YYYY-MM-DD`. It compares the counts now with the last ones recorded before the period,
so anything written since that record is included, even if some of it is older than the period.
If you write outside `bart edit`, run it at the end of a session to keep the days apart. Renaming a piece keeps its history.

`bart status` also shows each project's words this week, without adding to the log.

Add a deadline to the manifest, beside `target`, to see the words a day it takes:

```toml
target = 90000
deadline = 2027-06-01
```

### "Next time" notes

`bart note <piece> "..."` adds a line to the `== Next time` section of `_notes.adoc`, naming the
piece:

```asciidoc
== Next time

* 02-the-house.adoc: check what Mara already knows
* 02-the-house.adoc: the letters need a date
```

The last one for a piece is its current note: `bart list` shows it, as does the TUI. `bart note
<piece>` prints them all, oldest first. `bart` never removes a note, so prune them by hand when
you like, or write your own. The piece itself is never changed. To mark an exact spot in a piece,
write a `// TODO:` comment there.

Notes used to be `// bart-next:` comments at the end of a piece. Those are still read, as older
than any in `_notes.adoc`.

### Adding pieces

`bart add <file>` puts a piece in the manifest, last unless you say `--before`, `--after` or
`--to`. If there's no such file, it is created with a title and empty `:status:`,
`:description:` and `:target:` entries. The title is `--title`, or else comes from the file name
(`05-the-flood` becomes "The flood"). A file that's already there is only listed, never changed.

### Removing pieces

`bart remove <piece>` takes a piece out of the manifest. It never deletes the file. In a
terminal it asks whether to move the file into `sketches/` as well; `--sketch` and `--keep`
answer in advance, and without a terminal the file stays put. Moving updates the `include::`
lines that point at it, as `rename` does, and never overwrites a sketch of the same name. A file
left at the top of the project is reported by `bart check` until you move it.

### Reordering and renaming

`bart reorder` changes only the order of `pieces` in the manifest; comments move with the entry
they're on or above. In the TUI, `J` and `K` move the selected piece.

`bart rename` renames or moves a piece within its project. It updates the manifest and every
`include::` that points at the piece, in any AsciiDoc file in the project, and if the piece
changes folder, the includes inside it. It never overwrites a file. If anything it would change
is open in an editor, it changes nothing and says which file to close. Includes whose path uses
an attribute, such as `include::{parts}/a.adoc[]`, are reported for you to check. Cross
references (`xref:`), image paths and includes from outside the project are not updated.

### Project notes and to-dos

Each project has a `_notes.adoc` with sections for notes and to-dos (and one for "next time"
notes, above):

```asciidoc
= Project notes

== Notes

Anything, in any shape.

== To-dos

* [ ] 02-the-house.adoc: check the dates
* [x] decide on a title
```

To-dos are checklist items. One that starts with a piece's file name and `: ` is about that
piece, and `bart rename` keeps the name current. `bart` also collects lines starting `// TODO:`
from the pieces and the files they include, and shows them with their file and line.

`bart todo` lists open to-dos (`--all` for finished ones too, `--piece` for one piece's), and
`bart notes` shows them under your notes. Numbers follow the file's order, including finished
items, and are what `todo done` takes. Inline comments have no number: delete the line when
you've dealt with it. `bart` only ever adds to `_notes.adoc` or ticks a box there.

### Word counts

Counts come from [asciidocr](https://github.com/delfanbaum/asciidocr). They are
made on the rendered text: titles and headings count, `include::` directives are
resolved, and comments and markup are left out. If an included file is missing,
the rest of the piece is still counted and the missing include is reported.

`bart diff` shows how those counts have changed since the last git commit,
whether or not the changes are staged. It is a net figure: cutting 300 words and
writing 300 new ones shows no change. Name pieces to compare only those, or add
`--json`. It works inside a project and needs `git`. Only the pieces and the files
they include are read from the commit, and those includes have to be in the
repository to be counted on the committed side.

### Safe writes and open files

- Every write is atomic: a temp file is written and then renamed into place.
- Before changing a piece, `bart` checks whether it is open in an editor. If it
  is, `bart` leaves the piece alone and writes its version next to it, as
  `name.bart.swap.adoc`. It tells you both paths so you can reconcile them by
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

Emacs gives no sign of a file that's open with no changes, so `bart` writes it. Turn on
`global-auto-revert-mode` to have Emacs pick those writes up. A lock left behind by a crash
counts until you delete it.

More editors are planned. Pull requests that add one are welcome.
