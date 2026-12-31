# Counting and progress

Counts are made on the rendered text: titles and headings count, and comments, front matter and
markup are left out. AsciiDoc is counted by
[asciidocr](https://github.com/delfanbaum/asciidocr), with `include::` directives resolved. If an
included file is missing, the rest of the piece is still counted and the missing include is
reported. Markdown is counted by the same rules.

`bart diff` shows how counts have changed since the last git commit, whether or not the changes
are staged. It is a net figure: cutting 300 words and writing 300 new ones shows no change. Name
pieces to compare only those, or add `--json`. It works inside a project and needs `git`. Only
the pieces and the files they include are read from the commit, and those includes have to be in
the repository to be counted on the committed side.

## Progress

`bart` keeps a log of word counts in `.project.log`, a plain-text file in the project that is
safe to commit. A count is added when it has changed: at `bart init`, when a piece is added, before
and after `bart edit`, and each time you run `bart progress`.

`bart progress` shows the net words written today and this week (from Monday), and since
`--since YYYY-MM-DD`. It compares the counts now with the last ones recorded before the period,
so anything written since that record is included, even if some of it is older than the period.
If you write outside `bart edit`, run it at the end of a session to keep the days apart.
Renaming a piece keeps its history.

`bart status` also shows each project's words this week, and in a workspace the words today and this
week across all of them, without adding to the log.

Add a deadline to the manifest, beside `target`, to see the words a day it takes:

```toml
target = 90000
deadline = 2027-06-01
```
