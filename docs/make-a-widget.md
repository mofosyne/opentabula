# Make a widget

For people and for LLMs. This page should be enough for a simple widget: paste it into a chatbot and say what you
want. The full list of calls is in [api.md](api.md) ("Draw API").

A widget is one Lua 5.4 file that draws into a box on an 800 x 480 e-paper screen. It cannot use the network
or files: it draws what the device has already fetched.

## Rules

- Define `render(ctx)`. It draws once and returns; there is no loop or animation.
- `WIDTH` and `HEIGHT` are the size of the widget's box, not of the screen. (0, 0) is the box's top left, and
  anything outside is cut off. Boxes are multiples of 40 x 24 pixels: 400 x 240 is a quarter of the screen.
  Work positions out from `WIDTH` and `HEIGHT`, so it fits any box.
- Use `local`. Reading or creating an unknown global inside `render` is an error.
- Any data may be missing. `slot(...)` can be nil, and so can any field in it. Say so on the screen, for
  example "No forecast yet".
- `text(x, y, ...)` takes the top of the line as `y`. Its font is `sans24` unless you name one.
- Do not write `local text = require("text/1")`: it hides the `text()` call. Use another name.
- Print times only if the widget needs them. Reading the hour or minute with `ctx.time` makes the device redraw
  every few minutes, which costs battery. Dates are free.
- Colours: `BLACK`, `WHITE`, `DARK` and `LIGHT`. In black and white, `DARK` shows as black and `LIGHT` as white.

## Calls

```lua
text(x, y, "words", { font = "bold24", align = "center", max_w = 200, color = DARK })  -- returns the width drawn
text_width("words", "bold24")
line(x1, y1, x2, y2, { width = 2, color = BLACK })
rect(x, y, w, h, { fill = true, color = BLACK })     -- without fill = true, an outline
circle(x, y, radius, { fill = true, color = BLACK })
polygon({ x1, y1, x2, y2, x3, y3 }, { color = BLACK })  -- always filled
print(value)                  -- to the log, for finding out what a slot holds

ctx.time("%H:%M")             -- a function: local time as text, strftime codes; nil if the clock is not set
ctx.battery()                 -- percent, volts; nil if not known
ctx.settings.limit            -- a number, true/false or text, as the manifest declares it
```

The option tables may be left out. `align` is `left` (the default), `center` or `right` about `x`. For white on black,
draw a filled `rect`, then `text` with `color = WHITE`. For the hour as a number: `tonumber(ctx.time("%H") or "")`, nil without a clock.

| Font | Line height | For |
|---|---|---|
| `sans18` | 22 | small print, labels |
| `sans24` | 29 | text |
| `bold24` | 29 | headings |
| `bold32` | 38 | larger headings |
| `bold48` | 57 | the main thing |
| `digits128` | 150 | one large number; only digits and `% - . : ? °` |

Widths vary by letter: measure with `text_width(str, font)`, or cut with `max_w`.

## The forecast

`slot("weather")` is nil until there is a forecast. Otherwise:

```lua
{
  place = "Melbourne", updated = "09:00",
  now = { temp = 16, code = 2 },           -- may be missing
  days = {                                 -- up to 16; how many depends on the source
    { date = "2026-11-28", code = 61,      -- code: WMO weather code
      min = 12, max = 23,                  -- whole °C
      rain = 55,                           -- chance, 0 to 100; often nil for the last days
      uv = 7,
      morning = 13, midday = 16, afternoon = 16,   -- 08:00, 12:00, 16:00
      temps = { 12.1, 11.8 --[[ 24 values, temps[1] at 00:00; nil where missing ]] } },
  },
}
```

All dates and hours are local time. After midnight, `days[1]` can still be yesterday. `require("forecast").days(slot("weather"), ctx)` gives the
days from today on, or nil without a forecast. Without a clock it gives the days as they are. Yesterday, if you want it,
is still in `slot("weather").days`.

Others: `slot("sensors")` (temperature inside, battery; see [api.md](api.md)) and `slot("cal")` (the calendar:
the table under `ical.parse` there).

## Libraries

