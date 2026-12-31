-- Air widget: the air quality index now, what it means, fine dust (PM2.5) and, from 200 pixels
-- high, the index over today and tomorrow. Input: air, kind air-quality/1 (place; now: time,
-- us_aqi, european_aqi, pm2_5; date; hours; credit; error). Settings: index, graph (air.json).
-- Library: chart. Draw API: docs/api.md

local time = require("time/1")
local text_ = require("text/1")
local chart = require("chart")

-- The top of each step and its name, as the US EPA and the European Environment Agency (as
-- Open-Meteo scales it) call them.
local STEPS = {
  US = { key = "us_aqi", { 50, "Good" }, { 100, "Moderate" }, { 150, "Unhealthy if sensitive" }, { 200, "Unhealthy" },
    { 300, "Very unhealthy" }, { math.huge, "Hazardous" } },
  European = { key = "european_aqi", { 20, "Good" }, { 40, "Fair" }, { 60, "Moderate" }, { 80, "Poor" }, { 100, "Very poor" },
    { math.huge, "Extremely poor" } },
}

function render(ctx)
  local air = slot("air")
  local steps = STEPS[ctx.settings.index]
  local value = air and air.now and air.now[steps.key]
  if not value then
    local why = require("problem").say(air, "Air quality", "No air quality yet")
    local lines = text_.wrap(why, WIDTH - 16, { font = "sans24", lines = math.max(1, HEIGHT // 24 - 1) })
    local y = (HEIGHT - #lines * 24) // 2
    for i, l in ipairs(lines) do text(WIDTH // 2, y + (i - 1) * 24, l, { align = "center" }) end
    return
  end
  local meaning
  for _, step in ipairs(steps) do
    if value <= step[1] then meaning = step[2] break end
  end
  local today = time.today()
  local old = air.error or (today and air.now.time:sub(1, 10) ~= today)
  local width = WIDTH - 16

  text(8, 4, "Air (" .. ctx.settings.index .. " index)", { font = "sans18", max_w = width - (old and 40 or 0) })
  if old then text(WIDTH - 8, 4, "old", { font = "sans18", align = "right" }) end
  local w = text(8, 26, tostring(value), { font = "bold48" })
  local dust = air.now.pm2_5 and string.format("PM2.5: %.0f µg/m³", air.now.pm2_5)
  -- What it means goes beside the number where it fits, else under it.
  local beside = width - w - 14
  local y = 86
  if text_width(meaning, "bold24") <= beside then
    text(8 + w + 14, dust and 28 or 40, meaning, { font = "bold24" })
    if dust and text_width(dust, "sans18") <= beside then
      text(8 + w + 14, 57, dust, { font = "sans18" })
      dust = nil
    end
  else
    local font = text_.fit(meaning, width, { "bold24", "sans24", "sans18" }) or "sans18"
    text(8, 82, meaning, { font = font, max_w = width })
    y = 114
  end
  if dust and y + 22 <= HEIGHT then
    text(8, y, dust, { font = "sans18", max_w = width })
    y = y + 26
  end

  -- Today and tomorrow, of what may be more days.
  local hours = air.hours and air.hours[steps.key]
  hours = hours and { table.unpack(hours, 1, math.min(#hours, 48)) }
  local bottom = HEIGHT - 26
  if ctx.settings.graph and hours and bottom - y >= 80 then
    chart.line(8, y + 4, width, bottom - y - 8, hours, { min = 0, fill = "light", grid = 10,
      ticks = { { 1, time.weekday(air.date) or "" }, { 25, time.weekday(time.add_days(air.date, 1)) or "" } } })
  end
  if bottom >= y then text(8, bottom, (air.credit or "") .. ", " .. air.now.time:sub(12), { font = "sans18", max_w = width }) end
end
