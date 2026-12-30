--- The current piece's status.
local cli = require("bart.cli")

local M = {}

--- Replaces only the lines that differ, so that marks and the cursor stay put.
local function apply(buf, old, new)
  local first = 0
  while first < math.min(#old, #new) and old[first + 1] == new[first + 1] do
    first = first + 1
  end
  local last = 0
  while last < math.min(#old, #new) - first and old[#old - last] == new[#new - last] do
    last = last + 1
  end
  vim.api.nvim_buf_set_lines(buf, first, #old - last, true, vim.list_slice(new, first + 1, #new - last))
end

--- `:Bart status <value>`: sets the status in the buffer, as one change that can be undone. bart
--- edits the text, so its rules about metadata stay there. Nothing is saved.
---@param status string
function M.set(status)
  local buf = vim.api.nvim_get_current_buf()
  local path = cli.buffer_path(buf)
  if not path then
    vim.notify("bart: this buffer isn't a file", vim.log.levels.ERROR)
    return
  end
  if not vim.bo[buf].modifiable then
    vim.notify("bart: this buffer can't be changed", vim.log.levels.ERROR)
    return
  end
  local old = vim.api.nvim_buf_get_lines(buf, 0, -1, true)
  local tick = vim.api.nvim_buf_get_changedtick(buf)
  -- `=` lets a status start with a dash.
  local args = { "set", path, "--status=" .. status, "--stdin" }
  cli.run(vim.fs.dirname(path), args, function(result)
    if result.code ~= 0 then
      vim.notify(result.stderr, vim.log.levels.ERROR)
      return
    end
    -- Don't write over anything typed in the meantime.
    if not vim.api.nvim_buf_is_valid(buf) or vim.api.nvim_buf_get_changedtick(buf) ~= tick then
      vim.notify("bart: the text changed before the status was set; try again", vim.log.levels.WARN)
      return
    end
    local new = vim.split((result.stdout:gsub("\n$", "")), "\n", { plain = true })
    if vim.deep_equal(old, new) then
      vim.notify("The status is already " .. status .. ".")
      return
    end
    apply(buf, old, new)
    vim.notify("Status set to " .. status .. ". Save the file to keep it.")
  end, table.concat(old, "\n") .. "\n")
end

--- The project's statuses that start with `typed`, in its order.
---@param typed string
---@return string[]
function M.complete(typed)
  local report = cli.json_now(cli.current_dir(), { "status" })
  return vim.tbl_filter(function(status)
    return vim.startswith(status, typed)
  end, report and report.statuses or {})
end

return M
