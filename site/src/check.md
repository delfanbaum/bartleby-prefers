# Check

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
