-- Run from the repository with: PATH="$PWD/target/debug:$PATH" nvim --clean --headless -l tests/nvim/run.lua
-- Uses the real bart and git, on a temporary copy of tests/nvim/fixture.
local here = vim.fs.dirname(vim.fn.fnamemodify(debug.getinfo(1, "S").source:sub(2), ":p"))
local repo = vim.fs.dirname(vim.fs.dirname(here))
vim.opt.runtimepath:prepend(repo)
vim.cmd.runtime("plugin/bart.lua")
vim.o.swapfile = false

local tmp = vim.fn.tempname()
vim.env.BART_CONFIG = tmp .. "/no-config.toml"
local book, count = nil, 0

local function sh(...)
  local result = vim.system({ ... }, { cwd = book, text = true }):wait()
  assert(result.code == 0, result.stderr)
end

local function write(name, text)
  local f = assert(io.open(book .. "/" .. name, "w"))
  f:write(text)
  f:close()
end

local function new_book()
  count = count + 1
  book = tmp .. "/book" .. count
  vim.fn.mkdir(tmp, "p")
  local copied = vim.system({ "cp", "-R", here .. "/fixture", book }):wait()
  assert(copied.code == 0, copied.stderr)
  sh("git", "init", "-q")
  sh("git", "add", ".")
  local as = { "-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false" }
  sh("git", unpack(vim.list_extend(as, { "commit", "-qm", "start" })))
end

local messages = {}
vim.notify = function(text, level)
  table.insert(messages, { text = text, level = level })
end

local function wait(what, ready)
  assert(vim.wait(5000, ready, 10), "timed out waiting for " .. what)
end

--- Runs a command and returns the message it ends with.
local function message(cmd)
  messages = {}
  vim.cmd(cmd)
  wait("a message", function()
    return #messages > 0
  end)
  return messages[1].text, messages[1].level
end

local function eq(got, want)
  assert(vim.deep_equal(got, want), ("got %s, want %s"):format(vim.inspect(got), vim.inspect(want)))
end

local function has(text, part)
  assert(text:find(part, 1, true), ("%q isn't in %q"):format(part, text))
end

local function edit(name)
  vim.cmd.edit(vim.fn.fnameescape(book .. "/" .. name))
end

local function open_float()
  vim.cmd("Bart! diff")
  wait("the float", function()
    return vim.bo.filetype == "bart"
  end)
  return vim.api.nvim_buf_get_lines(0, 0, -1, false)
end

local function press(key)
  vim.api.nvim_feedkeys(vim.keycode(key), "xt", false)
end

