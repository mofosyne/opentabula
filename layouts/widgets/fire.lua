-- Fire widget: the Fire Danger Rating of today and the next days, and a black band on a day of
-- Total Fire Ban. A reminder, not a warning service: it says when it was last checked, and says
-- "no ban" only for a check of today that worked. Input: fire, kind fire-danger/1 (district;
-- days: date, rating, ban; checked; credit; error). Setting: days (fire.json). Draw API: docs/api.md

local time = require("time/1")
local text_ = require("text/1")

local LEVELS = { MODERATE = 1, HIGH = 2, EXTREME = 3, CATASTROPHIC = 4 }

local function message(words)
  local lines = text_.wrap(words, WIDTH - 16, { font = "sans24", lines = math.max(1, HEIGHT // 29) })
  local y = (HEIGHT - #lines * 29) // 2
  for i, l in ipairs(lines) do text(WIDTH // 2, y + (i - 1) * 29, l, { align = "center" }) end
end

-- One line, in the largest of the fonts it fits.
local function fitted(x, y, h, words, width, fonts, color)
  local font = text_.fit(words, width, fonts) or fonts[#fonts]
  text(x, y + (h - text_.height(font)) // 2, words, { font = font, align = "center", max_w = width, color = color })
end

function render(ctx)
  local fire = slot("fire")
  if not fire or not fire.days then
    return message(fire and fire.error and ("Fire danger: " .. fire.error) or "No fire danger yet")
  end
  local today = time.today()
  local days = {}
  for _, day in ipairs(fire.days) do
    if not today or day.date >= today then days[#days + 1] = day end
  end
  if #days == 0 then return message("Fire danger is out of date. Check cfa.vic.gov.au") end

  local checked = fire.checked or ""
  local fresh = today and not fire.error and checked:sub(1, 10) == today
  local foot = 24
  local bottom = HEIGHT - foot
  local shown = math.min(#days, ctx.settings.days, WIDTH // 160)
  local column = WIDTH // shown
  local tall = bottom >= 170
  local head = tall and 34 or 28
  local band = tall and 36 or 28
  local scale = tall and 26 or 0
  for i = 1, shown do
    local day, left = days[i], column * (i - 1)
    local cx, width = left + column // 2, column - 12
    if i > 1 then line(left, 6, left, bottom - 6, { color = LIGHT }) end
    local name = time.weekday(day.date, "long") or day.date
    if day.date == today then name = "Today"
    elseif today and day.date == time.add_days(today, 1) then name = "Tomorrow" end
    fitted(cx, 2, head, name, width, { "sans24", "sans18" }, BLACK)
    fitted(cx, head, bottom - head - band - scale - 4, day.rating or "Rating: see CFA", width,
      tall and { "bold48", "bold32", "bold24", "sans18" } or { "bold32", "bold24", "sans18" }, BLACK)
    local level = LEVELS[day.rating]
    if scale > 0 and level then
      -- Four boxes, filled up to the day's rating.
      local w = math.min(48, (width - 18) // 4)
      local x = cx - (4 * w + 18) // 2
      for n = 1, 4 do rect(x + (n - 1) * (w + 6), bottom - band - scale - 2, w, 14, { fill = n <= level }) end
    end
    local y = bottom - band - 2
    if day.ban then
      rect(left + 4, y, column - 8, band, { fill = true })
      fitted(cx, y, band, "TOTAL FIRE BAN", width - 4, { "bold24", "sans18" }, WHITE)
    else
      fitted(cx, y, band, day.ban == false and fresh and "No total fire ban" or "Fire ban? Check CFA", width, { "sans18" }, BLACK)
    end
  end
  -- When it was checked: with its day when that is not today.
  local when = fresh and checked:sub(12) or ((time.weekday(checked:sub(1, 10)) or "") .. checked:sub(11))
  text(6, bottom, fire.district .. ", " .. (fire.credit or ""), { font = "sans18", max_w = WIDTH // 2 - 8 })
  text(WIDTH - 6, bottom, (fresh and "checked " or "OLD: ") .. when, { font = "sans18", align = "right", max_w = WIDTH // 2 - 4 })
end
