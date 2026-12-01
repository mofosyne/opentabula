-- Date widget: the day and date, sized to its box. Draw API: docs/api.md
-- A box of 360 x 240 pixels or more also shows the day of the month large:
-- beside the weekday in a box 560 wide or more, above it in a narrower one.
-- Setting: big_date (clock.json) turns the large number off.
-- Works in any box from 1 x 1 cells (200 x 120) up.

local text_ = require("text/1")

function render(ctx)
  local day = ctx.time("%A")
  if not day then
    text(WIDTH // 2, HEIGHT // 2 - 12, "No clock yet", { font = "sans24", align = "center", max_w = WIDTH - 8 })
    return
  end

  if WIDTH < 360 or HEIGHT < 240 or not ctx.settings.big_date then
    local big = WIDTH >= 400 and "bold48" or "bold32"
    text(WIDTH // 2, HEIGHT // 2 - 52, day, { font = big, align = "center", max_w = WIDTH - 16 })
    text(WIDTH // 2, HEIGHT // 2 + 8, ctx.time("%d %B"), { font = "sans24", align = "center", max_w = WIDTH - 16 })
    return
  end

  local number = tostring(tonumber(ctx.time("%d")))
  local month = ctx.time("%B %Y")
  local number_w = text_width(number, "digits128")
  if WIDTH >= 560 then
    -- Number and text side by side, as a group centred in the box.
    local gap = 32
    local room = WIDTH - 16 - number_w - gap
    local font = text_.fit(day, room, { "bold48", "bold32", "bold24" }) or "bold24"
    local text_w = math.max(text_width(day, font), text_width(month, "sans24"))
    local left = (WIDTH - (number_w + gap + math.min(text_w, room))) // 2
    text(left, (HEIGHT - 150) // 2, number, { font = "digits128" })
    local x = left + number_w + gap
    text(x, HEIGHT // 2 - 52, day, { font = font, max_w = room })
    text(x, HEIGHT // 2 + 8, month, { font = "sans24", max_w = room })
  else
    -- Number above the text.
    local block = 150 + 8 + 38 + 29
    local top = math.max(0, (HEIGHT - block) // 2)
    text(WIDTH // 2, top, number, { font = "digits128", align = "center" })
    local font = text_.fit(day, WIDTH - 16, { "bold32", "bold24" }) or "bold24"
    text(WIDTH // 2, top + 150 + 8, day, { font = font, align = "center", max_w = WIDTH - 16 })
    text(WIDTH // 2, top + 150 + 8 + 38, month, { font = "sans24", align = "center", max_w = WIDTH - 16 })
  end
end
