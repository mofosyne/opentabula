-- Sticky widget: a short note, in the largest type that fits its box. Input: note, kind
-- note/1 (text; updated). Draw API: docs/api.md

local text_ = require("text/1")

local MARGIN = 10
local FONTS = { "bold48", "bold32", "sans24", "sans18" }

function render(ctx)
  local set = slot("note")
  rect(2, 2, WIDTH - 4, HEIGHT - 4)
  local note = set and set.text
  if not note or note == "" then
    text(WIDTH // 2, HEIGHT // 2 - 10, "No note", { font = "sans18", align = "center" })
    return
  end
  local width, room = WIDTH - 2 * MARGIN, HEIGHT - 2 * MARGIN
  -- The largest font whose wrapped text fits; the smallest one shortens with "…".
  for i, font in ipairs(FONTS) do
    local rows = math.max(1, room // text_.height(font))
    local lines = text_.wrap(note, width, { font = font, lines = rows + 1 })
    if #lines <= rows or i == #FONTS then
      lines = text_.wrap(note, width, { font = font, lines = rows })
      local h = text_.height(font)
      local y = MARGIN + (room - #lines * h) // 2
      for n, l in ipairs(lines) do text(MARGIN, y + (n - 1) * h, l, { font = font }) end
      return
    end
  end
end
