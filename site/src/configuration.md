# Configuration

Your own settings go in `~/.config/bart/config.toml` (or under `$XDG_CONFIG_HOME`, or wherever
`$BART_CONFIG` points). Everything is optional. `bart config --init` creates this global file (not
a project's, which is `bart init`), commented, to
start from (the same as [config.example.toml](#every-setting)), and `bart config` shows each
setting and where it comes from.

It sets your editor, the format new projects start in, the TUI's starting views (cards,
board or table for a project; rows, cards or board for a workspace),
the author for new projects, the statuses, what to call a piece, build defaults, the names a project file can have,
the notes file, the sketches and reference folders and the to-do marker. The command line wins
over a project's own file, which wins over this one. A project can't set the editor or the
`volksbuch` command, since that would let a downloaded project run any command.

Changing your statuses also changes existing projects that don't list their own. `bart init`
writes a list that isn't the default into the project, so it reads the same for everyone.

## Every setting

This is what `bart config --init` writes:

```toml
{{#include ../../config.example.toml}}
```
