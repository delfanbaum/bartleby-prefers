# Commands

```
bart                 # open the TUI (workspace overview, or the project you're in)

bart new <folder>    # create a project in a new folder
bart init            # make the current folder a project
bart config          # show your settings; --init creates your global config

bart status          # workspace tree, or a summary of the current project (or `bart st`)
bart list            # the current project's pieces (--all for front and back matter)
bart check           # what is wrong with a project (or every project below)
bart progress        # words today and this week, and the pace for a deadline (or `bart p`)
bart diff            # how counts have changed since the last git commit

bart idea <title>    # jot down an idea, from anywhere (see Ideas)

bart edit <piece>    # open it in your editor, then count and note (or `bart e`)
bart set <piece> --status revision --description "Mara finds the letters." --target 4000
bart note <piece> "the letters need a date"   # leave off where you can pick up again
bart note <piece>    # read its notes
bart set --project --status hold --description "Mara goes home."   # the project's own
bart note --project "with Sam for a read"     # a dated note about the whole project
bart notes           # project notes and to-dos; `bart notes "..."` adds a note
bart todo            # open to-dos
bart todo add "check the dates" --piece <piece>
bart todo done 1     # check off the first

bart add 05-the-flood                   # create a piece, or list an existing file
bart add 06-ebb 07-silt 08-salt         # or several at once
bart remove <piece>                     # take it out of the project; --sketch moves the file too
bart reorder <piece> --before <other>   # or --after <other>, or --to 3
bart rename <piece> <new-name>          # or into a folder: part-one/
bart exclude <piece>                    # leave it out of counts and builds
bart include <piece>                    # put it back

bart dead-letter                        # put the project out of sight (see Dead letters)
bart redeliver                          # bring it back

bart build           # build the project into build/ (html by default)
bart preview         # show a chapbook in the browser as you write (see Chapbooks)
bart outline         # a document listing each piece's title, description, status and count
```

`<piece>` is its file name, extension included, or a path to it. `bart help <command>` lists a
command's options. `-C <dir>` runs as if started in `<dir>`. The commands that report something
take `--json`, which gives the project's full path as `root`. Files are relative to it.
