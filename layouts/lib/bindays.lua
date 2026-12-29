-- Bin days worked out from what the owner typed in, for the bins widget and the bin-weeks source.
-- Settings: day ("Monday" to "Sunday"), weekly (a bin of every week), turn_a and turn_b (bins that
-- take turns; date_a is any day in a week, Monday to Sunday, with turn_a), fourth and date_fourth
-- (a bin of every fourth week). A bin with no name is left out.
--   local bindays = require("bindays")
--   bindays.next(settings, today)   --> date, bins, whether a date is missing; nil without a day
local time = require("time/1")

local M = {}

local DAYS = { Monday = 0, Tuesday = 1, Wednesday = 2, Thursday = 3, Friday = 4, Saturday = 5, Sunday = 6 }
local A_MONDAY = "2024-01-01"

-- The week a date is in, counted from a Monday; nil if it is not a date.
local function week(date)
  local n = date:match("^%d%d%d%d%-%d%d%-%d%d$") and time.days_between(A_MONDAY, date)
  return n and n // 7
end

-- The collection on `from` or next after it.
function M.next(set, from)
  if not DAYS[set.day] then return nil end
  local date = time.add_days(from, (DAYS[set.day] - time.days_between(A_MONDAY, from)) % 7)
  local out, unset = {}, false
  if set.weekly ~= "" then out[#out + 1] = set.weekly end
  if set.turn_a ~= "" or set.turn_b ~= "" then
    local first = week(set.date_a)
    if first then
      local name = (week(date) - first) % 2 == 0 and set.turn_a or set.turn_b
      if name ~= "" then out[#out + 1] = name end
    else unset = true end
  end
  if set.fourth ~= "" then
    local first = week(set.date_fourth)
    if first then
      if (week(date) - first) % 4 == 0 then out[#out + 1] = set.fourth end
    else unset = true end
  end
  return date, out, unset
end

return M
