-- Feed source: reads an RSS, Atom or JSON Feed and keeps its newest items. Fills its data
-- set: title (the feed's), items (title, link, date, summary), updated (when the items
-- last changed: an unchanged feed writes nothing to flash); error is set when the last
-- fetch failed (the earlier items stay). Kind feed-items/1. It asks the server only for
-- what changed: the ETag of the last answer goes in `_etag`, with `_url` for the address
-- it came from (values starting with _ are the source's own; widgets never get them).
-- Settings: url (the feed's address; its host is the one this source may contact),
-- count (feed.json). Try it without a network: opentabula-emu fetch
-- layouts/sources/feed.lua --set url=https://news.example.com/feed.xml
--   --http https://news.example.com/feed.xml=tests/fixtures/feeds/rss.xml

local feed = require("feed")
local json = require("json/1")

function fetch(ctx)
  local url = ctx.settings.url
  if url == "" then
    data.set("error", "set the feed address")
    return
  end
  local headers = { Accept = "application/rss+xml, application/atom+xml, application/feed+json, application/json, application/xml, text/xml" }
  -- The tag from last time, if it was for this address.
  local etag = data.get("_url") == url and data.get("_etag") or nil
  if etag then headers["If-None-Match"] = etag end
  local status, body, response = http.get(url, headers)
  if status == 304 and etag then
    -- Not modified: the feed is as we have it, so there is nothing to read or write.
    data.set("error", nil)
    return
  end
  if status ~= 200 then
    -- Keep what we have, and say why it is old. `body` is the reason if there was no reply.
    data.set("error", status and ("HTTP " .. status) or body)
    return
  end
  local ok, result = pcall(feed.parse, body, ctx.settings.count)
  if not ok then
    -- Without the position Lua puts in front ("feed.lua:53: ") and our own "xml: ".
    local reason = tostring(result):gsub("^[%w_.]+:%d+: ", ""):gsub("^xml: ", ""):gsub("^json: ", "")
    data.set("error", "not a feed: " .. reason)
    return
  end
  -- `updated` moves only when the items do.
  local same = json.encode(result.items) == json.encode(data.get("items") or {})
  data.set("title", result.title)
  data.set("items", result.items)
  if not same then data.set("updated", ctx.time("%Y-%m-%d %H:%M")) end
  data.set("_url", url)
  data.set("_etag", response.etag) -- nil, and so removed, when the server sent none
  data.set("error", nil)
end
