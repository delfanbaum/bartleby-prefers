--- "Next time" notes.
local cli = require("bart.cli")

local M = {}

--- bart exits with this when it wrote a copy because the file is open with unsaved changes.
local SIDE_FILE = 3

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
    cli.run(vim.fs.dirname(path), { "note", piece, "--", text }, function(result)
      if result.code == SIDE_FILE then
        vim.notify(result.stderr, vim.log.levels.WARN)
      elseif result.code ~= 0 then
        fail(result.stderr)
      else
        vim.notify(result.stdout)
        -- Picks up the change if the notes file is open here.
        vim.cmd.checktime()
      end
    end)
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
