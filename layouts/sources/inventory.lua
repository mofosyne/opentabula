-- Inventory source: fetches a stock list (JSON) from a service and keeps it, with
-- the names of the items running low. Fills its data set: items, low, updated;
-- error is set when the last fetch failed (the earlier items stay).
-- Settings: low_at (inventory.json). Hosts: inventory.example.com (inventory.json).
-- Try it without a network: opentabula-emu fetch layouts/sources/inventory.lua
--   --http https://inventory.example.com/stock.json=tests/fixtures/stock.json

local json = require("json/1")

function fetch(ctx)
  local status, body = http.get("https://inventory.example.com/stock.json", { Accept = "application/json" })
  if status ~= 200 then
    -- Keep what we have, and say why it is old. `body` is the reason if there was no reply.
    data.set("error", status and ("HTTP " .. status) or body)
    return
  end
  local list = json.decode(body)
  if type(list) ~= "table" or type(list.items) ~= "table" then
    data.set("error", "not a stock list")
    return
  end
  local items, low = {}, {}
  for _, item in ipairs(list.items) do
    if type(item.name) == "string" and math.type(item.count) == "integer" then
      items[#items + 1] = { name = item.name, count = item.count }
      if item.count < ctx.settings.low_at then low[#low + 1] = item.name end
    end
  end
  data.set("items", items)
  data.set("low", low)
  data.set("updated", ctx.time("%Y-%m-%d %H:%M"))
  data.set("error", nil)
end
