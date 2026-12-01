-- Forecast widget: one column per coming day, as many as fit the box, with an
-- icon for each day when the box is two rows high or more.
-- Data: slot("weather"). Settings: days, icons (days.json). Libraries: layouts/lib;
-- module time/1. Draw API: docs/api.md

local time = require("time/1")
local icons = require("icons")

function render(ctx)
  local w = slot("weather")
  if not w or not w.days or #w.days < 2 then
    text(WIDTH // 2, HEIGHT // 2 - 12, "No forecast yet", { align = "center" })
    return
  end
  local shown = math.min(#w.days - 1, WIDTH // 100, ctx.settings.days)
  local column = WIDTH // shown
  -- Room for an icon: the text takes about 104 pixels of height.
  local size = math.min(column * 6 // 10, HEIGHT - 128)
  local tall = ctx.settings.icons and size >= 40
  local top = tall and (HEIGHT - size - 108) // 2 or HEIGHT // 2 - 44
  local function temps(day) return (day.min or "-") .. "°-" .. (day.max or "-") .. "°" end
  -- One font for every column: the smaller one if any column's text needs it.
  local font = "sans24"
  for i = 1, shown do
    if text_width(temps(w.days[i + 1]), "sans24") > column - 8 then font = "sans18" end
  end
  for i = 1, shown do
    local day = w.days[i + 1]
    local cx = column * (i - 1) + column // 2
    if i > 1 then line(column * (i - 1), 8, column * (i - 1), HEIGHT - 8) end
    local y = top
    text(cx, y, (time.weekday(day.date) or ""), { font = "bold24", align = "center" })
    y = y + 36
    if tall then
      icons.weather(day.code, cx - size // 2, y, size)
      y = y + size + 8
    end
    text(cx, y, temps(day), { font = font, align = "center", max_w = column - 8 })
    if day.rain then text(cx, y + 32, day.rain .. "% rain", { font = "sans18", align = "center" }) end
  end
end
