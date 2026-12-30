--- Runs bart and reads its JSON.
local M = {}

--- The file in a buffer, or nil if it doesn't hold one.
function M.buffer_path(buf)
  local name = vim.api.nvim_buf_get_name(buf)
  if name == "" or vim.bo[buf].buftype ~= "" or name:match("^%a[%w+.-]*://") then
    return nil
  end
  return vim.fs.normalize(vim.fn.fnamemodify(name, ":p"))
end

--- The folder to ask about: the current file's, or else the current directory.
function M.current_dir()
  local path = M.buffer_path(0)
  return path and vim.fs.dirname(path) or vim.fn.getcwd()
end

--- The project a folder is in: the nearest one above, as bart finds it.
---@param dir string
---@return string?
function M.root(dir)
  local found = vim.fs.find(require("bart").config.manifests, {
    path = dir,
    upward = true,
    type = "file",
    limit = 1,
  })
  return found[1] and vim.fs.dirname(found[1])
end

--- The project file in `root`.
---@param root string
---@return string?
function M.manifest(root)
  for _, name in ipairs(require("bart").config.manifests) do
    local path = vim.fs.joinpath(root, name)
    if vim.uv.fs_stat(path) then
      return path
    end
  end
end

--- Runs `bart -C <dir> <args>` without blocking. `done` is called on the main loop with the exit
--- code and the output. If it failed, `stderr` always says something. The output is trimmed, unless
--- there's `input`: then it's a file's text, and is passed on exactly.
---@param dir string
---@param args string[]
---@param done fun(result: { code: integer, stdout: string, stderr: string })
---@param input string? for bart's stdin
function M.run(dir, args, done, input)
  local command = require("bart").config.command
  local finish = vim.schedule_wrap(function(result)
    local stderr = vim.trim(result.stderr or "")
    if result.code ~= 0 and stderr == "" then
      stderr = "bart: exited with code " .. result.code
    end
    local stdout = result.stdout or ""
    done({ code = result.code, stdout = input and stdout or vim.trim(stdout), stderr = stderr })
  end)

  -- vim.system throws if the program can't be started.
  local cmd = vim.list_extend({ command, "-C", dir }, args)
  local ok, err = pcall(vim.system, cmd, { text = not input, stdin = input }, finish)
  if not ok then
    vim.schedule(function()
      done({ code = -1, stdout = "", stderr = ("bart: cannot run `%s`: %s"):format(command, err) })
    end)
  end
end

--- bart exits with this when it wrote a copy because the file is open with unsaved changes.
local SIDE_FILE = 3

--- Runs a command that changes a file, and says what it did. `fail` gets the error if it didn't.
---@param dir string
---@param args string[]
---@param fail fun(err: string)
function M.change(dir, args, fail)
  M.run(dir, args, function(result)
    if result.code == SIDE_FILE then
      vim.notify(result.stderr, vim.log.levels.WARN)
    elseif result.code ~= 0 then
      fail(result.stderr)
    else
      vim.notify(result.stdout)
      -- Picks up the change if the file is open here.
      vim.cmd.checktime()
    end
  end)
end

local function decode(text)
  local ok, report = pcall(vim.json.decode, text, { luanil = { object = true, array = true } })
  return ok and type(report) == "table" and report or nil
end

--- Runs a command with `--json` and waits for it, but not for long. For completion, which can't be
--- asynchronous. Quiet: nil if anything goes wrong.
---@param dir string
---@param args string[]
---@return table?
function M.json_now(dir, args)
  local cmd = vim.list_extend({ require("bart").config.command, "-C", dir }, args)
  table.insert(cmd, "--json")
  local ok, job = pcall(vim.system, cmd, { text = true })
  local result = ok and job:wait(1000)
  return result and result.code == 0 and decode(result.stdout) or nil
end

--- Runs a command with `--json`. `done` gets the decoded report, or nil and an error. Warnings
--- from a run that worked come third.
---@param dir string
---@param args string[]
---@param done fun(report: table?, err: string?, warnings: string?)
function M.json(dir, args, done)
  M.run(dir, vim.list_extend(vim.list_slice(args), { "--json" }), function(result)
    -- `bart check` exits with 1 when it finds errors, but still prints its report.
    if result.code ~= 0 and result.stdout == "" then
      return done(nil, result.stderr)
    end
    local report = decode(result.stdout)
    if not report then
      return done(nil, "bart: could not read the output of `bart " .. args[1] .. " --json`")
    end
    done(report, nil, result.code == 0 and result.stderr ~= "" and result.stderr or nil)
  end)
end

return M
