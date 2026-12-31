-- What a widget says in place of data it does not have: what went wrong, or `none`. A source's error
-- that begins with "set " is for its owner to do: the device's web pages list it, and the display
-- does not. Draw API: docs/api.md

local M = {}

-- `source` is the slot's data, or nil; `name` goes before what went wrong.
function M.say(source, name, none)
  local error = source and source.error
  if type(error) == "string" and not error:find("^set ") then return name .. ": " .. error end
  return none
end

return M
