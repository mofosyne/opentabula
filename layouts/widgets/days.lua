-- Forecast widget: one column per coming day, as many as fit the box.
-- Data: slot("weather"). Draw API: docs/api.md

local WEEKDAYS = { "Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat" }

local function weekday(date) -- "YYYY-MM-DD", Sakamoto's method
  local y, m, d = date:match("^(%d+)-(%d+)-(%d+)$")
  if not y then return "" end
  y, m, d = tonumber(y), tonumber(m), tonumber(d)
  local offset = { 0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4 }
  if m < 3 then y = y - 1 end
  return WEEKDAYS[(y + y // 4 - y // 100 + y // 400 + offset[m] + d) % 7 + 1]
end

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
    text(cx, HEIGHT // 2 - 44, weekday(day.date), { font = "bold24", align = "center" })
    text(cx, HEIGHT // 2 - 8, day.min .. "°-" .. day.max .. "°", { font = "sans24", align = "center", max_w = column - 8 })
    if day.rain then text(cx, HEIGHT // 2 + 24, day.rain .. "% rain", { font = "sans18", align = "center" }) end
  end
end
