-- Room feed source: another OpenTabula device's bookings, for an overview display. It reads
-- the other device's local feed, ADDRESS/feed.json, which is served while its server mode
-- is on. Setting url (room-feed.json): the app's address there, such as
-- http://meetingroom.local/apps/bookings. Kind bookings/1, as sources/bookings.lua, so
-- the room widget draws it; stale (true when the last fetch failed) and error.
-- Try it: opentabula-emu fetch layouts/sources/room-feed.lua
--   --set url=http://meetingroom.local/apps/bookings
--   --http http://meetingroom.local/apps/bookings/feed.json=tests/fixtures/room-feed.json

local json = require("json/1")
local time = require("time/1")

local function fail(why)
  if data.get("bookings") then data.set("stale", true) end
  data.set("error", why)
end

local function clock(text)
  local h, m = tostring(text):match("^(%d%d):(%d%d)$")
  return h and tonumber(h) < 24 and tonumber(m) < 60
end

local function line(text, max)
  return type(text) == "string" and #text <= max and not text:find("%c")
end

function fetch(ctx)
  local base = ctx.settings.url:gsub("/+$", "")
  if base == "" then
    data.set("error", "set the room address")
    return
  end
  local status, body = http.get(base .. "/feed.json")
  if status ~= 200 then
    fail(status == 503 and "the room is not serving" or status and ("HTTP " .. status) or "no answer")
    return
  end
  local feed = json.decode(body)
  if type(feed) ~= "table" then
    fail("not a feed")
    return
  end
  -- The feed comes from the network: only well-formed bookings are kept.
  local list = {}
  for _, b in ipairs(type(feed.bookings) == "table" and feed.bookings or {}) do
    if #list < 40 and type(b) == "table" and line(b.title, 40) and line(b.day, 10) and time.weekday(b.day)
      and clock(b.start) and clock(b.till) then
      list[#list + 1] = { id = tonumber(b.id) or #list + 1, title = b.title, day = b.day, start = b.start, till = b.till }
    end
  end
  data.set("bookings", list)
  data.set("note", line(feed.note, 120) and feed.note or nil)
  data.set("updated", ctx.time("%Y-%m-%d %H:%M"))
  data.set("stale", false)
  data.set("error", nil)
end
