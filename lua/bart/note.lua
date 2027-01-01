--- "Next time" notes.
local cli = require("bart.cli")

local M = {}

--- Runs `bart note` about the current piece, or the first that includes this file.
---@param rest string[] what follows the piece
local function about_current(rest)
  local path = cli.buffer_path(0)
  if not path then
    vim.notify("bart: this buffer isn't a file", vim.log.levels.ERROR)
    return
  end

  local function run(piece, fail)
    cli.change(vim.fs.dirname(path), vim.list_extend({ "note", piece }, rest), fail)
  end

  local function report(err)
    vim.notify(err, vim.log.levels.ERROR)
  end
  run(path, function(err)
    require("bart.piece").parent(path, err, function(parent)
      if parent then
        run(parent, report)
      else
        report(err)
      end
    end)
  end)
end

--- `:Bart note <text>`
---@param text string
function M.add(text)
  -- `--` lets a note start with a dash.
  about_current({ "--", text })
end

--- `:Bart note --done`: clears the current note, and keeps the earlier ones.
function M.done()
  about_current({ "--done" })
end

--- What can follow `note ` when `typed` has been typed of it.
---@param typed string
---@return string[]
function M.complete(typed)
  return vim.startswith("--done", typed) and { "--done" } or {}
end

return M
