-- Open-Meteo source: a forecast for a place, in the same shape the device's own
-- "weather" slot has. Kind weather/1. Fills: place, now (temp, code), days (date, code,
-- max, min, rain, uv, morning/midday/afternoon, temps: 24 hourly values, temps[1] at
-- 00:00), updated ("HH:MM") and updated_day ("Sun 6 Dec"); error is set when the last
-- fetch failed (the earlier forecast stays); credit, the attribution to show with it.
-- Data: Open-Meteo, CC BY 4.0.
-- Settings: latitude, longitude (decimal degrees; sent to two decimals, about 1 km),
-- place (the name shown), days (open-meteo.json). Left blank, the first three are the
-- device's own location. Also keeps utc_offset (seconds) and zone (such as
-- "Australia/Melbourne"): the device takes its time zone from them.
-- Try it without a network: opentabula-emu fetch layouts/sources/open-meteo.lua
--   --set latitude=-37.81 --set longitude=144.96
--   --http "https://api.open-meteo.com/v1/forecast=tests/fixtures/open-meteo.json"

local json = require("json/1")

local function round(v)
  if type(v) ~= "number" then return nil end
  return math.floor(v + 0.5)
end

local function tenths(v)
  if type(v) ~= "number" then return nil end
  return math.floor(v * 10 + 0.5) / 10
end

local WEEKDAYS = { "Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat" }
local MONTHS = { "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec" }

-- "2026-11-28" to "Sat 28 Nov" (Sakamoto's method for the weekday).
local function day_label(date)
  local y, m, d = date:match("^(%d+)-(%d+)-(%d+)$")
  y, m, d = tonumber(y), tonumber(m), tonumber(d)
  if not y or not MONTHS[m] then return nil end
  local t = { 0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4 }
  if m < 3 then y = y - 1 end
  local w = (y + y // 4 - y // 100 + y // 400 + t[m] + d) % 7
  return WEEKDAYS[w + 1] .. " " .. d .. " " .. MONTHS[m]
end

function fetch(ctx)
  local lat = tonumber(ctx.settings.latitude)
  local lon = tonumber(ctx.settings.longitude)
  if not lat or not lon or math.abs(lat) > 90 or math.abs(lon) > 180 then
    data.set("error", "no location set")
    return
  end
  local url = string.format(
    "https://api.open-meteo.com/v1/forecast?latitude=%.2f&longitude=%.2f"
      .. "&current=temperature_2m,weather_code&hourly=temperature_2m"
      .. "&daily=weather_code,temperature_2m_max,temperature_2m_min,precipitation_probability_max,uv_index_max"
      .. "&timezone=auto&forecast_days=%d", lat, lon, ctx.settings.days)
  local status, body = http.get(url)
  if status ~= 200 then
    data.set("error", status and ("HTTP " .. status) or body)
    return
  end
  local ok, answer = pcall(json.decode, body)
  local daily = ok and type(answer) == "table" and answer.daily
  if not daily or type(daily.time) ~= "table" or #daily.time == 0 then
    data.set("error", "no forecast in the answer")
    return
  end

  local days = {}
  local hourly = type(answer.hourly) == "table" and answer.hourly or {}
  local times, temps = hourly.time or {}, hourly.temperature_2m or {}
  for i, date in ipairs(daily.time) do
    if i > 16 then break end
    local day = {
      date = date,
      code = round((daily.weather_code or {})[i]),
      max = round((daily.temperature_2m_max or {})[i]),
      min = round((daily.temperature_2m_min or {})[i]),
      rain = round((daily.precipitation_probability_max or {})[i]),
      uv = round((daily.uv_index_max or {})[i]),
    }
    -- temps[1] is 00:00; a repeated hour (daylight saving) keeps its first value.
    local hours, filled = {}, {}
    for h, time in ipairs(times) do
      if temps[h] == nil and h > #temps then break end
      if type(time) == "string" and #time >= 13 and time:sub(1, 10) == date then
        local hour = tonumber(time:sub(12, 13))
        if hour and hour >= 0 and hour < 24 and not filled[hour] then
          hours[hour + 1] = tenths(temps[h])
          filled[hour] = true
        end
        local name = ({ [8] = "morning", [12] = "midday", [16] = "afternoon" })[hour]
        if name then day[name] = round(temps[h]) end
      end
    end
    -- A list with holes: fill 24 places so `temps` always has 24, nil where missing.
    day.temps = setmetatable(hours, nil)
    days[#days + 1] = day
  end

  local now
  local current = answer.current
  if type(current) == "table" and type(current.temperature_2m) == "number" then
    now = { temp = round(current.temperature_2m), code = current.weather_code and round(current.weather_code) }
  end

  data.set("place", ctx.settings.place)
  if type(answer.utc_offset_seconds) == "number" then data.set("utc_offset", math.floor(answer.utc_offset_seconds)) end
  if type(answer.timezone) == "string" and #answer.timezone <= 64 then data.set("zone", answer.timezone) end
  data.set("now", now)
  data.set("days", days)
  -- Until the device has a time zone (this forecast gives it), the time the answer is for.
  local updated, updated_day = ctx.time("%H:%M"), ctx.time("%a %e %b")
  if not updated and type(current) == "table" and type(current.time) == "string" then
    updated, updated_day = current.time:sub(12, 16), day_label(current.time:sub(1, 10))
  end
  data.set("updated", updated)
  data.set("updated_day", updated_day and (updated_day:gsub("%s+", " ")))
  data.set("credit", "Weather: Open-Meteo.com")
  data.set("error", nil)
end
