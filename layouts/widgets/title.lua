-- Title widget: the day and date at the left, the weather's place at the right.
-- Data: slot("weather") (for the place). Draw API: docs/api.md
-- Made for a strip a few rows high and wide; the text is vertically centred. In a narrower
-- box the place goes under the date, or is left out if there is no room for it there either.

function render(ctx)
  local w = slot("weather")
  local date = ctx.time("%A %d %B") or "OpenTabula"
  local place = w and w.place
  local side = 24
  local font = HEIGHT >= 60 and text_width(date, "bold32") <= WIDTH - 2 * side and "bold32" or "bold24"
  local size = font == "bold32" and 32 or 24
  local date_w = text_width(date, font)
  local place_w = place and text_width(place, "sans24") or 0
  if place and side + date_w + 24 + place_w + side <= WIDTH then
    local y = (HEIGHT - size) // 2
    text(side, y, date, { font = font })
    text(WIDTH - side, y + 4, place, { font = "sans24", align = "right" })
  elseif place and size + 8 + 24 <= HEIGHT - 8 then
    local y = (HEIGHT - size - 8 - 24) // 2
    text(side, y, date, { font = font, max_w = WIDTH - 2 * side })
    text(side, y + size + 8, place, { font = "sans24", max_w = WIDTH - 2 * side })
  else
    text(side, (HEIGHT - size) // 2, date, { font = font, max_w = WIDTH - 2 * side })
  end
end
