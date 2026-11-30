-- Weather screen. Data: slot("weather"). Draw API: docs/api.md
-- Icons and clothing advice adapted from mofosyne/crosspoint-reader (MIT).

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

local function weather_icon(code, x, y, s)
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

local TEE = { 30, 10, 42, 10, 50, 20, 58, 10, 70, 10, 95, 30, 82, 48, 72, 40, 72, 92, 28, 92, 28, 40, 18, 48, 5, 30 }
local SLEEVES = { 30, 8, 42, 8, 50, 18, 58, 8, 70, 8, 90, 32, 95, 92, 82, 92, 74, 46, 72, 94, 28, 94, 26, 46,
  18, 92, 5, 92, 10, 32 }
local COAT = { 30, 6, 42, 6, 50, 16, 58, 6, 70, 6, 90, 30, 95, 94, 82, 94, 74, 44, 74, 100, 26, 100, 26, 44,
  18, 94, 5, 94, 10, 30 }

local clothing = {}

local function outer(shape_points, seam_to)
  return function(x, y, s)
    shape(x, y, s, shape_points)
    if seam_to then
      line(x + s // 2, y + s * 22 // 100, x + s // 2, y + s * seam_to // 100, { width = 2, color = WHITE })
    end
  end
end

clothing["T-shirt"] = outer(TEE)
clothing["Cardigan"] = outer(SLEEVES, 90)
clothing["Jacket"] = outer(SLEEVES, 90)
clothing["Coat"] = outer(COAT, 96)
clothing["Warm coat"] = function(x, y, s)
  outer(COAT, 96)(x, y, s)
  for i = 0, 2 do
    circle(x + s * 58 // 100, y + s * (40 + 17 * i) // 100, math.max(1, s // 22), { fill = true, color = WHITE })
  end
end

clothing["Umbrella"] = function(x, y, s)
  local cx, r = x + s // 2, s * 44 // 100
  local top = y + s * 8 // 100 + r
  circle(cx, top, r, { fill = true })
  rect(x, top + 1, s, r + 1, { fill = true, color = WHITE }) -- keep the top half of the disc
  local w, foot = 3, y + s * 88 // 100
  line(cx, top, cx, foot, { width = w })
  line(cx, foot, cx - s * 10 // 100, foot, { width = w })
  line(cx - s * 10 // 100, foot, cx - s * 10 // 100, y + s * 80 // 100, { width = w })
end

clothing["Sunscreen"] = function(x, y, s) sun(x + s // 2, y + s // 2, s * 20 // 100, 12, 2) end

clothing["Layers"] = function(x, y, s)
  for i = 0, 2 do
    local top = y + s * (22 + 22 * i) // 100
    line(x + s * 10 // 100, top + s * 12 // 100, x + s // 2, top - s * 6 // 100, { width = 3 })
    line(x + s // 2, top - s * 6 // 100, x + s * 90 // 100, top + s * 12 // 100, { width = 3 })
  end
end

-- What to wear and bring for a day.
local function advice(day)
  local list = {}
  local hi, lo = day.max, day.min
  if hi then
    list[1] = hi < 10 and "Warm coat" or hi < 15 and "Coat" or hi < 20 and "Jacket" or hi < 25 and "Cardigan"
      or "T-shirt"
    if lo and lo < 15 and hi >= 18 and hi - lo >= 8 then list[#list + 1] = "Layers" end
  end
  if (day.rain or 0) >= 40 then list[#list + 1] = "Umbrella" end
  if (day.uv or 0) >= 6 then list[#list + 1] = "Sunscreen" end
  return list
end

local WEEKDAYS = { "Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat" }

local function weekday(date) -- "YYYY-MM-DD", Sakamoto's method
  local y, m, d = date:match("^(%d+)-(%d+)-(%d+)$")
  if not y then return "" end
  y, m, d = tonumber(y), tonumber(m), tonumber(d)
  local offset = { 0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4 }
  if m < 3 then y = y - 1 end
  return WEEKDAYS[(y + y // 4 - y // 100 + y // 400 + offset[m] + d) % 7 + 1]
end

local function degrees(v) return v and (v .. "°") or "-" end

function render(ctx)
  local w = slot("weather")

  if w and w.stale then -- a bar in place of the date, so old data is not read as today's
    rect(0, 0, WIDTH, 64, { fill = true })
    text(400, 12, "Out of date: updated " .. (w.updated_day or "") .. " " .. (w.updated or ""),
      { font = "bold32", align = "center", color = WHITE, max_w = 760 })
  else
    text(24, 12, ctx.time("%A %d %B") or "OpenTabula", { font = "bold32", max_w = 520 })
    if w then text(776, 18, w.place, { font = "sans24", align = "right", max_w = 220 }) end
    line(24, 62, 776, 62, { width = 2 })
  end

  if not w or not w.days or not w.days[1] then
    text(400, 180, "No forecast yet", { font = "bold48", align = "center" })
    text(400, 260, "To set up Wi-Fi: press the middle button, then the top one", { align = "center", max_w = 752 })
    return
  end

  local today = w.days[1]
  local now = w.now or { temp = today.max, code = today.code }

  -- now
  weather_icon(now.code, 24, 78, 170)
  local width = text(220, 82, degrees(now.temp), { font = "digits128" })
  text(220 + width // 2, 232, DESCRIPTION[now.code] or "", { font = "bold24", align = "center", max_w = 280 })

  -- today
  line(500, 80, 500, 266)
  text(640, 76, degrees(today.min) .. " to " .. degrees(today.max), { font = "bold48", align = "center" })
  local items = advice(today)
  for i, name in ipairs(items) do -- two per row
    local x = 506 + 140 * ((i - 1) % 2)
    local y = 138 + 50 * ((i - 1) // 2)
    clothing[name](x, y + 2, 40)
    text(x + 44, y + 12, name, { font = "sans18", max_w = 98 })
  end
  if today.morning and today.midday and today.afternoon then
    text(640, 242, "8h " .. degrees(today.morning) .. "   12h " .. degrees(today.midday) .. "   16h " ..
      degrees(today.afternoon), { font = "sans18", align = "center" })
  end

  -- the days after today
  line(24, 276, 776, 276, { width = 2 })
  local shown = math.min(#w.days - 1, 4)
  if shown > 0 then
    local column = 752 // shown
    for i = 1, shown do
      local day = w.days[i + 1]
      local cx = 24 + column * (i - 1) + column // 2
      text(cx, 288, weekday(day.date), { font = "bold24", align = "center" })
      weather_icon(day.code, cx - 36, 316, 72)
      text(cx, 392, degrees(day.min) .. " to " .. degrees(day.max), { font = "sans24", align = "center" })
      if day.rain then text(cx, 422, day.rain .. "% rain", { font = "sans18", align = "center" }) end
      if i > 1 then line(24 + column * (i - 1), 292, 24 + column * (i - 1), 440) end
    end
  end

  -- footer
  local footer = {}
  if w.updated then footer[#footer + 1] = "Updated " .. w.updated end
  local percent = ctx.battery()
  if percent then footer[#footer + 1] = "Battery " .. percent .. "%" end
  text(24, 452, table.concat(footer, "   "), { font = "sans18" })
  text(776, 452, "Weather: Open-Meteo.com", { font = "sans18", align = "right" })
end
