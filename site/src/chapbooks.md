# Chapbooks

`bart` can make a project into a small book to print at home, fold and staple, using
[volksbuch](https://github.com/delfanbaum/volksbuch), which you install separately:

```
bart build --format pdf       # build/<title>.pdf, to read
bart build --format print     # build/<title>-print.pdf, arranged to print two-sided
```

Any `type` of project can do this. How the book looks goes in its manifest, where everything is
optional:

```toml
[volksbuch]
css = ["style/book.css"]           # over volksbuch's own style; later files win
default_css = true                 # false: start from nothing
paper = "letter"                   # letter, legal or a4; a page is half a sheet
cover = "inline"                   # inline, separate (a PDF of its own, with print) or none
front_cover = "cover/front.html"   # and inside_front_cover, inside_back_cover, back_cover
make_cover = true                  # make a front cover from the title, if there isn't one
flip = "long"                      # long or short: the edge your printer flips on
```

- A cover file is HTML, and holds only what goes on the page: no `<html>` or `<body>`. Style it in
  your CSS as `.front-cover`, `.back-cover` and so on. A cover can also be a block in a piece, such
  as `[.back-cover]` in AsciiDoc or `<section class="back-cover">`
  [in Markdown](markdown.md#page-breaks-and-covers), but not both.
- Images are looked for beside the piece (or cover) that names them, then from the project's folder.
  If one is missing, `bart` warns you and makes the PDF without it.
- In Markdown, an image that is a paragraph of its own is a figure, and its title is the caption:
  `![Alt](x.png "Caption")`. For a dedication on its own page, put the text between
  `<section data-type="dedication">` and `</section>`, with blank lines around it.
- Pieces built by name are for proofing, so they get the style but no covers. `--no-front` leaves
  out the front cover too, and `--no-back` the back one.
- `flip` can go under `[volksbuch]` in your own config too, since it's about your printer. The
  project's wins, and `bart build --flip` wins over both. If `volksbuch` isn't on your `PATH`, set
  `command` there as well. A project can't set that one.

`bart preview` shows the book in your browser as it will look on paper, and updates it when you save
a piece, a file it includes, a cover, a stylesheet or the manifest. If something can't be built, the
last good pages stay up and the terminal says what's wrong. Ctrl-C stops it.

- To pick up a change to an image, save the piece that uses it.
- After changing `css`, `paper` or the like in `[volksbuch]`, stop it and run it again. (Changes
  inside a stylesheet show at once.)
- `--port` picks the port, and `--no-open` leaves the browser alone.

CSS can load any file you can read, as `include::` can, so look over someone else's project before
you build it.
