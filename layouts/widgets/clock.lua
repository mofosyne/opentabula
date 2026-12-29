-- Clock widget: the day and date, and the time if set, sized to its box. Draw API: docs/api.md
-- A roomy box also shows the day of the month large: beside the weekday in a box 560 x 160
-- pixels or more, above it in one 360 x 240 or more.
-- Setting: big_date (clock.json) turns the large number off. Setting time shows the time
-- above the date instead; the device then redraws it with a partial refresh every minute on
-- mains, and every few minutes or less often on battery. The time is 12-hour with AM or PM beside it, unless
-- setting hours24 is on.
-- Setting indoor (on by default) adds the temperature indoors to the date line where it fits: the
-- room sensor's, else the panel controller's (slot("sensors").temp).
-- With bin days, fire danger or air quality linked (inputs bins, fire, air), the one alert that
-- matters most shows white on black under the date, with "+1" for another, where the date is shown
-- without the time in a box 360 x 168 or more (library notices). Setting: air_index.
-- Works in any box from 1 x 1 cells (200 x 120) up.

local text_ = require("text/1")
local notices = require("notices")

-- `line` with the indoor temperature after it, if that is wanted, known, and fits in `width`.
local function with_indoor(ctx, line, font, width)
  local inside = ctx.settings.indoor and slot("sensors")
  if not (inside and inside.temp) then return line end
  local longer = line .. string.format(", %.0f° inside", inside.temp)
  return text_width(longer, font) <= width and longer or line
end

-- The alert under the date, in a bar from `left`, `width` wide; nothing when there is none.
local function alert(ctx, left, y, width)
  local given = { bins = slot("bins"), fire = slot("fire"), air = slot("air"), index = ctx.settings.air_index }
  if not (given.bins or given.fire or given.air) then return end
  local words, others = notices.read(ctx, given).alert()
  if not words then return end
  local more = others > 0 and "+" .. others
  local room = width - 20 - (more and text_width(more, "sans18") + 12 or 0)
  local font = text_.fit(words, room, { "sans24", "sans18" }) or "sans18"
  rect(left, y, width, 36, { fill = true })
  text(left + 10, y + (36 - text_.height(font)) // 2, words, { font = font, color = WHITE, max_w = room })
  if more then text(left + width - 10, y + 7, more, { font = "sans18", align = "right", color = WHITE }) end
end

-- The time as text, and "AM" or "PM" (nil on a 24-hour clock).
local function clock_time(ctx)
  if ctx.settings.hours24 then return ctx.time("%H:%M"), nil end
  return (ctx.time("%I:%M"):gsub("^0", "")), ctx.time("%p")
end

function render(ctx)
  local day = ctx.time("%A")
  if not day then
    text(WIDTH // 2, HEIGHT // 2 - 12, "No clock yet", { font = "sans24", align = "center", max_w = WIDTH - 8 })
    return
  end

  if ctx.settings.time then
    local now, ampm = clock_time(ctx)
    -- AM or PM goes beside the time in a smaller font (digits128 has no letters).
    local beside = { digits128 = "bold32", bold48 = "sans24", bold32 = "sans18" }
    local function width(font)
      return text_width(now, font) + (ampm and 8 + text_width(ampm, beside[font]) or 0)
    end
    local big = (WIDTH >= width("digits128") + 16 and HEIGHT >= 190) and "digits128"
      or (HEIGHT >= 110 and "bold48") or "bold32"
    local small = (HEIGHT >= 190 and WIDTH >= 360) and "sans24" or "sans18"
    local date
    for _, form in ipairs({ "%A %d %B %Y", "%a %d %b %Y", "%a %d %b" }) do
      date = ctx.time(form)
      if text_width(date, small) <= WIDTH - 16 then break end
    end
    date = with_indoor(ctx, date, small, WIDTH - 16)
    local gap = big == "digits128" and 0 or 4
    local block = text_.height(big) + gap + text_.height(small)
    local top = math.max(0, (HEIGHT - block) // 2)
    if ampm and width(big) <= WIDTH - 8 then
      local left = (WIDTH - width(big)) // 2
      text(left, top, now, { font = big })
      -- Level with the bottom of the digits.
      local sink = big == "digits128" and 30 or 4
      local y = top + text_.height(big) - text_.height(beside[big]) - sink
      text(left + text_width(now, big) + 8, y, ampm, { font = beside[big] })
    else
      text(WIDTH // 2, top, now, { font = big, align = "center", max_w = WIDTH - 8 })
    end
    text(WIDTH // 2, top + text_.height(big) + gap, date, { font = small, align = "center", max_w = WIDTH - 16 })
    return
  end

  -- The number beside the text needs a wide box but only its own height; above it, a tall one.
  local roomy = (WIDTH >= 560 and HEIGHT >= 160) or (WIDTH >= 360 and HEIGHT >= 240)
  if not roomy or not ctx.settings.big_date then
    local big = WIDTH >= 400 and "bold48" or "bold32"
    text(WIDTH // 2, HEIGHT // 2 - 52, day, { font = big, align = "center", max_w = WIDTH - 16 })
    local date = ctx.time("%d %B %Y")
    if text_width(date, "sans24") > WIDTH - 16 then date = ctx.time("%d %B") end
    text(WIDTH // 2, HEIGHT // 2 + 8, with_indoor(ctx, date, "sans24", WIDTH - 16),
      { font = "sans24", align = "center", max_w = WIDTH - 16 })
    if WIDTH >= 360 and HEIGHT >= 168 then alert(ctx, WIDTH // 2 - 150, HEIGHT // 2 + 46, 300) end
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
    if HEIGHT >= 168 then alert(ctx, x, HEIGHT // 2 + 46, math.min(room, 300)) end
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
