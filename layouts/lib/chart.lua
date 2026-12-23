-- Charts for widgets: sparklines, line graphs, bars and low-high ranges.
-- local chart = require("chart"). Draw API: docs/api.md
--
-- Every chart draws inside the box (x, y, w, h) it is given, in the widget's own
-- coordinates. `values` is a list of numbers; `false` marks a gap (set
-- `values.n` if the list ends in gaps). Labels are left out when the box is too
-- small for them. With no numbers at all, the box says "No data".

local chart = {}

local FONT = "sans18"
local LABEL_H = 22 -- line height of sans18

local function count(values) return values.n or #values end

local function value_at(values, i)
  local v = values[i]
  if type(v) == "number" and v == v then return v end -- skips false, nil, NaN
  return nil
end

-- Lowest and highest number in any of the lists, or nil when there are none.
local function extent(...)
  local lo, hi
  for _, values in ipairs({ ... }) do
    for i = 1, count(values) do
      local v = value_at(values, i)
      if v then
        if not lo or v < lo then lo = v end
        if not hi or v > hi then hi = v end
      end
    end
  end
  return lo, hi
end

-- The value range to draw: opts.min and opts.max win; a flat line gets room.
local function range_of(opts, lo, hi)
  lo, hi = opts.min or lo, opts.max or hi
  if hi <= lo then lo, hi = lo - 1, hi + 1 end
  return lo, hi
end

local function label(v, opts)
  if opts.decimals then return string.format("%." .. opts.decimals .. "f", v) .. (opts.unit or "") end
  return string.format("%d", math.floor(v + 0.5)) .. (opts.unit or "")
end

