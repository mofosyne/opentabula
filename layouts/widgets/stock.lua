-- Stock widget: items and their counts from an inventory source, the ones running
-- low first and marked. Input: stock, kind inventory/1 (items: name and count;
-- low: names; updated; error). Setting: only_low (stock.json). Draw API: docs/api.md

local hours = require("hours")
local text_ = require("text/1")

local MARGIN = 8

function render(ctx)
  local stock = slot("stock")
  local roomy = HEIGHT >= 200
  if not stock or not stock.items then
    local why = stock and stock.error and ("Stock: " .. stock.error) or "No stock data yet"
    local lines = text_.wrap(why, WIDTH - 2 * MARGIN, { lines = math.max(1, HEIGHT // 24 - 1) })
    local y = (HEIGHT - #lines * 24) // 2
    for i, l in ipairs(lines) do text(WIDTH // 2, y + (i - 1) * 24, l, { align = "center" }) end
    return
  end

  local is_low = {}
  for _, name in ipairs(stock.low or {}) do is_low[name] = true end
  -- The low items first, fewest first; then the rest as given.
  local low, rest = {}, {}
  for _, item in ipairs(stock.items) do
    if is_low[item.name] then low[#low + 1] = item else rest[#rest + 1] = item end
  end
  table.sort(low, function(a, b) return a.count < b.count end)
  local rows = low
  if not ctx.settings.only_low then
    rows = {}
    for _, item in ipairs(low) do rows[#rows + 1] = item end
    for _, item in ipairs(rest) do rows[#rows + 1] = item end
  end

  local row_font = roomy and "sans24" or "sans18"
  local row_h = text_.height(row_font) + 4
  text(MARGIN, 6, "Stock", { font = "bold24" })
  local heading = #low == 0 and "all fine" or (#low .. " low")
  text(WIDTH - MARGIN, 10, heading, { font = "sans18", align = "right" })

  local footer_h = roomy and 24 or 0
  local top = 6 + text_.height("bold24") + 4
  local fit = math.max(0, (HEIGHT - top - footer_h - MARGIN) // row_h)
  -- Keep a line for "+N more" unless everything fits.
  local shown = #rows <= fit and #rows or math.max(0, fit - 1)
  local count_w = text_width("0000", row_font)
  for i = 1, shown do
    local item, y = rows[i], top + (i - 1) * row_h
    text(MARGIN, y, item.name, { font = row_font, max_w = WIDTH - 2 * MARGIN - count_w - 8 })
    local number = tostring(item.count)
    if is_low[item.name] then
      -- Low: the count in a black box.
      local w = math.max(text_width(number, row_font) + 12, 36)
      rect(WIDTH - MARGIN - w, y, w, row_h - 2, { fill = true })
      text(WIDTH - MARGIN - 6, y + 1, number, { font = row_font, align = "right", color = WHITE })
    else
      text(WIDTH - MARGIN - 6, y + 1, number, { font = row_font, align = "right" })
    end
  end
  if shown < #rows then
    text(MARGIN, top + shown * row_h, "+" .. (#rows - shown) .. " more", { font = "sans18" })
  end
  if roomy then
    local note = stock.error and ("Out of date: " .. stock.error) or (stock.updated and ("Changed " .. hours.ampm(stock.updated)))
    if note then text(MARGIN, HEIGHT - 26, note, { font = "sans18", max_w = WIDTH - 2 * MARGIN }) end
  elseif stock.error then
    text(WIDTH - MARGIN, 30, "old", { font = "sans18", align = "right" })
  end
end
