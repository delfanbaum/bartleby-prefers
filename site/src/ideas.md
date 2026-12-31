# Ideas

An idea is something to write that isn't a project or a piece yet. Each is one file in your ideas
folder, which you name in [your own config](configuration.md):

```toml
ideas = "~/writing/ideas"
```

Only your config can set it, so every `bart idea` command works the same from anywhere.

```
bart idea "Tide tables"                        # jot one down
bart idea "Tide tables" "Who printed them?"    # with its first words
bart idea add tide-tables "Who trusted them?"  # add a paragraph
bart idea list                                 # the most recently updated first
bart idea edit tide-tables                     # open it in your editor
bart idea retire tide-tables                   # out of sight, in dead-letters/
```

Name an idea by its file name, with or without the extension, or by its title. A title that is
also a command, such as "list", goes after `--`: `bart idea -- list`.

A new idea is written in the `format` your config names, AsciiDoc by default:

```asciidoc
= Tide tables
:updated: 2026-12-31

Who printed them?
```

`bart` sets `updated` when it makes an idea, adds to it, or opens it with `bart idea edit` or
`bart edit` and you change it. Edits made any other way leave the date alone. Ideas have no
statuses.

Retired ideas move to `dead-letters/` inside the folder. `bart idea list --with-dead-letters`
shows them. To bring one back, press `x` on it in the TUI, or move the file.

## In the TUI

Press `I`, from the workspace or a project. The ideas are listed with the one you're on laid out
beside it (on a narrow terminal, only the list shows).

- `j`/`k` move, and `e` or `enter` opens the idea in your editor.
- `a` jots down a new one and `o` adds a paragraph.
- `s` starts it: choose the open project (or, from the workspace, any of them) or a new one, then
  `p` for a piece or `s` for the sketches. A new project takes the idea's title, in a folder you
  name, without the other questions `bart new` asks.
- `x` retires it or brings it back, and `D` shows or hides the retired ones.
- `space` and `ctrl-f`/`ctrl-b`/`ctrl-d`/`ctrl-u` scroll the text, and `esc` goes back.

## Starting one

```
bart idea start tide-tables                       # into the project you're in
bart idea start tide-tables --into ../salt-year   # or one you name
bart idea start tide-tables --new ../tides        # or a new one
```

`bart` asks whether it becomes a **piece**, listed last, or goes into the project's **sketches**
folder. `--piece` and `--sketch` answer ahead of time. Either way the file moves out of your
ideas folder, and its `updated` date is dropped. An AsciiDoc idea can't be a piece of a Markdown
project, or the other way around, but it can go into its sketches.
