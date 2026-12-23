-- Hourly widget: the temperature over the next hours (24 unless the setting says
-- fewer), from the current hour. A dotted line marks midnight. Without a clock,
-- today from 00:00.
-- Data: slot("weather"), each day's `temps` (24 values, temps[1] at 00:00).
-- Settings: hours, title (hourly.json). Libraries: layouts/lib. Draw API: docs/api.md

local clock = require("hours")
local chart = require("chart")

-- The count + 1 temperatures from `hour` on `start` (an index into days), with
-- gaps as false, and the hour of the day of each.
local function window(days, start, hour, count)
  local values, hours = { n = count + 1 }, {}
  for k = 1, count + 1 do
    local h = hour + k - 1
    local day = days[start + h // 24]
    local t = day and day.temps and day.temps[h % 24 + 1]
    values[k] = type(t) == "number" and t or false
    hours[k] = h % 24
  end
  return values, hours
end

local function find_day(days, date)
  for i, day in ipairs(days) do
    if day.date == date then return i end
  end
end

function render(ctx)
  local w = slot("weather")
  local days = w and w.days
  if not days or #days == 0 then
    text(WIDTH // 2, HEIGHT // 2 - 12, "No forecast yet", { align = "center", max_w = WIDTH - 8 })
    return
  end

  local today = ctx.time("%Y-%m-%d")
  local start = today and find_day(days, today)
  local hour = start and tonumber(ctx.time("%H")) or 0
  start = start or 1
  local count = ctx.settings.hours
  local values, hours = window(days, start, hour, count)

  local ticks, midnight = {}, nil
  local every = WIDTH >= 600 and 3 or WIDTH >= 400 and 6 or 12
  for k = 1, count + 1 do
    if hours[k] == 0 and k > 1 then midnight = k end
    if k == 1 and today then
      ticks[#ticks + 1] = { 1, "Now" }
    elseif hours[k] % every == 0 and (k > 3 or not today) then
      ticks[#ticks + 1] = { k, clock.label(hours[k]) }
    end
  end

  local top = 0
  if HEIGHT >= 200 then
    top = 36
    local title = ctx.settings.title
    if title == "" then title = today and ("Next " .. count .. " hours") or "Today" end
    text(8, 4, title, { font = "bold24", max_w = WIDTH - 140 })
    local now = w.now and w.now.temp
    if today and now then text(WIDTH - 8, 6, "Now " .. now .. "°", { font = "sans24", align = "right" }) end
  end
  chart.line(4, top + 4, WIDTH - 12, HEIGHT - top - 8, values,
    { unit = "°", fill = "dots", mark = midnight, ticks = ticks, grid = 1 })
end
