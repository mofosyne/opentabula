-- Agenda widget: the coming events, grouped by day, as many as fit the box.
-- Data: slot("cal"), the private calendar slot (see docs/api.md); module time/1
-- and text/1. Works at one cell (200 x 120) and up; larger boxes use larger text.

local time = require("time/1")
local text_ = require("text/1")

local function day_label(cal, date)
  if date == cal.today then return "Today" end
  if date == cal.tomorrow then return "Tomorrow" end
  return (time.weekday(date) or "") .. " " .. tonumber(date:sub(9, 10))
end

-- What goes in the time column: the start, "all day", or "until 11:00" for an
-- event that began before this day.
local function when(event)
  if event.all_day then return "all day" end
  if event.start then return event.start end
  if event["end"] then return "to " .. event["end"] end
  return "all day"
end

local function title(event)
  if event["until"] then
    return event.title .. " (to " .. (time.weekday(event["until"]) or event["until"]) .. ")"
  end
  return event.title
end

function render(ctx)
  local cal = slot("cal")
  if not cal then
    text(WIDTH // 2, HEIGHT // 2 - 12, "No calendar", { align = "center", max_w = WIDTH - 8 })
    return
  end
  local events = cal.events or {}
  if #events == 0 then
    local message = cal.error and ("Calendar: " .. cal.error) or "Nothing coming up"
    local lines = text_.wrap(message, WIDTH - 16, { lines = math.max(1, HEIGHT // 24 - 1) })
    local y = (HEIGHT - #lines * 24) // 2
    for i, l in ipairs(lines) do text(WIDTH // 2, y + (i - 1) * 24, l, { align = "center" }) end
    return
  end

  -- Larger text when the box is roomy.
  local big = WIDTH >= 400 and HEIGHT >= 240
  local head_font, row_font = "bold24", big and "sans24" or "sans18"
  local head_h, row_h = text_.height(head_font) + 4, text_.height(row_font) + 2
  local margin = 8
  local time_w = text_width("to 00:00", row_font) + 10
  local y = margin
  -- The out-of-date note goes beside the first heading, or in a narrow box
  -- on the bottom line, next to "+N more".
  local note_w = 0
  local note_below = cal.stale and WIDTH < 300
  if cal.stale and not note_below then
    note_w = text(WIDTH - margin, y, "out of date", { font = "sans18", align = "right" }) + 8
  end
  local last_date, shown = nil, 0
  for i, event in ipairs(events) do
    local need = row_h + (event.date ~= last_date and head_h or 0)
    -- Keep a line for "+N more" unless this is the last event.
    local reserve = (i < #events or note_below) and row_h or 0
    if y + need + reserve > HEIGHT - margin then break end
    if event.date ~= last_date then
      if last_date then y = y + 4 end
      text(margin, y, day_label(cal, event.date), { font = head_font, max_w = WIDTH - 2 * margin - note_w })
      note_w = 0
      y = y + head_h
      last_date = event.date
    end
    text(margin, y, when(event), { font = row_font })
    text(margin + time_w, y, title(event), { font = row_font, max_w = WIDTH - 2 * margin - time_w })
    y = y + row_h
    shown = i
  end
  local more = #events - shown + (cal.more or 0)
  if more > 0 then
    text(margin, y, "+" .. more .. " more", { font = "sans18" })
  end
  if note_below then
    text(WIDTH - margin, y, "out of date", { font = "sans18", align = "right" })
  end
end
