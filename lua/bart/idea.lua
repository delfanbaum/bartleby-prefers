--- Jotting down ideas.
local cli = require("bart.cli")

local M = {}

local function create(title, open)
  -- A new buffer's folder may not be there yet.
  local dir = cli.current_dir()
  if vim.fn.isdirectory(dir) == 0 then
    dir = vim.fn.getcwd()
  end
  -- `--` lets a title start with a dash, or be a word like `list`.
  cli.run(dir, { "idea", "--json", "--", title }, function(result)
    if result.code ~= 0 then
      vim.notify(result.stderr, vim.log.levels.ERROR)
      return
    end
    local path = vim.json.decode(result.stdout).path
    if open then
      vim.cmd.split(vim.fn.fnameescape(path))
      -- Ready for the first words.
      vim.cmd("normal! G")
    else
      vim.notify("Created " .. path)
    end
  end)
end

--- `:Bart idea [title]`: jots down an idea, asking for the title if there's none. With `!`, opens
--- it in a split.
---@param title string
---@param open boolean
function M.add(title, open)
  if title ~= "" then
    return create(title, open)
  end
  vim.ui.input({ prompt = "Idea: " }, function(typed)
    typed = vim.trim(typed or "")
    if typed ~= "" then
      create(typed, open)
    end
  end)
end

return M
