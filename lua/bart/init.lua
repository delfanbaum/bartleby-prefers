local M = {}

M.config = {
  -- The bart program: a name on your PATH, or a full path.
  command = "bart",
  -- Names a project file can have. Match `manifests` in bart's own config if you changed it.
  manifests = { "_book.toml", "_project.toml" },
}

--- Optional. Changes the defaults above.
function M.setup(opts)
  M.config = vim.tbl_extend("force", M.config, opts or {})
end

--- Words changed since the last commit in a buffer's file, like `+5 words`, or "" if there's
--- nothing to say. Never waits: the count is fetched in the background.
---@param buf integer? the current buffer by default
---@return string
function M.statusline(buf)
  return require("bart.diff").statusline(buf)
end

return M
