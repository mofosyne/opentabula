-- Status widget: OpenTabula (setting name), when a source last fetched (or that the last
-- fetch failed), a box for each saved screen (the one shown filled, home larger), the battery's level (after a battery that fills with it, a USB plug when a
-- computer is connected, or a mains plug on other power) and about how long it has left, the temperature indoors (setting indoor, on by default: the room
-- sensor's, else the panel controller's) and the credit the linked data asks for, if any. The firmware's status bar
-- draws it across the bottom row.
-- If the data is old, a black bar says so, so old numbers are not read as today's.
-- Data: slot("weather"), slot("sensors"). Draw API: docs/api.md
-- Made for a strip one cell high along the bottom, with a rule above; works wider than 2 cells best.

local hours = require("hours")

-- A plug, 12 x 19, its top left at x, y.
local function plug(x, y)
  rect(x + 2, y, 2, 5, { fill = true })
  rect(x + 8, y, 2, 5, { fill = true })
  rect(x, y + 5, 12, 7, { fill = true })
  polygon({ x + 1, y + 12, x + 11, y + 12, x + 8, y + 15, x + 4, y + 15 })
  rect(x + 5, y + 15, 2, 4, { fill = true })
end

-- A USB plug on its side, 29 x 14: the cable, the grip, and the metal end with its two holes.
local function usb(x, y)
  rect(x, y + 6, 4, 2, { fill = true })
  rect(x + 4, y, 12, 14, { fill = true })
  rect(x + 16, y + 1, 13, 12, { fill = true })
  rect(x + 16, y + 2, 12, 10, { fill = true, color = WHITE })
  rect(x + 20, y + 4, 4, 2, { fill = true })
  rect(x + 20, y + 8, 4, 2, { fill = true })
end

-- A battery on its side, 28 x 14, filled to percent.
local function cell(x, y, percent)
  rect(x, y, 26, 14, { fill = true })
  rect(x + 2, y + 2, 22, 10, { fill = true, color = WHITE })
  rect(x + 26, y + 4, 2, 6, { fill = true })
  local level = math.floor(18 * math.max(0, math.min(100, percent)) / 100 + 0.5)
  if percent > 0 then rect(x + 4, y + 4, math.max(1, level), 6, { fill = true }) end
end

-- One box a screen from x, level with cy: the one shown filled, home (number 1) larger.
local function boxes(screens, shown, x, cy)
  for i, n in ipairs(screens) do
    local size = n == 1 and 14 or 10
    local left, top = x + (i - 1) * 16 + (14 - size) // 2, cy - size // 2
    rect(left, top, size, size, { fill = true })
    if n ~= shown then rect(left + 2, top + 2, size - 4, size - 4, { fill = true, color = WHITE }) end
  end
end

-- Spaces at least w wide: room in the line of text for an icon drawn over it.
local function room_for(w)
  local space = ""
  while text_width(space, "sans18") < w do space = space .. " " end
  return space
end

-- A number of days, roughly: "5 hours", "9 days", "6 weeks", "4 months", "1.5 years".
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
  local icon -- one: what the power comes from
  local percent = ctx.battery()
  if percent then
    -- About how long it has left, on battery: from the settings, then from how fast it has gone down.
    local days = board and type(board.battery_days) == "number" and board.battery_days
    local icon_w = 28
    if board and board.computer == true then
      icon, icon_w = function(x, y) usb(x, y + 2) end, 29
    elseif board and board.powered == true then
      icon, icon_w = plug, 12
    else
      icon = function(x, y) cell(x, y + 2, percent) end
    end
    battery = room_for(icon_w + 6) .. percent .. "%"
    parts[#parts + 1] = battery .. (days and (" (" .. span(days) .. " left)") or "")
    battery_at = #parts
  end
  local inside = ctx.settings.indoor and board
  if inside and inside.temp then parts[#parts + 1] = string.format("Inside %.0f°", inside.temp) end
  -- The saved screens, in the order the buttons go through them.
  local screens = board and type(board.screens) == "table" and #board.screens > 1 and board.screens
  local screens_w = screens and #screens * 16 + 16 or 0
  local y = HEIGHT // 2 - 9
  local credit = WIDTH >= 480 and w and type(w.credit) == "string" and w.credit or nil
  local function width(t) return t and text_width(t, "sans18") or 0 end
  local function fits()
    local room = WIDTH - 48 - screens_w - (credit and width(credit) + 24 or 0)
    return width(table.concat(parts, "   ")) <= room
  end
  -- Short of room: the credit without its label ("Open-Meteo.com" still credits it), then
  -- without the time the battery has left, the name, the temperature and the screens.
  if not fits() and credit then credit = credit:gsub("^[^:]*:%s*", "") end
  if not fits() and battery_at then parts[battery_at] = battery end
  if not fits() and ctx.settings.name and #parts > 1 then
    table.remove(parts, 1)
    if battery_at then battery_at = battery_at - 1 end
  end
  if not fits() and battery_at then parts[battery_at + 1] = nil end
  if not fits() then screens, screens_w = nil, 0 end
  -- Still too long (a narrow strip): the credit keeps at most 40 % and the rest is cut.
  local credit_w = credit and math.min(width(credit), WIDTH * 4 // 10) or 0
  local left_w = WIDTH - 48 - screens_w - (credit and credit_w + 24 or 0)
  if battery_at then
    local before = table.concat(parts, "   ", 1, battery_at - 1)
    local x = 24 + (battery_at > 1 and width(before .. "   ") or 0)
    if x + width(battery) <= 24 + left_w then
      icon(x, y)
    else
      -- No room for the icon with its number: neither, nor what follows.
      for i = #parts, battery_at, -1 do parts[i] = nil end
    end
  end
  text(24, y, table.concat(parts, "   "), { font = "sans18", max_w = left_w })
  if screens then
    boxes(screens, board.screen, 24 + math.min(left_w, width(table.concat(parts, "   "))) + 16, HEIGHT // 2)
  end
  if credit then text(WIDTH - 24, y, credit, { font = "sans18", align = "right", max_w = credit_w }) end
end
