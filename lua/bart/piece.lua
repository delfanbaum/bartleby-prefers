--- Finding and opening pieces.
local cli = require("bart.cli")

local M = {}

--- Opens a piece in the current window.
---@param root string the project
---@param file string the piece, as bart lists it
function M.open(root, file)
  local path = M.path(root, file)
  if not path then
    return
  end
  -- Fails if the buffer has unsaved changes and 'hidden' is off.
  local ok, err = pcall(vim.cmd.edit, { args = { path }, magic = { file = false, bar = false } })
  if not ok then
    vim.notify(err, vim.log.levels.ERROR)
  end
end

--- The full path of a piece. Says so, and returns nil, if there's no such file.
---@return string?
function M.path(root, file)
  local path = vim.fs.joinpath(root, file)
  if vim.uv.fs_stat(path) then
    return path
  end
  vim.notify("bart: cannot find " .. file, vim.log.levels.WARN)
end

--- After bart said that `path` is not a piece (in `err`), finds the first piece that includes it.
---@param path string absolute
---@param err string
---@param done fun(parent: string?, included: string?) the piece's full path, and `path` as bart
--- lists it; nil if there's no such piece, or `err` is about something else
function M.parent(path, err, done)
  local real = vim.uv.fs_realpath(path)
  -- A project can have its own word for a piece.
  if not real or not err:find("is not an? .- in ") then
    return done()
  end
  cli.json(vim.fs.dirname(path), { "list" }, function(list)
    for _, piece in ipairs(list and list.pieces or {}) do
      for _, file in ipairs(piece.includes or {}) do
        if vim.uv.fs_realpath(vim.fs.joinpath(list.root, file)) == real then
          return done(vim.fs.joinpath(list.root, piece.file), file)
        end
      end
    end
    done()
  end)
end

return M
