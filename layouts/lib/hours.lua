-- Times as people here read them: 12-hour with AM or PM. Sources keep 24-hour "HH:MM" in
-- their data; widgets turn it into this when drawing.
--   local hours = require("hours")
--   hours.ampm("14:05")              --> "2:05 PM"
--   hours.ampm("2026-12-14 09:30")   --> "2026-12-14 9:30 AM" (every HH:MM in a text)
--   hours.label(14)                  --> "2pm", short, for chart ticks
local M = {}

local function one(h, m)
  h = tonumber(h)
  local suffix = h < 12 and "AM" or "PM"
  h = h % 12
  if h == 0 then h = 12 end
  return h .. ":" .. m .. " " .. suffix
end

-- Every "HH:MM" (or "H:MM") in `text` as 12-hour time; anything else as it is.
function M.ampm(text)
  if text == nil then return nil end
  local out = tostring(text):gsub("%f[%d](%d%d?):(%d%d)%f[%D]", one)
  return out
end

-- An hour of the day (0 to 23) as a short label: "12am", "3pm".
function M.label(hour)
  local h = hour % 12
  if h == 0 then h = 12 end
  return h .. (hour % 24 < 12 and "am" or "pm")
end

return M
