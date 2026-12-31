# Bartleby Prefers, or `bart`

> **About these docs:** most of what's here was drafted by AI. A proper human review and rewrite
> will come in later versions. Until then, if something is unclear or wrong, please
> [open an issue](https://github.com/delfanbaum/bartleby-prefers/issues/new).

`bart` shows what a writing project contains and what state each piece is in, keeps them in
order, counts words, holds your notes and to-dos, and builds the project (novel, collection, whatever) into a document. If you want it to do more or different things, please [open an issue](https://github.com/delfanbaum/bartleby-prefers/issues/new).

The idea is that you already have an editor you like to write in, and so you keep writing in that editor. Right now we support AsciiDoc (via [`asciidocr`](https://github.com/delfanbaum/asciidocr)) and Markdown (via [`pulldown-cmark`](https://github.com/pulldown-cmark/pulldown-cmark)).
Everything lives in easily diff-able text files: a manifest per project, plus a
few metadata lines in each piece.

Start with [installing it](install.md) and the [quick start](quick-start.md). If you write in
Markdown, read [Using Markdown](markdown.md) too.
