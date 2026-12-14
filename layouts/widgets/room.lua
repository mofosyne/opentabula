-- Room widget: whether a room is free now, what is next, today's bookings and the
-- sticky note. Input: bookings, kind bookings/1 (bookings: id, title, day, start,
-- till; note; updated). Setting: title (room.json). Draw API: docs/api.md

local text_ = require("text/1")
local time = require("time/1")
local hours = require("hours")

local MARGIN = 8

local function minutes(hhmm)
  local h, m = tostring(hhmm):match("^(%d%d):(%d%d)$")
  return tonumber(h) * 60 + tonumber(m)
end

local function centered(message)
  local lines = text_.wrap(message, WIDTH - 2 * MARGIN, { lines = math.max(1, HEIGHT // 24 - 1) })
  local y = (HEIGHT - #lines * 24) // 2
  for i, l in ipairs(lines) do text(WIDTH // 2, y + (i - 1) * 24, l, { align = "center" }) end
end

function render(ctx)
  local set = slot("bookings")
  text(MARGIN, 6, ctx.settings.title, { font = "bold24", max_w = WIDTH - 2 * MARGIN })
  local today, clock = time.today(), ctx.time("%H:%M")
  if not today or not clock then
    centered("Clock not set")
    return
  end
  local now = minutes(clock)
  local mine = {}
  for _, b in ipairs(set and set.bookings or {}) do
    if b.day == today then mine[#mine + 1] = b end
  end
  table.sort(mine, function(a, b) return a.start < b.start end)

  local current, upcoming = nil, {}
  for _, b in ipairs(mine) do
    if minutes(b.start) <= now and now < minutes(b.till) then
      current = b
    elseif minutes(b.start) > now then
      upcoming[#upcoming + 1] = b
    end
  end

  local top = 6 + text_.height("bold24") + 6
  -- The answer people look for, large.
  local headline = current and "BUSY" or "FREE"
  local detail
  if current then
    detail = current.title .. " until " .. hours.ampm(current.till)
  elseif upcoming[1] then
    detail = "until " .. hours.ampm(upcoming[1].start)
  else
    detail = "all day"
  end
  if HEIGHT >= 200 then
    text(MARGIN, top, headline, { font = "bold48" })
    text(MARGIN, top + text_.height("bold48") + 2, detail, { font = "sans24", max_w = WIDTH - 2 * MARGIN })
    top = top + text_.height("bold48") + text_.height("sans24") + 14
  else
    local w = text(MARGIN, top, headline, { font = "bold32" })
    text(MARGIN + w + 10, top + 6, detail, { font = "sans18", max_w = WIDTH - w - 3 * MARGIN })
    top = top + text_.height("bold32") + 8
  end

  local note = set and set.note
  local note_lines = {}
  if note and HEIGHT >= 200 then
    note_lines = text_.wrap(note, WIDTH - 4 * MARGIN, { font = "sans18", lines = 2 })
  end
  local note_h = #note_lines > 0 and (#note_lines * 22 + 2 * MARGIN) or 0

  -- The rest of today.
  local row_h = text_.height("sans18") + 4
  local fit = math.max(0, (HEIGHT - top - note_h - MARGIN) // row_h)
  if fit > 0 and #upcoming > 0 then
    local rows = {}
    for i = 1, #upcoming do rows[#rows + 1] = upcoming[i] end
    local shown = #rows <= fit and #rows or math.max(0, fit - 1)
    line(MARGIN, top - 4, WIDTH - MARGIN, top - 4)
    for i = 1, shown do
      local b = rows[i]
      text(MARGIN, top + (i - 1) * row_h, hours.ampm(b.start) .. "–" .. hours.ampm(b.till) .. "  " .. b.title,
        { font = "sans18", max_w = WIDTH - 2 * MARGIN })
    end
    if shown < #rows then
      text(MARGIN, top + shown * row_h, "+" .. (#rows - shown) .. " more", { font = "sans18" })
    end
  end

  -- The sticky note, boxed at the bottom.
  if #note_lines > 0 then
    local y = HEIGHT - note_h
    rect(MARGIN, y, WIDTH - 2 * MARGIN, note_h - MARGIN)
    for i, l in ipairs(note_lines) do text(2 * MARGIN, y + 6 + (i - 1) * 22, l, { font = "sans18" }) end
  end
end
