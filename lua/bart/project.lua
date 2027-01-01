--- The project as a whole: its status, description and dated notes.
local cli = require("bart.cli")

local M = {}

local function fail(err)
  vim.notify(err, vim.log.levels.ERROR)
end

--- The project's status. One that bart doesn't know is shown as the file has it.
local function status(project)
  return project.unknown_status and project.unknown_status .. "?" or project.status
end

--- `4 pieces · 52,310 / 90,000 words · +120 this week`
local function counts(project)
  local diff = require("bart.diff")
  local words = diff.thousands(project.words)
  if project.target then
    words = words .. " / " .. diff.thousands(project.target)
  end
  local parts = {
    ("%d %s"):format(project.pieces, project.piece_word[project.pieces == 1 and "one" or "many"]),
    words .. " words",
  }
  if project.words_this_week then
    table.insert(parts, diff.signed(project.words_this_week) .. " this week")
  end
  return table.concat(parts, " · ")
end

--- What the float shows, and which of its lines are notes. The newest note comes first.
---@return string[] lines, table<integer, boolean> noted
function M.lines(project, notes)
  local title = ("%s [%s]"):format(project.title, status(project))
  local lines = { title .. (project.type and "  " .. project.type or ""), counts(project) }
  if project.description then
    table.insert(lines, project.description)
  end
  table.insert(lines, "")
  if #notes == 0 then
    table.insert(lines, "No notes about the project yet.")
  end
  local noted = {}
  for i = #notes, 1, -1 do
    local note = notes[i]
    table.insert(lines, (note.date and note.date .. "  " or "") .. note.text)
    noted[#lines] = true
  end
  return lines, noted
end

--- `:Bart project`
local function show()
  local dir = cli.current_dir()
  -- This one fails outside a project, where `status` would list every project below.
  cli.json(dir, { "note", "--project" }, function(report, err)
    if not report then
      return fail(err)
    end
    cli.json(report.root, { "status" }, function(project, status_err)
      if not project then
        return fail(status_err)
      end
      local lines, noted = M.lines(project, report.notes)
      require("bart.float").open(lines, {
        title = " bart project ",
        wrap = true,
        on_enter = function(line)
          if noted[line] then
            return require("bart.piece").path(report.root, report.file)
          end
          return cli.manifest(report.root)
        end,
      })
    end)
  end)
end

local function set(key, value)
  -- `=` lets a value start with a dash.
  cli.change(cli.current_dir(), { "set", "--project", ("--%s=%s"):format(key, value) }, fail)
end

local actions = {
  note = function(text)
    if text == "" or text:match("^%-%-done%s") then
      return false
    end
    -- `--done` clears the current note.
    local rest = text == "--done" and { text } or { "--", text }
    cli.change(cli.current_dir(), vim.list_extend({ "note", "--project" }, rest), fail)
  end,
  status = function(text)
    if text == "" then
      return false
    end
    set("status", text)
  end,
  -- With no text, asks for it, starting from what's there.
  description = function(text)
    if text ~= "" then
      return set("description", text)
    end
    local dir = cli.current_dir()
    cli.json(dir, { "note", "--project" }, function(report, err)
      if not report then
        return fail(err)
      end
      cli.json(report.root, { "status" }, function(project, status_err)
        if not project then
          return fail(status_err)
        end
        local old = project.description or ""
        vim.ui.input({ prompt = project.title .. ": description: ", default = old }, function(new)
          -- nil is a cancel; nothing at all clears it.
          if new and vim.trim(new) ~= old then
            cli.change(report.root, { "set", "--project", "--description=" .. vim.trim(new) }, fail)
          end
        end)
      end)
    end)
  end,
}

--- `:Bart project [note|status|description] [text]`
---@param args string what comes after `project`
---@return boolean understood
function M.run(args)
  if args == "" then
    show()
    return true
  end
  local name, text = args:match("^(%S+)%s*(.*)$")
  return actions[name] ~= nil and actions[name](text) ~= false
end

--- What can follow `project ` when `typed` has been typed of it.
---@param typed string
---@return string[]
function M.complete(typed)
  local value = typed:match("^status%s+(.*)$")
  local choices, prefix = vim.tbl_keys(actions), ""
  local note = typed:match("^note%s+(.*)$")
  if note then
    return vim.tbl_map(function(choice)
      return "note " .. choice
    end, require("bart.note").complete(note))
  end
  if value then
    local report = cli.json_now(cli.current_dir(), { "status" })
    choices, prefix = report and report.project_statuses or {}, typed:sub(1, #typed - #value)
    typed = value
  else
    table.sort(choices)
  end
  return vim.tbl_map(function(choice)
    return prefix .. choice
  end, vim.tbl_filter(function(choice)
    return vim.startswith(choice, typed)
  end, choices))
end

--- `poetry/small-hours  Small Hours  review  2026-12-20  With Sam for a read.`, lined up.
local function project_lines(projects)
  local rows = vim.tbl_map(function(project)
    if project.error then
      return { project.path, project.title, "error", project.error }
    end
    local note = project.note
    local said = note and (note.date and note.date .. "  " or "") .. note.text
    return { project.path, project.title, status(project), said or project.description or "" }
  end, projects)
  return require("bart.pieces").align(rows)
end

--- `:Bart projects`: picks one of the projects below the current directory, then one of its pieces.
function M.pick()
  local dir = vim.fn.getcwd()
  cli.json(dir, { "status" }, function(report, err)
    if not report then
      return fail(err)
    end
    -- In a project, bart reports on that one.
    if not report.projects then
      return require("bart.pieces").show(report.root)
    end
    -- Dead letters stay out of sight here too.
    local projects = vim.tbl_filter(function(project)
      return not project.dead_letter
    end, report.projects)
    if #projects == 0 then
      local what = #report.projects > 0 and "only dead letters" or "no projects"
      vim.notify("bart: " .. what .. " in " .. dir, vim.log.levels.WARN)
      return
    end
    local lines, items = project_lines(projects), {}
    for n, project in ipairs(projects) do
      items[n] = { root = project.root, line = lines[n] }
    end
    vim.ui.select(items, {
      prompt = "Projects",
      kind = "bart_project",
      format_item = function(item)
        return item.line
      end,
    }, function(item)
      if item then
        require("bart.pieces").show(item.root)
      end
    end)
  end)
end

return M
