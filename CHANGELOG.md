# Changelog

What's new in each release of `bart`, newest first.

From 0.2.0 on, a change that could break an existing project file, notes file, config or script
reading `--json` is listed under **Breaking**, with what to do about it. New keys can appear in
`--json` output at any time, so ignore the ones you don't know.

## 0.2.1 (2026-12-30)

**Changed**

- **The workspace has no lifetime word total any more.** The top of the workspace view and of
  `bart status` shows the words written today and this week across your projects instead. Each project
  still shows its own count, and `bart status --json` still has the total, as `words`. If you miss it,
  please open an issue.
- **`s` in the TUI opens a list of statuses** instead of going to the next one, for pieces and
  projects. `s` or `j`/`k` move, and `enter` sets. Number keys still set one directly.
- **`toc = true` in `[front]` makes a table of contents**, in Markdown projects too. It was accepted
  before but did nothing, so if a project already has it, its next build will have one.
- **Projects in a folder called `dead-letters` are hidden** in a workspace, and left out of its totals.
  See below.

**New**

- **A board** in the TUI, for pieces and for projects, with a column for each status. `H` and `L` move a
  card to the previous or next one. `v` now goes through three views, and `view = "board"` or
  `projects_view = "board"` in your config starts with it.
- **Dead letters:** put a project you're done with, or have given up on, out of sight. `x` in the
  workspace view or `bart dead-letter` does it, `D` shows them dimmed, and `x` or `bart redeliver`
  brings one back. `bart status` and `bart check` leave them out of a workspace unless you add
  `--with-dead-letters`.
- **Your own word for pieces:** `piece_word = "file"` (or "chapter", "poem"...) in a project's manifest
  or your config changes what `bart` calls them, in the TUI, printed output and Neovim. Commands,
  manifest keys and `--json` keep their names.
- **The list of keys**, `?`, works in the workspace view too. In both views it names each status beside
  its number, and setting a status says which one was set.
- **For scripts:** `bart status --json` always lists dead letters, with `dead_letter` set, but leaves
  them out of `words`. Each project with a progress log has `words_today`, and `piece_word` says what
  a project calls its pieces. `bart check --json` says how many it skipped, as `dead_letters_skipped`.

**Fixed**

- `{name}` attributes are filled in wherever a project's title shows, in the `[front]` author, and in
  the headings the TUI's details panel lists. A build's file name comes from the filled-in title, so
  `To {place}` builds `to-rome.html`, not `to-place.html`.
- Apostrophes, dashes and the like in an AsciiDoc piece's title show as themselves in lists, not as
  codes (`Mara&#8217;s`).
- A change to a manifest with Windows line endings keeps them, instead of rewriting every line.
- A path with `..` in it, as in `bart -C ../other`, no longer finds a project in the folder it leaves.
- The line of keys at the bottom of the TUI always ends with `?` and `q`, however narrow the terminal.

## 0.2.0 (2026-12-30)

The first public release. This sums up what `bart` does, rather than what
changed in each 0.1 version.

- **Projects:** a folder of AsciiDoc or Markdown files and a `_book.toml` that keeps them in order,
  with front and back matter. `bart new` starts one and `bart init` adopts a folder.
- **Pieces:** a status, description and word target in each file. Add, remove, reorder, rename and
  exclude them, with every other byte of the file left as it was.
- **Workspaces:** every project under a folder, with its own status (active, hold, review or done),
  description and newest dated note, as rows or cards.
- **The TUI:** cards or a table of pieces, a preview, a details panel, notes and to-dos, and an
  editing session that ends by asking for a status and a note.
- **Counting:** words by piece, status and project, progress by day and week, the pace a deadline
  needs, and changes since the last git commit.
- **Notes:** project notes, to-dos (`TODO:` comments included) and dated "next time" notes, in a
  plain file.
- **Building:** HTML and HTMLBook, DOCX for AsciiDoc projects, PDF and print-ready chapbooks with
  `volksbuch`, and an outline.
- **Checking:** `bart check` finds missing and unlisted files, unknown statuses, broken includes and
  more.
- **Neovim:** a plugin in the same repository, to open pieces, set statuses, take notes and see to-dos,
  word counts and problems without leaving the editor.
- **For scripts and editors:** `--json` on the commands that report something, and
  `bart set --stdin`.
