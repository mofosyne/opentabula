-- Weather icons for widgets: the same drawings as firmware/scripts/weather.lua.
-- local icons = require("icons"). Draw API: docs/api.md
-- Icons adapted from mofosyne/crosspoint-reader (MIT).
-- weather.lua keeps its own copy until the device offers require (plan phase 2).

local icons = {}

local function cloud(x, y, s, dy, grow, color)
  local function disc(px, py, r)
    circle(x + s * px // 100, y + s * py // 100 + dy, s * r // 100 + grow, { fill = true, color = color })
  end
  disc(30, 58, 20)
  disc(50, 44, 26)
  disc(74, 60, 18)
  rect(x + s * 30 // 100, y + s * 58 // 100 + dy - grow, s * 44 // 100, s * 22 // 100 + 2 * grow,
    { fill = true, color = color })
end

local function sun(cx, cy, r, rays, width)
  circle(cx, cy, r, { fill = true })
  for i = 0, rays - 1 do
    local a = 2 * math.pi * i / rays
    local c, s = math.cos(a), math.sin(a)
    line(cx + c * r * 1.45, cy + s * r * 1.45, cx + c * r * 2, cy + s * r * 2, { width = width })
  end
end

-- Points are given in percent of an s x s square.
local function shape(x, y, s, points, color)
  local p = {}
  for i = 1, #points, 2 do
    p[i] = x + s * points[i] // 100
    p[i + 1] = y + s * points[i + 1] // 100
  end
  polygon(p, { color = color })
end

local function kind(code)
  if code == 0 or code == 1 then return "sun" end
  if code == 2 then return "partly" end
  if code == 45 or code == 48 then return "fog" end
  if (code >= 71 and code <= 77) or code == 85 or code == 86 then return "snow" end
  if code >= 95 then return "storm" end
  if code >= 51 then return "rain" end
  return "cloud"
end

local DESCRIPTION = {
  [0] = "Clear", [1] = "Mostly clear", [2] = "Partly cloudy", [3] = "Cloudy", [45] = "Fog", [48] = "Fog",
  [51] = "Drizzle", [53] = "Drizzle", [55] = "Drizzle", [56] = "Freezing drizzle", [57] = "Freezing drizzle",
  [61] = "Light rain", [63] = "Rain", [65] = "Heavy rain", [66] = "Freezing rain", [67] = "Freezing rain",
  [71] = "Snow", [73] = "Snow", [75] = "Snow", [77] = "Snow", [80] = "Showers", [81] = "Showers",
  [82] = "Heavy showers", [85] = "Snow showers", [86] = "Snow showers", [95] = "Thunderstorm",
  [96] = "Thunderstorm, hail", [99] = "Thunderstorm, hail",
}

-- The icon for a WMO weather code in an s x s square at (x, y).
function icons.weather(code, x, y, s)
  local k, w = kind(code or 3), math.max(2, s // 24)
  local function at(px, py) return x + s * px // 100, y + s * py // 100 end
  local function stroke(x1, y1, x2, y2)
    local ax, ay = at(x1, y1)
    local bx, by = at(x2, y2)
    line(ax, ay, bx, by, { width = w })
  end
  if k == "sun" then
    sun(x + s // 2, y + s // 2, s * 22 // 100, 8, w)
  elseif k == "partly" then
    sun(x + s * 62 // 100, y + s * 36 // 100, s * 17 // 100, 8, w)
    cloud(x, y, s, s * 6 // 100, math.max(2, s // 18), WHITE) -- a white margin round the cloud
    cloud(x, y, s, s * 6 // 100, 0, BLACK)
  elseif k == "cloud" then
    cloud(x, y, s, 0, 0, BLACK)
  elseif k == "fog" then
    cloud(x, y, s, -s * 8 // 100, 0, BLACK)
    stroke(18, 78, 80, 78)
    stroke(28, 90, 90, 90)
  elseif k == "rain" then
    cloud(x, y, s, -s * 8 // 100, 0, BLACK)
    for i = 0, 2 do stroke(37 + 18 * i, 74, 29 + 18 * i, 94) end
  elseif k == "snow" then
    cloud(x, y, s, -s * 8 // 100, 0, BLACK)
    for i = 0, 2 do
      local cx, cy = at(34 + 17 * i, 82 + (i % 2) * 8)
      circle(cx, cy, math.max(2, s // 18), { fill = true })
    end
  else
    cloud(x, y, s, -s * 10 // 100, 0, BLACK)
    shape(x, y, s, { 54, 60, 38, 84, 50, 84, 44, 100, 66, 74, 54, 74, 62, 60 })
  end
end

-- "sun", "partly", "cloud", "fog", "rain", "snow" or "storm".
icons.kind = kind

-- A short description of a WMO weather code, or nil.
function icons.describe(code) return DESCRIPTION[code] end

return icons
