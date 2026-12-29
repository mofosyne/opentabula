-- Bin weeks source: bin days typed in by the owner, for the widgets that show the days ahead.
-- Nothing is fetched and nothing leaves the device. It cannot know of a day moved for a public
-- holiday. Kind bin-days/1. Fills: days (date, bins) for the next five weeks; error is set while
-- the collection day, or a date that says whose turn it is, is missing.
-- Settings: day, weekly, turn_a, date_a, turn_b, fourth, date_fourth (bin-weeks.json; see layouts/lib/bindays.lua).

local time = require("time/1")
local bindays = require("bindays")

local WEEKS = 5

function fetch(ctx)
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
