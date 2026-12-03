-- Sticky note source: a page app. Someone leaves a short note from a phone, on a page the
-- device serves at /apps/ID/; the display draws it with the sticky widget.
-- It has no fetch: it runs only when a page is asked for. Its data set (kind note/1):
-- text (the note, or absent), updated ("YYYY-MM-DD HH:MM", absent while the clock is not set).
-- Try it: opentabula-emu serve layouts/preview/sticky.json

local html = require("html")
local time = require("time/1")

local MAX_NOTE = 200

-- Text a person typed: trimmed, runs of white space (line breaks too) made one space.
local function clean(text)
  return (tostring(text or ""):gsub("%s+", " "):match("^%s*(.-)%s*$"))
end

local function page(req, problem)
  local note = data.get("text")
  local out = { "<h1>Sticky note</h1>" }
  if problem then out[#out + 1] = '<p class="error">' .. html.esc(problem) .. "</p>" end
  if note then
    out[#out + 1] = "<p>On the display now:</p><blockquote>" .. html.esc(note) .. "</blockquote>"
    local when = data.get("updated")
    if when then out[#out + 1] = '<p class="muted">Left ' .. html.esc(when) .. "</p>" end
  else
    out[#out + 1] = '<p class="muted">No note is shown.</p>'
  end
  out[#out + 1] = html.post(req, "/note",
    html.field("text", "New note", { value = note, maxlength = MAX_NOTE, required = true })
      .. "<p><button>Show it</button></p>")
  if note then
    out[#out + 1] = html.post(req, "/clear", '<p><button class="plain">Take it down</button></p>')
  end
  return { html = table.concat(out) }
end

local function refuse(req, status, why)
  local answer = page(req, why)
  answer.status = status
  return answer
end

function handle(req, ctx)
  if req.path == "/" and req.method == "GET" then return page(req) end
  if req.method ~= "POST" then return { status = 404, html = "<h1>Not found</h1>" } end

  if req.path == "/note" then
    local note = clean(req.form.text)
    if note == "" then return refuse(req, 422, "Write something first.") end
    if #note > MAX_NOTE then return refuse(req, 422, "The note is at most " .. MAX_NOTE .. " characters.") end
    data.set("text", note)
    -- The clock may not be set yet: the note is still taken, just without a time.
    data.set("updated", time.today() and time.format(time.now(), "%Y-%m-%d %H:%M") or nil)
    return { redirect = "/" }
  end

  if req.path == "/clear" then
    data.set("text", nil)
    data.set("updated", nil)
    return { redirect = "/" }
  end

  return { status = 404, html = "<h1>Not found</h1>" }
end
