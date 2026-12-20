-- Status widget: OpenTabula (setting name), when the weather was updated, the battery, the
-- Wi-Fi signal at the last connection (or that the last fetch failed), the
-- temperature indoors (setting indoor, on by default: the room sensor's, else the panel
-- controller's) and the credit the linked data asks for, if any. The firmware's status bar
-- draws it across the bottom row.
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
  if ctx.settings.name then parts[#parts + 1] = "OpenTabula" end
  if w and w.updated then parts[#parts + 1] = "Updated " .. hours.ampm(w.updated) end
  local percent = ctx.battery()
  if percent then parts[#parts + 1] = "Battery " .. percent .. "%" end
  local board = slot("sensors")
  local inside = ctx.settings.indoor and board
  if inside and inside.temp then parts[#parts + 1] = string.format("Inside %.0f°", inside.temp) end
  -- Last, as the first to go when the strip is short of room; a failed fetch stays.
  local wifi
  if board and type(board.last_fetch) == "string" and board.last_fetch:sub(1, 6) == "failed" then
    parts[#parts + 1] = "Fetch failed"
  elseif board and board.wifi_rssi then
    wifi = "Wi-Fi " .. board.wifi_rssi .. " dBm"
    parts[#parts + 1] = wifi
  end
  local y = HEIGHT // 2 - 9
  local credit = WIDTH >= 480 and w and type(w.credit) == "string" and w.credit or nil
  local function width(t) return t and text_width(t, "sans18") or 0 end
  local function fits()
    local room = WIDTH - 48 - (credit and width(credit) + 24 or 0)
    return width(table.concat(parts, "   ")) <= room
  end
  -- Short of room: the credit without its label ("Open-Meteo.com" still credits it), then
  -- without the Wi-Fi signal.
  if not fits() and credit then credit = credit:gsub("^[^:]*:%s*", "") end
  if not fits() and wifi and parts[#parts] == wifi then parts[#parts] = nil end
  local left = table.concat(parts, "   ")
  -- Still too long (a narrow strip): the credit keeps at most 40 % and the rest is cut.
  local credit_w = credit and math.min(width(credit), WIDTH * 4 // 10) or 0
  text(24, y, left, { font = "sans18", max_w = WIDTH - 48 - (credit and credit_w + 24 or 0) })
  if credit then text(WIDTH - 24, y, credit, { font = "sans18", align = "right", max_w = credit_w }) end
end
