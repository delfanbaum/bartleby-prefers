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
  pieces = function()
    require("bart.pieces").show()
  end,
  note = function(_, text)
    require("bart.note").add(text)
  end,
  check = function()
    require("bart.check").show()
  end,
  status = function(_, text)
    require("bart.status").set(text)
  end,
}

-- These take the rest of the line, and need it.
local takes_text = { note = true, status = true }

vim.api.nvim_create_user_command("Bart", function(opts)
  local name = opts.fargs[1]
  local text = opts.args:match("^%s*%S+%s+(.-)%s*$") or ""
  local run = subcommands[name]
  -- Only `diff` has a `!`.
  if not run or (opts.bang and name ~= "diff") or (text ~= "") ~= (takes_text[name] or false) then
    vim.notify(
      "bart: usage: :Bart[!] diff, :Bart check|pieces|todo, :Bart note <text>, or :Bart status <value>",
      vim.log.levels.ERROR
    )
    return
  end
  run(opts, text)
end, {
  nargs = "+",
  bang = true,
  desc = "Show what bart knows about this writing project",
  complete = function(lead, line, pos)
    line = line:sub(1, pos)
    local typed = line:match("Bart%s+status%s+(.*)$")
    if typed then
      -- Only the last word is replaced, and a status can have several.
      return vim.tbl_map(function(status)
        return status:sub(#typed - #lead + 1)
      end, require("bart.status").complete(typed))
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
