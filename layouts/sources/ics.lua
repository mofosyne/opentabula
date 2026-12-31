-- iCalendar source: fetches an .ics address (a calendar's "secret address", a shared holiday
-- calendar, a Nextcloud or Radicale export) and keeps the coming events, as the built-in
-- calendar slot does. Kind calendar/1: today, tomorrow, events (date, title, all_day, and where
-- they apply start, end, until), more, skipped, incomplete; updated ("HH:MM"); stale (true when
-- the last fetch failed and the events are the earlier ones); error.
-- The manifest says "private": true, so while a widget shows this data the web screen and data
-- need the device code, as for the built-in calendar. The address is a secret of its own: the
-- host keeps it out of the scene, and this source never puts it in the data set or in an error.
-- Settings: url, a secret_site (ics.json): entered over the device's own access point, not in the
-- scene, and its host is the one this source may contact; days. Needs the clock, and the device's
-- time zone, which comes with the forecast.
-- Try it: opentabula-emu fetch layouts/sources/ics.lua --time 2026-11-28T10:40
--   --secret url=https://calendar.example.com/home.ics --http https://calendar.example.com/home.ics=tests/fixtures/calendar.ics

local ical = require("ical/1")

local function fail(why)
  -- Keep the earlier events and say they are old.
  if data.get("events") then data.set("stale", true) end
  data.set("error", why)
end

function fetch(ctx)
  local url = ctx.settings.url
  if url == "" then
    data.set("error", "set the calendar address")
    return
  end
  if not ctx.time("%H:%M") then
    fail("the clock is not set")
    return
  end
  local status, body = http.get(url, { Accept = "text/calendar, text/plain" })
  if status ~= 200 then
    fail(status and ("HTTP " .. status) or "no answer")
    return
  end
  local calendar, why = ical.parse(body, ctx.settings.days)
  if not calendar then
    fail("not a calendar: " .. why)
    return
  end
  for _, key in ipairs({ "today", "tomorrow", "events", "more", "skipped", "incomplete" }) do
    data.set(key, calendar[key])
  end
  data.set("updated", ctx.time("%H:%M"))
  data.set("stale", false)
  data.set("error", nil)
end
