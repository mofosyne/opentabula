-- Notices for the day ahead: bins to put out, fire danger and poor air, in few words, each with a
-- small picture. The days widget lists them under their day; the clock widget shows the one that
-- matters most; the now widget has the air in a word.
--   local notices = require("notices")
--   local found = notices.read(ctx, { bins = slot("bins"), fire = slot("fire"), air = slot("air") })
--   found.on(date)                 --> list of { kind, words, short, first }, the most pressing first
--   found.air(date)                --> the day's highest air quality index, a number; or nil
--   found.alert()                  --> words, how many other alerts there are; or nil
--   notices.air_now(air, index)    --> "good", "moderate", ... or nil
--   notices.icon(kind, x, y [, color])   -- 20 x 20
-- The data: kinds bin-days/1, fire-danger/1 and air-quality/1; any may be nil. A reminder, not a
-- warning service: what was not checked lately is said to be so, never shown as no danger.
local time = require("time/1")

local M = {}

-- The top of each step of the air quality indexes, in plain words. Steps as the US EPA and the
-- European Environment Agency (as Open-Meteo scales it) have them; "poor" is where the US index
-- says unhealthy for sensitive groups, "harmful" where it says unhealthy or worse.
local AIR = {
  US = { key = "us_aqi", { 50, "good" }, { 100, "moderate" }, { 150, "poor" }, { math.huge, "harmful" } },
  European = { key = "european_aqi", { 20, "good" }, { 40, "fair" }, { 60, "moderate" }, { 80, "poor" },
    { math.huge, "harmful" } },
}
local RATINGS = { HIGH = "Fire: high", EXTREME = "Fire: extreme", CATASTROPHIC = "Fire: catastrophic" }
-- Hours after which a fire danger check no longer speaks for a day.
local CHECK_LASTS = 12

local ICONS = {
  general = {
    "....................",
    "....############....",
    "..################..",
    "..################..",
    "....................",
    "...##############...",
    "...##############...",
    "...###..##..#####...",
    "...###..##..#####...",
    "...###..##..#####...",
    "...###..##..#####...",
    "....##..##..####....",
    "....##..##..####....",
    "....##..##..####....",
    "....##..##..####....",
    "....############....",
    "....############....",
    ".....##########.....",
    "....................",
    "....................",
  },
  recycling = {
    "........####........",
    ".......######.......",
    "......###..###..#...",
    ".....###....#####...",
    ".....##......####...",
    "....###.....#####...",
    "...###..............",
    "...##............##.",
    ".######.........###.",
    "..#####..........##.",
    "..####...........###",
    "..#.##............##",
    ".##..............###",
    ".##......#.......##.",
    ".###....##......###.",
    "..########.########.",
    "...#######.#######..",
    "........##..........",
    ".........#..........",
    "....................",
  },
  garden = {
    "....................",
    "...............####.",
    "...........########.",
    "........###########.",
    "......#######.#####.",
    ".....#######.######.",
    "....#######.######..",
    "...#######.#######..",
    "...######.########..",
    "...#####.########...",
    "...####.#########...",
    "...###.#########....",
    "...##.#########.....",
    "...#.#########......",
    "....########........",
    "...#................",
    "..##................",
    ".##.................",
    ".#..................",
    "....................",
  },
  air = {
    "....................",
    "....................",
    "...........####.....",
    "..........##..##....",
    ".........##....##...",
    "...............##...",
    "...............##...",
    ".#############.##...",
    ".################...",
    "....................",
    "....................",
    ".###############....",
    ".#################..",
    "................##..",
    ".................##.",
    "............##...##.",
    "............##..###.",
    ".............#####..",
    "..............###...",
    "....................",
  },
  fire = {
    "....................",
    ".........#..........",
    ".........##.........",
    "........####........",
    "........#####.......",
    ".......#######......",
    "......########.#....",
    ".....#########.##...",
    "....##############..",
    "....##############..",
    "...######.########..",
    "...#####..#########.",
    "...#####...########.",
    "...####.....#######.",
    "...####......#####..",
    "....###......#####..",
    "....####....#####...",
    ".....############...",
    ".......########.....",
    "....................",
  },
  glass = {
    "....................",
    "........####........",
    "........####........",
    "........####........",
    ".........##.........",
    "........####........",
    "........####........",
    ".......######.......",
    "......########......",
    "......########......",
    "......########......",
    "......#......#......",
    "......#......#......",
    "......#......#......",
    "......########......",
    "......########......",
    "......########......",
    "......########......",
    "......########......",
    "....................",
  },
}

