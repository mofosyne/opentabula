-- Readings widget: named values (a temperature, a door, a power meter) as rows: the name on the
-- left, the value and its unit on the right. Input: readings, kind readings/1 (items: name, value,
-- unit; updated; stale; error). Setting: title (readings.json). Draw API: docs/api.md

local text_ = require("text/1")

local MARGIN = 8

function render(ctx)
  local readings = slot("readings")
  if not readings or not readings.items then
    local why = readings and readings.error and ("Readings: " .. readings.error) or "No readings yet"
    local lines = text_.wrap(why, WIDTH - 2 * MARGIN, { lines = math.max(1, HEIGHT // 24 - 1) })
    local y = (HEIGHT - #lines * 24) // 2
    for i, l in ipairs(lines) do text(WIDTH // 2, y + (i - 1) * 24, l, { align = "center" }) end
    return
  end

  local roomy = HEIGHT >= 200
  local row_font = roomy and "bold24" or "sans18"
  local row_h = text_.height(row_font) + 6
  local top = MARGIN
  if ctx.settings.title ~= "" then
    text(MARGIN, 6, ctx.settings.title, { font = "bold24", max_w = WIDTH - 2 * MARGIN - 40 })
    if readings.stale then text(WIDTH - MARGIN, 10, "old", { font = "sans18", align = "right" }) end
    top = 6 + text_.height("bold24") + 6
  end
  local fit = math.max(0, (HEIGHT - top - MARGIN) // row_h)
  for i = 1, math.min(#readings.items, fit) do
    local item, y = readings.items[i], top + (i - 1) * row_h
    -- The unit goes only with a number ("21.5 °C"), not with "off" or "n/a".
    local value = (item.unit ~= "" and tonumber(item.value)) and (item.value .. " " .. item.unit) or item.value
    local value_w = math.min(text_width(value, row_font), WIDTH // 2)
    text(WIDTH - MARGIN, y, value, { font = row_font, align = "right", max_w = WIDTH // 2 })
    text(MARGIN, y + (text_.height(row_font) - text_.height("sans18")) // 2, item.name, { font = "sans18", max_w = WIDTH - 2 * MARGIN - value_w - 8 })
    if i < math.min(#readings.items, fit) then
      line(MARGIN, y + row_h - 3, WIDTH - MARGIN, y + row_h - 3)
    end
  end
end
