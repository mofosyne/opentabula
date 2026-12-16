-- Outlook widget: the coming days' low to high temperatures, with the chance of
-- rain under them. In a box one row high, just the temperature bars.
-- Data: slot("weather"). Settings: rain (outlook.json). Libraries: layouts/lib;
-- module time/1. Draw API: docs/api.md

local chart = require("chart")
local time = require("time/1")
local forecast = require("forecast")

-- One row: low to high bars on one scale, with the weekday under each. As many
-- days as fit with room for their names and numbers.
local function compact(days)
  local shown = math.min(#days, math.max(1, (WIDTH - 16) // 44))
  local lows, highs, names = {}, {}, {}
  local slot_w = (WIDTH - 16) / shown
  for i = 1, shown do
    local day = days[i]
    lows[i], highs[i] = day.min or false, day.max or false
    names[i] = (i == 1 and slot_w >= 70) and "Today" or (time.weekday(day.date) or "")
  end
  lows.n, highs.n = shown, shown
  chart.range(8, 0, WIDTH - 16, HEIGHT, lows, highs, { unit = "°", labels = names })
end

function render(ctx)
  local days = forecast.days(slot("weather"), ctx)
  if not days or #days == 0 then
    text(WIDTH // 2, HEIGHT // 2 - 12, "No forecast yet", { align = "center", max_w = WIDTH - 8 })
    return
  end
  if HEIGHT < 240 then return compact(days) end

  local lows, highs, rain, names = {}, {}, {}, {}
  for i, day in ipairs(days) do
    lows[i], highs[i], rain[i] = day.min or false, day.max or false, day.rain or false
    names[i] = i == 1 and "Today" or (time.weekday(day.date) or "")
  end
  local n = #days
  lows.n, highs.n, rain.n = n, n, n

  if not ctx.settings.rain then
    chart.range(8, 4, WIDTH - 16, HEIGHT - 8, lows, highs, { unit = "°", labels = names })
    return
  end

  local split = HEIGHT * 3 // 5
  chart.range(8, 4, WIDTH - 16, split - 8, lows, highs, { unit = "°" })
  text(8, split, "Rain", { font = "sans18" })
  chart.bars(8, split + 4, WIDTH - 16, HEIGHT - split - 8, rain,
    { max = 100, unit = "%", values = true, labels = names })
end
