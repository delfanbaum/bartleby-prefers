# Quick start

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
[Using Markdown](markdown.md) says what's supported. Examples elsewhere in these docs mostly use
`.adoc` names, and work the same with `.md` ones.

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

`bart edit` uses `$VISUAL` or `$EDITOR`, or the `editor` in your [config](configuration.md).
Writing in your editor directly is fine too: `bart` reads the files each time.
