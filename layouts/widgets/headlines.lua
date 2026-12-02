-- Headlines widget: the newest items of a feed, as many as fit, each with its date
-- and as many lines of its title as the setting allows. Input: news, kind
-- feed-items/1 (title: the feed's; items: title, link, date, summary; updated; error).
-- Settings: lines, show_dates (headlines.json). Draw API: docs/api.md

local time = require("time/1")
local text_ = require("text/1")

local MARGIN = 8

-- "2026-11-27" as "27 Nov", or "".
local function short_date(date)
  local d = time.parse(date)
  return d and time.format(d, "%e %b"):gsub("^ ", "") or ""
end

function render(ctx)
  local news = slot("news")
  if not news or not news.items then
    local why = news and news.error and ("Feed: " .. news.error) or "No headlines yet"
    local lines = text_.wrap(why, WIDTH - 2 * MARGIN, { lines = math.max(1, HEIGHT // 24 - 1) })
    local y = (HEIGHT - #lines * 24) // 2
    for i, l in ipairs(lines) do text(WIDTH // 2, y + (i - 1) * 24, l, { align = "center" }) end
    return
  end

  local roomy = HEIGHT >= 200
  local font = WIDTH >= 400 and "sans24" or "sans18"
  local line_h = text_.height(font)
  local top = MARGIN
  if roomy and news.title and news.title ~= "" then
    text(MARGIN, top, news.title, { font = "bold24", max_w = WIDTH - 2 * MARGIN - (news.error and 80 or 0) })
    if news.error then text(WIDTH - MARGIN, top + 4, "old", { font = "sans18", align = "right" }) end
    top = top + text_.height("bold24") + 6
  end

  local lines_each = ctx.settings.lines
  local dates = ctx.settings.show_dates
  local y, shown = top, 0
  for i, item in ipairs(news.items) do
    local lines = text_.wrap(item.title, WIDTH - 2 * MARGIN, { font = font, lines = lines_each })
    local date_h = (dates and item.date ~= "") and 20 or 0
    local need = date_h + #lines * line_h + 8
    local more = i < #news.items
    -- Keep a line for "+N more" unless this is the last item.
    if y + need + (more and 22 or 0) > HEIGHT - MARGIN then break end
    if date_h > 0 then text(MARGIN, y, short_date(item.date), { font = "sans18" }) end
    y = y + date_h
    for _, l in ipairs(lines) do
      text(MARGIN, y, l, { font = font })
      y = y + line_h
    end
    y = y + 8
    shown = i
  end
  if shown < #news.items then
    text(MARGIN, y, "+" .. (#news.items - shown) .. " more", { font = "sans18" })
  end
end
