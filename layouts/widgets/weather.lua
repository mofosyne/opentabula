-- Full-screen weather widget: the original weather screen, drawn for a box of
-- 800 x 480 pixels (4 x 4 cells). Data: slot("weather"). Libraries: layouts/lib.
-- For smaller boxes use now, today, days, outlook, hourly, status. Draw API: docs/api.md

local hours = require("hours")
local icons = require("icons")
local clothing = require("clothing")
local forecast = require("forecast")

local WEEKDAYS = { "Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat" }

local function weekday(date) -- "YYYY-MM-DD", Sakamoto's method
  local y, m, d = date:match("^(%d+)-(%d+)-(%d+)$")
  if not y then return "" end
  y, m, d = tonumber(y), tonumber(m), tonumber(d)
  local offset = { 0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4 }
  if m < 3 then y = y - 1 end
  return WEEKDAYS[(y + y // 4 - y // 100 + y // 400 + offset[m] + d) % 7 + 1]
end

local function degrees(v) return v and (v .. "°") or "-" end

function render(ctx)
  local w = slot("weather")

  if w and w.stale then -- a bar in place of the date, so old data is not read as today's
    rect(0, 0, WIDTH, 64, { fill = true })
    text(400, 12, "Out of date: updated " .. (w.updated_day or "") .. " " .. (hours.ampm(w.updated) or ""),
      { font = "bold32", align = "center", color = WHITE, max_w = 760 })
  else
    text(24, 12, ctx.time("%A %d %B") or "OpenTabula", { font = "bold32", max_w = 520 })
    if w then text(776, 18, w.place, { font = "sans24", align = "right", max_w = 220 }) end
    line(24, 62, 776, 62, { width = 2 })
  end

  local days = forecast.days(w, ctx)
  if not days or not days[1] then
    text(400, 180, "No forecast yet", { font = "bold48", align = "center" })
    text(400, 260, "To set up Wi-Fi: press the middle button, then the top one", { align = "center", max_w = 752 })
    return
  end

  local today = days[1]
  local now = w.now or { temp = today.max, code = today.code }

  -- now
  icons.weather(now.code, 24, 78, 170)
  local width = text(220, 82, degrees(now.temp), { font = "digits128" })
  text(220 + width // 2, 232, icons.describe(now.code) or "", { font = "bold24", align = "center", max_w = 280 })

  -- today
  line(500, 80, 500, 266)
  -- The high, large, with the low beside it.
  local high, low = degrees(today.max), "low " .. degrees(today.min)
  local hw = text_width(high, "bold48")
  local left = 640 - (hw + 12 + text_width(low, "sans24")) // 2
  text(left, 76, high, { font = "bold48" })
  text(left + hw + 12, 96, low, { font = "sans24" })
  local items = clothing.advice(today)
  for i, name in ipairs(items) do -- two per row
    local x = 506 + 140 * ((i - 1) % 2)
    local y = 138 + 50 * ((i - 1) // 2)
    clothing.draw(name, x, y + 2, 40)
    text(x + 44, y + 12, name, { font = "sans18", max_w = 98 })
  end
  if today.morning and today.midday and today.afternoon then
    text(640, 242, "8am " .. degrees(today.morning) .. "  12pm " .. degrees(today.midday) .. "  4pm " ..
      degrees(today.afternoon), { font = "sans18", align = "center" })
  end

  -- the days after today
  line(24, 276, 776, 276, { width = 2 })
  local shown = math.min(#days - 1, 4)
  if shown > 0 then
    local column = 752 // shown
    for i = 1, shown do
      local day = days[i + 1]
      local cx = 24 + column * (i - 1) + column // 2
      text(cx, 288, weekday(day.date), { font = "bold24", align = "center" })
      icons.weather(day.code, cx - 32, 314, 64)
      -- The high as one number; the low and the rain under it.
      text(cx, 380, degrees(day.max), { font = "bold32", align = "center" })
      local under = {}
      if day.min then under[#under + 1] = "low " .. degrees(day.min) end
      if day.rain then under[#under + 1] = day.rain .. "% rain" end
      text(cx, 420, table.concat(under, ", "), { font = "sans18", align = "center", max_w = column - 8 })
      if i > 1 then line(24 + column * (i - 1), 292, 24 + column * (i - 1), 440) end
    end
  end

  -- footer
  local footer = {}
  if w.updated then footer[#footer + 1] = "Updated " .. hours.ampm(w.updated) end
  local percent = ctx.battery()
  if percent then footer[#footer + 1] = "Battery " .. percent .. "%" end
  text(24, 452, table.concat(footer, "   "), { font = "sans18" })
  text(776, 452, "Weather: Open-Meteo.com", { font = "sans18", align = "right" })
end
