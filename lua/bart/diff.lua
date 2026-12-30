--- Word counts compared with the last git commit.
local cli = require("bart.cli")

local M = {}

---@class bart.PieceDiff
---@field file string relative to the project
---@field head integer? nil when absent or uncounted
---@field now integer?
---@field change integer? nil when either side couldn't be counted
---@field state string

---@class bart.FileDiff
---@field piece bart.PieceDiff
---@field included string? the file asked about, when `piece` is the one that includes it

local labels = {
  new = "new",
  removed = "removed",
  excluded = "excluded",
  ["newly-excluded"] = "newly excluded",
  ["newly-included"] = "newly included",
  matter = "front or back matter",
}

--- `1,200`
function M.thousands(n)
  local s = tostring(n):reverse():gsub("(%d%d%d)", "%1,"):reverse()
  return (s:gsub("^,", ""))
end

local thousands = M.thousands

--- `+1,200`, `-30` or `0`, as bart writes them.
function M.signed(n)
  if n == 0 then
    return "0"
  end
  return (n > 0 and "+" or "-") .. thousands(math.abs(n))
end

local signed = M.signed

local function words(n)
  return signed(n) .. (math.abs(n) == 1 and " word" or " words")
end

--- `-` for no piece on that side, `!` for one that couldn't be counted.
local function side(count, absent)
  if count then
    return thousands(count)
  end
  return absent and "-" or "!"
end

local function sides(piece)
  return side(piece.head, piece.state == "new"), side(piece.now, piece.state == "removed")
end

--- `01-arrival.adoc: 11 → 16 (+5)`
---@param diff bart.FileDiff
function M.line(diff)
  local piece = diff.piece
  local head, now = sides(piece)
  local notes = { piece.change and signed(piece.change) or "not counted" }
  if labels[piece.state] then
    table.insert(notes, labels[piece.state])
  end
  local line = ("%s: %s → %s (%s)"):format(piece.file, head, now, table.concat(notes, ", "))
  if diff.included then
    line = line .. ", which includes " .. diff.included
  end
  return line
end

--- The whole report as aligned lines, and the piece each line is about.
---@return string[] lines, table<integer, bart.PieceDiff> pieces
function M.table(report)
  if #report.pieces == 0 then
    return { "No word count changes since the last commit." }, {}
  end
  local rows = { { "file", "HEAD", "now", "change", "" } }
  for _, piece in ipairs(report.pieces) do
    local head, now = sides(piece)
    local change = piece.change and signed(piece.change) or "!"
    local label = labels[piece.state]
    table.insert(rows, { piece.file, head, now, change, label and "(" .. label .. ")" or "" })
  end
  local widths = { 0, 0, 0, 0, 0 }
  for _, row in ipairs(rows) do
    for i, cell in ipairs(row) do
      widths[i] = math.max(widths[i], vim.fn.strdisplaywidth(cell))
    end
  end
  local lines, pieces = {}, {}
  for n, row in ipairs(rows) do
    local cells = {}
    for i, cell in ipairs(row) do
      local pad = (" "):rep(widths[i] - vim.fn.strdisplaywidth(cell))
      -- Numbers line up on the right.
      cells[i] = (i >= 2 and i <= 4) and pad .. cell or cell .. pad
    end
    lines[n] = (table.concat(cells, "  "):gsub("%s+$", ""))
    pieces[n] = report.pieces[n - 1]
  end
  table.insert(lines, "")
  local caveat = report.complete and "" or " (not counting pieces marked !)"
  table.insert(lines, "total: " .. words(report.change) .. caveat)
  return lines, pieces
end

