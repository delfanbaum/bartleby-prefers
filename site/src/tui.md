# The TUI

In the TUI, `j`/`k` move, `enter` opens a project and `esc` goes back. `I` opens your
[ideas](ideas.md#in-the-tui).

The workspace view shows each project's [status, description and newest note](statuses.md#what-a-projects-up-to),
with its counts, and the words you've written today and this week across all of them (not a lifetime
total: if you'd like one, [open an issue](https://github.com/delfanbaum/bartleby-prefers/issues/new)).
It comes as rows, as cards or on a [board](#the-board). `v` switches between them, and
`projects_view = "cards"` (or `"board"`) in your config starts there. For the selected project, `s` opens a list of statuses (number
keys set one directly), `d` edits the description, `o` adds a dated note and `c`
clears it. `x` makes it a
[dead letter](statuses.md#dead-letters), and `D` shows or hides those. `?` lists the keys, and the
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
- `c` [clears the piece's "next time" note](notes.md#next-time-notes), in the grid or its preview.
  The earlier notes are kept.
- `a` adds a piece after the selected one, and `x` excludes it or includes it again.
- `m` shows or hides the front and back matter.
- `J`/`K` reorder, `s` opens a list of statuses (number keys set one directly), `d` edits the description,
  `t` edits the target, `r` reloads and `q` quits.

## The board

Both views have a board: a column for each status, with a small card for each piece or project.
`h`/`l` move between columns and `j`/`k` within one. `H`/`L` move the selected card to the previous
or next status. Pieces stay in the book's order in each column, and `J`/`K` don't reorder them here.

As in the summary at the top, a project's column counts leave out excluded pieces and front and back
matter, even when their cards are showing. A column with more cards than fit says how many are out of
sight, and `‹` and `›` mean there are more columns that way.

## Typing

Anything you type goes in a dialog. The arrow keys, `home` and `end` move the cursor, `ctrl-w`
deletes a word and `ctrl-u` clears the text. `enter` saves, so the text is always one paragraph.
