-- Today widget: today's low to high, and what to wear and bring.
-- Data: slot("weather"). Libraries: layouts/lib. Draw API: docs/api.md
-- Two items to a row; as many as fit the box.

local clothing = require("clothing")

local function degrees(v) return v and (v .. "°") or "-" end

function render(ctx)
  local w = slot("weather")
  local today = w and w.days and w.days[1]
  if not today then
    text(WIDTH // 2, HEIGHT // 2 - 12, "No forecast yet", { align = "center", max_w = WIDTH - 8 })
    return
  end
  local roomy = HEIGHT >= 180
  text(WIDTH // 2, 4, degrees(today.min) .. " to " .. degrees(today.max),
    { font = roomy and "bold48" or "bold32", align = "center", max_w = WIDTH - 8 })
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
    text(WIDTH // 2, HEIGHT - 26, "8h " .. degrees(today.morning) .. "   12h " .. degrees(today.midday)
      .. "   16h " .. degrees(today.afternoon), { font = "sans18", align = "center", max_w = WIDTH - 8 })
  end
end
