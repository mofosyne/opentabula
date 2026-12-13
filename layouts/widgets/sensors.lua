-- Sensors widget: the last two days of one of the board's own readings as a line, with the
-- latest value. Data: slot("sensors") and its history. Settings: show, title (sensors.json).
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

function render(ctx)
  local kind = KINDS[ctx.settings.show] or KINDS.temperature
  local sensors = slot("sensors")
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
  local step = history.step_hours
  local ticks = { { 1, "-" .. history.hours .. " h" }, { n - 24 // step, "-1 day" }, { n, "now" } }
  chart.line(4, top + 4, WIDTH - 12, HEIGHT - top - 8, values,
    { min = lo, max = hi, unit = kind.unit, decimals = kind.decimals, ticks = ticks })
end
