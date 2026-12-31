# Writing sessions

`bart edit <piece>` opens the piece in `$VISUAL` or `$EDITOR`. When the editor exits, `bart`
shows how many words you added, records the counts in the progress log, and asks for a new
status and a "next time" note. Press Enter to skip either. `--no-prompt` skips both, and
nothing is asked without a terminal. Quitting with an error (`:cq` in vim) also skips them.

The editor has to stay open until you're done, so an editor that returns at once needs its wait
flag, as in `EDITOR="code --wait"`. Any file that isn't a piece just opens. `bart edit` doesn't
work under WASI, which can't start other programs.

For Emacs, set `EDITOR="emacs -nw"`, or `EDITOR="emacsclient -t"` with a server running. With
`emacsclient`, `C-x #` finishes and `M-x server-edit-abort` skips the questions, like `:cq`. An
aborted buffer stays unsaved in the server, so `bart` writes side files for that piece until you
save or kill it.
