if vim.g.loaded_bart then
  return
end
vim.g.loaded_bart = true

local subcommands = {
  diff = function(opts)
    local diff = require("bart.diff")
    if opts.bang then
      diff.show_project()
    else
      diff.show_file()
    end
  end,
  todo = function()
    require("bart.todo").show()
  end,
  project = function(_, text)
    return require("bart.project").run(text)
  end,
  projects = function()
    require("bart.project").pick()
  end,
  pieces = function()
    require("bart.pieces").show()
  end,
  idea = function(opts, text)
    require("bart.idea").add(text, opts.bang)
  end,
  note = function(_, text)
    if text == "--done" then
      require("bart.note").done()
    elseif text:match("^%-%-done%s") then
      return false
    else
      require("bart.note").add(text)
    end
  end,
  check = function()
    require("bart.check").show()
  end,
  status = function(_, text)
    require("bart.status").set(text)
  end,
}

-- These take the rest of the line, and need it. `project` can do without.
local takes_text = { note = true, status = true }

local function usage()
  vim.notify(
    "bart: usage: :Bart[!] diff, :Bart[!] idea [title], :Bart check|pieces|projects|todo, "
      .. ":Bart note <text>|--done, "
      .. ":Bart status <value>, or :Bart project [note <text>|--done|status <value>|description [text]]",
    vim.log.levels.ERROR
  )
end

vim.api.nvim_create_user_command("Bart", function(opts)
  local name = opts.fargs[1]
  local text = opts.args:match("^%s*%S+%s+(.-)%s*$") or ""
  local run = subcommands[name]
  local fits = name == "project" or name == "idea" or (text ~= "") == (takes_text[name] or false)
  -- Only `diff` and `idea` have a `!`.
  if not run or (opts.bang and name ~= "diff" and name ~= "idea") or not fits or run(opts, text) == false then
    usage()
  end
end, {
  nargs = "+",
  bang = true,
  desc = "Show what bart knows about this writing project",
  complete = function(lead, line, pos)
    line = line:sub(1, pos)
    for _, name in ipairs({ "note", "status", "project" }) do
      local typed = line:match("Bart%s+" .. name .. "%s+(.*)$")
      if typed then
        -- Only the last word is replaced, and a status can have several.
        return vim.tbl_map(function(choice)
          return choice:sub(#typed - #lead + 1)
        end, require("bart." .. name).complete(typed))
      end
    end
    -- Only the first argument is a subcommand.
    if line:match("Bart!?%s+%S+%s") then
      return {}
    end
    local names = vim.tbl_filter(function(name)
      return vim.startswith(name, lead)
    end, vim.tbl_keys(subcommands))
    table.sort(names)
    return names
  end,
})
