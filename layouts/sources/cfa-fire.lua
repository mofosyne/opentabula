-- Fire danger source: the Fire Danger Ratings and Total Fire Bans of one fire district of
-- Victoria, Australia, from the feed of the Country Fire Authority (www.cfa.vic.gov.au/rss-feeds).
-- Kind fire-danger/1. Fills: district; days (date; rating, in the CFA's own word, such as
-- "EXTREME"; ban: true or false, left out when the feed's wording is not understood);
-- checked ("YYYY-MM-DD HH:MM", the last time the feed was read); credit. error is set when
-- the last fetch failed (the earlier days stay).
-- A reminder, not a warning service: it is only as fresh as the last fetch.
-- Setting: district (cfa-fire.json); nothing is fetched until it is chosen. Try it without a network: opentabula-emu fetch
-- layouts/sources/cfa-fire.lua --set district=Central --http https://www.cfa.vic.gov.au/cfa/rssfeed/central-firedistrict_rss.xml=tests/fixtures/cfa-fire.xml

local xml = require("xml/1")

local MONTHS = { January = 1, February = 2, March = 3, April = 4, May = 5, June = 6, July = 7, August = 8,
  September = 9, October = 10, November = 11, December = 12 }
-- "North Central" before "Central", which is part of its name.
local DISTRICTS = { "West and South Gippsland", "Northern Country", "East Gippsland", "North Central", "North East",
  "South West", "Wimmera", "Mallee", "Central" }
local RATINGS = { ["NO RATING"] = true, MODERATE = true, HIGH = true, EXTREME = true, CATASTROPHIC = true }

-- The feed's items as { title, description }.
local function items(body)
  local out, item, field, depth = {}, nil, nil, 0
  for kind, value in xml.events(body) do
    if kind == "start" then
      depth = depth + 1
      if value == "item" then item = { title = "", description = "", depth = depth }
      elseif item and depth == item.depth + 1 and (value == "title" or value == "description") then field = value end
    elseif kind == "text" then
      if field and #item[field] < 4096 then item[field] = item[field] .. value end
    else
      if item and depth == item.depth then
        out[#out + 1] = item
        item = nil
      elseif item and depth == item.depth + 1 then field = nil end
      depth = depth - 1
    end
  end
  return out
end

-- "Monday, 28 December 2026" to "2026-12-28", or nil.
local function date_of(title)
  local day, month, year = title:match("(%d%d?) (%a+) (%d%d%d%d)")
  if not day or not MONTHS[month] then return nil end
  return string.format("%04d-%02d-%02d", tonumber(year), MONTHS[month], tonumber(day))
end

-- Whether the day is one of Total Fire Ban in `district`: true, false, or nil if that is not
-- clear. Every district's feed names the districts with a ban, so the words alone are not enough.
local function ban_in(district, words, picture)
  local ban
  local where = words:match("declared a day of Total Fire Ban in (.-) of Victoria") or words:match("declared a day of Total Fire Ban(.-)%.")
  if where then
    if where:lower():find("whole", 1, true) or where:lower():find("entire", 1, true) then
      ban = true
    elseif where:find("district", 1, true) then
      ban = false
      for _, name in ipairs(DISTRICTS) do
        local from, to = where:find(name, 1, true)
        if from then
          if name == district then ban = true end
          where = where:sub(1, from - 1) .. where:sub(to + 1)
        end
      end
    end
  elseif words:find("is not currently a day of Total Fire Ban", 1, true) then
    ban = false
  end
  -- The feed's picture says it too ("extreme_tfb.gif"). Where the two differ, neither is trusted.
  if picture and ban ~= nil and ban ~= (picture:find("_tfb", 1, true) ~= nil) then return nil end
  return ban
end

function fetch(ctx)
  local district = ctx.settings.district
  if data.get("district") ~= district then
    -- Never another district's days under this name.
    data.set("days", nil)
    data.set("checked", nil)
    data.set("district", district)
  end
  if district == "Not set" then
    -- A guess could tell someone there is no ban where there is one.
    data.set("error", "set your fire district on the device's page")
    return
  end
  local url = "https://www.cfa.vic.gov.au/cfa/rssfeed/" .. district:lower():gsub(" ", "") .. "-firedistrict_rss.xml"
  local status, body = http.get(url)
  if status ~= 200 then
    data.set("error", status and ("HTTP " .. status) or body)
    return
  end
  local ok, list = pcall(items, body)
  if not ok then
    data.set("error", "the feed could not be read")
    return
  end
  local days = {}
  for _, item in ipairs(list) do
    local date = date_of(item.title)
    if date and #days < 7 then
      local picture = item.description:match('/fdr/[^"]*/([%w_-]+)%.')
      local words = item.description:gsub("<[^>]*>", "\n")
      local rating = words:match("\n" .. district .. ":%s*([%u ]+)")
      rating = rating and rating:gsub("%s+$", "")
      days[#days + 1] = { date = date, rating = RATINGS[rating] and rating or nil,
        ban = ban_in(district, words:gsub("%s+", " "), picture) }
    end
  end
  if #days == 0 then
    data.set("error", "no days in the feed")
    return
  end
  data.set("days", days)
  data.set("checked", ctx.time("%Y-%m-%d %H:%M"))
  data.set("credit", "CFA")
  data.set("error", nil)
end
