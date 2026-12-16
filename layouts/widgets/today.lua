-- Today widget: today's high, the low beside it, and what to wear and bring.
-- Data: slot("weather"). Libraries: layouts/lib. Draw API: docs/api.md
-- Two items to a row; as many as fit the box.

local clothing = require("clothing")
local forecast = require("forecast")

local function degrees(v) return v and (v .. "°") or "-" end

function render(ctx)
  local days = forecast.days(slot("weather"), ctx)
  local today = days and days[1]
  if not today then
    text(WIDTH // 2, HEIGHT // 2 - 12, "No forecast yet", { align = "center", max_w = WIDTH - 8 })
    return
  end
  local roomy = HEIGHT >= 180
  -- The high, large, with the low beside it in smaller text where it fits.
  local big, small = roomy and "bold48" or "bold32", roomy and "sans24" or "sans18"
  local high, low = degrees(today.max), today.min and ("low " .. degrees(today.min))
  local hw = text_width(high, big)
  local lw = low and text_width(low, small) + 12 or 0
  if hw + lw > WIDTH - 8 then low, lw = nil, 0 end
  local left = (WIDTH - hw - lw) // 2
  text(left, 4, high, { font = big })
  if low then text(left + hw + 12, roomy and 24 or 14, low, { font = small }) end
  local top = roomy and 64 or 44
  local cols = WIDTH >= 280 and 2 or 1
  local cell = WIDTH // cols
  for i, name in ipairs(clothing.advice(today)) do
    local x = cell * ((i - 1) % cols) + 8
    local y = top + 50 * ((i - 1) // cols)
    if y + 44 > HEIGHT - (roomy and 28 or 0) then break end
    clothing.draw(name, x, y + 2, 40)
    text(x + 44, y + 12, name, { font = "sans18", max_w = cell - 60 })
  end
  if roomy and today.morning and today.midday and today.afternoon then
    text(WIDTH // 2, HEIGHT - 26, "8am " .. degrees(today.morning) .. "   12pm " .. degrees(today.midday)
      .. "   4pm " .. degrees(today.afternoon), { font = "sans18", align = "center", max_w = WIDTH - 8 })
  end
end
