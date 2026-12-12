-- Month widget: a calendar grid. Span (month.json): "2 weeks" (this week and the next, with
-- titles), "month" (this month, with titles where there is room), "6 months" or "year" (small
-- months from this one, busy days filled black). Today has a frame.
-- Data: slot("cal"), the private calendar slot: `first`, `busy` (one digit a day from
-- `first`) and `days` (titles near today), see docs/api.md. Without a calendar it is a plain
-- calendar from the clock. Modules time/1 and text/1. Works from one cell (200 x 120) up;
-- the more room, the more it shows.

local time = require("time/1")
local text_ = require("text/1")

local MARGIN = 6
local NAMES = { "Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun" }
local MONTHS = { "January", "February", "March", "April", "May", "June", "July", "August",
  "September", "October", "November", "December" }

-- 1 for Monday to 7 for Sunday.
local function weekday_number(date)
  local name = time.weekday(date)
  for i, n in ipairs(NAMES) do
    if n == name then return i end
  end
  return 1
end

local function month_start(year, month)
  return string.format("%04d-%02d-01", year, month)
end

local function next_month(year, month)
  if month == 12 then return year + 1, 1 end
  return year, month + 1
end

local function month_length(year, month)
  local y, m = next_month(year, month)
  return time.days_between(month_start(year, month), month_start(y, m))
end

-- Days to step back from `date` to the start of its week.
local function back_to_week_start(date, monday_first)
  local n = weekday_number(date)
  return monday_first and (n - 1) or (n % 7)
end

