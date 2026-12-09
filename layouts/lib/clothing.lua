-- Clothing and what-to-bring icons, and the advice for a day's forecast.
-- Adapted from mofosyne/crosspoint-reader (MIT). Draw API: docs/api.md

local clothing = {}

-- Points are given in percent of an s x s square.
local function shape(x, y, s, points, color)
  local p = {}
  for i = 1, #points, 2 do
    p[i] = x + s * points[i] // 100
    p[i + 1] = y + s * points[i + 1] // 100
  end
  polygon(p, { color = color })
end

local function sun(cx, cy, r, rays, width)
  circle(cx, cy, r, { fill = true })
  for i = 0, rays - 1 do
    local a = 2 * math.pi * i / rays
    local c, s = math.cos(a), math.sin(a)
    line(cx + c * r * 1.45, cy + s * r * 1.45, cx + c * r * 2, cy + s * r * 2, { width = width })
  end
end

local TEE = { 30, 10, 42, 10, 50, 20, 58, 10, 70, 10, 95, 30, 82, 48, 72, 40, 72, 92, 28, 92, 28, 40, 18, 48, 5, 30 }
local SLEEVES = { 30, 8, 42, 8, 50, 18, 58, 8, 70, 8, 90, 32, 95, 92, 82, 92, 74, 46, 72, 94, 28, 94, 26, 46,
  18, 92, 5, 92, 10, 32 }
local COAT = { 30, 6, 42, 6, 50, 16, 58, 6, 70, 6, 90, 30, 95, 94, 82, 94, 74, 44, 74, 100, 26, 100, 26, 44,
  18, 94, 5, 94, 10, 30 }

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
function clothing.advice(day)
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

-- Draws the icon named by an advice entry, in an s x s square at x, y.
function clothing.draw(name, x, y, s)
  local f = clothing[name]
  if f then f(x, y, s) end
end

return clothing
