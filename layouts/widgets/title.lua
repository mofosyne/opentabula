-- Title widget: the day and date at the left, the weather's place at the right.
-- Data: slot("weather") (for the place). Draw API: docs/api.md
-- Made for a strip a few rows high and wide; the text is vertically centred.

function render(ctx)
  local w = slot("weather")
  local font = HEIGHT >= 60 and "bold32" or "bold24"
  local y = (HEIGHT - (font == "bold32" and 32 or 24)) // 2
  text(24, y, ctx.time("%A %d %B") or "OpenTabula", { font = font, max_w = WIDTH * 65 // 100 })
  if w and w.place then
    text(WIDTH - 24, y + 4, w.place, { font = "sans24", align = "right", max_w = WIDTH * 30 // 100 })
  end
end
