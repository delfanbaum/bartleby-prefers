# Working with pieces

## Adding pieces

`bart add <file>` puts a piece in the manifest, last unless you say `--before`, `--after` or
`--to`. If there's no such file, it is created with a title and empty `status`, `description`
and `target` entries. The title is `--title`, or else comes from the file name (`05-the-flood`
becomes "The flood"). A file that's already there is only listed, never changed.

Name several files to scaffold a project in one go: `bart add 01-arrival 02-the-house 03-tide`.
They're listed together in the order given, and any options apply to all of them. If one can't be
added, none are.

## Removing pieces

`bart remove <piece>` takes a piece out of the manifest. It never deletes the file. In a
terminal it asks whether to move the file into `sketches/` as well; `--sketch` and `--keep`
answer in advance, and without a terminal the file stays put. Moving updates the `include::`
lines that point at it, as `rename` does, and never overwrites a sketch of the same name. A file
left at the top of the project is reported by `bart check` until you move it.

## Reordering and renaming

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

## Excluding pieces

`bart exclude <piece>` leaves a piece out of counts and builds (it stays listed), and
`bart include <piece>` puts it back. Both edit only the `exclude` list in the manifest,
keeping your comments and layout.

## Included files (AsciiDoc)

A file pulled in with `include::` belongs to the piece that includes it, unless it's listed as a
piece itself. Its words count toward that piece, and `bart list` shows it underneath.

## Setting metadata

`bart set <piece>` sets `--status`, `--description` or `--target`. `--scaffold` adds whichever of
the three entries the piece lacks, with no value, ready to fill in by hand.

`--stdin` is for editor plugins: it reads the piece's text from stdin and prints it with the change
made, writing no files. An editor can use it on a piece that's open, unsaved changes included.
