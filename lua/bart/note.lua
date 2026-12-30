--- "Next time" notes.
local cli = require("bart.cli")

local M = {}

--- `:Bart note <text>`: adds a note about the current piece, or the first that includes this file.
---@param text string
function M.add(text)
  local path = cli.buffer_path(0)
  if not path then
    vim.notify("bart: this buffer isn't a file", vim.log.levels.ERROR)
    return
  end

  local function add(piece, fail)
    -- `--` lets a note start with a dash.
    cli.change(vim.fs.dirname(path), { "note", piece, "--", text }, fail)
  end

  local function report(err)
    vim.notify(err, vim.log.levels.ERROR)
  end
  add(path, function(err)
    require("bart.piece").parent(path, err, function(parent)
      if parent then
        add(parent, report)
      else
        report(err)
      end
    end)
  end)
end

return M