local tests = {
  { "shows the change for a piece", function()
    write("a.adoc", "One two three four five.\n")
    edit("a.adoc")
    eq(message("Bart diff"), "a.adoc: 3 → 5 (+2)")
  end },

  { "says when there are unsaved changes", function()
    edit("a.adoc")
    vim.api.nvim_buf_set_lines(0, 0, -1, false, { "Just one more word here." })
    eq(message("Bart diff"), "a.adoc: 3 → 3 (0) [as last saved]")
  end },

  { "shows the piece that includes a file", function()
    write("scenes/s.adoc", "Four.\n")
    edit("scenes/s.adoc")
    eq(message("Bart diff"), "b.adoc: 3 → 2 (-1), which includes scenes/s.adoc")
  end },

  { "passes on bart's error for a file that isn't a piece", function()
    edit("stray.adoc")
    local text, level = message("Bart diff")
    has(text, "is not a piece in Test Book")
    eq(level, vim.log.levels.ERROR)
  end },

  { "passes on bart's error outside a project", function()
    vim.fn.writefile({ "Hello." }, tmp .. "/outside.adoc")
    vim.cmd.edit(vim.fn.fnameescape(tmp .. "/outside.adoc"))
    has(message("Bart diff"), "is not inside a project")
  end },

  { "says when bart can't be run", function()
    require("bart").setup({ command = "no-such-bart" })
    edit("a.adoc")
    local text = message("Bart diff")
    require("bart").setup({ command = "bart" })
    has(text, "cannot run `no-such-bart`")
  end },

  { "lists every change in the float, and opens a piece", function()
    write("a.adoc", ("word "):rep(1203) .. "\n")
    write("d.adoc", "Brand new.\n")
    write("_book.toml", 'pieces = ["a.adoc", "b.adoc", "d.adoc"]\n')
    edit("b.adoc")
    eq(open_float(), {
      "file    HEAD    now  change",
      "a.adoc     3  1,203  +1,200",
      "d.adoc     -      2      +2  (new)",
      "c.adoc     2      -      -2  (removed)",
      "",
      "total: +1,200 words",
    })
    press("<CR>")
    eq(vim.uv.fs_realpath(vim.api.nvim_buf_get_name(0)), vim.uv.fs_realpath(book .. "/a.adoc"))
    eq(#vim.api.nvim_list_wins(), 1)
  end },

  { "closes the float with q", function()
    edit("a.adoc")
    eq(open_float(), { "No word count changes since the last commit." })
    press("q")
    eq(#vim.api.nvim_list_wins(), 1)
  end },

  { "keeps the statusline up to date", function()
    local statusline = require("bart").statusline
    edit("a.adoc")
    eq(statusline(), "")
    wait("the first count", function()
      return statusline() == "0 words"
    end)
    vim.api.nvim_buf_set_lines(0, 0, -1, false, { "One two three four." })
    eq(statusline(), "0 words*")
    vim.cmd("silent write")
    wait("the count after saving", function()
      return statusline() == "+1 word"
    end)
  end },

  { "keeps the statusline quiet outside a project", function()
    messages = {}
    vim.cmd.edit(vim.fn.fnameescape(tmp .. "/outside.adoc"))
    require("bart").statusline()
    vim.wait(200)
    eq(require("bart").statusline(), "")
    eq(messages, {})
  end },

  { "puts open to-dos in the quickfix list, each once", function()
    write("_book.toml", 'pieces = ["a.adoc", "b.adoc", "c.adoc"]\n')
    write("_notes.adoc", "= Notes\n\n== To-dos\n\n* [ ] a.adoc: check dates\n* [x] finished\n* [ ] pick a title\n")
    write("scenes/s.adoc", "Four.\n\n// TODO: fix this\n")
    write("c.adoc", "include::scenes/s.adoc[]\n")
    -- From a subfolder, to check that paths come from the project.
    edit("scenes/s.adoc")
    vim.cmd("Bart todo")
    wait("the quickfix window", function()
      return vim.bo.buftype == "quickfix"
    end)
    local got = vim.tbl_map(function(item)
      return { vim.fs.basename(vim.api.nvim_buf_get_name(item.bufnr)), item.lnum, item.text }
    end, vim.fn.getqflist())
    eq(got, {
      { "_notes.adoc", 5, "a.adoc: check dates" },
      { "_notes.adoc", 7, "pick a title" },
      { "s.adoc", 3, "fix this" },
    })
    eq(vim.fn.getqflist({ title = 1 }).title, "bart todo")
    vim.cmd("cc 3")
    eq(vim.uv.fs_realpath(vim.api.nvim_buf_get_name(0)), vim.uv.fs_realpath(book .. "/scenes/s.adoc"))
    eq(vim.api.nvim_win_get_cursor(0)[1], 3)
    vim.cmd("cclose")
  end },

  { "leaves the quickfix list alone when there are no to-dos", function()
    vim.fn.setqflist({}, " ", { title = "mine", items = { { text = "x" } } })
    edit("a.adoc")
    eq(message("Bart todo"), "No open to-dos.")
    eq(vim.fn.getqflist({ title = 1 }).title, "mine")
  end },

  { "passes on bart's error for to-dos outside a project", function()
    vim.cmd.edit(vim.fn.fnameescape(tmp .. "/outside.adoc"))
    local text, level = message("Bart todo")
    has(text, "is not inside a project")
    eq(level, vim.log.levels.ERROR)
  end },

  { "rejects a ! that means nothing", function()
    has(message("Bart! todo"), "usage")
  end },

  { "picks a piece to open", function()
    write("_book.toml", 'pieces = ["a.adoc", "b.adoc"]\nexclude = ["b.adoc"]\nfront_matter = ["c.adoc"]\n')
    write("a.adoc", "= The Start\n:status: drafting\n:target: 3000\n\nOne two three.\n")
    write("b.adoc", "= B\n:status: odd\n\nWords.\n")
    edit("scenes/s.adoc")
    local lines
    local select = vim.ui.select
    vim.ui.select = function(items, opts, choose)
      lines = vim.tbl_map(opts.format_item, items)
      for _, item in ipairs(items) do
        if item.file == "a.adoc" then
          choose(item)
        end
      end
    end
    vim.cmd("Bart pieces")
    wait("the picker", function()
      return lines
    end)
    vim.ui.select = select
    table.sort(lines)
    eq(#lines, 3)
    has(lines[1], "1   a.adoc  The Start  drafting  5 / 3,000")
    has(lines[2], "2   b.adoc  B ")
    has(lines[2], "(excluded)")
    has(lines[3], "f1  c.adoc")
    eq(vim.uv.fs_realpath(vim.api.nvim_buf_get_name(0)), vim.uv.fs_realpath(book .. "/a.adoc"))
  end },

  { "adds a note, as typed, about the current piece", function()
    write("_notes.adoc", "= Notes\n")
    vim.cmd.edit(vim.fn.fnameescape(book .. "/_notes.adoc"))
    local notes = vim.api.nvim_get_current_buf()
    vim.o.hidden = true
    edit("a.adoc")
    has(message([[Bart note -- "it's | here"  and % too]]), "Added a note about a.adoc")
    -- The notes file was open, so it's reloaded.
    wait("the reload", function()
      local text = table.concat(vim.api.nvim_buf_get_lines(notes, 0, -1, false), "\n")
      return text:find([[-- "it's | here"  and % too]], 1, true)
    end)
  end },

  { "finds the including piece whatever pieces are called", function()
    local manifest = book .. "/_book.toml"
    local before = table.concat(vim.fn.readfile(manifest), "\n") .. "\n"
    write("_book.toml", 'piece_word = "essay"\n' .. before)
    edit("scenes/s.adoc")
    local text = message("Bart note from an essay")
    write("_book.toml", before)
    has(text, "Added a note about b.adoc")
  end },

  { "adds a note about the piece that includes a file", function()
    edit("scenes/s.adoc")
    has(message("Bart note from here"), "Added a note about b.adoc")
  end },

  { "clears the current note, about a piece or the project", function()
    write("_notes.adoc", "== Next time\n\n* a.adoc: the quay\n* with Sam\n")
    local function notes()
      return table.concat(vim.fn.readfile(book .. "/_notes.adoc"), "\n")
    end
    edit("a.adoc")
    has(message("Bart note --done"), "Cleared the note about a.adoc")
    has(notes(), "* a.adoc: the quay")
    has(notes(), "* a.adoc: [")
    has(message("Bart note --done"), "a.adoc has no current note")
    has(message("Bart project note --done"), "Cleared the note about the project")
    has(message("Bart project note --done"), "The project has no current note")
    local before = notes()
    has(message("Bart note --done now"), "usage")
    has(message("Bart project note --done now"), "usage")
    eq(notes(), before)
  end },

  { "passes on bart's error for a note about something else", function()
    edit("stray.adoc")
    local text, level = message("Bart note hello")
    has(text, "is not a piece in Test Book")
    eq(level, vim.log.levels.ERROR)
  end },

  { "shows problems as diagnostics", function()
    write("a.adoc", "= A\n:status: odd\n\nWords.\n")
    vim.fn.delete(book .. "/c.adoc")
    edit("scenes/s.adoc")
    has(message("Bart check"), "errors")
    local got = {}
    for _, d in ipairs(vim.diagnostic.get(nil)) do
      eq({ d.lnum, d.source }, { d.code == "unknown-status" and 1 or 0, "bart" })
      got[d.code] = vim.fs.basename(vim.api.nvim_buf_get_name(d.bufnr)) .. ": " .. d.message
    end
    has(got["unknown-status"], "a.adoc: unknown status `odd`")
    has(got["unlisted-file"], "stray.adoc: ")
    has(got["missing-file"], "_book.toml: c.adoc: ")
    has(got["missing-notes"], "_book.toml: no notes file")
    eq(vim.fn.getqflist({ title = 1 }).title, "bart check")
    vim.cmd("cclose")

    -- Fixed: they go away.
    write("a.adoc", "Words.\n")
    write("c.adoc", "Words.\n")
    write("_notes.adoc", "= Notes\n")
    vim.fn.delete(book .. "/stray.adoc")
    edit("a.adoc")
    message("Bart check")
    eq(vim.tbl_filter(function(d)
      return d.severity == vim.diagnostic.severity.ERROR
    end, vim.diagnostic.get(nil)), {})
  end },

  { "puts a problem on its line, in the file it's in, once", function()
    write("a.adoc", "Words.\n\ninclude::nope.adoc[]\n")
    write("c.adoc", "include::scenes/s.adoc[]\n")
    write("scenes/s.adoc", "Four.\ninclude::gone.adoc[]\n")
    edit("a.adoc")
    message("Bart check")
    local got = {}
    for _, d in ipairs(vim.diagnostic.get(nil)) do
      if d.code == "broken-include" then
        table.insert(got, vim.fs.basename(vim.api.nvim_buf_get_name(d.bufnr)) .. ":" .. d.lnum + 1)
      end
    end
    table.sort(got)
    eq(got, { "a.adoc:3", "s.adoc:2" })
    vim.cmd("cclose")
  end },

  { "sets the status in the buffer, as one change", function()
    write("a.adoc", "= A\r\n:status: drafting\r\n\r\nWords.\r\n")
    edit("a.adoc")
    local function lines()
      return vim.api.nvim_buf_get_lines(0, 0, -1, false)
    end
    -- Unsaved text is kept, and so is the cursor's place in it.
    vim.api.nvim_buf_set_lines(0, 3, 4, false, { "Unsaved words.", "", "" })
    vim.api.nvim_win_set_cursor(0, { 4, 3 })
    -- Ends the change above, as typing the next command would.
    vim.cmd("let &undolevels = &undolevels")
    has(message("Bart status revision"), "Status set to revision")
    eq(lines(), { "= A", ":status: revision", "", "Unsaved words.", "", "" })
    eq(vim.api.nvim_win_get_cursor(0), { 4, 3 })
    eq(vim.fn.readfile(book .. "/a.adoc")[2], ":status: drafting")
    has(message("Bart status revision"), "already revision")
    vim.cmd("silent undo")
    eq(lines(), { "= A", ":status: drafting", "", "Unsaved words.", "", "" })
  end },

  { "adds a status to a piece without one", function()
    edit("a.adoc")
    message("Bart status done")
    eq(vim.api.nvim_buf_get_lines(0, 0, -1, false), { ":status: done", "", "One two three." })
  end },

  { "doesn't set a status over newer text", function()
    edit("a.adoc")
    messages = {}
    vim.cmd("Bart status done")
    vim.api.nvim_buf_set_lines(0, 0, -1, false, { "Typed." })
    wait("a message", function()
      return #messages > 0
    end)
    has(messages[1].text, "try again")
    eq(vim.api.nvim_buf_get_lines(0, 0, -1, false), { "Typed." })
  end },

  { "passes on bart's errors about a status", function()
    edit("a.adoc")
    has(message("Bart status odd"), "`odd` is not a status")
    eq(vim.bo.modified, false)
    edit("scenes/s.adoc")
    has(message("Bart status done"), "is not a piece in Test Book")
  end },

  { "completes the project's statuses, in order", function()
    edit("a.adoc")
    eq(vim.fn.getcompletion("Bart status ", "cmdline"), { "drafting", "revision", "done" })
    eq(vim.fn.getcompletion("Bart status d", "cmdline"), { "drafting", "done" })
    write("_book.toml", 'pieces = ["a.adoc"]\nstatuses = ["first draft", "first edit", "done"]\n')
    eq(vim.fn.getcompletion("Bart status first ", "cmdline"), { "draft", "edit" })
    vim.cmd.edit(vim.fn.fnameescape(tmp .. "/outside.adoc"))
    eq(vim.fn.getcompletion("Bart status ", "cmdline"), {})
  end },

  { "checks every project below a folder", function()
    vim.cmd.edit(vim.fn.fnameescape(tmp .. "/outside.adoc"))
    message("Bart check")
    local found = false
    for _, d in ipairs(vim.diagnostic.get(nil)) do
      local name = vim.api.nvim_buf_get_name(d.bufnr)
      found = found or name:find("/book" .. count .. "/stray.adoc", 1, true) ~= nil
    end
    assert(found, "no problem on this book's stray.adoc")
    vim.cmd("cclose")
  end },

  { "shows the project, and opens its files", function()
    write("_book.toml", 'type = "novel"\nstatus = "hold"\ndescription = "A house."\ntarget = 3000\n'
      .. 'pieces = ["a.adoc"]\n[front]\ntitle = "Test Book"\n')
    local long = ("words "):rep(40) .. "end"
    write("_notes.adoc", "= Notes\n\n== Next time\n\n* by hand\n* a.adoc: not this\n* [2026-12-28] " .. long .. "\n")
    edit("scenes/s.adoc")
    local function open()
      vim.cmd("Bart project")
      wait("the float", function()
        return vim.bo.filetype == "bart"
      end)
    end
    open()
    eq(vim.api.nvim_buf_get_lines(0, 0, -1, false), {
      "Test Book [hold]  novel",
      "1 piece · 3 / 3,000 words",
      "A house.",
      "",
      "2026-12-28  " .. long,
      "by hand",
    })
    -- Tall enough for the note that wraps.
    assert(vim.api.nvim_win_get_height(0) > 6)
    press("<CR>")
    has(vim.api.nvim_buf_get_name(0), "/_book.toml")
    open()
    vim.api.nvim_win_set_cursor(0, { 5, 0 })
    press("<CR>")
    has(vim.api.nvim_buf_get_name(0), "/_notes.adoc")
  end },

  { "changes the project's status, description and notes", function()
    edit("_book.toml")
    local manifest = vim.api.nvim_get_current_buf()
    has(message("Bart project status hold"), "Set status in ")
    wait("the reload", function()
      local text = table.concat(vim.api.nvim_buf_get_lines(manifest, 0, -1, false), "\n")
      return text:find('status = "hold"', 1, true)
    end)
    edit("a.adoc")
    has(message("Bart project status drafting"), "active, hold, review or done")
    has(message([[Bart project description -- A "house" | sea]]), "Set description in ")
    has(message("Bart project note -- with Sam"), "Added a note about the project")
    local function read(name)
      return table.concat(vim.fn.readfile(book .. "/" .. name), "\n")
    end
    has(read("_book.toml"), [[-- A "house" | sea]])
    has(read("_notes.adoc"), "] -- with Sam")

    -- Asks, starting from what's there. Emptied, it's cleared.
    local input, asked = vim.ui.input, nil
    vim.ui.input = function(opts, done)
      asked = opts.default
      done("")
    end
    message("Bart project description")
    vim.ui.input = input
    eq(asked, [[-- A "house" | sea]])
    has(read("_book.toml"), 'description = ""')
  end },

  { "picks a project, then a piece of it", function()
    write("_book.toml", 'pieces = ["a.adoc"]\nstatus = "review"\n[front]\ntitle = "Test Book"\n')
    write("_notes.adoc", "== Next time\n\n* [2026-12-28] with Sam\n")
    local shelf = tmp .. "/shelf" .. count
    vim.fn.mkdir(shelf .. "/other", "p")
    vim.fn.writefile({ "pieces = 3" }, shelf .. "/other/_book.toml")
    vim.fn.mkdir(shelf .. "/gone", "p")
    vim.fn.writefile({ "dead_letter = true", "pieces = []" }, shelf .. "/gone/_book.toml")
    assert(vim.uv.fs_rename(book, shelf .. "/mine"))
    local back = vim.fn.getcwd()
    vim.cmd.cd(vim.fn.fnameescape(shelf))
    local lines, select = nil, vim.ui.select
    vim.ui.select = function(items, opts, choose)
      lines = lines or vim.tbl_map(opts.format_item, items)
      choose(items[1])
    end
    local ok, err = pcall(function()
      vim.cmd("Bart projects")
      wait("the piece", function()
        return vim.api.nvim_buf_get_name(0):find("/mine/a.adoc", 1, true)
      end)
    end)
    vim.ui.select = select
    vim.cmd.cd(vim.fn.fnameescape(back))
    assert(ok, err)
    has(lines[1], "mine   Test Book  review  2026-12-28  with Sam")
    has(lines[2], "other  other      error ")
    eq(#lines, 2)
  end },

  { "says when there are only dead letters to check", function()
    local shelf = tmp .. "/shelf" .. count
    vim.fn.mkdir(shelf .. "/gone", "p")
    vim.fn.writefile({ "dead_letter = true", "pieces = []" }, shelf .. "/gone/_book.toml")
    vim.cmd.enew()
    local back = vim.fn.getcwd()
    vim.cmd.cd(vim.fn.fnameescape(shelf))
    local ok, said = pcall(message, "Bart check")
    vim.cmd.cd(vim.fn.fnameescape(back))
    assert(ok, said)
    has(said, "only dead letters in ")
  end },

  { "completes what can be done to a project", function()
    edit("a.adoc")
    eq(vim.fn.getcompletion("Bart project ", "cmdline"), { "description", "note", "status" })
    eq(vim.fn.getcompletion("Bart project status ", "cmdline"), { "active", "hold", "review", "done" })
    eq(vim.fn.getcompletion("Bart project status h", "cmdline"), { "hold" })
    eq(vim.fn.getcompletion("Bart project note ", "cmdline"), { "--done" })
    eq(vim.fn.getcompletion("Bart note ", "cmdline"), { "--done" })
    for _, bad in ipairs({ "project nope", "project note", "project status", "projects x" }) do
      has(message("Bart " .. bad), "usage")
    end
    vim.cmd.edit(vim.fn.fnameescape(tmp .. "/outside.adoc"))
    has(message("Bart project"), "is not inside a project")
  end },

  { "needs text for a note or status, and takes none for the rest", function()
    has(message("Bart note"), "usage")
    has(message("Bart status"), "usage")
    has(message("Bart todo now"), "usage")
  end },

  { "jots down an idea", function()
    local ideas = tmp .. "/ideas" .. count
    vim.fn.writefile({ ("ideas = '%s'"):format(ideas) }, vim.env.BART_CONFIG)
    edit("a.adoc")
    has(message("Bart idea Tide tables"), "tide-tables.adoc")
    eq(vim.fn.readfile(ideas .. "/tide-tables.adoc")[1], "= Tide tables")
    has(message("Bart idea Tide tables"), "already an idea")
    vim.cmd("Bart! idea list")
    wait("the new idea", function()
      return vim.api.nvim_buf_get_name(0):match("list%.adoc$") ~= nil
    end)
    vim.fn.delete(vim.env.BART_CONFIG)
  end },

  { "says when there's no ideas folder", function()
    local text, level = message("Bart idea Low water")
    has(text, "no ideas folder")
    eq(level, vim.log.levels.ERROR)
  end },

  { "completes subcommands", function()
    eq(vim.fn.getcompletion("Bart ", "cmdline"), {
      "check", "diff", "idea", "note", "pieces", "project", "projects", "status", "todo",
    })
    eq(vim.fn.getcompletion("Bart diff ", "cmdline"), {})
  end },
}

local failed = 0
for _, test in ipairs(tests) do
  local ok, err = xpcall(function()
    vim.cmd("silent! %bwipeout!")
    new_book()
    test[2]()
  end, debug.traceback)
  print((ok and "ok    " or "FAIL  ") .. test[1] .. (ok and "" or "\n" .. err))
  failed = failed + (ok and 0 or 1)
end
vim.fn.delete(tmp, "rf")
print(("%d of %d passed"):format(#tests - failed, #tests))
os.exit(failed == 0 and 0 or 1)
