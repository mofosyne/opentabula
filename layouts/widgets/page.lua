-- Page widget: a QR code to the device's page app, with its name and address.
-- Turning server mode on adds it to a scene with a page app. Reads slot("page"),
-- which the device fills: on, title, host, path, url. Draw API: docs/api.md
-- Works in any box from 1 x 1 cells (200 x 120) up.

local text_ = require("text/1")
local qr = require("qr/1")

local MARGIN = 6

local function centered(lines)
  local y = (HEIGHT - #lines * 24) // 2
  for i, l in ipairs(lines) do
    text(WIDTH // 2, y + (i - 1) * 24, l, { font = "sans18", align = "center", max_w = WIDTH - 2 * MARGIN })
  end
end

-- Draws the code as large as fits in `room` pixels; `x_of(width)` places it.
local function draw_code(url, room, x_of, y_of)
  local size = qr.encode(url)
  local scale = math.max(1, room // (size + 4))
  local width = (size + 4) * scale
  qr.draw(url, x_of(width), y_of(width), { scale = scale })
  return width
end

-- The host in one line, or an IPv4 address split after its second dot.
local function host_lines(host, width)
  if text_width(host, "sans18") <= width then return { host } end
  local front, back = host:match("^(%d+%.%d+%.)(.+)$")
  if front then return { front, back } end
  return { host }
end

function render()
  local page = slot("page")
  if not page or not page.on then
    centered({ page and page.title or "Page app", "Server mode is off" })
    return
  end
  if not page.title then
    centered({ "Server mode is on", "No page app here" })
    return
  end
  if not page.url or not qr.encode(page.url) then
    centered({ page.title, "No network address" })
    return
  end
  local url, shown = page.url, page.host .. page.path

  if HEIGHT >= 240 then
    -- Name above, code in the middle, address below.
    text(WIDTH // 2, MARGIN, page.title, { font = "bold24", align = "center", max_w = WIDTH - 2 * MARGIN })
    local top = MARGIN + text_.height("bold24") + 4
    local lines = text_width(shown, "sans18") <= WIDTH - 2 * MARGIN and { shown } or { page.host, page.path }
    local room = math.min(WIDTH - 2 * MARGIN, HEIGHT - top - #lines * 22 - MARGIN)
    draw_code(url, room, function(w) return (WIDTH - w) // 2 end, function(w) return top + (room - w) // 2 end)
    for i, l in ipairs(lines) do
      text(WIDTH // 2, HEIGHT - MARGIN - (#lines - i + 1) * 22, l,
        { font = "sans18", align = "center", max_w = WIDTH - 2 * MARGIN })
    end
    return
  end

  -- Code on the left, words beside it.
  local room = math.min(HEIGHT - 2 * MARGIN, WIDTH // 2 + 8)
  local width = draw_code(url, room, function() return 2 end, function(w) return (HEIGHT - w) // 2 end)
  local x = width + MARGIN
  local w = WIDTH - x - 2
  local lines = {}
  if w >= 220 then
    lines[1] = { page.title, "bold24" }
    lines[2] = { "Scan, or open", "sans18" }
    lines[3] = { page.host, "sans18" }
    lines[4] = { page.path, "sans18" }
  else
    local address = host_lines(page.host, w)
    for _, l in ipairs(text_.wrap(page.title, w, { font = "sans18", lines = 4 - #address })) do
      lines[#lines + 1] = { l, "sans18" }
    end
    for _, l in ipairs(address) do lines[#lines + 1] = { l, "sans18" } end
    lines[#lines + 1] = { "/apps", "sans18" }
  end
  local total = 0
  for _, l in ipairs(lines) do total = total + text_.height(l[2]) end
  local y = math.max(0, (HEIGHT - total) // 2)
  for _, l in ipairs(lines) do
    text(x, y, l[1], { font = l[2], max_w = w })
    y = y + text_.height(l[2])
  end
end