--- Compares one file. If it isn't a piece, compares the first piece that includes it.
---@param path string absolute
---@param done fun(diff: bart.FileDiff?, err: string?, warnings: string?)
function M.file(path, done)
  local dir = vim.fs.dirname(path)

  local function compare(name, included, fail)
    cli.json(dir, { "diff", name }, function(report, err, warnings)
      if not report then
        return fail(err)
      end
      local piece = report.pieces[1]
      if not piece then
        return done(nil, "bart: nothing to compare for " .. vim.fs.basename(path))
      end
      done({ piece = piece, included = included }, nil, warnings)
    end)
  end

  compare(path, nil, function(err)
    require("bart.piece").parent(path, err, function(parent, included)
      if not parent then
        return done(nil, err)
      end
      compare(parent, included, function(parent_err)
        done(nil, parent_err)
      end)
    end)
  end)
end

-- The cache -------------------------------------------------------------------------------------

--- By buffer. `run` numbers the requests, so that a slow old answer can't replace a newer one.
---@type table<integer, { run: integer, diff: bart.FileDiff? }>
local cache = {}

local function fetch(buf, path, done)
  local entry = cache[buf] or { run = 0 }
  cache[buf] = entry
  entry.run = entry.run + 1
  local run = entry.run
  M.file(path, function(diff, err, warnings)
    if cache[buf] == entry and entry.run == run then
      entry.diff = diff
      vim.cmd.redrawstatus({ bang = true })
    end
    if done then
      done(diff, err, warnings)
    end
  end)
end

--- Counts again in the background. Quiet, and starts nothing outside a project.
local function refresh(buf)
  if not vim.api.nvim_buf_is_valid(buf) then
    return
  end
  local path = cli.buffer_path(buf)
  if path and cli.root(vim.fs.dirname(path)) then
    fetch(buf, path)
  else
    cache[buf] = { run = 0 }
  end
end

local watching = false

--- Started by the first `statusline()`, so that nobody else pays for it.
local function watch()
  if watching then
    return
  end
  watching = true
  local group = vim.api.nvim_create_augroup("bart", {})
  vim.api.nvim_create_autocmd({ "BufReadPost", "BufWritePost", "BufFilePost" }, {
    group = group,
    callback = function(args)
      refresh(args.buf)
    end,
  })
  vim.api.nvim_create_autocmd("BufWipeout", {
    group = group,
    callback = function(args)
      cache[args.buf] = nil
    end,
  })
end

--- See `require("bart").statusline`. A `*` means there are unsaved changes it doesn't count.
function M.statusline(buf)
  if not buf or buf == 0 then
    buf = vim.api.nvim_get_current_buf()
  end
  watch()
  local entry = cache[buf]
  if not entry then
    cache[buf] = { run = 0 }
    vim.schedule(function()
      refresh(buf)
    end)
    return ""
  end
  local change = entry.diff and entry.diff.piece.change
  if not change then
    return ""
  end
  return words(change) .. (vim.bo[buf].modified and "*" or "")
end

-- Commands --------------------------------------------------------------------------------------

local function warn(warnings)
  if warnings then
    vim.notify(warnings, vim.log.levels.WARN)
  end
end

--- `:Bart diff`
function M.show_file()
  local buf = vim.api.nvim_get_current_buf()
  local path = cli.buffer_path(buf)
  if not path then
    vim.notify("bart: this buffer isn't a file", vim.log.levels.ERROR)
    return
  end
  fetch(buf, path, function(diff, err, warnings)
    if not diff then
      vim.notify(err, vim.log.levels.ERROR)
      return
    end
    warn(warnings)
    local stale = vim.api.nvim_buf_is_valid(buf) and vim.bo[buf].modified
    vim.notify(M.line(diff) .. (stale and " [as last saved]" or ""))
  end)
end

--- `:Bart! diff`
function M.show_project()
  local dir = cli.current_dir()
  cli.json(dir, { "diff" }, function(report, err, warnings)
    if not report then
      vim.notify(err, vim.log.levels.ERROR)
      return
    end
    warn(warnings)
    local lines, pieces = M.table(report)
    require("bart.float").open(lines, {
      title = " bart diff ",
      on_enter = function(line)
        local piece = pieces[line]
        if not piece then
          return nil
        end
        return require("bart.piece").path(report.root, piece.file)
      end,
    })
  end)
end

return M
