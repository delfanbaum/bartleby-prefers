# Writing a piece

A project is all AsciiDoc or all Markdown. A piece has a title, some optional metadata at the
top, and your text.

**AsciiDoc**: metadata goes in the document header as attribute entries.

```asciidoc
= The House
:status: revision
:description: Mara finds the letters.
:target: 4000

The body starts after the first blank line.

// TODO: what year is this?

'''

A new scene.
```

**Markdown**: metadata goes in front matter, YAML between `---` lines or TOML between `+++`.

```markdown
---
status: revision
description: Mara finds the letters.
target: 4000
---

# The House

The body.

<!-- TODO: what year is this? -->

---

A new scene.
```

- `status` is `drafting`, `revision` or `done`, unless the project has [its own](statuses.md#statuses). A
  piece with no status counts as the first one.
- `target` is a word count.
- The title is the document title (in Markdown, a `title` in the front matter), then the first
  heading, then the filename.
- All entries are optional, and you can write them by hand. When `bart` sets a value, it changes
  only that one line, or adds it. Nothing else in the file changes, byte for byte.
- `TODO:` comments show up with your [to-dos](notes.md). No comment is ever built or
  previewed.

In Markdown, leave a blank line before a `---` scene break: directly under a line of text, it
makes that line a heading (`bart check` warns you). In a sentence, `--` prints as an en dash and
`---` as an em dash. In AsciiDoc, `--` is an em dash.

For a poem in Markdown, use a code block marked `verse`, with who it's by after it if you like:

````markdown
```verse A. Poet, Some Book
One line of verse,
    and another, *indented*
```
````

Line breaks and spaces are kept, and italics and the like work inside it. It builds and previews
as a `[verse]` block does in AsciiDoc. Footnotes and reference links don't work inside a poem.
