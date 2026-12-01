-- Forecast widget: one column per coming day, as many as fit the box.
-- Data: slot("weather"). Libraries: layouts/lib. Draw API: docs/api.md

local dates = require("dates")

function render(ctx)
  local w = slot("weather")
  if not w or not w.days or #w.days < 2 then
    text(WIDTH // 2, HEIGHT // 2 - 12, "No forecast yet", { align = "center" })
    return
  end
  local shown = math.min(#w.days - 1, WIDTH // 100)
  local column = WIDTH // shown
  for i = 1, shown do
    local day = w.days[i + 1]
    local cx = column * (i - 1) + column // 2
    if i > 1 then line(column * (i - 1), 8, column * (i - 1), HEIGHT - 8) end
    text(cx, HEIGHT // 2 - 44, dates.weekday(day.date), { font = "bold24", align = "center" })
    text(cx, HEIGHT // 2 - 8, day.min .. "°-" .. day.max .. "°", { font = "sans24", align = "center", max_w = column - 8 })
    if day.rain then text(cx, HEIGHT // 2 + 24, day.rain .. "% rain", { font = "sans18", align = "center" }) end
  end
end
