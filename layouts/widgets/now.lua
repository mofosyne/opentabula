-- Now widget: the weather icon, the temperature now and what the sky is doing.
-- Data: slot("weather"). Libraries: layouts/lib. Draw API: docs/api.md
-- Best in 2 x 2 cells or more; smaller boxes show the icon and a smaller number.

local icons = require("icons")

function render(ctx)
  local w = slot("weather")
  local today = w and w.days and w.days[1]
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
  text(left + used // 2, (HEIGHT + height) // 2 + (big and 0 or -4), describe,
    { font = big and "bold24" or "sans18", align = "center", max_w = WIDTH - left - 8 })
end
