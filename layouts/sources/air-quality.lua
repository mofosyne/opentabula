-- Air quality source: air pollution at a place, now and by the hour, from Open-Meteo. These are
-- values of a model (CAMS), not of a sensor in the street. Kind air-quality/1. Fills: place;
-- now (time "YYYY-MM-DDTHH:MM", us_aqi, european_aqi, pm2_5 and pm10 in µg/m³); date and hours
-- (us_aqi, european_aqi: up to 5 days of values from 00:00 of `date`, false where missing); credit. error is
-- set when the last fetch failed (the earlier values stay). Data: Open-Meteo, CC BY 4.0; CAMS.
-- Settings: latitude, longitude (sent to two decimals, about 1 km), place (air-quality.json);
-- left blank they are the device's own location. Tried on tests/fixtures/air-quality.json by the
-- emulator's tests (rust/emulator/src/fetch.rs).

local json = require("json/1")

local function number(v)
  return type(v) == "number" and v or nil
end

local function whole(v)
  return type(v) == "number" and math.floor(v + 0.5) or nil
end

local function hours(list)
  local out = {}
  if type(list) ~= "table" then return out end
  for i = 1, math.min(#list, 120) do out[i] = whole(list[i]) or false end
  return out
end

function fetch(ctx)
  local lat, lon = tonumber(ctx.settings.latitude), tonumber(ctx.settings.longitude)
  if not lat or not lon or math.abs(lat) > 90 or math.abs(lon) > 180 then
    data.set("error", "no location set")
    return
  end
  local status, body = http.get(string.format(
    "https://air-quality-api.open-meteo.com/v1/air-quality?latitude=%.2f&longitude=%.2f"
      .. "&current=us_aqi,european_aqi,pm2_5,pm10&hourly=us_aqi,european_aqi&timezone=auto&forecast_days=5", lat, lon))
  if status ~= 200 then
    data.set("error", status and ("HTTP " .. status) or body)
    return
  end
  local ok, answer = pcall(json.decode, body)
  local now = ok and type(answer) == "table" and answer.current
  local hourly = ok and type(answer) == "table" and answer.hourly
  if type(now) ~= "table" or type(now.time) ~= "string" then
    data.set("error", "no air quality in the answer")
    return
  end
  data.set("place", ctx.settings.place)
  data.set("now", { time = now.time, us_aqi = whole(now.us_aqi), european_aqi = whole(now.european_aqi),
    pm2_5 = number(now.pm2_5), pm10 = number(now.pm10) })
  if type(hourly) == "table" and type(hourly.time) == "table" and type(hourly.time[1]) == "string" then
    data.set("date", hourly.time[1]:sub(1, 10))
    data.set("hours", { us_aqi = hours(hourly.us_aqi), european_aqi = hours(hourly.european_aqi) })
  end
  data.set("credit", "Open-Meteo, CAMS")
  data.set("error", nil)
end
