-- Now widget: the weather icon, the temperature now and what the sky is doing.
-- Data: slot("weather"), and slot("sensors") for the indoor temperature (setting indoor, on by
-- default: the room sensor's, else the panel controller's). Libraries: layouts/lib. Draw API: docs/api.md
-- Best in 2 x 2 cells or more; smaller boxes show the icon and a smaller number.

local icons = require("icons")
local forecast = require("forecast")

function render(ctx)
  local w = slot("weather")
  local days = forecast.days(w, ctx)
  local today = days and days[1]
  if not today then
    text(WIDTH // 2, HEIGHT // 2 - 12, "No forecast yet", { align = "center", max_w = WIDTH - 8 })
    return
  end
  local now = w.now or { temp = today.max, code = today.code }
  local big = HEIGHT >= 180 and WIDTH >= 360
  local icon = math.min(HEIGHT - 16, big and WIDTH * 30 // 100 or WIDTH * 40 // 100)
  icons.weather(now.code, 8, (HEIGHT - icon) // 2, icon)
  local left = icon + 16
  local label = now.temp and (now.temp .. "°") or "-"
  local font = big and "digits128" or "bold48"
  local height = big and 128 or 48
  local used = text(left, (HEIGHT - height) // 2 - (big and 0 or 14), label, { font = font })
  local describe = icons.describe(now.code) or ""
  local y = (HEIGHT + height) // 2 + (big and 0 or -4)
  local font = big and "bold24" or "sans18"
  text(left + used // 2, y, describe, { font = font, align = "center", max_w = WIDTH - left - 8 })
  -- The room's temperature, under the sky, where the box has a line to spare.
  -- Read only where it can be drawn: a screen that reads the sensors is redrawn with each reading.
  local line = big and 30 or 22
  local inside = ctx.settings.indoor and y + 2 * line <= HEIGHT and slot("sensors")
  if inside and inside.temp then
    text(left + used // 2, y + line, string.format("%.0f° inside", inside.temp),
      { font = big and "sans24" or "sans18", align = "center", max_w = WIDTH - left - 8 })
  end
end
