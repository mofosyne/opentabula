-- Forecast widget: one column per day, as many as fit the box, with an icon for each
-- day when the box is two rows high or more. Each day shows its high as one large
-- number, the low under it, then the chance of rain. It starts tomorrow, for a scene
-- with the today widget beside it, or today with the setting today.
-- With bin days, fire danger or air quality linked (inputs bins, fire, air) and a box 250 pixels
-- high or more, the lower part lists each day's bins and warnings under it (library notices), and
-- the weather has no icons. With air linked each day also has its highest index as a number, "AQI 72"
-- (setting air_number); the now widget has it in a word. What does not fit is counted, "+1 more"; a total fire ban
-- and bins due today or tomorrow are the last to go.
-- Data: slot("weather"). Settings: days, icons, today, air_index, air_number (days.json). Libraries: layouts/lib;
-- module time/1. Draw API: docs/api.md

local time = require("time/1")
local icons = require("icons")
local forecast = require("forecast")
local notices = require("notices")
local text_ = require("text/1")

local LINE, GAP = 20, 5

-- Whether `words` fit two lines with no word broken.
local function fits(words, width)
  for word in words:gmatch("%S+") do if text_width(word, "sans18") > width then return false end end
  return #text_.wrap(words, width, { font = "sans18", lines = 3 }) <= 2
end

-- A day's notices as rows for a column, and their height.
local function rows_of(found, width)
  local rows, height = {}, 0
  for i, n in ipairs(found) do
    local lines = text_.wrap(n.short and not fits(n.words, width - 27) and n.short or n.words, width - 27, { font = "sans18", lines = 2 })
    rows[i] = { note = n, lines = lines, h = #lines * LINE + GAP }
    height = height + rows[i].h
  end
  return rows, height
end

-- Draws them, from y down to `bottom`.
local function list(found, left, width, y, bottom)
  local rows, height = rows_of(found, width)
  -- Short of room: the last goes first, what matters most (`first`) after the others.
  local cut = 0
  while #rows > 0 and height - GAP + (cut > 0 and LINE + GAP or 0) > bottom - y do
    local drop = #rows
    for i = #rows, 1, -1 do if not rows[i].note.first then drop = i break end end
    height = height - rows[drop].h
    table.remove(rows, drop)
    cut = cut + 1
  end
  for _, row in ipairs(rows) do
    notices.icon(row.note.kind, left + 2, y + (#row.lines * LINE - 20) // 2)
    for _, l in ipairs(row.lines) do
      text(left + 25, y, l, { font = "sans18" })
      y = y + LINE
    end
    y = y + GAP
  end
  if cut > 0 then text(left + width // 2, y, "+" .. cut .. " more", { font = "sans18", align = "center", color = DARK }) end
end

function render(ctx)
  local days = forecast.days(slot("weather"), ctx)
  -- The first day shown: today (days[1]) or tomorrow.
  local skip = ctx.settings.today and 0 or 1
  if not days or #days < skip + 1 then
    text(WIDTH // 2, HEIGHT // 2 - 12, "No forecast yet", { align = "center" })
    return
  end
  local shown = math.min(#days - skip, WIDTH // 100, ctx.settings.days)
  local column = WIDTH // shown
  local given = HEIGHT >= 250 and { bins = slot("bins"), fire = slot("fire"), air = slot("air"),
    index = ctx.settings.air_index } or {}
  local found = (given.bins or given.fire or given.air) and notices.read(ctx, given)
  -- Room for an icon: the text takes about 110 pixels of height.
  local size = math.min(column * 6 // 10, HEIGHT - 134)
  local tall = ctx.settings.icons and size >= 40 and not found
  local top = found and 10 or tall and (HEIGHT - size - 114) // 2 or math.max(0, (HEIGHT - 110) // 2)
  local function degrees(v) return v and (string.format("%.0f", v) .. "°") or "-" end
  -- One font for every column: the larger one if every column's high fits.
  local font = "bold32"
  for i = 1, shown do
    if text_width(degrees(days[i + skip].max), "bold32") > column - 8 or HEIGHT < 130 then font = "bold24" end
  end
  -- The air's number, with its line kept free in every column if any has one.
  local numbers, below = {}, 140
  for i = 1, shown do
    numbers[i] = found and ctx.settings.air_number and found.air(days[i + skip].date) or nil
    if numbers[i] then below = 162 end
  end
  -- The number is a detail: it gives way where it would push out a bin or a warning.
  for i = 1, below > 140 and shown or 0 do
    local _, height = rows_of(found.on(days[i + skip].date), column)
    if height > 0 and height - GAP > HEIGHT - 4 - 162 then numbers, below = {}, 140 break end
  end
  for i = 1, shown do
    local day = days[i + skip]
    local cx = column * (i - 1) + column // 2
    if i > 1 then 
      local x, inset = column * (i - 1), found and 0 or 8
      line(x, inset, x, HEIGHT - 1 - inset, { color = LIGHT })
    end
    local y = top
    local name = (i + skip == 1 and column >= 90) and "Today" or (time.weekday(day.date) or "")
    text(cx, y, name, { font = "bold24", align = "center" })
    y = y + 36
    if tall then
      icons.weather(day.code, cx - size // 2, y, size)
      y = y + size + 8
    end
    text(cx, y, degrees(day.max), { font = font, align = "center", max_w = column - 8 })
    y = y + (font == "bold32" and 38 or 30)
    if day.min then
      text(cx, y, "low " .. degrees(day.min), { font = "sans18", align = "center", max_w = column - 8, color = DARK })
      y = y + 22
    end
    -- Not known: said, where a gap would show above the air's number.
    if day.rain or below > 140 then
      text(cx, y, (day.rain or "-") .. "% rain", { font = "sans18", align = "center", max_w = column - 8, color = DARK })
    end
    if below > 140 then text(cx, 128, "AQI " .. (numbers[i] or "-"), { font = "sans18", align = "center", max_w = column - 8, color = DARK }) end
    if found then list(found.on(day.date), column * (i - 1), column, below, HEIGHT - 4) end
  end
end