function M.icon(kind, x, y, color)
  for j, row in ipairs(ICONS[kind] or ICONS.general) do
    for from, run in row:gmatch("()(#+)") do
      rect(x + from - 1, y + j - 1, #run, 1, { fill = true, color = color or BLACK })
    end
  end
end

-- The picture for a bin, from words in its name; the bin itself for a name it does not know.
function M.bin_kind(name)
  local n = name:lower()
  local function has(...)
    for _, word in ipairs({ ... }) do if n:find(word, 1, true) then return true end end
  end
  if has("glass") then return "glass" end
  if has("recycl", "paper", "cardboard") then return "recycling" end
  if has("garden", "green", "organic", "food", "fogo", "compost") then return "garden" end
  return "general"
end

-- A bin's name for where the whole one does not fit: without "waste" and the like, or the usual
-- word for household rubbish. Nil for a name it does not know, which could mean something else.
local function short_bin(name)
  local n = name:lower()
  if n:find("hard", 1, true) or n:find("bulk", 1, true) then return nil end
  if M.bin_kind(name) == "general" then
    for _, word in ipairs({ "household", "general", "rubbish", "landfill", "garbage", "refuse" }) do
      if n:find(word, 1, true) then return "Rubbish" end
    end
    return nil
  end
  local words = {}
  for word in name:gmatch("%S+") do
    local w = word:lower()
    if w ~= "waste" and w ~= "bin" and w ~= "bins" and w ~= "collection" and w ~= "organics" then words[#words + 1] = word end
  end
  return #words > 0 and table.concat(words, " ") or nil
end

local function step(value, index)
  for _, s in ipairs(AIR[index] or AIR.US) do if value <= s[1] then return s[2] end end
end

-- The air's index in an hour (0 to 23) of a day, as forecast; nil if not known.
local function air_at(air, index, date, hour)
  local values = air and air.date and type(air.hours) == "table" and air.hours[(AIR[index] or AIR.US).key]
  local ahead = values and time.days_between(air.date, date)
  return ahead and ahead >= 0 and values[ahead * 24 + hour + 1] or nil
end

-- The air now in a word: measured by the hour, so an old fetch still speaks for the present hour.
function M.air_now(air, index)
  local now = time.now()
  if not now then return nil end
  local date, hour = time.date(now), tonumber(time.format(now, "%H"))
  local value = air_at(air, index, date, hour)
  local got = air and air.now
  if got and type(got.time) == "string" and got.time:sub(1, 13) == string.format("%sT%02d", date, hour) then
    value = got[(AIR[index] or AIR.US).key] or value
  end
  return value and step(value, index)
end

-- What is known, for a widget to ask by day. `given.index` is the air quality index, US or European.
function M.read(ctx, given)
  local now = time.now()
  local today = now and time.date(now)
  local hour = now and tonumber(time.format(now, "%H"))
  local bins, fire, air = given.bins, given.fire, given.air
  local found = {}

  local collections = {}
  for _, day in ipairs(bins and bins.days or {}) do
    if #day.bins > 0 then collections[day.date] = day end
  end
  -- Whether the fire danger was read lately enough to say that there is none.
  local read_at = fire and type(fire.checked) == "string" and time.parse((fire.checked:gsub(" ", "T")))
  local fire_fresh = now and read_at and now - read_at <= CHECK_LASTS * 3600
  local fires = {}
  for _, day in ipairs(fire and fire.days or {}) do fires[day.date] = day end

  -- The worst of the day's air, of today's only what is still to come.
  local function highest_air(date)
    local worst
    for h = date == today and hour or 0, 23 do
      local value = air_at(air, given.index, date, h)
      if value and (not worst or value > worst) then worst = value end
    end
    return worst
  end
  local function worst_air(date)
    local worst = highest_air(date)
    return worst and step(worst, given.index)
  end

  -- The day's highest air quality index as a number; nil where the forecast does not reach its evening.
  function found.air(date)
    if not today or not date or not (date == today or air_at(air, given.index, date, 18)) then return nil end
    return highest_air(date)
  end

  -- `first`: the last to be left out for want of room: a total fire ban, catastrophic fire danger, and
  -- bins due today or tomorrow.
  function found.on(date)
    local out = {}
    local function add(kind, words, first) out[#out + 1] = { kind = kind, words = words, first = first } end
    if not today or not date then return out end
    local day = fires[date]
    if day and day.ban then add("fire", "Total fire ban", true) end
    if day and RATINGS[day.rating] and (not day.ban or day.rating == "CATASTROPHIC") then
      add("fire", RATINGS[day.rating], day.rating == "CATASTROPHIC")
    end
    -- A district not chosen yet is said in the web pages, not here.
    if fire and fire.district ~= "Not set" and date == today and not (day and day.ban) and not (fire_fresh and day and day.ban ~= nil) then
      add("fire", "Fire ban unknown")
    end
    local quality = worst_air(date)
    if quality == "poor" or quality == "harmful" then add("air", "Air: " .. quality) end
    local collection = collections[date]
    if collection then
      local soon = time.days_between(today, date) <= 1
      for _, name in ipairs(collection.bins) do
        add(M.bin_kind(name), name, soon)
        out[#out].short = short_bin(name)
      end
      if collection.holiday then add("general", "Day may move", false) end
    end
    if bins and bins.error and not bins.error:find("^set ") and not next(collections) and date == today then add("general", "No bin days") end
    return out
  end

  -- The one alert that matters most, and how many others there are, one at most of each sort:
  -- a total fire ban or catastrophic fire danger, harmful air, then bins (tonight, or today until midday).
  function found.alert()
    if not today then return nil end
    local tomorrow = time.add_days(today, 1)
    local all = {}
    local function first_of(test)
      for _, when in ipairs({ { today, " today" }, { tomorrow, " tomorrow" } }) do
        local words = test(when[1])
        if words then all[#all + 1] = words .. when[2] return end
      end
    end
    first_of(function(date)
      local day = fires[date]
      return day and (day.rating == "CATASTROPHIC" and "Fire: catastrophic" or day.ban and "Fire ban")
    end)
    first_of(function(date) return worst_air(date) == "harmful" and "Harmful air" end)
    if collections[today] and hour < 12 then all[#all + 1] = "Bins today"
    elseif collections[tomorrow] then all[#all + 1] = "Bins out tonight" end
    return all[1], math.max(0, #all - 1)
  end

  return found
end

return M
