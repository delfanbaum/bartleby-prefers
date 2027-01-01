# Notes and to-dos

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

## "Next time" notes

`bart note <piece> "..."` adds a line to the Next time section of the notes file, naming the
piece and dated today. The last one for a piece is its current note: `bart list` shows it, as
does the TUI. `bart note <piece>` prints them all, oldest first. `bart` never removes a note, so
prune them by hand when you like, or write your own, with or without a date. The piece itself is
never changed. To mark an exact spot in a piece, write a `TODO:` comment there.

When you've dealt with a note, `bart note <piece> --done` clears it. This adds a `(done)` entry, so
the piece has no current note until you write another, and the earlier ones stay where they are.
Delete that line to bring the note back. `bart note --project --done` does the same for the project.
With `--json`, `(done)` entries are listed among the notes, so the last one isn't current if its
text is `(done)`.

```asciidoc
* 02-the-house.adoc: [2026-12-27] the letters need a date
* 02-the-house.adoc: [2027-01-01] (done)
```

An entry that names no piece is about the project as a whole. `bart note --project "..."` adds one,
as does `o` in the TUI's workspace view, and `bart note --project` prints them:

```asciidoc
* [2026-12-28] Part two is drafted. Next is the flood.
```

(Older `bart-next:` comments at the end of a piece are still read, as older than any in the notes
file.)
