-- Feeds for sources: feed.parse(text, limit) reads RSS 2.0, Atom or RSS 1.0 into
-- one shape: { title = "...", items = { { title, link, date, summary }, ... } },
-- the items in the order of the feed, at most `limit`. `date` is "YYYY-MM-DD" or
-- "" and `summary` is plain text of up to 240 characters. A text that is not a
-- feed (or not well formed, or has a DTD) is an error: use pcall.
-- local feed = require("feed"). Uses module xml/1.

local xml = require("xml/1")

local feed = {}

local MONTHS = { Jan = 1, Feb = 2, Mar = 3, Apr = 4, May = 5, Jun = 6, Jul = 7, Aug = 8, Sep = 9, Oct = 10, Nov = 11, Dec = 12 }
local SUMMARY_LENGTH = 240

local function squash(s)
  return (s:gsub("%s+", " "):gsub("^ ", ""):gsub(" $", ""))
end

-- Tags that break a line; any other tag (b, a, em, span) disappears without a trace.
local BLOCK = {
  p = true, br = true, div = true, li = true, ul = true, ol = true, tr = true, td = true, table = true,
  blockquote = true, pre = true, hr = true, h1 = true, h2 = true, h3 = true, h4 = true, h5 = true, h6 = true,
}

-- HTML, or text with the entities of HTML, to plain text of one line.
local function plain(s)
  s = s:gsub("<!%-%-.-%-%->", "")
  s = s:gsub("<(/?)(%a[%w]*)[^>]*>", function(_, name) return BLOCK[name:lower()] and " " or "" end)
  s = s:gsub("&nbsp;", " "):gsub("&#160;", " "):gsub("\194\160", " ")
  s = s:gsub("&lt;", "<"):gsub("&gt;", ">"):gsub("&quot;", '"'):gsub("&#39;", "'"):gsub("&apos;", "'")
  s = s:gsub("&amp;", "&")
  return squash(s)
end

local function shorten(s, characters)
  if utf8.len(s) == nil or utf8.len(s) <= characters then return s end
  return s:sub(1, utf8.offset(s, characters) - 1):gsub("%s+%S*$", "") .. "…"
end

-- "2026-11-27T09:00:00+11:00", "2026-11-27", or "Fri, 27 Nov 2026 08:30:00 +1100" to
-- "2026-11-27": the date as the feed states it, without moving it to a time zone.
local function date_of(s)
  local y, m, d = s:match("^%s*(%d%d%d%d)-(%d%d)-(%d%d)")
  if y then return y .. "-" .. m .. "-" .. d end
  local day, month, year = s:match("(%d%d?)%s+(%a%a%a)%a*%s+(%d%d%d%d)")
  if day and MONTHS[month] then return string.format("%04d-%02d-%02d", tonumber(year), MONTHS[month], tonumber(day)) end
  return ""
end

local DATES = { pubDate = true, updated = true, published = true, ["dc:date"] = true }
local SUMMARIES = { description = true, summary = true }
local CONTENTS = { content = true, ["content:encoded"] = true }

function feed.parse(text, limit)
  limit = limit or 20
  local result = { title = "", items = {} }
  local stack = {}
  local item, item_depth
  local reading, reading_depth, field, buffer = false, 0, nil, ""
  for kind, value, attributes in xml.events(text) do
    if kind == "start" then
      stack[#stack + 1] = value
      if item == nil and (value == "item" or value == "entry") then
        item, item_depth = { title = "", link = "", date = "", summary = "", content = "" }, #stack
      elseif not reading then
        local depth, parent = #stack, stack[#stack - 1]
        if item and depth == item_depth + 1 then
          if value == "title" then
            reading, field = true, "title"
          elseif value == "link" then
            if attributes.href then
              -- Atom: the alternate link, which is the one without a rel as well.
              if item.link == "" and (attributes.rel == nil or attributes.rel == "alternate") then item.link = attributes.href end
            else
              reading, field = true, "link"
            end
          elseif DATES[value] and item.date == "" then
            reading, field = true, "date"
          elseif SUMMARIES[value] then
            reading, field = true, "summary"
          elseif CONTENTS[value] then
            reading, field = true, "content"
          end
        elseif item == nil and value == "title" and (parent == "channel" or parent == "feed") and result.title == "" then
          reading, field = true, "channel"
        end
        if reading then reading_depth, buffer = depth, "" end
      end
    elseif kind == "text" then
      if reading and #buffer < 8192 then buffer = buffer .. value end
    else -- "end"
      if reading and #stack == reading_depth then
        if field == "channel" then
          result.title = shorten(plain(buffer), 80)
        elseif field == "date" then
          item.date = date_of(buffer)
        elseif field == "link" then
          item.link = squash(buffer)
        elseif field == "title" then
          item.title = shorten(plain(buffer), 160)
        elseif item[field] == "" then
          item[field] = plain(buffer)
        end
        reading = false
      end
      if item and #stack == item_depth then
        if item.title ~= "" then
          local summary = item.summary ~= "" and item.summary or item.content
          result.items[#result.items + 1] = {
            title = item.title,
            link = shorten(item.link, 200),
            date = item.date,
            summary = shorten(summary, SUMMARY_LENGTH),
          }
        end
        item = nil
        if #result.items >= limit then return result end
      end
      stack[#stack] = nil
    end
  end
  if #result.items == 0 and result.title == "" then error("xml: no feed found", 0) end
  return result
end

return feed
