--- A picker for the project's pieces.
local cli = require("bart.cli")

local M = {}

--- `16 / 3,000`, or `!` for a piece that couldn't be counted.
local function count(piece)
  local thousands = require("bart.diff").thousands
  local words = piece.words and thousands(piece.words) or "!"
  return piece.target and words .. " / " .. thousands(piece.target) or words
end

--- Each row as one line, with its columns lined up.
---@param rows string[][]
---@return string[]
function M.align(rows)
  local widths = {}
  for _, row in ipairs(rows) do
    for i, cell in ipairs(row) do
      widths[i] = math.max(widths[i] or 0, vim.fn.strdisplaywidth(cell))
    end
  end
  return vim.tbl_map(function(row)
    for i = 1, #row - 1 do
      row[i] = row[i] .. (" "):rep(widths[i] - vim.fn.strdisplaywidth(row[i]))
    end
    return table.concat(row, "  ")
  end, rows)
end

--- One aligned line for each piece, numbered as bart does: f1 and b1 are front and back matter.
---@param pieces table[]
---@return string[]
function M.lines(pieces)
  local prefix, seen = { front = "f", back = "b" }, {}
  local rows = {}
  for n, piece in ipairs(pieces) do
    seen[piece.part] = (seen[piece.part] or 0) + 1
    rows[n] = {
      (prefix[piece.part] or "") .. seen[piece.part],
      piece.file,
      piece.title,
      -- A status the project doesn't have counts as the first one. Show what the file says.
      piece.unknown_status and piece.unknown_status .. "?" or piece.status,
      count(piece) .. (piece.excluded and " (excluded)" or ""),
    }
  end
  return M.align(rows)
end

--- `:Bart pieces`
---@param dir string? a folder in the project, the current one by default
function M.show(dir)
  dir = dir or cli.current_dir()
  cli.json(dir, { "list" }, function(report, err, warnings)
    if not report then
      vim.notify(err, vim.log.levels.ERROR)
      return
    end
    if warnings then
      vim.notify(warnings, vim.log.levels.WARN)
    end
    if #report.pieces == 0 then
      vim.notify("No " .. report.piece_word.many .. " in " .. report.title .. ".")
      return
    end
    local lines, items = M.lines(report.pieces), {}
    for n, piece in ipairs(report.pieces) do
      items[n] = { file = piece.file, line = lines[n] }
    end
    vim.ui.select(items, {
      prompt = report.title,
      kind = "bart_piece",
      format_item = function(item)
        return item.line
      end,
    }, function(item)
      if item then
        require("bart.piece").open(report.root, item.file)
      end
    end)
  end)
end

return M
