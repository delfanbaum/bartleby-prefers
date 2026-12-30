--- A small read-only window in the middle of the screen.
local M = {}

---@param lines string[]
---@param opts { title: string, on_enter: fun(line: integer): string? } `on_enter` returns the
--- file to open, or nil to stay
function M.open(lines, opts)
  local origin = vim.api.nvim_get_current_win()
  local buf = vim.api.nvim_create_buf(false, true)
  vim.api.nvim_buf_set_lines(buf, 0, -1, false, lines)
  vim.bo[buf].modifiable = false
  vim.bo[buf].bufhidden = "wipe"
  vim.bo[buf].filetype = "bart"

  local width = vim.fn.strdisplaywidth(opts.title)
  for _, line in ipairs(lines) do
    width = math.max(width, vim.fn.strdisplaywidth(line))
  end
  width = math.max(1, math.min(width, vim.o.columns - 4))
  local height = math.max(1, math.min(#lines, vim.o.lines - 6))
  local win = vim.api.nvim_open_win(buf, true, {
    relative = "editor",
    row = math.max(0, math.floor((vim.o.lines - height) / 2) - 1),
    col = math.max(0, math.floor((vim.o.columns - width) / 2) - 1),
    width = width,
    height = height,
    style = "minimal",
    border = "rounded",
    title = opts.title,
  })
  vim.wo[win].cursorline = true
  vim.wo[win].wrap = false
  if #lines > 1 then
    vim.api.nvim_win_set_cursor(win, { 2, 0 })
  end

  local function close()
    if vim.api.nvim_win_is_valid(win) then
      vim.api.nvim_win_close(win, true)
    end
  end

  vim.keymap.set("n", "q", close, { buffer = buf, nowait = true, desc = "Close" })
  vim.keymap.set("n", "<CR>", function()
    local file = opts.on_enter(vim.api.nvim_win_get_cursor(win)[1])
    if not file then
      return
    end
    close()
    if vim.api.nvim_win_is_valid(origin) then
      vim.api.nvim_set_current_win(origin)
    end
    -- Fails if the buffer has unsaved changes and 'hidden' is off.
    local ok, err = pcall(vim.cmd.edit, { args = { file }, magic = { file = false, bar = false } })
    if not ok then
      vim.notify(err, vim.log.levels.ERROR)
    end
  end, { buffer = buf, nowait = true, desc = "Open the piece" })
  vim.api.nvim_create_autocmd("WinLeave", { buffer = buf, once = true, callback = close })
end

return M
