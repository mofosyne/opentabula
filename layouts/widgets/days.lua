-- Forecast widget: one column per day, as many as fit the box, with an icon for each
-- day when the box is two rows high or more. Each day shows its high as one large
-- number, the low under it, then the chance of rain. It starts tomorrow, for a scene
-- with the today widget beside it, or today with the setting today.
-- Data: slot("weather"). Settings: days, icons, today (days.json). Libraries: layouts/lib;
-- module time/1. Draw API: docs/api.md

local time = require("time/1")
local icons = require("icons")
local forecast = require("forecast")

function render(ctx)
  local days = forecast.days(slot("weather"), ctx)
  -- The first day shown: today (days[1]) or tomorrow.
  local skip = ctx.settings.today and 0 or 1
  if not days or #days < skip + 1 then
    text(WIDTH // 2, HEIGHT // 2 - 12, "No forecast yet", { align = "center" })
    return
  end
  local shown = math.min(#days - skip, WIDTH // 100, ctx.settings.days)
  local column = WIDTH // shown
  -- Room for an icon: the text takes about 110 pixels of height.
  local size = math.min(column * 6 // 10, HEIGHT - 134)
  local tall = ctx.settings.icons and size >= 40
  local top = tall and (HEIGHT - size - 114) // 2 or math.max(0, (HEIGHT - 110) // 2)
  local function degrees(v) return v and (string.format("%.0f", v) .. "°") or "-" end
  -- One font for every column: the larger one if every column's high fits.
  local font = "bold32"
  for i = 1, shown do
    if text_width(degrees(days[i + skip].max), "bold32") > column - 8 or HEIGHT < 130 then font = "bold24" end
  end
  for i = 1, shown do
    local day = days[i + skip]
    local cx = column * (i - 1) + column // 2
    if i > 1 then line(column * (i - 1), 8, column * (i - 1), HEIGHT - 8, { color = LIGHT }) end
    local y = top
    local name = (i + skip == 1 and column >= 90) and "Today" or (time.weekday(day.date) or "")
    text(cx, y, name, { font = "bold24", align = "center" })
    y = y + 36
    if tall then
      icons.weather(day.code, cx - size // 2, y, size)
      y = y + size + 8
    end
    text(cx, y, degrees(day.max), { font = font, align = "center", max_w = column - 8 })
    y = y + (font == "bold32" and 38 or 30)
    if day.min then
      text(cx, y, "low " .. degrees(day.min), { font = "sans18", align = "center", max_w = column - 8, color = DARK })
      y = y + 22
    end
    if day.rain then
      text(cx, y, day.rain .. "% rain", { font = "sans18", align = "center", max_w = column - 8, color = DARK })
    end
  end
end