- `require("icons")`: `weather(code, x, y, size)` draws a weather icon; `describe(code)` gives "Partly cloudy".
- `require("chart")`: two graphs; every option may be left out, and a gap in `values` is `false`, not nil. `h`
  includes the labels.
  - `bars(x, y, w, h, values, { max = 100, unit = "%", values = true, labels = { "Sat", "Sun" } })`: `values`
    writes each number, `labels` goes under the bars. For 0 and up.
  - `line(x, y, w, h, values, { unit = "°", min = 0, max = 30, fill = "dots", mark = 5, ticks = { { 1, "18:00" }, { 7, "midnight" } } })`:
    writes its lowest and highest value on the left; negative values are fine. `mark` is the index of a point to mark,
    `ticks` are labels under the points at those indexes.
- `require("time/1")`: `today()`, `weekday(date)` ("Sat"), `weekday(date, "long")`, `days_between(a, b)`.
- `require("text/1")`: `wrap`, `shorten`, `fit`, `height`.

## A whole example

`draw.lua`:

```lua
-- Umbrella: the next day with rain, and a bar for each day's chance.
local time = require("time/1")
local chart = require("chart")
local forecast = require("forecast")

function render(ctx)
  local days = forecast.days(slot("weather"), ctx)
  if not days or #days == 0 then
    text(WIDTH // 2, HEIGHT // 2 - 14, "No forecast yet", { align = "center", max_w = WIDTH - 16 })
    return
  end
  local limit = ctx.settings.limit
  local wet
  local values, labels = {}, {}
  for i = 1, math.min(#days, 7) do
    local day = days[i]
    values[i] = day.rain or false
    labels[i] = time.weekday(day.date) or ""
    if not wet and day.rain and day.rain >= limit then wet = day end
  end
  local title = wet and (time.weekday(wet.date, "long") or wet.date) or "No umbrella"
  local why = wet and (wet.rain .. "% chance of rain") or ("No day reaches " .. limit .. "%")
  text(WIDTH // 2, 4, title, { font = "bold48", align = "center", max_w = WIDTH - 16 })
  text(WIDTH // 2, 62, why, { font = "sans18", align = "center", max_w = WIDTH - 16 })
  local top = 92
  if HEIGHT - top >= 80 then
    chart.bars(8, top, WIDTH - 16, HEIGHT - top - 4, values, { max = 100, unit = "%", values = true, labels = labels })
  end
end
```

`manifest.json`:

```json
{
  "kind": "widget",
  "id": "umbrella",
  "name": "Umbrella",
  "version": "1.0.0",
  "widget": {
    "entry": "draw.lua",
    "sizes": [[2, 2], [4, 2]],
    "requires": ["core/1", "draw/1", "slots/1"],
    "modules": ["time/1"],
    "inputs": [{ "name": "weather", "label": "Forecast", "accepts": "weather/1" }],
    "settings": [
      { "key": "limit", "label": "Rain chance that counts (%)", "type": "number", "min": 10, "max": 100, "default": 50 }
    ]
  }
}
```

Copy `kind` and `requires` as they are for a widget that draws a slot. `sizes` are the boxes it suits, in blocks of 200 x 120 pixels (5 x 5 cells): `[2, 2]` is 400 x 240, `[4, 2]` is 800 x 240. `modules` lists every `NAME/1` it loads; libraries need no entry,
but the modules they load do (`chart`, `icons` and `forecast` load none). A number setting may be negative. Every setting is always there in `ctx.settings`, with its default.

## Try it

- **On the device:** open `http://opentabula.local/code`, paste the two files and press preview. Errors show there with their
  line number. Install asks you to hold the top button. Then place it in the scene editor, `/editor`, and link its
  Forecast input.
- **On a PC, with the repo:** see [CLAUDE.md](../CLAUDE.md) for building the emulator, then
  `opentabula-emu render draw.lua -o out.png` and `opentabula-emu check draw.lua`, which also tries it with no data,
  old data and no clock. A widget with settings needs `draw.json` beside it: `{ "settings": [...] }`, as in the
  manifest; nothing else is needed. Look at the picture: text that does not fit is cut off without an error.

## Adding it to the repo

1. `layouts/widgets/NAME.lua`, and `NAME.json` beside it with `min_size`, `inputs` and `settings`
   ([layouts/README.md](../layouts/README.md), "Manifests and settings").
2. A row in the table in `layouts/README.md`, and an entry in `layouts/gallery.json`.
3. `tools/check.sh`.
