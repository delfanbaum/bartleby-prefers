# Install

You need Rust, which [rustup](https://rustup.rs) installs. Then:

```
cargo install bartleby-prefers
```

That puts `bart` in `~/.cargo/bin`, which rustup adds to your `PATH`. To update, run it again. The
[changelog](changelog.md) says what's new.

To install the latest from this repository instead:

```
cargo install --git https://github.com/delfanbaum/bartleby-prefers
```

## Shell completions

Completions for bash, zsh and fish know your commands, pieces and statuses. They're an optional
feature, because the part of `clap_complete` they use isn't stable yet:

```
cargo install bartleby-prefers --features completions
```

Then add the line for your shell:

```
eval "$(BART_COMPLETE=bash bart)"              # in ~/.bashrc
source <(BART_COMPLETE=zsh bart)               # in ~/.zshrc, after `compinit`
BART_COMPLETE=fish bart | source               # in ~/.config/fish/completions/bart.fish
```

After updating `bart`, use the same install command and start a new shell.

## Smaller builds

The TUI is the `tui` feature, on by default. Leave it out for a smaller, command-line only
`bart`, where running it with no command shows the status:

```
cargo build --release --no-default-features
```

That is also how to build for [a-Shell](https://holzschu.github.io/a-Shell_iOS/) on iOS:

```
rustup target add wasm32-wasip1
cargo build --release --no-default-features --target wasm32-wasip1
```

Under WASI, AsciiDoc builds, `bart diff` and `bart edit` don't work, `include::` directives
aren't resolved (so included text isn't counted), and writes are made without the project lock.
