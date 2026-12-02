-- Latest widget: the newest item of a feed, large: its title, its date and, where
-- there is room, the first words of its summary. Input: news, kind feed-items/1.
-- Setting: summary (latest.json). Draw API: docs/api.md

local time = require("time/1")
local text_ = require("text/1")

local MARGIN = 8

function render(ctx)
  local news = slot("news")
  local item = news and news.items and news.items[1]
  if not item then
    local why = news and news.error and ("Feed: " .. news.error) or "No headlines yet"
    local lines = text_.wrap(why, WIDTH - 2 * MARGIN, { lines = math.max(1, HEIGHT // 24 - 1) })
    local y = (HEIGHT - #lines * 24) // 2
    for i, l in ipairs(lines) do text(WIDTH // 2, y + (i - 1) * 24, l, { align = "center" }) end
    return
  end

  local fonts = { "bold32", "bold24" }
  local font = WIDTH >= 360 and HEIGHT >= 200 and fonts[1] or fonts[2]
  local line_h = text_.height(font)
  local width = WIDTH - 2 * MARGIN
  local small = HEIGHT < 200
  local lines = text_.wrap(item.title, width, { font = font, lines = small and 2 or 3 })
  local y = MARGIN
  local d = time.parse(item.date)
  local caption = d and time.format(d, "%a %e %b"):gsub("%s+", " ") or ""
  if news.title and news.title ~= "" then caption = caption ~= "" and (news.title .. ", " .. caption) or news.title end
  if caption ~= "" then
    text(MARGIN, y, caption, { font = "sans18", max_w = width })
    y = y + 24
  end
  for _, l in ipairs(lines) do
    text(MARGIN, y, l, { font = font })
    y = y + line_h
  end
  if ctx.settings.summary and item.summary ~= "" then
    y = y + 6
    local room = (HEIGHT - MARGIN - y) // 22
    if room >= 1 then
      for _, l in ipairs(text_.wrap(item.summary, width, { font = "sans18", lines = room })) do
        text(MARGIN, y, l, { font = "sans18" })
        y = y + 22
      end
    end
  end
  if news.error then text(WIDTH - MARGIN, HEIGHT - 26, "old", { font = "sans18", align = "right" }) end
end
