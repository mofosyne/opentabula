-- Sensors widget: the last two days of one of the board's own readings as a line, with the
-- latest value; or, with span "30 days", each day's low to high temperature (or the battery at
-- the end of each day) for the last 30 days. Data: slot("sensors"), its history and days.
-- Settings: show, span, title (sensors.json).
-- Libraries: layouts/lib. Draw API: docs/api.md

local chart = require("chart")

local KINDS = {
  -- The room's temperature as best known: a room sensor's, otherwise the panel controller's.
  temperature = { series = "temp", title = "Temperature", unit = "°", decimals = 0, span = 4 },
  panel = { series = "panel", title = "Panel temperature", unit = "°", decimals = 0, span = 4 },
  battery = { series = "volts", title = "Battery", unit = " V", decimals = 2, span = 0.1 },
  chip = { series = "chip", title = "Chip temperature", unit = "°", decimals = 0, span = 4 },
  room = { series = "room", title = "Room temperature", unit = "°", decimals = 1, span = 2 },
  humidity = { series = "humidity", title = "Room humidity", unit = " %", decimals = 0, span = 10 },
}

-- The last 30 days: bars from each day's low to its high, or the battery as a line.
local function render_days(ctx, kind, days)
  local daily_temp = kind.series == "temp"
  local values = daily_temp and days.high or days.volts
  local latest_i
  for i, v in ipairs(values) do if v then latest_i = i end end
  local title = ctx.settings.title
  if title == "" then title = kind.title .. ", 30 days" end
  local top = 0
  if HEIGHT >= 120 then
    top = 36
    local value = ""
    if latest_i and daily_temp then
      value = string.format("%.0f° to %.0f°", days.low[latest_i], days.high[latest_i])
    elseif latest_i then
      value = string.format("%.2f V", days.volts[latest_i])
    end
    local value_w = value ~= "" and text_width(value, "sans24") or 0
    if value ~= "" then text(WIDTH - 8, 6, value, { font = "sans24", align = "right" }) end
    text(8, 4, title, { font = "bold24", max_w = WIDTH - 24 - value_w })
  end
  if not latest_i then
    text(WIDTH // 2, top + (HEIGHT - top) // 2 - 12, "No days yet", { align = "center", max_w = WIDTH - 8 })
    return
  end
  local axis = 20
  local h = HEIGHT - top - 8 - axis
  if daily_temp then
    -- The scale's ends at the left, as the two-day line has them.
    local lo, hi
    for i = 1, days.count do
      local l, u = days.low[i], days.high[i]
      if l then lo = math.min(lo or l, l) end
      if u then hi = math.max(hi or u, u) end
    end
    if hi - lo < kind.span then
      local middle = (hi + lo) / 2
      lo, hi = middle - kind.span / 2, middle + kind.span / 2
    end
    local left = 44
    text(left - 6, top + 4, string.format("%.0f°", hi), { font = "sans18", align = "right" })
    text(left - 6, top + 4 + h - 18, string.format("%.0f°", lo), { font = "sans18", align = "right" })
    chart.range(left, top + 4, WIDTH - left - 8, h, days.low, days.high, { min = lo, max = hi })
    text(left, HEIGHT - axis, "30 days ago", { font = "sans18" })
  else
    chart.line(4, top + 4, WIDTH - 12, h, values, { unit = " V", decimals = 2 })
    text(4, HEIGHT - axis, "30 days ago", { font = "sans18" })
  end
  text(WIDTH - 8, HEIGHT - axis, "yesterday", { font = "sans18", align = "right" })
end

function render(ctx)
  local kind = KINDS[ctx.settings.show] or KINDS.temperature
  local sensors = slot("sensors")
  -- Only the temperature and the battery are kept by day.
  if ctx.settings.span == "30 days" and sensors and sensors.days and (kind.series == "temp" or kind.series == "volts") then
    return render_days(ctx, kind, sensors.days)
  end
  -- A room sensor reads tenths; the panel only whole degrees.
  if kind.series == "temp" and sensors and sensors.temp_from == "room" then
    kind = { series = "temp", title = kind.title, unit = kind.unit, decimals = 1, span = 2 }
  end
  local history = sensors and sensors.history
  local values = history and history[kind.series]

  local latest, lo, hi
  for _, v in ipairs(values or {}) do
    if v then
      latest = v
      lo = math.min(lo or v, v)
      hi = math.max(hi or v, v)
    end
  end

  local title = ctx.settings.title
  if title == "" then title = kind.title end
  local top = 0
  if HEIGHT >= 120 then
    top = 36
    local value = latest and (string.format("%." .. kind.decimals .. "f", latest) .. kind.unit) or ""
    local value_w = value ~= "" and text_width(value, "sans24") or 0
    -- Wi-Fi warms the chip: say so beside the value, or on a line of its own where narrow.
    local warm = latest and kind.series == "chip" and sensors.wifi_on
    if warm and WIDTH >= 400 then value = value .. " (Wi-Fi on)" end
    value_w = value ~= "" and text_width(value, "sans24") or 0
    if value ~= "" then text(WIDTH - 8, 6, value, { font = "sans24", align = "right" }) end
    if warm and WIDTH < 400 and HEIGHT >= 200 then
      text(WIDTH - 8, top, "Wi-Fi on", { font = "sans18", align = "right" })
      top = top + 24
    end
    text(8, 4, title, { font = "bold24", max_w = WIDTH - 24 - value_w })
  end

  if not latest then
    text(WIDTH // 2, top + (HEIGHT - top) // 2 - 12, "No readings yet", { align = "center", max_w = WIDTH - 8 })
    return
  end

  -- A nearly flat line is not stretched to fill the box: noise is not a trend.
  if hi - lo < kind.span then
    local middle = (hi + lo) / 2
    lo, hi = middle - kind.span / 2, middle + kind.span / 2
  end

  local n = #values
  -- Steps in a day: 96 of 15 minutes (older firmware: 12 of 2 hours).
  local per_day = history.step_minutes and 24 * 60 // history.step_minutes or 24 // history.step_hours
  local ticks = { { 1, "-" .. history.hours .. " h" }, { n - per_day, "-1 day" }, { n, "now" } }
  chart.line(4, top + 4, WIDTH - 12, HEIGHT - top - 8, values,
    { min = lo, max = hi, unit = kind.unit, decimals = kind.decimals, ticks = ticks,
      -- Highs and lows by value: the graph then reads even when short.
      peaks = kind.span / 2, fill = "light" })
end