-- The calendar's facts about a day: its event count (nil if unknown) and its titles.
local function reader(cal)
  if not cal or not cal.first or not cal.busy then
    return function() return nil, {} end, function() return nil end
  end
  local titles = {}
  for _, item in ipairs(cal.days or {}) do
    local list = titles[item.d] or {}
    list[#list + 1] = item
    titles[item.d] = list
  end
  local function facts(date)
    local i = time.days_between(cal.first, date)
    if not i or i < 0 or i >= #cal.busy then return nil, {} end
    return tonumber(cal.busy:sub(i + 1, i + 1)), titles[i] or {}
  end
  -- The busy count `n` days after `date`, cheaply: for drawing many days.
  local function busy_from(date)
    local base = time.days_between(cal.first, date)
    return function(n)
      local i = base and base + n
      if not i or i < 0 or i >= #cal.busy then return nil end
      return cal.busy:byte(i + 1) - 48
    end
  end
  return facts, busy_from
end

local function weekday_header(x, y, cw, monday_first, short)
  for i = 0, 6 do
    local name = NAMES[(monday_first and i or (i + 6) % 7) + 1]
    if short then name = name:sub(1, 1) end
    text(x + i * cw + cw // 2, y, name, { font = "sans18", align = "center" })
  end
end

-- A day number: black with white digits when busy, framed when today.
local heights = {}

local function day_number(x, y, w, h, day, busy, is_today, font)
  local label = tostring(day)
  local th = heights[font] or text_.height(font)
  heights[font] = th
  if busy then rect(x + 1, y + 1, w - 2, h - 2, { fill = true }) end
  text(x + w // 2, y + (h - th) // 2, label, { font = font, align = "center", color = busy and WHITE or BLACK })
  if is_today then
    rect(x, y, w, h)
    rect(x + 1, y + 1, w - 2, h - 2, { color = busy and WHITE or BLACK })
  end
end

-- A small month: its name, maybe weekday initials, and the days, busy ones filled.
local function small_month(x, y, w, h, year, month, today, busy_from, monday_first, with_year)
  local title = MONTHS[month] .. (with_year and (" " .. year) or "")
  local title_font = (w >= 220 and h >= 200) and "bold24" or "sans18"
  text(x + w // 2, y, title, { font = title_font, align = "center", max_w = w })
  local top = y + text_.height(title_font) + 2
  local cw = w // 7
  local left = x + (w - cw * 7) // 2
  local row_h = (y + h - top) // 7
  if row_h >= text_.height("sans18") then
    weekday_header(left, top, cw, monday_first, true)
    top = top + row_h
  else
    row_h = (y + h - top) // 6
  end
  local first = month_start(year, month)
  local skip = back_to_week_start(first, monday_first)
  local busy = busy_from(first)
  local today_day = today:sub(1, 7) == first:sub(1, 7) and tonumber(today:sub(9, 10))
  for day = 1, month_length(year, month) do
    local slot_ = skip + day - 1
    local count = busy(day - 1)
    day_number(left + (slot_ % 7) * cw, top + (slot_ // 7) * row_h, cw, row_h, day,
      count and count > 0, day == today_day, "sans18")
  end
end

-- Smallest readable small month: 7 columns of 22 pixels, a title and 6 rows of 19.
local SMALL_W, SMALL_H = 7 * 22, 24 + 6 * 19

-- The grid of small months that leaves each the most room (about 7 wide to 8 high), or nil
-- when `count` do not fit.
local function months_grid(count)
  local best, best_cols = 0, nil
  for cols = 1, count do
    local rows = (count + cols - 1) // cols
    local w, h = (WIDTH - 2 * MARGIN - (cols - 1) * 10) // cols, (HEIGHT - 2 * MARGIN - (rows - 1) * 10) // rows
    local score = math.min(w / 7, h / 8)
    if w >= SMALL_W and h >= SMALL_H and score > best then best, best_cols = score, cols end
  end
  return best_cols
end

local function too_small()
  local lines = text_.wrap("Make this box bigger to show the calendar", WIDTH - 2 * MARGIN, { font = "sans18", lines = 3 })
  local top = (HEIGHT - #lines * 22) // 2
  for i, l in ipairs(lines) do text(WIDTH // 2, top + (i - 1) * 22, l, { font = "sans18", align = "center" }) end
end

local function months_view(count, today, busy_from, monday_first)
  -- As many of the months as fit, from this one.
  local cols = months_grid(count)
  while not cols and count > 1 do
    count = count - 1
    cols = months_grid(count)
  end
  if not cols then return too_small() end
  local rows = (count + cols - 1) // cols
  local gap = 10
  local w = (WIDTH - 2 * MARGIN - (cols - 1) * gap) // cols
  local h = (HEIGHT - 2 * MARGIN - (rows - 1) * gap) // rows
  local year, month = tonumber(today:sub(1, 4)), tonumber(today:sub(6, 7))
  for i = 0, count - 1 do
    local col, row = i % cols, i // cols
    small_month(MARGIN + col * (w + gap), MARGIN + row * (h + gap), w, h, year, month, today, busy_from,
      monday_first, i == 0 or month == 1)
    year, month = next_month(year, month)
  end
end

-- One day of a big grid: its number, then as many titles as fit, each on up to two lines.
-- When some are left over, the last line says how many ("+2"), beside a title if it can.
local function day_cell(x, y, w, h, date, today, facts, dim)
  local count, titles = facts(date)
  local day = tonumber(date:sub(9, 10))
  local is_today = date == today
  local nh = text_.height("bold24")
  if is_today then
    rect(x + 1, y + 1, w - 2, nh + 2, { fill = true })
  end
  text(x + 4, y + 2, tostring(day), { font = "bold24", color = is_today and WHITE or BLACK })
  if dim then
    -- Another month's day: a light hatch under the number.
    for dx = 4, w - 4, 6 do line(x + dx, y + nh + 4, x + dx + 2, y + nh + 4) end
  end
  local total = math.max(count or 0, #titles)
  local row_h = text_.height("sans18")
  local ty = y + nh + 6
  -- Titles only where a word or two fits; narrower cells get a dot.
  local lines_left = w >= 90 and (y + h - ty) // row_h or 0
  local with_time = w >= 150
  local shown = 0
  for i, item in ipairs(titles) do
    if lines_left < 1 then break end
    local label = (item.t and with_time) and (item.t .. " " .. item.s) or item.s
    local after = total - i
    if after > 0 and lines_left == 1 then
      -- The last line: this title, cut to leave room for the count of the rest.
      local more = "+" .. after
      local more_w = text_width(more, "sans18")
      if w - 8 - more_w - 6 >= 40 then
        text(x + 4, ty, label, { font = "sans18", max_w = w - 8 - more_w - 6 })
        shown = shown + 1
      end
      break
    end
    local room = math.min(2, lines_left - (after > 0 and 1 or 0))
    local wrapped = room > 1 and text_.wrap(label, w - 8, { font = "sans18", lines = room })
      or { text_.shorten(label, w - 8, "sans18") }
    for _, l in ipairs(wrapped) do
      text(x + 4, ty, l, { font = "sans18" })
      ty = ty + row_h
    end
    lines_left = lines_left - #wrapped
    shown = shown + 1
  end
  local more = total - shown
  if more > 0 then
    if lines_left >= 1 or shown > 0 then
      local more_y = lines_left >= 1 and ty or (ty - row_h)
      text(x + w - 4, more_y, "+" .. more, { font = "sans18", align = "right" })
    else
      -- No room for titles: a dot beside the number says there is something on.
      circle(x + w - 10, y + 12, 5, { fill = true })
    end
  end
end

local function grid_view(start, weeks, today, facts, monday_first, month)
  local title, title_font
  if month then
    local y, m = tonumber(today:sub(1, 4)), tonumber(today:sub(6, 7))
    title = MONTHS[m] .. " " .. y
    title_font = (HEIGHT >= 240 and text_.fit(title, WIDTH - 2 * MARGIN, { "bold24" })) or "sans18"
  end
  local head = (title and text_.height(title_font) + 2 or 0) + text_.height("sans18") + 4
  local cw = (WIDTH - 2 * MARGIN) // 7
  local rh = (HEIGHT - 2 * MARGIN - head) // weeks
  if rh < 18 or cw < 22 then return too_small() end
  local top = MARGIN
  if title then
    text(WIDTH // 2, top, title, { font = title_font, align = "center", max_w = WIDTH - 2 * MARGIN })
    top = top + text_.height(title_font) + 2
  end
  local left = MARGIN + (WIDTH - 2 * MARGIN - cw * 7) // 2
  weekday_header(left, top, cw, monday_first, cw < 48)
  top = top + text_.height("sans18") + 4
  if cw < 40 or rh < text_.height("bold24") + 6 then
    -- Too small for a grid with lines: small numbers, busy days filled black.
    for i = 0, weeks * 7 - 1 do
      local date = time.add_days(start, i)
      local count = facts(date)
      local other = month and date:sub(6, 7) ~= today:sub(6, 7)
      if not other then
        day_number(left + (i % 7) * cw, top + (i // 7) * rh, cw, math.min(rh, 30), tonumber(date:sub(9, 10)),
          count and count > 0, date == today, "sans18")
      end
    end
    return
  end
  for i = 0, 7 do line(left + i * cw, top, left + i * cw, top + weeks * rh) end
  for i = 0, weeks do line(left, top + i * rh, left + 7 * cw, top + i * rh) end
  for i = 0, weeks * 7 - 1 do
    local date = time.add_days(start, i)
    day_cell(left + (i % 7) * cw, top + (i // 7) * rh, cw, rh, date, today, facts,
      month and date:sub(6, 7) ~= today:sub(6, 7))
  end
end

function render(ctx)
  local today = time.today()
  if not today then
    text(WIDTH // 2, HEIGHT // 2 - 12, "No clock yet", { align = "center", max_w = WIDTH - 8 })
    return
  end
  local cal = slot("cal")
  local facts, busy_from = reader(cal)
  local monday_first = ctx.settings.week_starts ~= "Sunday"
  local span = ctx.settings.span
  if span == "year" then
    months_view(12, today, busy_from, monday_first)
  elseif span == "6 months" then
    months_view(6, today, busy_from, monday_first)
  elseif span == "2 weeks" then
    local start = time.add_days(today, -back_to_week_start(today, monday_first))
    grid_view(start, 2, today, facts, monday_first, false)
  else
    local y, m = tonumber(today:sub(1, 4)), tonumber(today:sub(6, 7))
    local first = month_start(y, m)
    local skip = back_to_week_start(first, monday_first)
    local weeks = (skip + month_length(y, m) + 6) // 7
    grid_view(time.add_days(first, -skip), weeks, today, facts, monday_first, true)
  end
  if cal and cal.stale then
    text(WIDTH - MARGIN, HEIGHT - text_.height("sans18") - 2, "out of date", { font = "sans18", align = "right" })
  end
end
