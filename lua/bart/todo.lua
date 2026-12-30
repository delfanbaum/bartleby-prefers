--- Open to-dos, in the quickfix list.
local cli = require("bart.cli")

local M = {}

--- Quickfix entries for bart's to-dos, in its order.
---@param root string the project, which bart's paths are relative to
---@param todos table[]
function M.items(root, todos)
  local items, seen = {}, {}
  for _, todo in ipairs(todos) do
    -- bart repeats a file that several pieces include, once for each.
    local key = todo.file .. "\n" .. todo.line
    if not seen[key] then
      seen[key] = true
      -- Files outside the project have full paths already.
      local inside = not vim.startswith(todo.file, "/")
      -- A numbered to-do is in the notes file, so say which piece it's about.
      local about = todo.number and todo.piece and todo.piece .. ": " or ""
      table.insert(items, {
        filename = inside and vim.fs.joinpath(root, todo.file) or todo.file,
        lnum = todo.line,
        text = about .. todo.text,
      })
    end
  end
  return items
end

--- `:Bart todo`
function M.show()
  local dir = cli.current_dir()
  cli.json(dir, { "todo" }, function(report, err, warnings)
    if not report then
      vim.notify(err, vim.log.levels.ERROR)
      return
    end
    if warnings then
      vim.notify(warnings, vim.log.levels.WARN)
    end
    if #report.todos == 0 then
      vim.notify("No open to-dos.")
      return
    end
    vim.fn.setqflist({}, " ", { title = "bart todo", items = M.items(report.root, report.todos) })
    vim.cmd("botright copen")
  end)
end

return M
