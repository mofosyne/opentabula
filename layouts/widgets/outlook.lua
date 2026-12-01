-- Outlook widget: the coming days' low to high temperatures, with the chance of
-- rain under them. In a box one row high, a sparkline of the highs instead.
-- Data: slot("weather"). Libraries: layouts/lib; module time/1. Draw API: docs/api.md

local chart = require("chart")
local time = require("time/1")

local function compact(days)
  local highs = {}
  for i, day in ipairs(days) do highs[i] = day.max or false end
  highs.n = #days
  local first, last = days[1].max, days[#days].max
  local title_font = WIDTH >= 400 and "bold24" or "sans18"
  text(8, 6, "Highs", { font = title_font })
  if first and last then
    text(WIDTH - 8, 6, first .. "° to " .. last .. "°", { font = "sans18", align = "right" })
  end
  chart.spark(8, 40, WIDTH - 16, HEIGHT - 50, highs, { last = true })
end

function render(ctx)
  local w = slot("weather")
  local days = w and w.days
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

  local split = HEIGHT * 3 // 5
  chart.range(8, 4, WIDTH - 16, split - 8, lows, highs, { unit = "°" })
  text(8, split, "Rain", { font = "sans18" })
  chart.bars(8, split + 4, WIDTH - 16, HEIGHT - split - 8, rain,
    { max = 100, unit = "%", values = true, labels = names })
end
