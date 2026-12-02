-- Feed source: reads an RSS or Atom feed and keeps its newest items. Fills its data
-- set: title (the feed's), items (title, link, date, summary), updated; error is set
-- when the last fetch failed (the earlier items stay). Kind feed-items/1.
-- Settings: url (the feed's address; its host is the one this source may contact),
-- count (feed.json). Try it without a network: opentabula-emu fetch
-- layouts/sources/feed.lua --set url=https://news.example.com/feed.xml
--   --http https://news.example.com/feed.xml=tests/fixtures/feeds/rss.xml

local feed = require("feed")

function fetch(ctx)
  local url = ctx.settings.url
  if url == "" then
    data.set("error", "no feed address set")
    return
  end
  local status, body = http.get(url, { Accept = "application/rss+xml, application/atom+xml, application/xml, text/xml" })
  if status ~= 200 then
    -- Keep what we have, and say why it is old. `body` is the reason if there was no reply.
    data.set("error", status and ("HTTP " .. status) or body)
    return
  end
  local ok, result = pcall(feed.parse, body, ctx.settings.count)
  if not ok then
    -- Without the position Lua puts in front ("feed.lua:53: ") and our own "xml: ".
    local reason = tostring(result):gsub("^[%w_.]+:%d+: ", ""):gsub("^xml: ", "")
    data.set("error", "not a feed: " .. reason)
    return
  end
  data.set("title", result.title)
  data.set("items", result.items)
  data.set("updated", ctx.time("%Y-%m-%d %H:%M"))
  data.set("error", nil)
end
