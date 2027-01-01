# Neovim

This repository is also a Neovim plugin, which needs Neovim 0.10 or later and `bart` on your
`PATH`. With [lazy.nvim](https://lazy.folke.io):

```lua
{ "delfanbaum/bartleby-prefers" }
```

- `:Bart pieces` picks a piece to open, and `:Bart todo` lists the open to-dos.
- `:Bart status <value>` sets the current piece's status, and `:Bart note <text>` adds a "next time"
  note about it. `:Bart note --done` [clears it](notes.md#next-time-notes).
- `:Bart project` shows the project's status, description and notes, and `:Bart project note`,
  `status` and `description` change them. `:Bart projects` picks from every project in a workspace.
- `:Bart idea <title>` jots down an [idea](ideas.md) without leaving what you're writing. With no
  title it asks for one, and `:Bart! idea` opens the new idea in a split.
- `:Bart diff` shows how a piece's word count has changed since the last commit (`:Bart! diff` for every
  piece), and `:Bart check` shows what's wrong as diagnostics.

`:help bart` has the rest, including a word count for your statusline. The plugin and `bart` are
released together, so update both at once.
