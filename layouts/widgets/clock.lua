-- Date widget: the day and date, sized to its box. Draw API: docs/api.md
-- A box of 360 x 240 pixels or more also shows the day of the month large:
-- beside the weekday in a box 560 wide or more, above it in a narrower one.
-- Setting: big_date (clock.json) turns the large number off. Setting time shows the time
-- above the date instead; the device then redraws it every few minutes, with a partial
-- refresh, and less often on a low battery.
-- Setting indoor (on by default) adds the temperature indoors to the date line where it fits: the
-- room sensor's, else the panel controller's (slot("sensors").temp).
-- Works in any box from 1 x 1 cells (200 x 120) up.

local text_ = require("text/1")

-- `line` with the indoor temperature after it, if that is wanted, known, and fits in `width`.
local function with_indoor(ctx, line, font, width)
  local inside = ctx.settings.indoor and slot("sensors")
  if not (inside and inside.temp) then return line end
  local longer = line .. string.format(", %.0f° inside", inside.temp)
  return text_width(longer, font) <= width and longer or line
end

function render(ctx)
  local day = ctx.time("%A")
  if not day then
    text(WIDTH // 2, HEIGHT // 2 - 12, "No clock yet", { font = "sans24", align = "center", max_w = WIDTH - 8 })
    return
  end

  if ctx.settings.time then
    local now = ctx.time("%H:%M")
    local date = ctx.time("%A %d %B")
    local big = (WIDTH >= text_width(now, "digits128") + 16 and HEIGHT >= 190) and "digits128"
      or (HEIGHT >= 110 and "bold48") or "bold32"
    local small = (HEIGHT >= 190 and WIDTH >= 360) and "sans24" or "sans18"
    if text_width(date, small) > WIDTH - 16 then date = ctx.time("%a %d %b") end
    date = with_indoor(ctx, date, small, WIDTH - 16)
    local gap = big == "digits128" and 0 or 4
    local block = text_.height(big) + gap + text_.height(small)
    local top = math.max(0, (HEIGHT - block) // 2)
    text(WIDTH // 2, top, now, { font = big, align = "center", max_w = WIDTH - 8 })
    text(WIDTH // 2, top + text_.height(big) + gap, date, { font = small, align = "center", max_w = WIDTH - 16 })
    return
  end

  if WIDTH < 360 or HEIGHT < 240 or not ctx.settings.big_date then
    local big = WIDTH >= 400 and "bold48" or "bold32"
    text(WIDTH // 2, HEIGHT // 2 - 52, day, { font = big, align = "center", max_w = WIDTH - 16 })
    text(WIDTH // 2, HEIGHT // 2 + 8, with_indoor(ctx, ctx.time("%d %B"), "sans24", WIDTH - 16),
      { font = "sans24", align = "center", max_w = WIDTH - 16 })
    return
  end

  local number = tostring(tonumber(ctx.time("%d")))
  local month = with_indoor(ctx, ctx.time("%B %Y"), "sans24", WIDTH >= 560 and WIDTH // 2 or WIDTH - 16)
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
