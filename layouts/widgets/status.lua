-- Status widget: OpenTabula (setting name), when a source last fetched (or that the last
-- fetch failed), the battery (a plug on USB or mains power) and about how long it has left, the Wi-Fi signal at the last connection, the
-- temperature indoors (setting indoor, on by default: the room sensor's, else the panel
-- controller's) and the credit the linked data asks for, if any. The firmware's status bar
-- draws it across the bottom row.
-- If the data is old, a black bar says so, so old numbers are not read as today's.
-- Data: slot("weather"), slot("sensors"). Draw API: docs/api.md
-- Made for a strip one cell high along the bottom, with a rule above; works wider than 2 cells best.

local hours = require("hours")

-- A number of days, roughly: "5 hours", "9 days", "6 weeks", "4 months", "1.5 years".
-- Spaces before the battery text that the plug is drawn over, on USB or mains power.
local PLUG = "    "

-- A plug, 12 x 19, its top left at x, y.
local function plug(x, y)
  rect(x + 2, y, 2, 5, { fill = true })
  rect(x + 8, y, 2, 5, { fill = true })
  rect(x, y + 5, 12, 7, { fill = true })
  polygon({ x + 1, y + 12, x + 11, y + 12, x + 8, y + 15, x + 4, y + 15 })
  rect(x + 5, y + 15, 2, 4, { fill = true })
end

local function span(days)
  local function n(x, unit) x = math.floor(x + 0.5); return x .. " " .. unit .. (x == 1 and "" or "s") end
  if days < 2 then return n(math.max(1, days * 24), "hour") end
  if days < 21 then return n(days, "day") end
  if days < 61 then return n(days / 7, "week") end
  if days < 730 then return n(days / 30.4, "month") end
  return string.format("%.1f years", days / 365)
end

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
  local board = slot("sensors")
  -- When a source last fetched: the device's, else the forecast's own.
  local fetched = board and board.fetched_at ~= "" and board.fetched_at or (w and w.updated)
  local failed = board and type(board.last_fetch) == "string" and board.last_fetch:sub(1, 6) == "failed"
  if failed then
    parts[#parts + 1] = "Fetch failed" .. (fetched and (", last " .. hours.ampm(fetched)) or "")
  elseif fetched then
    parts[#parts + 1] = "Fetched " .. hours.ampm(fetched)
  end
  local battery, battery_at
  local percent = ctx.battery()
  if percent then
    -- About how long it has left, on battery: from the settings, then from how fast it has gone down.
    local days = board and type(board.battery_days) == "number" and board.battery_days
    battery = (board and board.powered == true and PLUG or "") .. "Battery " .. percent .. "%"
    parts[#parts + 1] = battery .. (days and (" (" .. span(days) .. " left)") or "")
    battery_at = #parts
  end
  local inside = ctx.settings.indoor and board
  if inside and inside.temp then parts[#parts + 1] = string.format("Inside %.0f°", inside.temp) end
  -- Last, as the first to go when the strip is short of room.
  local wifi
  if board and board.wifi_rssi then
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
  -- without the Wi-Fi signal, then without the time the battery has left.
  if not fits() and credit then credit = credit:gsub("^[^:]*:%s*", "") end
  if not fits() and wifi and parts[#parts] == wifi then parts[#parts] = nil end
  if not fits() and battery_at then parts[battery_at] = battery end
  local left = table.concat(parts, "   ")
  -- Still too long (a narrow strip): the credit keeps at most 40 % and the rest is cut.
  local credit_w = credit and math.min(width(credit), WIDTH * 4 // 10) or 0
  if battery_at and parts[battery_at]:sub(1, #PLUG) == PLUG then
    local before = table.concat(parts, "   ", 1, battery_at - 1)
    local x = 24 + (battery_at > 1 and width(before .. "   ") or 0)
    if x + 12 < WIDTH - 24 then plug(x + 1, y) end
  end
  text(24, y, left, { font = "sans18", max_w = WIDTH - 48 - (credit and credit_w + 24 or 0) })
  if credit then text(WIDTH - 24, y, credit, { font = "sans18", align = "right", max_w = credit_w }) end
end
