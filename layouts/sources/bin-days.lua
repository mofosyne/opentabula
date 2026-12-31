-- Bin days source: which bins go out when. Kind bin-days/1. Two ways, by its setting `mode`:
-- * "Type them in": worked out for five weeks from the collection day and which bins take turns
--   (layouts/lib/bindays.lua). Nothing is sent, and the device lets it contact nobody
--   (`hosts_when` in bin-days.json). It cannot know of a day moved for a public holiday.
-- * "Look up my address": from Bin Days (https://bindays.au, free, no key), which asks the
--   council of an Australian street address.
-- Fills: days (date; bins: names; holiday: the name of a public holiday that may move it, if
-- known); when looked up also council, checked ("YYYY-MM-DD") and credit. error is set when
-- something is still to be set, or the last look failed (the earlier days stay).
-- Privacy: a looked-up address is sent to bindays.au, and by it to OpenStreetMap's Nominatim and
-- the council (https://bindays.au/privacy). So it is a secret setting: never in the scene, the
-- data set, an error or the log. The bins widget also works from its own settings, with no source.
-- Tried on tests/fixtures/bin-days.json by the emulator's tests (rust/emulator/src/fetch.rs).

local bindays = require("bindays")
local json = require("json/1")
local time = require("time/1")

local REASONS = {
  ADDRESS_NOT_FOUND = "address not found",
  INVALID_INPUT = "needs house number, street and suburb",
  COUNCIL_NOT_SUPPORTED = "council not covered by bindays.au",
}

local function escape(s)
  return (s:gsub("[^%w%-_.~]", function(c) return string.format("%%%02X", c:byte()) end))
end

local function short(v, letters)
  return type(v) == "string" and utf8.len(v) and v:sub(1, (utf8.offset(v, (letters or 24) + 1) or #v + 1) - 1) or nil
end

-- A place alone is "found" too, as some address there: a number typed must be in the answer.
local function same_number(typed, matched)
  local wanted = {}
  for n in typed:gsub("%f[%w]%d%d%d%d%s*$", ""):gmatch("%d+") do wanted[n] = true end
  for n in matched:gmatch("%d+") do
    if wanted[n] then return true end
  end
  return false
end

-- What the address was taken for, for the settings page. `_` values never reach a widget.
local function check(address, answer)
  local place = type(answer.address) == "table" and short(answer.address.matched, 100)
  if not place then return nil end
  local council = type(answer.council) == "table" and short(answer.council.name, 60)
  local said = (same_number(address, place) and "Recognised: " or "Is this yours? ") .. place
    .. (council and " (" .. council .. ")." or ".")
  if not same_number(address, place) then
    said = said .. " It does not have the number you typed. If it is another address, give the number, street, suburb and state."
  end
  local next = answer.next
  local at = type(next) == "table" and type(next.date) == "string" and time.parse(next.date)
  if not at then return said .. " No collection days are known for it." end
  local bins = {}
  for _, bin in ipairs(type(next.bins) == "table" and next.bins or {}) do
    if type(bin) == "table" and short(bin.name) and #bins < 6 then bins[#bins + 1] = short(bin.name) end
  end
  return said .. " Next: " .. time.weekday(next.date:sub(1, 10), "long") .. " " .. next.date:sub(1, 10)
    .. (#bins > 0 and ", " .. table.concat(bins, " and ") or "") .. "."
end

local function look_up(ctx)
  -- Days typed in before are not the council's.
  if not data.get("credit") then data.set("days", nil) end
  local address = ctx.settings.address
  if not address or address == "" then
    data.set("error", "set your address")
    return
  end
  local url = "https://bindays.au/v1/collections?address=" .. escape(address)
  -- Four weeks, so some days without Wi-Fi do no harm.
  local today = time.today()
  if today then url = url .. "&to=" .. time.add_days(today, 27) end
  local status, body = http.get(url)
  local ok, answer = pcall(json.decode, body or "")
  if not ok or type(answer) ~= "table" then answer = {} end
  if status ~= 200 then
    local code = type(answer.error) == "table" and answer.error.code
    if REASONS[code] then
      -- Similar addresses, to choose from on the settings page.
      local near = {}
      for _, other in ipairs(type(answer.error.suggestions) == "table" and answer.error.suggestions or {}) do
        if short(other, 100) and #near < 5 then near[#near + 1] = short(other, 100) end
      end
      data.set("_check", nil)
      data.set("_near", near)
    end
    data.set("error", REASONS[code] or (status and ("HTTP " .. status)) or "no answer from bindays.au")
    return
  end
  if type(answer.days) ~= "table" then
    data.set("error", "no bin days in the answer")
    return
  end
  local days = {}
  for _, day in ipairs(answer.days) do
    if type(day) == "table" and type(day.date) == "string" and time.parse(day.date) and type(day.bins) == "table" and #days < 28 then
      local bins = {}
      for _, bin in ipairs(day.bins) do
        local name = type(bin) == "table" and short(bin.name)
        if name and #bins < 6 then bins[#bins + 1] = name end
      end
      days[#days + 1] = { date = day.date:sub(1, 10), bins = bins,
        holiday = type(day.holiday) == "table" and short(day.holiday.name) or nil }
    end
  end
  data.set("days", days)
  data.set("council", type(answer.council) == "table" and short(answer.council.name) or nil)
  data.set("checked", today)
  data.set("credit", "bindays.au")
  data.set("_check", check(address, answer))
  data.set("_near", nil)
  data.set("error", nil)
end

local WEEKS = 5

local function work_out(ctx)
  for _, key in ipairs({ "council", "checked", "credit" }) do data.set(key, nil) end
  local today = time.today()
  if not today then
    data.set("error", "waiting for the clock")
    return
  end
  local days, missing = {}, false
  for n = 0, WEEKS - 1 do
    local date, bins, unset = bindays.next(ctx.settings, time.add_days(today, 7 * n))
    if not date then
      data.set("days", nil)
      data.set("error", "set the collection day")
      return
    end
    missing = missing or unset
    if #bins > 0 then days[#days + 1] = { date = date, bins = bins } end
  end
  data.set("days", days)
  data.set("error", missing and "set the dates" or nil)
end

function fetch(ctx)
  local mode = ctx.settings.mode
  if mode == "Look up my address" then return look_up(ctx) end
  if mode == "Type them in" then return work_out(ctx) end
  data.set("days", nil)
  data.set("error", "set your bin days on the device's page")
end
