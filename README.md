# Bartleby Prefers, or `bart`

A deeply idiosyncratic tool for people who want to manage their writing projects inside a terminal rather than with some heavyweight GUI app, a piece of paper vulnerable to fire, loss, water damage, etc. In particular, this is meant to facilitate easier project management for text- and git-based writing workflows.

The name (perhaps obviously) comes from a certain Bartleby, after whom a different writing app is named, which this project is in many ways a response to.

`bart` shows what a writing project contains and what state each piece is in, keeps them in
order, counts words, holds your notes and to-dos, and builds the project (novel, collection, whatever) into a document. If you want it to do more or different things, please [open an issue](https://github.com/delfanbaum/bartleby-prefers/issues/new).

The idea is that you already have an editor you like to write in, and so you keep writing in that editor. Right now we support AsciiDoc (via [`asciidocr`](https://github.com/delfanbaum/asciidocr)) and Markdown (via [`pulldown-cmark`](https://github.com/pulldown-cmark/pulldown-cmark)).
Everything lives in easily diff-able text files: a manifest per project, plus a
few metadata lines in each piece.

Since the project designer (one cannot say "author" anymore, as one no longer writes the code by hand, preferring instead to offload this work to an LLM such that the project designer can spend more time and mental energy on his (middling) prose) uses Neovim, a [Neovim plugin](https://delfanbaum.github.io/bartleby-prefers/neovim.html) is provided as well. Since the project designer's friend uses Emacs, well, there may someday be a plugin (do they use plugins?) for that as well.

It's still early (0.3.x), and things will, undoubtedly, change. But it feels in a good-enough shape, it's been play-tested about enough, to share out, and so we shall share it out.

**[Read the documentation](https://delfanbaum.github.io/bartleby-prefers/)** for everything else.

> **About the docs:** most of them, and much of this README, were drafted by AI. A proper human
> review and rewrite will come in later versions.

## Install

You need Rust, which [rustup](https://rustup.rs) installs. Then:

```
cargo install bartleby-prefers
```

That puts `bart` in `~/.cargo/bin`, which rustup adds to your `PATH`. To update, run it again. The
[changelog](CHANGELOG.md) says what's new.

To install the latest from this repository instead:

```
cargo install --git https://github.com/delfanbaum/bartleby-prefers
```

[Shell completions](https://delfanbaum.github.io/bartleby-prefers/install.html#shell-completions) and
[smaller, command-line only builds](https://delfanbaum.github.io/bartleby-prefers/install.html#smaller-builds) are optional.

## Quick start

A **project** is one book or collection: a folder of files, one per **piece** (a chapter, story,
essay or poem), and a `_book.toml` that keeps them in order.

To start a new one:

```
bart new my-book                     # asks for a title, author, type and target
cd my-book
bart add 01-arrival                  # creates 01-arrival.adoc
bart edit 01-arrival.adoc            # opens your editor, then asks how it went
```

For Markdown, use `bart new my-book --format markdown`, and the piece is `01-arrival.md`.
[Using Markdown](https://delfanbaum.github.io/bartleby-prefers/markdown.html) says what's supported.

To adopt a folder you already have:

```
cd my-book
bart init                            # lists the .adoc or .md files it finds
bart check                           # anything that needs fixing?
```

`init` adds empty metadata entries to the top of each piece. It overwrites nothing, but try it
on a copy (or commit first) if you want to see what it does before trusting it.

Then:

```
bart                                 # the TUI: every piece, its status and count
bart status                          # the same summary, printed
bart build                           # one HTML document in build/
```

`bart edit` uses `$VISUAL` or `$EDITOR`, or the `editor` in your [config](https://delfanbaum.github.io/bartleby-prefers/configuration.html).
Writing in your editor directly is fine too: `bart` reads the files each time.
