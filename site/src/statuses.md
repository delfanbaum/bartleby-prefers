# Statuses and dead letters

## Statuses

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

## What a project's up to

A project can have a status and a description of its own, in the manifest above the first
`[table]`:

```toml
status = "hold"         # active, hold, review or done
description = "Mara goes home to sell the house."
```

A project with no status counts as active. This is separate from `statuses`, the list for its
pieces. Notes about the project as a whole are dated, and go in the
[notes file](notes.md#next-time-notes). The workspace view shows all three, with the newest note, and so
does `bart status` in a project. Set them in the TUI's workspace view, or with
`bart set --project` (which takes `--target` too) and `bart note --project "..."`.

## Dead letters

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
