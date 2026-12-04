-- Bookings source: a page app. People book a room from a phone, on a page the device
-- serves at /apps/ID/; the display draws the result with the room widget.
-- It has no fetch: it runs only when a page is asked for. Its data set (kind
-- bookings/1): bookings (a list of id, title, day, start, till: "YYYY-MM-DD", "HH:MM"),
-- note (a sticky note), updated. _next (the next id) is private: widgets never see it.
-- GET /feed.ics gives the bookings as a calendar (local times, no zone) to subscribe to;
-- the host serves the data set as /feed.json, which sources/room-feed.lua reads on
-- another device.
-- Setting: max_minutes (bookings.json). Try it: opentabula-emu serve layouts/preview/room.json

local html = require("html")
local time = require("time/1")

local MAX_BOOKINGS = 40
local MAX_TITLE = 40
local MAX_NOTE = 120

-- "HH:MM" as minutes since midnight, or nil.
local function minutes(text)
  local h, m = tostring(text or ""):match("^(%d%d):(%d%d)$")
  h, m = tonumber(h), tonumber(m)
  if not h or h > 23 or m > 59 then return nil end
  return h * 60 + m
end

local function hhmm(total)
  return string.format("%02d:%02d", total // 60, total % 60)
end

-- One-line text a person typed: trimmed, with no line breaks.
local function line(text)
  return (tostring(text or ""):gsub("[\r\n\t]+", " "):match("^%s*(.-)%s*$"))
end

local function sorted(list)
  table.sort(list, function(a, b)
    if a.day ~= b.day then return a.day < b.day end
    return a.start < b.start
  end)
  return list
end

local function save(list)
  data.set("bookings", sorted(list))
  data.set("updated", time.format(time.now(), "%Y-%m-%d %H:%M"))
end

-- Text as iCalendar writes it.
local function ics_text(text)
  return (tostring(text):gsub("[\\;,]", "\\%0"):gsub("[\r\n]+", " "))
end

local function calendar(list)
  local out = { "BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//OpenTabula//Bookings//EN" }
  for _, b in ipairs(list) do
    local day = b.day:gsub("-", "")
    local from, till = day .. "T" .. b.start:gsub(":", "") .. "00", day .. "T" .. b.till:gsub(":", "") .. "00"
    for _, l in ipairs({
      "BEGIN:VEVENT",
      "UID:booking-" .. b.id .. "-" .. day .. "@opentabula",
      "DTSTAMP:" .. from .. "Z", -- required; the device does not keep when it was booked
      "DTSTART:" .. from,
      "DTEND:" .. till,
      "SUMMARY:" .. ics_text(b.title),
      "END:VEVENT",
    }) do
      out[#out + 1] = l
    end
  end
  out[#out + 1] = "END:VCALENDAR"
  return table.concat(out, "\r\n") .. "\r\n"
end

local function page(req, ctx, today, problem)
  local list = data.get("bookings") or {}
  local out = { "<h1>Meeting room</h1>" }
  if problem then out[#out + 1] = '<p class="error">' .. html.esc(problem) .. "</p>" end
  out[#out + 1] = "<h2>Bookings</h2>"
  if #list == 0 then out[#out + 1] = '<p class="muted">Nothing booked.</p>' end
  out[#out + 1] = "<ul>"
  for _, b in ipairs(list) do
    local when = (b.day == today) and "Today" or (time.weekday(b.day) .. " " .. b.day)
    out[#out + 1] = "<li><b>" .. html.esc(b.title) .. "</b> · " .. html.esc(when) .. " " .. b.start .. "–" .. b.till
      .. " " .. html.post(req, "/cancel", '<button class="plain">Cancel</button>', { { "id", b.id } }) .. "</li>"
  end
  out[#out + 1] = "</ul><h2>Book the room</h2>"
  out[#out + 1] = html.post(req, "/book",
    html.field("title", "What for", { maxlength = MAX_TITLE, required = true })
      .. html.field("day", "Day", { type = "date", value = today, required = true })
      .. html.field("start", "From", { type = "time", required = true })
      .. html.field("till", "Until", { type = "time", required = true })
      .. "<p><button>Book</button></p>")
  out[#out + 1] = "<h2>Sticky note</h2>"
  out[#out + 1] = html.post(req, "/note",
    html.field("note", "Shown on the display", { value = data.get("note"), maxlength = MAX_NOTE })
      .. "<p><button>Save note</button></p>")
  out[#out + 1] = '<p class="muted"><a href="' .. html.esc(req.base) .. '/feed.ics">Calendar feed</a></p>'
  return { html = table.concat(out) }
end

local function refuse(req, ctx, today, status, why)
  local answer = page(req, ctx, today, why)
  answer.status = status
  return answer
end

function handle(req, ctx)
  if req.path == "/feed.ics" and req.method == "GET" then
    return { ics = calendar(data.get("bookings") or {}) }
  end
  local today = time.today()
  if not today then
    return { status = 409, html = '<h1>Meeting room</h1><p class="error">The device clock is not set yet, so it cannot take bookings.</p>' }
  end
  if req.path == "/" and req.method == "GET" then return page(req, ctx, today) end
  if req.method ~= "POST" then return { status = 404, html = "<h1>Not found</h1>" } end

  local list = data.get("bookings") or {}

  if req.path == "/book" then
    local title, day = line(req.form.title), req.form.day
    local from, till = minutes(req.form.start), minutes(req.form.till)
    if title == "" or #title > MAX_TITLE then return refuse(req, ctx, today, 422, "Give the booking a short name.") end
    if not time.weekday(day or "") then return refuse(req, ctx, today, 422, "Pick a day.") end
    if day < today then return refuse(req, ctx, today, 422, "That day has passed.") end
    if not from or not till or till <= from then return refuse(req, ctx, today, 422, "The end must be after the start.") end
    if till - from > ctx.settings.max_minutes then
      return refuse(req, ctx, today, 422, "A booking is at most " .. ctx.settings.max_minutes .. " minutes.")
    end
    for _, b in ipairs(list) do
      if b.day == day and from < minutes(b.till) and minutes(b.start) < till then
        return refuse(req, ctx, today, 409, "That overlaps " .. b.title .. " (" .. b.start .. "–" .. b.till .. ").")
      end
    end
    if #list >= MAX_BOOKINGS then return refuse(req, ctx, today, 409, "The room is fully booked up: cancel one first.") end
    -- Drop what is long over, so the list does not grow for ever.
    local keep = {}
    for _, b in ipairs(list) do
      if time.days_between(b.day, today) <= 1 then keep[#keep + 1] = b end
    end
    local id = data.get("_next") or 1
    keep[#keep + 1] = { id = id, title = title, day = day, start = hhmm(from), till = hhmm(till) }
    data.set("_next", id + 1)
    save(keep)
    return { redirect = "/" }
  end

  if req.path == "/cancel" then
    local id, keep = tonumber(req.form.id), {}
    for _, b in ipairs(list) do
      if b.id ~= id then keep[#keep + 1] = b end
    end
    if #keep == #list then return refuse(req, ctx, today, 404, "That booking is gone already.") end
    save(keep)
    return { redirect = "/" }
  end

  if req.path == "/note" then
    local note = line(req.form.note)
    if #note > MAX_NOTE then return refuse(req, ctx, today, 422, "The note is at most " .. MAX_NOTE .. " characters.") end
    data.set("note", note ~= "" and note or nil)
    data.set("updated", time.format(time.now(), "%Y-%m-%d %H:%M"))
    return { redirect = "/" }
  end

  return { status = 404, html = "<h1>Not found</h1>" }
end
