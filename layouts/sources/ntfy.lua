-- ntfy source: the latest messages of an ntfy topic (ntfy.sh or your own server), shaped like
-- a feed, so the headlines and latest widgets show them. Kind feed-items/1: title (the
-- message's title, or its first words), link (empty), date, summary (the message); updated;
-- error (the earlier items stay). The topic name is the only secret of a public topic: keep it
-- long and do not publish a scene that names it.
-- Setting: url, the topic's address (its host is the one this source may contact), count.
-- It polls: GET URL/json?poll=1&since=12h answers one JSON message per line.
-- Try it without a network: opentabula-emu fetch layouts/sources/ntfy.lua
--   --set url=https://ntfy.example.com/house --http "https://ntfy.example.com/house/json?poll=1&since=12h=tests/fixtures/ntfy.ndjson"

local json = require("json/1")
local time = require("time/1")

local MAX_LINES = 200 -- of the answer; a busy topic is not read to the end

local function plain(s)
  return (tostring(s):gsub("%s+", " "):match("^%s*(.-)%s*$"))
end

local function shorten(s, characters)
  if utf8.len(s) == nil or utf8.len(s) <= characters then return s end
  return s:sub(1, utf8.offset(s, characters) - 1):gsub("%s+%S*$", "") .. "…"
end

function fetch(ctx)
  local url = ctx.settings.url
  if url == "" then
    data.set("error", "set the topic address")
    return
  end
  local status, body = http.get(url:gsub("/+$", "") .. "/json?poll=1&since=12h", { Accept = "application/x-ndjson" })
  if status ~= 200 then
    data.set("error", status and ("HTTP " .. status) or body)
    return
  end
  local messages, lines = {}, 0
  for row in body:gmatch("[^\n]+") do
    lines = lines + 1
    if lines > MAX_LINES then break end
    local m = json.decode(row)
    -- Only messages: ntfy also sends "open" and "keepalive" events.
    if type(m) == "table" and m.event == "message" and type(m.message) == "string" then
      messages[#messages + 1] = m
    end
  end
  if lines > 0 and #messages == 0 and not body:find('"event"', 1, true) then
    data.set("error", "not an ntfy topic")
    return
  end
  -- Newest first.
  table.sort(messages, function(a, b) return (tonumber(a.time) or 0) > (tonumber(b.time) or 0) end)
  local items = {}
  for i = 1, math.min(#messages, ctx.settings.count) do
    local m = messages[i]
    local text = shorten(plain(m.message), 240)
    local title = type(m.title) == "string" and plain(m.title) or ""
    local seconds = math.type(m.time) == "integer" and m.time or nil
    items[i] = {
      title = shorten(title ~= "" and title or text, title ~= "" and 160 or 80),
      link = "",
      date = seconds and time.date(seconds) or "",
      summary = title ~= "" and text or "",
    }
  end
  local same = json.encode(items) == json.encode(data.get("items") or {})
  data.set("title", "ntfy")
  data.set("items", items)
  if not same then data.set("updated", ctx.time("%Y-%m-%d %H:%M")) end
  data.set("error", nil)
end
