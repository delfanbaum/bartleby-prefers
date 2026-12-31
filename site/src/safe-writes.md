# Safe writes and open files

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
