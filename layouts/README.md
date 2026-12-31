# Layouts and widgets

New here? Start with [../docs/make-a-widget.md](../docs/make-a-widget.md): a whole example, and the data.

Lua that draws on the 800 × 480 black and white panel. Develop them with the
emulator (`rust/emulator`); see [../CLAUDE.md](../CLAUDE.md) for the commands.

## Widgets

A widget is a Lua file in `widgets/` defining `render(ctx)`. It draws into its
own box: `WIDTH` and `HEIGHT` are the box's size, `(0, 0)` is its top left
corner, and anything outside is cut off. Globals are strict: define them at the top level of the file (`render`,
helpers); once it has run, reading or creating an unknown global is an error,
so prefer `local`. Write it to fit any size it claims, from
its smallest size up (often 200 × 120), and to say something useful when its data is missing.

| File | Shows | Settings |
|---|---|---|
| [widgets/month.lua](widgets/month.lua) | A calendar grid: this month with titles in each day, this week and the next, or 6 or 12 small months with busy days in black. Today has a frame. Without a calendar, a plain calendar; in a box too small for the span, as many months as fit | `span` (month, 2 weeks, 6 months, year), `week_starts` |
| [widgets/agenda.lua](widgets/agenda.lua) | Coming events from the calendar, grouped by day; "+N more" when they do not fit. One row high: no headings, other days' events start with the weekday. 560 pixels wide or more: two columns | `look_ahead` (days) |
| [widgets/clock.lua](widgets/clock.lua) | Day and date; the day of the month large from 2 × 2 (beside the weekday from 3 columns wide). With bin days, fire danger or air quality linked, the one alert that matters most under the date | `big_date`, `air_index` |
| [widgets/days.lua](widgets/days.lua) | The days' forecast from tomorrow, or from today with `today`, as many as fit; icons when two rows high or more. With bin days, fire danger or air quality linked and 250 pixels of height, each day's bins and warnings under it, and its highest air quality index as a number, for the five days or so that the forecast reaches (the now widget says it in a word). At least 2 × 1 | `days`, `icons`, `today`, `air_index`, `air_number` |
| [widgets/hourly.lua](widgets/hourly.lua) | Temperature over the next 24 hours, midnight marked; today from 00:00 without a clock; the title from 2 × 2 | `hours`, `title` |
| [widgets/stock.lua](widgets/stock.lua) | Items and counts from an inventory source, low ones first and marked. Needs a source (see [Sources](#sources-preview)) | `only_low` |
| [widgets/headlines.lua](widgets/headlines.lua) | The newest items of a feed with their dates, as many as fit. Needs a source | `lines`, `show_dates` |
| [widgets/latest.lua](widgets/latest.lua) | The newest item of a feed, large, with its date and the start of its summary. Needs a source | `summary` |
| [widgets/sticky.lua](widgets/sticky.lua) | A short note left from a phone, in the largest type that fits. Needs the sticky source (see [Page apps](#page-apps)) | none |
| [widgets/sensors.lua](widgets/sensors.lua) | The last two days of one of the board's own readings as a line, the latest value beside the title; chip temperature says when Wi-Fi is on ([docs/sensors.md](../docs/sensors.md)) | `show`, `title` |
| [widgets/readings.lua](widgets/readings.lua) | Named values (a temperature, a door) as rows, from the Home Assistant source (`preview/home.json`) | `title` |
| [widgets/fire.lua](widgets/fire.lua) | Victoria, Australia: the Fire Danger Rating today and the next days, a black band on a day of Total Fire Ban. A reminder, not a warning service. Needs the `cfa-fire` source | `days` |
| [widgets/air.lua](widgets/air.lua) | The air quality index now and what it means, PM2.5, and from 200 pixels high a graph of today and tomorrow. Needs the `air-quality` source | `index` (US, European), `graph` |
| [widgets/bins.lua](widgets/bins.lua) | Which bins go out for the next collection; white on black from the day before. Works from its settings alone, or from the `bin-days` or `bin-weeks` source | `day`, `weekly`, `turn_a`, `date_a`, `turn_b`, `fourth`, `date_fourth` |
| [widgets/room.lua](widgets/room.lua) | Whether a room is free now, what is next today and a sticky note. Needs a bookings source (see [Page apps](#page-apps)) | `title` |
| [widgets/page.lua](widgets/page.lua) | A QR code to the page app, with its name and address. The device adds it when server mode is turned on (see [Page apps](#page-apps)) | none |
| [widgets/outlook.lua](widgets/outlook.lua) | Low to high temperatures per day, with the chance of rain under them from 2 × 2; one row high: just the temperature bars | `rain` |

## Manifests and settings

A widget may have a manifest, `widgets/NAME.json` beside `NAME.lua`: its
smallest size and its settings. The editor draws a form for the settings, the
scene file keeps the values, and the widget reads them from `ctx.settings`,
always with every key present (the default where the scene gives none):

```json
{ "min_size": [2, 1],
  "settings": [
    { "key": "days", "label": "Days shown (at most)", "type": "number", "min": 1, "max": 6, "default": 6 },
    { "key": "icons", "label": "Weather icons when tall", "type": "bool", "default": true } ] }
```

```lua
local shown = math.min(#w.days - 1, ctx.settings.days)
```

| Type | Fields besides `key`, `label`, `default` | Value |
|---|---|---|
| `number` | `min`, `max` | a whole number in range |
| `bool` | | `true` or `false` |
| `choice` | `options`: 2 to 12 strings | one of the options |
| `text` | `max_len` (at most 80, default 40) | plain text |
| `site` | (default empty) | an `https://` address on a public host name, no login or port, up to 200 characters, or empty. A source may contact its host, as if its manifest listed it |

Any setting may also have `"when": { "KEY": "OPTION" }`: it is asked for only while the `choice` setting `KEY`, listed
before it, is `OPTION` (the script still gets its value). A source's `"hosts_when"`, written the same way, opens the
manifest's `hosts` only then: with any other choice the device refuses to contact them.

Where to find a value goes in `"help"` (up to 240 characters) and `"help_url"` (an `https://` page): the web forms show
them beside the setting. A `choice` with `"ask": true` counts as not chosen while it has its default, and the device's
web pages list it under "Still to set". **What the owner has to set is not for the display:** a source says it as an
`error` that begins with "set " (such as `set the feed address`), and a widget leaves that out
([lib/problem.lua](lib/problem.lua)); any other error is for both.

A `secret_text` or `secret_site` setting is for a **secret** (a token, a private link): dots as it is typed. With
`"sensitive": true` it is **sensitive** instead, personal but no key, such as a street address: shown as it is typed, so it
can be checked, and marked as sensitive. The device keeps both the same way: never in the scene, a backup of it or the log,
and never shown again.

At most 12 settings. A scene gives values in the widget's entry, and keeps only
those that differ from the default:

```json
{ "script": "../widgets/days.lua", "at": [0, 3], "size": [4, 1], "settings": { "days": 3 } }
```

### Lines round a widget

Any widget entry may have `"border"`: `"box"` (square), `"round"` (rounded corners), or any of `top`, `bottom`, `left`, `right`
joined by commas, for example `"border": "top,bottom"`. The host draws a black line 2
pixels wide along those edges of the widget's box, over its outermost pixels, so widgets
need no code for it. The scene editor has a Border choice for the selected widget.
`layouts/scenes/weather.json` uses it to separate the weather widgets.

The checks: a box smaller than `min_size`, an unknown key or a value that does
not fit is refused when you save in the editor and when the emulator draws a
scene. A scene already stored on the device never stops a widget: a bad value
falls back to the default, a number out of range is pulled into range. To try a
single widget with settings: `opentabula-emu render layouts/widgets/days.lua
--set days=3 --set icons=false`. A widget with no manifest has no settings and
any size.

## Sources (preview)

A source fetches data for widgets: `sources/NAME.lua` defines `fetch(ctx)`, with
`NAME.json` beside it for the kind of data it fills (`provides`), its `hosts` (the
only addresses it may contact) and settings. It has no drawing and no slots; it
has `data` (its own data set) and `http.get`, and a run that fails changes
nothing. See [../docs/api.md](../docs/api.md#fetch-runs) and `sources/inventory.lua`.

A scene lists its sources, and links each data input of a widget to one:

```json
{ "sources": [ { "id": "inventory", "script": "../sources/inventory.lua", "settings": { "low_at": 3 } } ],
  "widgets": [
    { "script": "../widgets/stock.lua", "at": [0, 1], "size": [2, 3], "inputs": { "stock": "inventory" } } ] }
```

The widget declares the input in its manifest, with the kind of data it accepts
(`"inputs": [{ "name": "stock", "label": "Stock list", "accepts": "inventory/1" }]`),
and reads it with `slot("stock")`: the data set of the source linked, without the
values whose names start with `_`, or nil if there is no data yet. An input may
also be linked to built-in data (`weather`, `cal`, `room`); a widget without
declared inputs keeps reading the built-in slots by name, as before. A link must
match kinds: the widget's `accepts` against the source's `provides`. `"optional": true` says that
the widget can also do without, by its own settings: once one is set, a preview shows those and
not made-up data. `"sample": false` marks an extra: a preview never makes up data for it.

A widget can draw the world: `local world = require("world")`, then `world.draw(x, y, w, h)`
for the coastlines and `world.project(latitude, longitude, x, y, w, h)` for where a place falls
in that box. The outline is coarse (Natural Earth 1:110m, whole degrees).

The weather comes from a source: `sources/open-meteo.lua` (kind `weather/1`, settings
`latitude`, `longitude`, `place`, which left blank are the device's own location) makes the
forecast the weather widgets take through their `weather` input, and also keeps the time zone,
which the device takes from it. On the device a scene that still reads the built-in `weather`
gets this source added when it loads. The emulator still fills a `weather` slot from
`tests/fixtures/open-meteo.json`, for the full-screen layout and the C++ comparison.
Weather data: Open-Meteo, CC BY 4.0.

A source's address is a `site` setting: the feed source (`sources/feed.lua`)
has `url`, and may contact that host only. `tests/fixtures/feeds/` holds made-up
RSS, Atom and RSS 1.0 feeds, and one hostile one (a DTD that tries to read a
file) that must be refused; `preview/news.json` shows a feed in two widgets. The feed source
also reads JSON Feed (`tests/fixtures/feeds/jsonfeed.json`). `sources/ntfy.lua` shows the latest
messages of an ntfy topic as feed items (`preview/ntfy.json`).

`sources/room-feed.lua` reads another device's bookings (`ADDRESS/feed.json`, with its server mode
on) into the same kind, `bookings/1`, so the `room` widget draws it on an overview display.

`sources/homeassistant.lua` reads up to four entities of a Home Assistant (REST, `Authorization: Bearer`).
Its access token is a `secret_text` setting, kept like a secret address: entered over the device's own
access point or USB (or with the admin password), never in the scene, and sent only by this source's
fetch run. On your local network the address may be plain `http://` with a port, such as
`http://homeassistant.local:8123`; the token then travels unencrypted. From outside it has to be
`https://` with no port (Home Assistant Cloud, or your own reverse proxy with a certificate). The test fakes a server that wants the
token (`opentabula-emu fetch --bearer URL=TOKEN`). Written and tested without a real Home Assistant: the
REST shape is from its documentation, not tried against one.

Three sources for the day ahead (`preview/victoria.json`; answers of the real services were read with them on
2026-12-28 in the emulator, not on the board):

- `sources/cfa-fire.lua`: Fire Danger Ratings and Total Fire Bans of a fire district of Victoria, from the CFA's
  feeds. Every district's feed speaks of a ban that is on anywhere, so the source reads the list of districts, checks it
  against the feed's picture, and says "not known" when they differ. The widget says "no ban" only after a
  check that worked today.
- `sources/air-quality.lua`: Open-Meteo's air quality (a model, CAMS) for the device's location. Open-Meteo's pollen
  is for Europe only, so it is not read.
- `sources/bin-days.lua`: bin days, in one of two ways (its setting `mode`). *Type them in*: the collection day, and which
  bins take turns; nothing is sent, and the device lets the source contact nobody. It cannot know of a day moved for a
  public holiday. *Look up my address*: from <https://bindays.au> (free, no key, 217 Australian councils). **That sends your
  street address there**, and they pass it to OpenStreetMap's Nominatim and your council
  ([their privacy page](https://bindays.au/privacy)). The address is a secret setting, so it is not in the scene.
  Scenes from before 31 December 2026 may name `sources/bin-weeks.lua`, the typed-in half: the device reads them as this one.

`preview/notices.json` (the ready-made "Weather and notices" screens) shows all of them in the clock, now and days
widgets, with rules in `lib/notices.lua`: warnings first, then bins. Fire danger that was not checked in the last 12 hours
is said to be unknown. A reminder, not a warning service.

`sources/ics.lua` fetches an iCalendar address (a `secret_site` setting: entered over the device's
access point or USB, never in the scene) into a private data set, read with the
`ical/1` module (the same reader as the built-in calendar, in the device's time zone, which
comes with the forecast). The agenda widget has a `cal` input: link it to such a source
(`preview/work.json`), or leave it unlinked to show the built-in calendar. The source says
`"private": true`, so while a widget shows it the web screen and data need the device code
(on the device: written without the board, not compiled or tried).

Try it, with the network replaced by files (the emulator never uses the network):

```bash
E=rust/emulator/target/release/opentabula-emu
$E fetch layouts/preview/inventory.json --data-dir /tmp/data \
  --http https://inventory.example.com/stock.json=tests/fixtures/stock.json   # runs every source
$E render layouts/preview/inventory.json --data-dir /tmp/data -o /tmp/inventory.png
$E edit layouts/preview/inventory.json --data-dir /tmp/data   # add and remove sources, link inputs
```

A source says in its manifest how often it wants to run: `"every_minutes": 60`
(5 to 1440) and `"tolerance_minutes": 15`, how much earlier a run may come to share
a Wi-Fi session with another source's run. A scene may set its own interval for a
source, for example `{ "id": "forecast", "script": "../sources/open-meteo.lua",
"every_minutes": 180 }`, when it needs the data less often (or more) than the source
asks; the Indoors and out scene fetches its forecast every 3 hours. After a failure it is retried once soon
(a quarter of the interval, at least 10 minutes), then at the usual interval, then
less often, up to two hours (or its interval, if longer). A run counts as failed if
it did not run or its data set has an `error` value. To see this work without a
device, run the scene's sources on a fake clock:

```bash
$E simulate layouts/preview/office.json --hours 12 --down 3-8 \
  --http https://inventory.example.com/stock.json=tests/fixtures/stock.json \
  --http https://news.example.com/feed.xml=tests/fixtures/feeds/rss.xml
```

It prints each wake (the sources that ran in that Wi-Fi session, and how each went)
and the totals: runs, requests, sessions and writes to flash. `--hours N` is how
long, from `--time`; `--down A-B` has no network from hour A to hour B. A source
should change its data set only when what it fetched changed (for example,
move an `updated` time only then), so a fetch that finds the same data writes
nothing.

`--data-dir DIR` holds one `ID.json` data set per source (default
`tests/fixtures/data`, made up); a source with no file has no data yet.
`--http URL=FILE` answers a request from a file (`URL=503:FILE` for a status).
`--etag URL=VALUE` makes that URL a server that tags its answers: it sends `ETag:
"VALUE"` and, to a request carrying that tag in `If-None-Match`, answers 304 with
no body (the file is not even read). The feed source asks this way, keeping the
tag in `_etag` (with the address in `_url`; values starting with `_` are the
source's own and widgets never get them), so an unchanged feed costs a 304: no
download, nothing to parse, nothing written.
`fetch SOURCE.lua --data FILE` runs a single source on one data set.

`screens.json` holds the ready-made screens the device's web page offers (`id`, `name`, `about`,
`needs`, `scene`). A test in `rust/emulator` checks and draws each one and compares it with its
picture in `docs/screens/`, which the README and website show; after a change run
`OT_WRITE_SCREENS=1 cargo test ready` in `rust/emulator` and look at the pictures.

The scenes that need sources are in `preview/`, not `scenes/`: the device does not
run sources yet, so it only embeds the scenes in `scenes/`, and a scene linked to
a source would show "no data" there. The editor keeps a scene's sources when it
saves, lets you add and remove them and link each widget's data; a source's own
settings are edited in the scene file.

### Page apps

A source can also answer requests from a phone: `"pages": true` in its manifest and a
`handle(req, ctx)` in the script, which returns `{ html = ... }`, `{ json = ... }` or
`{ redirect = "/" }` (see [../docs/api.md](../docs/api.md#request-runs-page-apps)). It runs
only when a page is asked for, and has no network. `"fetch": false` says it has no
`fetch(ctx)`, so the scheduler leaves it alone. Pages load no scripts: write HTML and
forms, and escape what people type with `layouts/lib/html.lua`.

[sources/sticky.lua](sources/sticky.lua) is the smallest: a note left from a phone, drawn by
[widgets/sticky.lua](widgets/sticky.lua) (`opentabula-emu serve layouts/preview/sticky.json`).
[sources/bookings.lua](sources/bookings.lua) is a bigger one: a room that takes bookings and a sticky note,
and [widgets/room.lua](widgets/room.lua) draws whether the room is free, what is next and the note.
Try it (the data lives in memory and the sample files are not changed):

```bash
$E serve layouts/preview/room.json --time 2026-11-28T10:40 --port 8080
# open http://127.0.0.1:8080/apps/bookings/ on a phone or PC; /screen.png shows the display
```

A source whose data is private (a calendar you fetch yourself) says `"private": true`; the device
treats it like the built-in calendar (written for the device but not yet compiled or tried; see the contract).
A source can also take pushes from your own system: `"push": true` in its manifest, then
`POST /data/ID` with the key in `X-Key` (see `sources/stock-push.lua`, `preview/push.json`;
`serve --push-key KEY`).

On the device, `/apps/` and `/data/` answer only in server mode. Turning it on puts the `page`
widget (a QR code for phones) in a free cell of a scene with a page app; if there is none, or it is
removed, a small mark in the bottom right corner shows that the device takes input. The widget
reads `slot("page")`, which the device and `serve` fill.

## Weather data

`slot("weather")` has `place`, `now` (`temp`, `code`), `updated`, `stale` and
`days`, one per day from today. Each day has `date`, `code`, `min`, `max`,
`rain` (chance, %), `uv`, `morning`, `midday`, `afternoon` (08:00, 12:00, 16:00,
whole degrees) and `temps`: 24 hourly temperatures to 0.1°, `temps[1]` at 00:00,
`nil` for an hour the forecast lacks. Any field can be `nil`: `rain` often is for the last days. The emulator's sample is
`tests/fixtures/open-meteo.json`.

## Modules

Built into the host, in Rust: `local time = require("time/1")` for dates and
weekdays, `local words = require("text/1")` (not `text`: that would hide the draw call) for wrapping, shortening and picking
a font that fits, `local json = require("json/1")` for decoding and encoding
JSON, `local xml = require("xml/1")` for reading XML as a stream of events
(no DTDs; see the API reference). Calls: [../docs/api.md](../docs/api.md). Available in the
emulator and the Rust firmware.

## Libraries

Lua shared between widgets, in `lib/`, loaded with `require("name")`. A library
returns a table and runs once per run; names are `a-z`, `0-9` and `_`. The
firmware builds them all in.

| File | Gives |
|---|---|
| [lib/chart.lua](lib/chart.lua) | `spark`, `line` (labels, fills, a marked point, x axis `ticks`, `grid`: a labelled line at each round value that fits), `bars`, `range`, `dotted`. Gaps as `false`; "No data" when empty |
| [lib/feed.lua](lib/feed.lua) | `parse(text, limit)`: RSS 2.0, Atom or RSS 1.0 into `{ title, items = { { title, link, date, summary } } }`; an error for anything else. For sources |
| [lib/forecast.lua](lib/forecast.lua) | `days(w, ctx)`: the weather slot's days from today on, so a forecast fetched yesterday does not show yesterday as today after midnight. Without a clock, the days as they are |
| [lib/problem.lua](lib/problem.lua) | What a widget says when it has no data: what went wrong, but not what its owner has yet to set |
| [lib/notices.lua](lib/notices.lua) | Bins, fire danger and poor air for a day, in few words with a picture each, and the one alert that matters most |
| [lib/bindays.lua](lib/bindays.lua) | `next(settings, date)`: the next collection, worked out from typed-in bin days |
| [lib/icons.lua](lib/icons.lua) | `weather(code, x, y, size)`: the weather screen's icons at any size; `kind(code)`, `describe(code)` |

```lua
local chart = require("chart")
chart.line(0, 0, WIDTH, HEIGHT, temps, { unit = "°", fill = "dots", mark = 1 })
chart.bars(0, 0, WIDTH, HEIGHT, rain, { max = 100, unit = "%", values = true, labels = days })
```

## Scenes

A scene places widgets on a 20 × 20 grid of 40 × 24 pixel cells, without overlap. It says
`"grid": [40, 24]` first. A scene without that line counts blocks of 200 × 120 pixels
(5 cells each way), as scenes did before the fine grid, so older ones still work. A manifest's
`min_size` counts those blocks; `min_cells` ([columns, rows], 1 to 20) says it in cells,
for a strip such as `status`. The example is the old `[4, 1]` and `[4, 2]` scene written in cells (the numbers times 5):

```json
{ "grid": [40, 24], "widgets": [
  { "script": "../widgets/clock.lua", "at": [0, 0], "size": [20, 5] },
  { "script": "../widgets/days.lua",  "at": [0, 5], "size": [20, 10] }
] }
```

`at` is `[column, row]` and `size` is `[columns, rows]`, both counted in cells.

To arrange a scene by dragging instead, run the editor and open the address it
prints:

```bash
rust/emulator/target/release/opentabula-emu edit layouts/scenes/example.json
```

Drag widgets from the list onto the grid, drag a box to move it and its corner
to resize it (or arrow keys, Shift+arrows, Delete), and click a box to change
its [settings](#manifests-and-settings); the preview is drawn by the emulator
after each change, and Save writes the scene file. It lists the
widgets in `../widgets` next to the scene and writes only that one file. A new
file name starts an empty scene.
A widget that fails shows its error in its own box; the others still draw.

## Status

The emulator and the Rust firmware both run widgets, scenes and libraries, with
the same code (`rust/script/src/scene.rs`). The firmware builds in every file in
`widgets/`, `lib/` and `scenes/`. On the device, a scene is chosen with the
editor at `http://DEVICE/editor` (saving needs the code on the settings page) or
`scene NAME` on the USB console; with no scene it shows the full-screen
`firmware/scripts/weather.lua`. The format may still change with packages (see
[../docs/app-contract.md](../docs/app-contract.md)).

## Writing a package in the browser

`opentabula-emu serve LAYOUT` and `edit SCENE` also serve the device's package editor at
`/code`: edit a package's `manifest.json` and Lua (a source, a widget or both), preview it
(a source against typed answers), download the ZIP.
"Install" writes the files to `packages/ID/`. See
[docs/app-contract.md](../docs/app-contract.md), "Writing a package on the device".

## The data graph

The scene editor draws, under the grid, where each widget's data comes from: the places data
comes from (hosts a source may contact, the weather service, your calendar address), the data the
device holds, and the widgets that draw it. A widget input with nothing linked shows in red. The
widget's own reads (`slot("weather")`) are found by reading its Lua, not declared. Private data (the
calendar, a private source) has a thick outline.

## The widget gallery

`gallery.json` lists each built-in widget with the box sizes to show, the data it needs and, for a
widget that takes a source, that source with made-up settings. `opentabula-emu gallery
layouts/gallery.json -o DIR` draws a picture of each at each size (from
`tests/fixtures/data` and `tests/fixtures/gallery-slots.json`, all made up) and writes `index.json`.
The website's Widgets page is these, drawn when the site is built; nothing is kept in the repository.
A test fails if a widget is missing from the list or draws an error or nothing.
