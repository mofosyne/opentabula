-- Bin days source: which bins go out when at an Australian street address, from Bin Days
-- (https://bindays.au, free, no key), which asks the address's own council. Kind bin-days/1.
-- Fills: council; days (date; bins: names, as the council calls them; holiday: the name of a
-- public holiday that may move it, if any); checked ("YYYY-MM-DD"); credit. error is set when
-- the last fetch failed (the earlier days stay).
-- Privacy: the address is sent to bindays.au, and by it to OpenStreetMap's Nominatim and the
-- council (https://bindays.au/privacy). So it is a secret setting: never in the scene, the data
-- set, an error or the log. The bins widget also works from its own settings, with no source.
-- Tried on tests/fixtures/bin-days.json by the emulator's tests (rust/emulator/src/fetch.rs).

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

local function short(v)
  return type(v) == "string" and utf8.len(v) and v:sub(1, (utf8.offset(v, 25) or #v + 1) - 1) or nil
end

function fetch(ctx)
  local address = ctx.settings.address
  if not address or address == "" then
    data.set("error", "no address set")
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
  data.set("error", nil)
end
