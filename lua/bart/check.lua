--- What `bart check` finds, as diagnostics.
local cli = require("bart.cli")

local M = {}

M.namespace = vim.api.nvim_create_namespace("bart")

local severities = {
  error = vim.diagnostic.severity.ERROR,
  note = vim.diagnostic.severity.INFO,
}

--- The project file in `root`.
local function manifest(root)
  for _, name in ipairs(require("bart").config.manifests) do
    local path = vim.fs.joinpath(root, name)
    if vim.uv.fs_stat(path) then
      return path
    end
  end
end

--- Diagnostics by file. A problem that bart gives no line for goes on the first.
---@return table<string, vim.Diagnostic.Set[]>
function M.diagnostics(projects)
  local by_file, seen = {}, {}
  for _, project in ipairs(projects) do
    local root = project.root
    for _, finding in ipairs(project.findings) do
      -- `file` can be one that the piece includes.
      local file = finding.file or finding.piece
      -- Files outside the project could have full paths already.
      local path = file and (vim.startswith(file, "/") and file or vim.fs.joinpath(root, file))
      local message = finding.message
      local line = finding.line or 1
      -- What isn't about a file that's there goes on the project file.
      if not path or not vim.uv.fs_stat(path) then
        path, line = manifest(root), 1
        message = finding.piece and finding.piece .. ": " .. message or message
      end
      -- A problem in a file that several pieces include is found once for each.
      local key = table.concat({ path or "", line, message }, "\n")
      if path and not seen[key] then
        seen[key] = true
        by_file[path] = by_file[path] or {}
        table.insert(by_file[path], {
          lnum = line - 1,
          col = 0,
          message = message,
          severity = severities[finding.severity] or vim.diagnostic.severity.WARN,
          source = "bart",
          code = finding.code,
        })
      end
    end
  end
  return by_file
end

local function plural(n, word)
  return ("%d %s%s"):format(n, word, n == 1 and "" or "s")
end

--- `:Bart check`
function M.show()
  local dir = cli.current_dir()
  cli.json(dir, { "check", "--no-input" }, function(report, err, warnings)
    if not report then
      vim.notify(err, vim.log.levels.ERROR)
      return
    end
    if warnings then
      vim.notify(warnings, vim.log.levels.WARN)
    end
    vim.diagnostic.reset(M.namespace)
    if #report.projects == 0 then
      vim.notify("bart: no projects in " .. dir, vim.log.levels.WARN)
      return
    end
    if report.errors + report.notes == 0 then
      vim.notify("No problems found.")
      return
    end
    for path, diagnostics in pairs(M.diagnostics(report.projects)) do
      -- Files that aren't open yet show theirs when they are.
      vim.diagnostic.set(M.namespace, vim.fn.bufadd(path), diagnostics)
    end
    vim.diagnostic.setqflist({ namespace = M.namespace, title = "bart check" })
    vim.notify(plural(report.errors, "error") .. ", " .. plural(report.notes, "note") .. ".")
  end)
end

return M
