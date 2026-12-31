-- Home Assistant source: the state of up to four entities (a temperature, a door, a power
-- meter), through Home Assistant's REST API: GET ADDRESS/api/states/ENTITY with the header
-- "Authorization: Bearer TOKEN". Kind readings/1: items (name, value, unit, entity), updated
-- ("HH:MM"), stale (true when the last fetch failed and the items are the earlier ones), error.
-- Settings (homeassistant.json): url, the address of your Home Assistant; token, a long-lived
-- access token (a secret_text: entered over the device's own access point, never in the scene,
-- and never in the data set or in an error); entity1 to entity4, such as
-- "sensor.living_room_temperature" or "binary_sensor.front_door" (four, as a fetch run makes at
-- most four requests; empty ones are skipped).
-- The address is https:// (Home Assistant Cloud, or your own reverse proxy with a certificate)
-- or, on your local network, plain http:// with a port, such as http://homeassistant.local:8123.
-- Plain http is not encrypted: others on the network can read the token.
-- Try it: opentabula-emu fetch layouts/sources/homeassistant.lua --time 2026-11-28T10:40
--   --set url=https://ha.example.com --set entity1=sensor.living_room_temperature --secret token=abc123
--   --bearer https://ha.example.com/api/states/sensor.living_room_temperature=abc123
--   --http https://ha.example.com/api/states/sensor.living_room_temperature=tests/fixtures/homeassistant/temperature.json

local json = require("json/1")

local function entity_ok(id)
  return id:match("^[a-z_]+%.[a-z0-9_]+$") ~= nil
end

local function fail(why)
  if data.get("items") then data.set("stale", true) end
  data.set("error", why)
end

function fetch(ctx)
  local base = ctx.settings.url:gsub("/+$", "")
  if base == "" then
    data.set("error", "set the Home Assistant address")
    return
  end
  if ctx.settings.token == "" then
    data.set("error", "set the access token")
    return
  end
  local ids = {}
  for i = 1, 4 do
    local id = ctx.settings["entity" .. i]:match("^%s*(.-)%s*$")
    if id ~= "" then
      if not entity_ok(id) then
        data.set("error", "not an entity: " .. id:sub(1, 40))
        return
      end
      ids[#ids + 1] = id
    end
  end
  if #ids == 0 then
    data.set("error", "no entities set")
    return
  end
  local headers = { Accept = "application/json", Authorization = "Bearer " .. ctx.settings.token }
  local items, bad = {}, 0
  for _, id in ipairs(ids) do
    local status, body = http.get(base .. "/api/states/" .. id, headers)
    if status == 401 or status == 403 then
      fail("the token was refused")
      return
    end
    local state = status == 200 and json.decode(body) or nil
    if type(state) == "table" and type(state.state) == "string" then
      local attributes = type(state.attributes) == "table" and state.attributes or {}
      local value = state.state
      if value == "unavailable" or value == "unknown" then value = "n/a" end
      items[#items + 1] = {
        name = type(attributes.friendly_name) == "string" and attributes.friendly_name or id,
        value = value,
        unit = type(attributes.unit_of_measurement) == "string" and attributes.unit_of_measurement or "",
        entity = id,
      }
    else
      bad = bad + 1
      items[#items + 1] = { name = id, value = status == 404 and "missing" or "n/a", unit = "", entity = id }
    end
  end
  if bad == #ids then
    fail("no entity could be read")
    return
  end
  data.set("items", items)
  data.set("updated", ctx.time("%H:%M"))
  data.set("stale", false)
  data.set("error", nil)
end
