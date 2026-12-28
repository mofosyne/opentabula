-- Bins widget: which bins go out for the next collection. Input: bins, kind bin-days/1 (days:
-- date, bins, holiday; error), from the council's own calendar. With no input it works them out
-- from its settings, and nothing is fetched; then it cannot know of a day moved for a public
-- holiday. Settings: day, weekly (a bin
-- of every week), turn_a and turn_b (bins that take turns; date_a is any day in a week, Monday
-- to Sunday, with turn_a), fourth and date_fourth (a bin of every fourth week). A bin with no
-- name is left out (bins.json). Modules time/1, text/1. Draw API: docs/api.md

local time = require("time/1")
local text_ = require("text/1")

local DAYS = { Monday = 0, Tuesday = 1, Wednesday = 2, Thursday = 3, Friday = 4, Saturday = 5, Sunday = 6 }
local A_MONDAY = "2024-01-01"

local function message(words)
  local lines = text_.wrap(words, WIDTH - 16, { font = "sans24", lines = math.max(1, HEIGHT // 24 - 1) })
  local y = (HEIGHT - #lines * 24) // 2
  for i, l in ipairs(lines) do text(WIDTH // 2, y + (i - 1) * 24, l, { align = "center" }) end
end

-- The week a date is in, counted from a Monday; nil if it is not a date.
local function week(date)
  local n = date:match("^%d%d%d%d%-%d%d%-%d%d$") and time.days_between(A_MONDAY, date)
  return n and n // 7
end

local function bin(x, y, h)
  local w = h * 7 // 10
  rect(x, y, w, h // 8 + 1, { fill = true })
  local top = y + h // 8 + 4
  polygon({ x + 2, top, x + w - 3, top, x + w - 3 - w // 8, y + h - 1, x + 2 + w // 8, y + h - 1 })
  return w
end

-- The next collection the source knows of: how many days ahead, its bins and a holiday; or nil.
local function from_source(days, today)
  for _, day in ipairs(days or {}) do
    if day.date >= today and #day.bins > 0 then
      return time.days_between(today, day.date), { table.unpack(day.bins) }, day.holiday, day.date
    end
  end
end

-- The same worked out from the settings; the third says that a date is missing.
local function from_settings(set, today)
  local ahead = (DAYS[set.day] - time.days_between(A_MONDAY, today)) % 7
  local date = time.add_days(today, ahead)

  local out, unset = {}, false
  if set.weekly ~= "" then out[#out + 1] = set.weekly end
  if set.turn_a ~= "" or set.turn_b ~= "" then
    local first = week(set.date_a)
    if first then
      local name = (week(date) - first) % 2 == 0 and set.turn_a or set.turn_b
      if name ~= "" then out[#out + 1] = name end
    else unset = true end
  end
  if set.fourth ~= "" then
    local first = week(set.date_fourth)
    if first then
      if (week(date) - first) % 4 == 0 then out[#out + 1] = set.fourth end
    else unset = true end
  end
  if unset then out[#out + 1] = "(set the dates)" end
  return ahead, out, date
end

function render(ctx)
  local source, set = slot("bins"), ctx.settings
  if not source and not DAYS[set.day] then return message("Bins: set the collection day") end
  local today = time.today()
  if not today then return message("Bins: waiting for the clock") end
  local ahead, out, holiday, date
  if source then
    ahead, out, holiday, date = from_source(source.days, today)
    if not ahead then return message("Bins: " .. (source.error or "no collection known")) end
  else
    ahead, out, date = from_settings(set, today)
  end

  -- The heading is white on black when there is something to do: the day before, and the day.
  local soon = ahead <= 1 and #out > 0
  local heading = ahead == 0 and "Bins today" or ahead == 1 and "Bins out tonight" or (ahead < 7 and "Bins " .. time.weekday(date, "long") or "Bins " .. time.format(time.parse(date), "%e %b"):gsub("  ", " "))
  local head = HEIGHT >= 180 and 42 or 32
  local font = text_.fit(heading, WIDTH - 16, HEIGHT >= 180 and { "bold32", "bold24", "sans18" } or { "bold24", "sans18" }) or "sans18"
  if soon then rect(0, 0, WIDTH, head, { fill = true }) end
  text(8, (head - text_.height(font)) // 2, heading, { font = font, color = soon and WHITE or BLACK, max_w = WIDTH - 16 })

  if holiday then out[#out + 1] = "(holiday: may move)" end
  if #out == 0 then out[1] = "None this week" end
  local row = math.min(60, (HEIGHT - head - 6) // #out)
  -- One font for them all: the largest in which each fits.
  local with_bin = row >= 22 and (row - 6) * 7 // 10 + 10 or 0
  local fonts = row >= 44 and { "bold32", "bold24", "sans18" } or row >= 29 and { "bold24", "sans18" } or { "sans18" }
  local size = 1
  for _, name in ipairs(out) do
    while size < #fonts and text_width(name, fonts[size]) > WIDTH - 16 - with_bin do size = size + 1 end
  end
  for i, name in ipairs(out) do
    local y = head + 6 + (i - 1) * row
    local x = 10
    if row >= 22 and name:sub(1, 1) ~= "(" and name ~= "None this week" then x = x + bin(x, y + 2, row - 6) + 10 end
    local f = name:sub(1, 1) == "(" and "sans18" or fonts[size]
    text(x, y + (row - 2 - text_.height(f)) // 2, name, { font = f, max_w = WIDTH - x - 6 })
  end
end