local function empty(x, y, w, h, opts)
  local message = opts.empty or "No data"
  if h >= LABEL_H then
    text(x + w // 2, y + (h - LABEL_H) // 2, message, { font = FONT, align = "center", max_w = w - 4 })
  end
end

-- Grid levels for lo..hi in at most `most` steps: a step of 1, 2 or 5 times a power of
-- ten, no finer than `finest`, with lo and hi moved out to whole steps.
local function levels(lo, hi, most, finest)
  local step = math.max(finest, (hi - lo) / math.max(1, most))
  step = 10 ^ math.floor(math.log(step, 10) + 1e-9)
  while true do
    for _, m in ipairs({ 1, 2, 5 }) do
      local s = step * m
      if s >= finest - 1e-9 then
        local a, b = math.floor(lo / s + 1e-9) * s, math.ceil(hi / s - 1e-9) * s
        if b <= a then b = a + s end
        if (b - a) / s <= most + 1e-9 then return a, b, s end
      end
    end
    step = step * 10
  end
end

-- A light grey line, for grid lines and markers that should not compete with data. (It was
-- dotted before grey; `gap` is kept for widgets that pass it.)
function chart.dotted(x1, y1, x2, y2, gap)
  line(x1, y1, x2, y2, { color = LIGHT })
end

-- Pixel positions of point i of n, and of value v, inside the plot area.
local function plotter(x, y, w, h, n, lo, hi)
  local function px(i)
    if n <= 1 then return x + w // 2 end
    return math.floor(x + (i - 1) * (w - 1) / (n - 1) + 0.5)
  end
  local function py(v)
    return math.floor(y + (h - 1) - (v - lo) / (hi - lo) * (h - 1) + 0.5)
  end
  return px, py
end

-- The polyline through the values, broken at gaps. Lone points get a dot.
local function trace(values, px, py, width)
  local n = count(values)
  for i = 1, n do
    local v = value_at(values, i)
    if v then
      local nxt = i < n and value_at(values, i + 1)
      local before = i > 1 and value_at(values, i - 1)
      if nxt then
        line(px(i), py(v), px(i + 1), py(nxt), { width = width })
      elseif not before then
        circle(px(i), py(v), math.max(1, width), { fill = true })
      end
    end
  end
end

-- The turning points of the line: the highs and lows it moves at least `swing` away from
-- before turning back, as {i, v, high}, and the highest and lowest points. A flat top or
-- bottom counts at its middle.
local function turns(values, swing)
  local out = {}
  local dir, ext, first_i = 0, nil, nil
  local hi, lo -- before the first turn: the highest and lowest so far, each {i1, i2, v}
  local function at(e) return (e[1] + e[2]) // 2 end
  for i = 1, count(values) do
    local v = value_at(values, i)
    if v then
      first_i = first_i or i
      if dir == 0 then
        if not hi or v > hi[3] then hi = { i, i, v } elseif v == hi[3] then hi[2] = i end
        if not lo or v < lo[3] then lo = { i, i, v } elseif v == lo[3] then lo[2] = i end
        if hi[3] - lo[3] >= swing then
          -- The earlier of the two is a turn (unless it is the start); the later one leads on.
          local done, going = lo, hi
          dir = 1
          if hi[1] < lo[1] then done, going, dir = hi, lo, -1 end
          if done[1] > first_i then out[#out + 1] = { at(done), done[3], dir < 0 } end
          ext = going
        end
      elseif (dir > 0 and v > ext[3]) or (dir < 0 and v < ext[3]) then
        ext = { i, i, v }
      elseif v == ext[3] then
        ext[2] = i
      elseif math.abs(ext[3] - v) >= swing then
        out[#out + 1] = { at(ext), ext[3], dir > 0 }
        dir, ext = -dir, { i, i, v }
      end
    end
  end
  -- The highest and lowest points too, ends included, unless a turn already shows them: a
  -- line that only rises still says from where to where.
  if hi and lo and hi[3] - lo[3] >= swing then
    local top, bottom = { 0, 0, -math.huge }, { 0, 0, math.huge }
    for i = 1, count(values) do
      local v = value_at(values, i)
      if v then
        if v > top[3] then top = { i, i, v } elseif v == top[3] and top[2] == i - 1 then top[2] = i end
        if v < bottom[3] then bottom = { i, i, v } elseif v == bottom[3] and bottom[2] == i - 1 then bottom[2] = i end
      end
    end
    local function shown(v, high)
      for _, t in ipairs(out) do
        if t[2] == v and t[3] == high then return true end
      end
    end
    if not shown(top[3], true) then out[#out + 1] = { at(top), top[3], true } end
    if not shown(bottom[3], false) then out[#out + 1] = { at(bottom), bottom[3], false } end
  end
  return out
end

-- Fills under the line down to `bottom`, column by column, so it is not held
-- to polygon()'s 32 points. style: "solid", "light" (light grey; white where the device
-- has no grey), "lines" (vertical hatching) or "dots".
local function fill_under(values, px, py, bottom, style)
  local n = count(values)
  for i = 1, n - 1 do
    local a, b = value_at(values, i), value_at(values, i + 1)
    if a and b then
      local x1, x2 = px(i), px(i + 1)
      for cx = x1, x2 do
        local t = x2 > x1 and (cx - x1) / (x2 - x1) or 0
        local top = math.floor(py(a) + (py(b) - py(a)) * t + 0.5)
        if style == "solid" then
          line(cx, top, cx, bottom)
        elseif style == "light" then
          line(cx, top, cx, bottom, { color = LIGHT })
        elseif style == "lines" then
          if cx % 3 == 0 then line(cx, top, cx, bottom) end
        elseif cx % 3 == 0 then -- dots
          for cy = bottom - ((bottom - top) % 3), top + 1, -3 do rect(cx, cy, 1, 1, { fill = true }) end
        end
      end
    end
  end
end

-- A bare line using the box's full height. opts: width (line), min, max, last
-- (a dot on the last value).
function chart.spark(x, y, w, h, values, opts)
  opts = opts or {}
  local lo, hi = extent(values)
  if not lo then return empty(x, y, w, h, opts) end
  local width = opts.width or 2
  local pad = opts.last and width + 2 or width // 2
  lo, hi = range_of(opts, lo, hi)
  local px, py = plotter(x + pad, y + pad, w - 2 * pad, h - 2 * pad, count(values), lo, hi)
  trace(values, px, py, width)
  if opts.last then
    for i = count(values), 1, -1 do
      local v = value_at(values, i)
      if v then
        circle(px(i), py(v), width + 2, { fill = true })
        break
      end
    end
  end
end

-- A line graph with its top and bottom values labelled on the left.
-- opts: min, max, unit ("°"), decimals (in the value labels), fill ("solid", "light", "lines", "dots"), width,
-- mark (index of a point to mark with a dotted line, such as "now"),
-- ticks (x axis labels: a list of {index, "text"}), labels (false to leave the
-- value labels out), peaks (a swing: each high and low the line turns at by at least this
-- much is labelled with its value, in place of the labels on the left), grid (a number: grey
-- lines at round values, each labelled on the left, as many as fit the height, never closer
-- than this, such as 1 for whole degrees; not with peaks).
function chart.line(x, y, w, h, values, opts)
  opts = opts or {}
  local lo, hi = extent(values)
  if not lo then return empty(x, y, w, h, opts) end
  lo, hi = range_of(opts, lo, hi)
  local width = opts.width or 2
  local gutter = 0
  -- Peak labels need a line of room above and below the plot, which comes first.
  local peaks = opts.peaks and h >= 3 * LABEL_H and opts.peaks
  local axis = (opts.ticks and h >= (peaks and 5 or 3) * LABEL_H + 8) and LABEL_H + 4 or 0
  local shared_axis = peaks and opts.ticks and axis == 0
  h = h - axis
  local show_labels = not peaks and opts.labels ~= false and h >= 2 * LABEL_H + 8 and w >= 120
  -- The plot area keeps the line inside the box: labels sit level with its ends.
  local inset = width // 2 + 1
  local area_y = y + (peaks and LABEL_H or show_labels and LABEL_H // 2 or inset)
  local area_h = h - (peaks and 2 * LABEL_H or show_labels and LABEL_H or 2 * inset)
  -- The values labelled: the top and bottom, or each grid level.
  local marks = { hi, lo }
  if show_labels and opts.grid then
    local most = math.max(1, (area_h - 1) // (LABEL_H + 2))
    local step
    local finest = type(opts.grid) == "number" and opts.grid > 0 and opts.grid or 1
    lo, hi, step = levels(lo, hi, most, finest)
    marks = {}
    for k = 0, math.floor((hi - lo) / step + 0.5) do marks[#marks + 1] = lo + k * step end
  end
  if show_labels then
    for _, v in ipairs(marks) do gutter = math.max(gutter, text_width(label(v, opts), FONT) + 8) end
  end
  local area_x, area_w = x + gutter, w - gutter
  local px, py = plotter(area_x + inset, area_y, area_w - 2 * inset, area_h, count(values), lo, hi)
  if show_labels then
    for _, v in ipairs(marks) do
      local ly = py(v)
      -- Level with its line: the top label at the top of the box, the bottom one at the bottom.
      local ty = area_h > 1 and math.floor(y + (ly - area_y) * (h - LABEL_H) / (area_h - 1) + 0.5) or y
      text(x + gutter - 6, ty, label(v, opts), { font = FONT, align = "right" })
      chart.dotted(area_x, ly, x + w - 1, ly)
    end
  end
  if opts.fill then fill_under(values, px, py, area_y + area_h - 1, opts.fill) end
  if opts.mark and opts.mark >= 1 and opts.mark <= count(values) then
    chart.dotted(px(opts.mark), y, px(opts.mark), y + h - 1, 3)
  end
  trace(values, px, py, width)
  -- Labels that would overlap one already drawn move or are left out.
  local placed = {}
  local function taken(l, r, t, b)
    for _, p in ipairs(placed) do
      if l < p[2] + 6 and r + 6 > p[1] and t < p[4] and b > p[3] then return p end
    end
  end
  if axis > 0 or shared_axis then
    -- Below the labels of the lows; or in their row, where there is no room for two.
    local bottom = area_y + area_h - 1 + (axis > 0 and peaks and LABEL_H or 0)
    local ty = shared_axis and bottom + 1 or bottom + 5
    local free = x -- labels that would touch the one before are left out
    for _, tick in ipairs(opts.ticks) do
      local i, name = tick[1], tick[2]
      if i >= 1 and i <= count(values) then
        local tx = px(i)
        -- Keep labels inside the box at either end.
        local half = text_width(name, FONT) // 2
        local cx = math.max(x + half, math.min(x + w - 1 - half, tx))
        if cx - half >= free then
          if not shared_axis then line(tx, bottom, tx, bottom + 4) end
          text(cx, ty, name, { font = FONT, align = "center" })
          placed[#placed + 1] = { cx - half, cx + half, ty, ty + LABEL_H }
          free = cx + half + 8
        end
      end
    end
  end
  if peaks then
    for _, turn in ipairs(turns(values, peaks)) do
      local name = label(turn[2], opts)
      local half = text_width(name, FONT) // 2
      local cx = math.max(x + half, math.min(x + w - 1 - half, px(turn[1])))
      local above, below = py(turn[2]) - LABEL_H - 1, py(turn[2]) + width + 1
      -- A high above its point, a low below. Where a time mark is in a low's way, just left or
      -- right of the mark: above the point it would sit on the line.
      local ty = turn[3] and above or below
      local spots = { cx }
      local mark = not turn[3] and taken(cx - half, cx + half, ty, ty + LABEL_H)
      if mark then
        local left, right = mark[1] - 14 - half, mark[2] + 14 + half
        ty = mark[3] -- level with it
        spots = cx - left <= right - cx and { left, right } or { right, left }
      end
      for _, sx in ipairs(spots) do
        if sx - half >= x and sx + half <= x + w and not taken(sx - half, sx + half, ty, ty + LABEL_H) then
          text(sx, ty, name, { font = FONT, align = "center" })
          placed[#placed + 1] = { sx - half, sx + half, ty, ty + LABEL_H }
          break
        end
      end
    end
  end
end

-- Bars from a baseline. opts: max (default the largest value), unit,
-- labels (a list drawn under the bars), values (true to print each value
-- above its bar), outline (true for hollow bars).
function chart.bars(x, y, w, h, values, opts)
  opts = opts or {}
  local n = count(values)
  local lo, hi = extent(values)
  if not lo or n == 0 then return empty(x, y, w, h, opts) end
  local top = math.max(opts.max or hi, 1)
  local slot = w / n
  local bar_w = math.max(1, math.floor(math.min(slot * 0.6, 48)))
  local below = (opts.labels and h >= 3 * LABEL_H) and LABEL_H or 0
  local above = (opts.values and h >= 3 * LABEL_H) and LABEL_H or 0
  local base = y + h - 1 - below
  local tallest = h - below - above - 1
  line(x, base, x + w - 1, base)
  for i = 1, n do
    local cx = math.floor(x + slot * (i - 0.5))
    local v = value_at(values, i)
    if v then
      local bar_h = math.floor(math.max(0, math.min(v, top)) / top * tallest + 0.5)
      if bar_h > 0 then
        rect(cx - bar_w // 2, base - bar_h, bar_w, bar_h, { fill = not opts.outline })
      end
      if above > 0 then
        text(cx, base - bar_h - LABEL_H, label(v, opts), { font = FONT, align = "center", max_w = math.floor(slot) })
      end
    end
    if below > 0 and opts.labels[i] then
      text(cx, base + 2, opts.labels[i], { font = FONT, align = "center", max_w = math.floor(slot) })
    end
  end
end

-- One upright bar per entry from its low to its high, such as each day's
-- temperatures, all on one scale. opts: unit, labels (a list drawn under the
-- bars), min, max.
function chart.range(x, y, w, h, lows, highs, opts)
  opts = opts or {}
  local n = math.max(count(lows), count(highs))
  local lo, hi = extent(lows, highs)
  if not lo then return empty(x, y, w, h, opts) end
  lo, hi = range_of(opts, lo, hi)
  local slot = w / n
  local numbers = h >= 4 * LABEL_H and slot >= 40
  local below = (opts.labels and h >= 5 * LABEL_H) and LABEL_H + 2 or 0
  local area_y = y + (numbers and LABEL_H or 0)
  local area_h = h - below - (numbers and 2 * LABEL_H or 0)
  local bar_w = math.max(3, math.floor(math.min(slot * 0.3, 16)))
  local _, py = plotter(x, area_y, w, area_h, n, lo, hi)
  for i = 1, n do
    local cx = math.floor(x + slot * (i - 0.5))
    local low, high = value_at(lows, i), value_at(highs, i)
    if low and high then
      local top, bottom = py(high), py(low)
      rect(cx - bar_w // 2, top, bar_w, math.max(bottom - top, 2), { fill = true })
      if numbers then
        text(cx, top - LABEL_H, label(high, opts), { font = FONT, align = "center" })
        text(cx, bottom + 2, label(low, opts), { font = FONT, align = "center" })
      end
    end
    if below > 0 and opts.labels[i] then
      text(cx, y + h - LABEL_H, opts.labels[i], { font = FONT, align = "center", max_w = math.floor(slot) })
    end
  end
end

return chart
