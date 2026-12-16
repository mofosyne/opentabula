-- The forecast's days from today on. A source fills days[1] with the day it fetched on;
-- after midnight, until it fetches again, that day is yesterday. Widgets that take the
-- first day as today use this instead of w.days:
--   local forecast = require("forecast")
--   local days = forecast.days(slot("weather"), ctx)   --> nil, or days from today on
-- Days dated before today, by the device's clock, are left out. Without a clock (or a
-- day without a date) the days are given as they are.
local M = {}

function M.days(w, ctx)
  local days = w and w.days
  if type(days) ~= "table" then return nil end
  local today = ctx.time("%Y-%m-%d")
  if not today then return days end
  local first = 1
  while days[first] and type(days[first].date) == "string" and days[first].date < today do
    first = first + 1
  end
  if first == 1 then return days end
  local out = {}
  for i = first, #days do out[#out + 1] = days[i] end
  return out
end

return M
