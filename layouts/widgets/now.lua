-- Now widget: the weather icon, the temperature now, what the sky is doing, and today's low,
-- high and chance of rain (setting today, on by default).
-- Data: slot("weather"), and slot("sensors") for the indoor temperature (setting indoor, on by
-- default: the room sensor's, else the panel controller's). Libraries: layouts/lib. Draw API: docs/api.md
-- With the input air linked (kind air-quality/1), a last line has the air in a word: "Air good".
-- Best in 2 x 2 cells or more; smaller boxes show the icon and a smaller number.

local icons = require("icons")
local forecast = require("forecast")
local notices = require("notices")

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
  local describe = icons.describe(now.code) or ""
  local font_line = big and "bold24" or "sans18"
  local room = WIDTH - left - 8
  -- The lines under the number, as many as the box has room for: the sky, today's low and
  -- high and chance of rain (as the days widget gives for the others), the room's temperature.
  local line = big and 28 or 22
  local spare = (HEIGHT - height) // line
  local lines = { describe }
  local range = ctx.settings.today and today.min and today.max
    and string.format("%.0f° to %.0f°", today.min, today.max)
  local rain = ctx.settings.today and today.rain and (today.rain .. "% rain")
  if range and rain and text_width(range .. ", " .. rain, big and "sans24" or "sans18") <= room then
    range, rain = range .. ", " .. rain, nil
  end
  if range and #lines < spare then lines[#lines + 1] = range end
  if rain and #lines < spare then lines[#lines + 1] = rain end
  local air = #lines < spare and notices.air_now(slot("air"), ctx.settings.air_index)
  if air then lines[#lines + 1] = "Air " .. air end
  -- Read only where it can be drawn: a screen that reads the sensors is redrawn with each reading.
  local inside = ctx.settings.indoor and #lines < spare and slot("sensors")
  if inside and inside.temp then lines[#lines + 1] = string.format("%.0f° inside", inside.temp) end
  local top = math.max(0, (HEIGHT - height - #lines * line) // 2)
  -- One centre for the number and its lines, so that the widest clears the icon.
  local function line_font(i) return i == 1 and font_line or big and "sans24" or "sans18" end
  local widest = text_width(label, font)
  for i, value in ipairs(lines) do widest = math.max(widest, math.min(room, text_width(value, line_font(i)))) end
  local cx = left + widest // 2
  text(cx, top, label, { font = font, align = "center" })
  for i, value in ipairs(lines) do
    text(cx, top + height + 2 + (i - 1) * line, value, { font = line_font(i), align = "center", max_w = room })
  end
end
