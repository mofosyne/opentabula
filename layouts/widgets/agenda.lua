-- Agenda widget: the coming events, grouped by day, as many as fit the box.
-- Data: slot("cal"), the private calendar slot (see docs/api.md); module time/1
-- and text/1. Setting: look_ahead (agenda.json). Works at one cell (200 x 120)
-- and up. A box under 200 pixels high has no day headings: other days' events
-- start with the weekday ("Tmrw 10:00"). A box 560 pixels wide or more flows
-- into two columns.

local time = require("time/1")
local hours = require("hours")
local text_ = require("text/1")

local MARGIN = 8

local function day_label(cal, date)
  if date == cal.today then return "Today" end
  if date == cal.tomorrow then return "Tomorrow" end
  return (time.weekday(date) or "") .. " " .. tonumber(date:sub(9, 10))
end

local function short_day(cal, date)
  if date == cal.tomorrow then return "Tmrw" end
  return time.weekday(date) or ""
end

-- What goes in the time column: the start, "all day", or "to 11:00" for an
-- event that began before this day. With `with_day`, events on other days than
-- today start with the weekday; an all-day one is just the weekday.
local function when(cal, event, with_day)
  local t
  if event.all_day then
    t = "all day"
  elseif event.start then
    t = hours.ampm(event.start)
  elseif event["end"] then
    t = "to " .. hours.ampm(event["end"])
  else
    t = "all day"
  end
  if with_day and event.date ~= cal.today then
    local day = short_day(cal, event.date)
    return t == "all day" and day or (day .. " " .. t)
  end
  return t
end

local function title(event)
  if event["until"] then
    return event.title .. " (to " .. (time.weekday(event["until"]) or event["until"]) .. ")"
  end
  return event.title
end

-- Draws events from index `first` in the column [x0, x0 + w); returns the index
-- of the first event that did not fit. In the last column it also writes
-- "+N more" and the out-of-date note.
local function column(cal, events, first, x0, w, last, look)
  local row_h, head_h = look.row_h, look.head_h
  local y = MARGIN
  local note_below = last and cal.stale and (w < 300 or not look.headers)
  local note_w = 0
  if last and cal.stale and not note_below then
    note_w = text(x0 + w, y, "out of date", { font = "sans18", align = "right" }) + 8
  end
  local i, last_date = first, nil
  while i <= #events do
    local event = events[i]
    local heading = look.headers and event.date ~= last_date
    local need = row_h + (heading and head_h or 0)
    -- Keep a line for "+N more" in the last column unless this is the last event.
    local reserve = (last and (i < #events or note_below)) and row_h or 0
    if y + need + reserve > HEIGHT - MARGIN then break end
    if heading then
      if last_date then y = y + 4 end
      text(x0, y, day_label(cal, event.date), { font = "bold24", max_w = w - note_w })
      note_w = 0
      y = y + head_h
      last_date = event.date
    end
    text(x0, y, when(cal, event, not look.headers), { font = look.row_font })
    text(x0 + look.time_w, y, title(event), { font = look.row_font, max_w = w - look.time_w })
    y = y + row_h
    i = i + 1
  end
  if last then
    local more = #events - (i - 1) + (cal.more or 0)
    if more > 0 then text(x0, y, "+" .. more .. " more", { font = "sans18" }) end
    if note_below then text(x0 + w, y, "out of date", { font = "sans18", align = "right" }) end
  end
  return i
end

function render(ctx)
  local cal = slot("cal")
  if not cal then
    text(WIDTH // 2, HEIGHT // 2 - 12, "No calendar", { align = "center", max_w = WIDTH - 8 })
    return
  end
  local events = cal.events or {}
  -- Only the coming `look_ahead` days. If that drops any event, the connector's
  -- count of events it left out would be beyond the window too.
  local limit = ctx.settings.look_ahead
  local within = {}
  for _, event in ipairs(events) do
    local days_off = time.days_between(cal.today, event.date)
    if not days_off or days_off < limit then within[#within + 1] = event end
  end
  if #within < #events then cal.more = 0 end
  events = within
  if #events == 0 then
    local message = cal.error and ("Calendar: " .. cal.error) or "Nothing coming up"
    local lines = text_.wrap(message, WIDTH - 16, { lines = math.max(1, HEIGHT // 24 - 1) })
    local y = (HEIGHT - #lines * 24) // 2
    for i, l in ipairs(lines) do text(WIDTH // 2, y + (i - 1) * 24, l, { align = "center" }) end
    return
  end

  local look = { headers = HEIGHT >= 200 }
  -- Larger text when the box is roomy.
  look.row_font = (WIDTH >= 400 and HEIGHT >= 240) and "sans24" or "sans18"
  look.head_h, look.row_h = text_.height("bold24") + 4, text_.height(look.row_font) + 2
  -- Size the time column by the events that can be on screen: one row per
  -- column is kept for "+N more".
  local widest = text_width("00:00", look.row_font)
  local rows = math.max(1, (HEIGHT - 2 * MARGIN) // look.row_h - 1)
  local columns = WIDTH < 560 and 1 or 2
  for i = 1, math.min(#events, rows * columns) do
    widest = math.max(widest, text_width(when(cal, events[i], not look.headers), look.row_font))
  end
  look.time_w = widest + 16

  if WIDTH < 560 then
    column(cal, events, 1, MARGIN, WIDTH - 2 * MARGIN, true, look)
    return
  end
  local gap = 24
  local w = (WIDTH - 2 * MARGIN - gap) // 2
  local next_event = column(cal, events, 1, MARGIN, w, false, look)
  if next_event <= #events then
    line(WIDTH // 2, MARGIN, WIDTH // 2, HEIGHT - MARGIN)
    column(cal, events, next_event, MARGIN + w + gap, w, true, look)
  else
    -- Everything fit in the first column: no "+N more" is owed, but the
    -- out-of-date note still is.
    if cal.stale then text(WIDTH - MARGIN, MARGIN, "out of date", { font = "sans18", align = "right" }) end
  end
end
