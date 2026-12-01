-- Dates for widgets, until the time/1 module of docs/plan.md replaces this.
-- local dates = require("dates")

local dates = {}

local WEEKDAYS = { "Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat" }
local OFFSET = { 0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4 }

-- "YYYY-MM-DD" to "Mon", by Sakamoto's method; "" if it is not a date.
function dates.weekday(date)
  local y, m, d = (date or ""):match("^(%d+)-(%d+)-(%d+)$")
  if not y then return "" end
  y, m, d = tonumber(y), tonumber(m), tonumber(d)
  if m < 1 or m > 12 then return "" end
  if m < 3 then y = y - 1 end
  return WEEKDAYS[(y + y // 4 - y // 100 + y // 400 + OFFSET[m] + d) % 7 + 1]
end

return dates
