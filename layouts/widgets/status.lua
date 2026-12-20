-- Status widget: when the weather was updated, the battery, the temperature indoors (setting
-- indoor, on by default: the room sensor's, else the panel controller's) and the data credit.
-- If the data is old, a black bar says so, so old numbers are not read as today's.
-- Data: slot("weather"), slot("sensors"). Draw API: docs/api.md
-- Made for a strip one cell high along the bottom, with a rule above; works wider than 2 cells best.

local hours = require("hours")
function render(ctx)
  local w = slot("weather")
  if w and w.stale then
    rect(0, 0, WIDTH, HEIGHT, { fill = true })
    text(WIDTH // 2, HEIGHT // 2 - 12, "Out of date: updated " .. (w.updated_day or "") .. " " .. (hours.ampm(w.updated) or ""),
      { font = "bold24", align = "center", color = WHITE, max_w = WIDTH - 16 })
    return
  end
  -- A rule along the top: the strip is apart from the scene above it.
  line(0, 0, WIDTH - 1, 0)
  local parts = {}
  if w and w.updated then parts[#parts + 1] = "Updated " .. hours.ampm(w.updated) end
  local percent = ctx.battery()
  if percent then parts[#parts + 1] = "Battery " .. percent .. "%" end
  local inside = ctx.settings.indoor and slot("sensors")
  if inside and inside.temp then parts[#parts + 1] = string.format("Inside %.0f°", inside.temp) end
  local y = HEIGHT // 2 - 9
  local credit = WIDTH >= 480
  text(24, y, table.concat(parts, "   "), { font = "sans18", max_w = credit and WIDTH // 2 or WIDTH - 48 })
  if credit then text(WIDTH - 24, y, "Weather: Open-Meteo.com", { font = "sans18", align = "right", max_w = WIDTH // 2 - 16 }) end
end
