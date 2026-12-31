# HTTP API

Generated from the route table in `rust/core/src/webapi.rs` by `opentabula-emu api`. Do not edit.

Reading is open to anyone on the same network, except what is marked private below.

| GET | Returns |
|---|---|
| `/` | Web page: the current screen, status and settings. |
| `/screen.png` | What is on the panel now: 800x480, 1-bit. On the settings page the QR code and access code are blanked. With a calendar set, the main screen is private: send the code in `X-Code` to get it, as it would be drawn now. |
| `/status.json` | Network, battery, last update and script result. `last_update` says how the last run of the sources went (`ok`, or which failed); each source's own is in `sources`. `calendar_set` says whether a calendar address is saved. `screen_version` changes when the screen does. `sleep` is when the device sleeps (`auto`, `always`, `never`), `awake_because` what keeps it awake, `woke` what started it; the wake counts are since the last reset. `quiet` is the hours without Wi-Fi, and `charge` how the battery stands (`fine`, `low`, `empty`). `panel_celsius` is the panel controller's temperature (whole degrees, ± 2 °C), `chip_celsius` the chip's own (not the room's), `room_celsius` and `room_humidity` the room sensor's if there is one; `sensor_every_s` and `calendar_every_s` are the chosen intervals, and `sensor_wakes` counts wakes for a reading alone. `todo` lists what the scene on the screen still needs: `{what}` is `wifi`, `location` (never set), `calendar`, `setting` (a source's blank address, set in the editor; with `id` and `label`), `choice` (one not made yet, such as the fire district; also with `kind`, the data it is for; it and `setting` are listed for every saved scene) or `secret` (with `id`, `key`, `label` and `token`). `bin_days` says how they are set (`not set`, `typed in`, `no address yet` or `address saved`, never the address) and `fire_district` which one, for the saved scenes that show them, else null. `busy` says that a change is still being applied. A sleeping device does not answer. |
| `/slots.json` | Every slot with its current value, as `slot(name)` returns it. `{}` when there is no data. With a calendar set, needs the code in `X-Code`. |
| `/sensors.csv` | The sensor log, oldest first: time (UTC, empty if the clock was not set), battery volts, chip temperature, room temperature and humidity if there is a room sensor, why the reading was taken, and how long the device was awake before the sleep it ended, the time since Wi-Fi was on, and the panel controller's temperature (`panel_celsius`, empty in readings from before it was logged). |
| `/sensors-daily.csv` | The daily summary of the sensor log, oldest first, kept for about 15 months: the local date, the temperature's low, high and mean (the room sensor's, else the panel's; empty for days with neither), mean humidity with a room sensor, the last battery reading, and how many wakes. A day is added once it is over, from the readings still in the log. |
| `/log.txt` | The console's last 300 lines, oldest first, each after the seconds since the device started. Kept in memory only: a reset or a sleep empties it. Push keys are not kept. |
| `/data.json` | The data sets the scene's sources hold, one per source, and the device's own slots: `{sets: [{id, script, kind, private, locked, fetches, every_s, status, last_try, last_ok, due, bytes, data, hidden, widgets}], builtin: [{name, private, locked, bytes, data}]}`. `data` is what widgets see; `hidden` names the source's own `_` values, without them. `last_try`, `last_ok` and `due` are Unix seconds, null when not known (or the clock is not set); `widgets` are the shown ones that read the set. With the code (or over the access point or USB) also `check`, what the source says its settings were taken for, such as the address found, and `near`, similar ones it offers: its `_check` and `_near`. Private sets (a private source's, the calendar) come `locked`, without their data, unless the code is in `X-Code`; a wrong code is refused. |
| `/api.md` | This document. |
| `/devices.json` | Other OpenTabula devices on the network, found over mDNS: a list of `{name, host, ip, place, url}`. A device drops off 3 minutes after it was last heard. |
| `/export.json` | Backup of the device's own data: each source on the screen that serves pages or takes pushes, private values included. Needs the code or password in `X-Code`. |
| `/packages.json` | The packages on the device: `{id, kind, version, host, hash, loaded, approved, problem}` each. Only the host of the address they came from, not the address. |
| `/editor` | Scene editor: drag the device's widgets onto the 20 x 20 grid, resize them, preview, save (with the code). |
| `/widgets.json` | The widgets built into the firmware: `{widgets: [{name, about, min_size, settings, inputs, reads}], sources: [{name, title, provides, hosts, private, push, settings}], builtin, scene, needs_code}`. An input with `optional` can do without data. `reads` is the device data a widget asks for by name in its Lua (found by reading it, so a name built at run time is missed); the editor draws the data graph from it, the links and the sources' hosts. |
| `/scene.json` | The scene on the screen: `{widgets: [{script, at, size}]}`, scripts as `../widgets/NAME.lua`. No widgets means the full-screen layout. |
| `/places.json` | For picking a location: `[[country, [[city, latitude, longitude], ...]], ...]`, the capital and largest cities of each country (GeoNames, CC BY 4.0). Sent gzipped. |
| `/zones.json` | The main place of each time zone, for a rough guess of the location: `{"Area/Place": [latitude, longitude], "Other/Name": "Area/Place"}` (IANA time zone database, public domain). Sent gzipped. |
| `/bins.js` | The bin days form of the setup and the settings page. Sent gzipped. |
| `/world.svg` | A rough world map for picking a location, 360 by 180 units: x is longitude + 180, y is 90 - latitude (Natural Earth). Sent gzipped. |
| `/scenes.json` | The saved scenes: `{slot, scenes: [SCENE or null, 5 of them]}`; `slot` is the one shown. A scene posted to `/settings/scene` with `"slot": N` (0 to 4) is kept there and shown (with `"show": false` too, kept without leaving the scene on the display; with `"share": true`, the settings of its sources go for the same ones, by id and script, in the other saved scenes too, which must otherwise agree); without it, it replaces the shown one. No widgets removes slot 1 to 4, and puts slot 0 back to the default scene (Indoors and out). The top and bottom buttons switch between saved scenes. |
| `/screens.json` | The ready-made screens the page offers: `[{id, name, about, needs, scene}]`. A `scene` goes to `/preview` or `/settings/scene` as it is; `needs` lists what the owner still has to give: `location`, `calendar`, `feed` (the address of the source `news`), `home assistant` (the source `home`), `ntfy` (the source `house`) or `server mode`. |
| `/secrets.json` | For the secret form, never any value: `{settings: [{id, key, label, token, set, reuse}], saved: [{id, key, entered_for}]}`. `settings` are the secret settings of the scene's sources; `reuse` says what a saved secret that could be reused was entered for. `saved` are those no source gets at present. Needs the code or password in `X-Code`. |
| `/welcome` | The first setup, one question at a time. `/` leads there over the device's own access point while no Wi-Fi is set. |
| `/networks.json` | The Wi-Fi networks last looked for, strongest first: `[{name, signal, open}]`. Only over the device's own access point and over USB, as they tell where the device is. |
| `/code` | Package editor: write a package (`manifest.json` and Lua: a source that fetches, a widget that draws, or both), preview it, download it or install it. |

## Changing settings

Only while the settings page is open on the device (middle button), or its access point page (hold the middle button). Send the code shown there in an `X-Code` header, and the fields as `application/x-www-form-urlencoded`. The reply is plain text: 202 accepted, 400 bad field, 401 wrong code, 403 settings page closed or not allowed over this link, 429 too many wrong codes. Over the device's own access point, opened by its own address or `.local` name, and over USB through the website's helper, nothing needs a code: send `X-Code: setup` (`setup` is true in `status.json` then). With an admin password set (`/settings/password`), send it in `X-Code` instead: changes then work with the settings page closed. Add `X-Approve: 1` with the password to answer yes to the question the change makes the device ask (a new address for a source, a package, server mode), in place of holding the top button; only a question that request itself caused is answered, and server mode still needs mains power. Traffic is not encrypted.

| POST | What it does |
|---|---|
| `/settings/fetch` | Body `{source?: ID}`: runs that source now, or every source and the calendar without one. At most once a minute. Needs no code: it fetches only what the scene already fetches. |
| `/settings/schedule` | Field `schedule`: rules joined by `;`, each `DAYS HH:MM SCENE` (days 1 Monday to 7 Sunday, scene 1 to 5), 8 at most; empty removes them. The scene stays until the next rule, and a button press holds until then. Read back as `schedule` in `status.json`. |
| `/settings/location` | Fields `latitude` and `longitude` (both, or neither to keep them) and `place` (a label up to 40 bytes; blank keeps it). Saves it, and sources given the device's location (the forecast) fetch again for it. |
| `/settings/wifi` | Fields `ssid`, `password` (empty for an open network). Tries the network and saves it only if it can join. |
| `/settings/calendar` | Field `url` (an iCalendar `https://` or `webcal://` address), accepted only over the device's own access point; or `remove=1`, accepted from anywhere; or `keep=1` (or `0`), accepted from anywhere: keep the calendar's events in flash so they outlast a reset or power cut (off by default; anyone with the board and a USB cable could read them), or stop and erase them. Read back as `calendar_keep` in `status.json`. The address is never returned. |
| `/settings/secret` | Fields `id` (a source of the scene), `key` (one of its `secret_site` or `secret_text` settings) and `url` (an `https://` or `webcal://` address, an `http://` one on the local network, or a token for a `secret_text`), accepted only over the device's own access point; or `remove=1`, accepted from anywhere; or `relink=1`, which asks on the device to give a saved, disconnected secret to the source as it is now (top button held, or the password with `X-Approve: 1`). The value is never returned and is not in the scene. |
| `/settings/password` | Field `password` (8 to 64 characters), the optional admin password: send it in `X-Code` instead of the code on the screen, from anywhere on the network. Setting it is accepted over the device's own access point, or while using the current password; `remove=1` removes it. Plain HTTP: use it only on a network you trust. Never returned. |
| `/settings/name` | Field `name`: the device's chosen name, so it also answers to `<name>.local` (1 to 63 letters, digits and hyphens; not `opentabula`). Empty removes it. Its own `opentabula-XXXX.local` always answers too. `status.json` says whether the name is in use: `name_state`. |
| `/settings/networks` | Looks for Wi-Fi networks, a few seconds; `/networks.json` has them once `busy` in `status.json` is false. No fields. The device also looks just before it opens its own access point, and cannot while that is open: the earlier list stays. |
| `/settings/welcome` | Skips the first setup: the device shows sample screens in place of its welcome until something is set. No fields. |
| `/settings/status-bar` | Field `mode`: when the status bar shows across the bottom row of the screen, over the scene: `press` (for a while after a button press on the main screen), `always` (the default), or `off`. A low or empty battery says so there whatever the mode. Read back as `status_bar` in `status.json`. |
| `/settings/home-after` | Field `mode`: how long after a press of the top or bottom button the home screen (scene 1, or the one the schedule has put up) comes back by itself: `10` (minutes, the default), `60`, or `never`. Read back as `home_after` in `status.json`. |
| `/settings/here` | What a browser knows by itself, so that a new device shows something at once. Fields: `time` (seconds since 1970), `offset` (seconds east of UTC), `zone` (such as `Australia/Melbourne`), and as a rough guess `latitude`, `longitude` and `place`. Each is used only while the device has nothing better: the internet's time, a forecast's time zone and a location someone chose always win. A guess shows as "near PLACE", and as `location_guess` in `status.json` until someone confirms it (`/settings/location` with `mode` `right`) or sets a location. |
| `/settings/home-scene` | Field `mode`: `2` to `5`, the saved scene to make the home screen. It changes places with scene 1 and is shown. The numbers in a schedule stay as they are. |
| `/settings/oem` | Saves the screens and settings as the OEM setup, which a reset leaves in place and can start from. Fields: `by` (who made it, up to 40 bytes) and `message` (up to 160), both shown on the welcome; `location` `1` to include the position; `details` `1` to include what was typed into the screens (bin days, a fire district, feed addresses). Wi-Fi, the calendar address, secrets and passwords are never in it, and a screen with a package is refused. `action` `remove` removes it. Read back as `oem` and `oem_note` in `status.json`. The reset itself is only on the device. |
| `/preview` | Body: a scene as JSON. Draws it with the current data without showing it: `{image (a PNG data URL), ok, status, clock, sampled}`; `clock` is true when it shows the time of day, so the device redraws it every minute plugged in, every 3 minutes or less often on battery. With `"sample": true` in it (the editor's widget list and ready-made screens), everything is made up: sources, calendar, sensors and clock. `"sample": "auto"` does that only while the clock is not set, before the device was ever online; `sampled` says whether it did. Needs the code only while a calendar is set, and never for a sampled picture. Changes nothing. |
| `/settings/scene` | Body: a scene as JSON, widgets from `/widgets.json` only. Saves it and shows it. `{"widgets": []}` goes back to the full-screen layout. |
| `/settings/import` | Body: a file from `/export.json` (JSON). Replaces the data of the matching sources: the same id and kind, else the only source of that kind. All or nothing. |
| `/settings/firmware` | Body: a firmware app image (`firmware.bin`), as it is, with `Content-Length`. It is written to the unused app slot and checked; it starts only after the owner holds the top button on the device (`X-Approve` does not do for an unsigned image). New firmware that does not start properly gives way to the previous one at the next restart. Needs mains power or enough battery. |
| `/settings/update` | Field `action`: `check` asks the project's website (over `https://`) which firmware it publishes; `install` also downloads it into the unused slot, to be allowed with the top button as an upload is. The device contacts the website only when asked, and the site then sees its IP address. The outcome is in `status.json`: `firmware_note`. |
| `/settings/package` | Fields `action` (`add`, `update`, `remove`, `unload` or `load`), `url` (https, for add) and `id` (for the others). Unload deletes the file and keeps the approval and saved data; load downloads it again and takes only the approved file. The device downloads the package and shows what it asks for; it runs only after the owner holds the top button on the device. |
| `/settings/package/file` | Body: a package ZIP file. The device checks it and shows what it asks for; it runs only after the owner holds the top button (`X-Approve` does not do). Like a package written on the device, it has no address to load or update it from. |
| `/settings/servermode` | Field `action`: `off` turns server mode off at once; `on` asks, and it turns on only after the owner holds the top button on the device, and only on mains power. While on, the device serves its page apps under `/apps/` and takes `POST /data/<source>`, and does not deep sleep. |
| `/code/open` | Body `{}`: `{widgets, sources, packages}`, what can be opened. `{"widget": NAME}` or `{"source": NAME}` (a built-in one, copied as a new package) or `{"package": ID}` (installed): `{files: {NAME: TEXT}}`. Needs no code. Changes nothing. |
| `/code/preview` | Body `{files: {NAME: TEXT}, source?: {settings?, secrets?, http?: {URL: BODY or {status?, headers?, body?}}, data?}, size?: [columns, rows], settings?: {}, data?: {INPUT: DATA SET}}`: tries the draft without keeping it. A source is run with its requests answered from `source.http`: it never uses the network, and sees only the secrets and starting data set sent here. A widget is then drawn; the calendar it sees is made up. `{ok, status, log, id, version, permissions, hash}`, with `source: {ok, status, log, requests, data}` for a source and `image`, `box`, `inputs` for a widget. `log` is what each half printed, by half (`source`, `widget`); `inputs` each slot the widget read, with what it got (the made-up calendar, never the real one). Needs no code. Changes nothing. |
| `/code/package` | Body `{files: {NAME: TEXT}}`: the package as a ZIP, the same bytes installing it would keep. Needs no code. Changes nothing. |
| `/settings/code` | Body `{files: {NAME: TEXT}}`: asks to keep this package: a source that fetches, a widget or both. It runs only after the owner holds the top button on the device (`X-Approve` does not do), and the panel shows every address it sends to. Refused: sources with pages or pushes, libraries, more than the panel can show, and (409) exactly the file already installed. |

# Draw API

Generated from `rust/script/src/lib.rs`.

How to start, the forecast's fields and a whole example: docs/make-a-widget.md.

A script defines `render(ctx)`. WIDTH x HEIGHT is the area it draws in: a widget's own box, or the whole screen (800 x 480) for a full-screen layout. Colours are BLACK, WHITE, LIGHT and DARK, and (0, 0) is the top left of that area. LIGHT and DARK are greys; drawn in black and white (the device until it draws grey, docs/grey.md), LIGHT shows as white and DARK as black.

| Call | What it does |
|---|---|
| `clear([color])` | Fill the screen. Default WHITE. |
| `rect(x, y, w, h [, {fill=, color=}])` | Rectangle outline, or filled with fill=true. |
| `line(x1, y1, x2, y2 [, {width=, color=}])` | Straight line, width 1 to 32. |
| `circle(x, y, r [, {fill=, color=}])` | Circle outline, or filled with fill=true. |
| `polygon({x1,y1, x2,y2, ...} [, {color=}])` | Filled polygon, 3 to 32 points. |
| `text(x, y, value [, {font=, align=, max_w=, color=}])` | Text with y at the top of the line. align is left, center or right about x. max_w cuts with an ellipsis. The font is sans24 unless named. Returns the width drawn. |
| `text_width(str [, font])` | Width of the text in pixels. The font is sans24 unless named. |
| `slot(name)` | Data from a built-in connector (`weather`, `cal`, `sensors`), or the data set linked to this widget's input of that name (without a source's private values); nil when there is none. The board's own sensors are `slot("sensors")` (`temp`, the room's temperature as best known, from a room sensor or else the panel's controller, and `temp_from`, `room` or `panel`; `panel_temp`, `chip_temp`, `battery_volts`, `battery_percent`, `battery_days` (about how many days the battery has left, on battery only; `battery_days_from` says `settings` or, after a few days of readings, `measured`), `powered` (on USB or mains power), `computer` (a computer is connected over USB), `wifi_rssi` (the last connection's signal, dBm), `last_fetch` (`ok`, or which sources failed), `fetched_at` (`HH:MM`, local, when a source last fetched), `read_at`, `history` for two days, `days` for 30) and, with a room sensor, `slot("room")` (`temp`, `humidity`, `read_at`). Temperatures are in °C; the chip's is not the room's. |
| `print(...)` | Write to the device log; in a preview, to its Log. Tables show their contents, three levels deep. |
| `ctx.time([format])` | Local time with strftime codes aAbBdeHIjmMpSyY%. Default "%H:%M". nil if the clock is not set. Reading the hour or minute (H I M p S) makes the screen a clock: the device redraws it with a partial refresh every minute plugged in, every 3 minutes on battery, every 15 minutes or hourly on a low one. |
| `ctx.battery()` | Returns percent, volts. nil if unknown. |
| `ctx.settings` | A table of the widget's settings, by key, as its manifest declares them (layouts/README.md). Empty for a full-screen layout. |

## Modules

Loaded with `local time = require("time/1")`, `require("text/1")`, `require("json/1")`, `require("qr/1")`, `require("xml/1")` or, in built-in code only and not in packages, `require("ical/1")`. Give text/1 another local name (`local words = ...`): `text` would hide the `text()` call. Dates are "YYYY-MM-DD" text in local time. In these calls (not in `text()`) the font defaults to sans18.

| Call | What it does |
|---|---|
| `time.now()` | Local time in seconds since 1970, or nil if the clock is not set. |
| `time.today()` | Today as "YYYY-MM-DD", or nil if the clock is not set. |
| `time.date(seconds)` | The date of a time, as "YYYY-MM-DD". |
| `time.parse(text)` | "YYYY-MM-DD" with optional "THH:MM[:SS]" to seconds, or nil. |
| `time.weekday(date [, "long"])` | "Sat" (or "Saturday"), or nil if it is not a date. |
| `time.add_days(date, n)` | The date n days later (or earlier), or nil. |
| `time.days_between(a, b)` | Days from date a to date b, or nil. |
| `time.format(seconds, format)` | Like ctx.time, for any time. |
| `text.wrap(str, max_w [, {font=, lines=}])` | Lines no wider than max_w; with lines, the last kept ends in an ellipsis if text is left over. |
| `text.shorten(str, max_w [, font])` | The text cut to fit, ending in an ellipsis when cut. |
| `text.fit(str, max_w [, fonts])` | The first font, largest first, in which the text fits on one line, or nil. Default: bold48, bold32, bold24, sans24, sans18. |
| `text.height(font)` | The font's line height in pixels: sans18 22, sans24 and bold24 29, bold32 38, bold48 57, digits128 150. |
| `xml.events(text)` | An iterator, `for kind, value, attributes in xml.events(text)`: "start", the tag's name and a table of its attributes; "end" and the name; "text" and the text (entities decoded; CDATA included). No tree: a feed costs no more memory than its largest text. Names are as written (`dc:creator`). A document with a DTD, or one that is not well formed, is an error where it is found. Up to 512 KB, 32 tags deep. |
| `ical.parse(text [, days])` | Reads one whole iCalendar text in the device's time zone, as the calendar slot is read, and gives the same table: `today`, `tomorrow` ("YYYY-MM-DD"), `events` (each `date`, `title`, `all_day`, and where they apply `start`, `end` and `until`), `more`, `skipped`, `incomplete`, and for month and year views `first` ("YYYY-MM-DD", 37 days ago), `busy` (a digit a day from `first` to a year ahead: the events that day, 9 for nine or more) and `days` (up to three titles a day from `first` to six weeks ahead: `d` days from `first`, `s` the title cut to 24 bytes, `t` its start). `days` (1 to 31, default 8) is how far ahead events are listed. nil and a message if the text is not one whole calendar; an error if the clock is not set. Up to 512 KB. |
| `json.decode(text)` | A Lua value, or nil and a message if it is not valid JSON. null becomes nil. |
| `json.encode(value)` | JSON text. Tables with keys 1 to n become lists, others objects with sorted string keys; an empty table becomes {}. |
| `qr.encode(text [, level])` | A QR code: its size in modules and a string of "1" (dark) and "0", row by row; nil if the text does not fit. Level "L", "M" (default), "Q" or "H" (more survives damage, less fits). |
| `qr.draw(text, x, y [, {size, scale, border, level}])` | Draws a QR code with its top left at x, y: black on a white quiet zone of `border` modules (default 2). `scale` is pixels per module (default 2), or `size` picks the largest scale that fits that many pixels. The width drawn, or nil if it does not fit. |

## Fetch runs

A source defines `fetch(ctx)` instead of `render(ctx)`, and is run when its data is due. It cannot draw and has no slots: it has its own data set and, for the hosts its manifest lists, HTTP. `ctx` has `time`, `battery` and `settings`; the modules and libraries work as in a draw run. A run that fails changes nothing; one that returns normally keeps what it set. At most 4 requests, 512 KB a response, 256 KB of data, 20 s.

| Call | What it does |
|---|---|
| `data.get(name)` | The value in the source's data set, or nil. |
| `data.set(name, value)` | Sets a value (anything json.encode takes); nil removes it. Over 256 KB is an error. |
| `data.keys()` | The names in the data set, sorted. |
| `http.get(url [, headers])` | status, body, response headers of a GET; or nil and a reason when the request failed. Only https:// on the manifest's hosts, or the address of a `site` setting, which on the local network may be http:// with a port: anything else is an error. headers: a table of strings. The response headers are a table of the few a script may see, names in lower case: etag, last-modified, content-type, retry-after. Send `If-None-Match` with a kept etag to get 304 and no body when nothing changed. |
| `print(...)` | Write to the device log; in a preview, to its Log. Tables show their contents, three levels deep. |

A name is 1 to 32 of a-z, 0-9 and _; one starting with _ stays with the source (widgets never get it).

## Request runs (page apps)

A source whose manifest has `"pages": true` defines `handle(req, ctx)`; it is run for each request to `/apps/ID/...`, one at a time. It has `data` (its own data set, changed only if the run returns normally) and `ctx` as in a fetch run, but no `http`: it cannot reach the network. `"fetch": false` in the manifest says the source has no `fetch(ctx)`. 1 s, 1 MB, 5 million instructions.

`req` is a table: `method` (`GET` or `POST`), `base` (`/apps/ID`, to build links with), `path` (below the app, `/` for its root, no `..`), `query` and `form` (tables of text; up to 32 fields; `form` only for a posted form), `body` (up to 16 KB) and `json` (the body decoded, if it was sent as JSON).

`handle` returns a table with exactly one of `html` (the body of a page, up to 64 KB; the host adds the head, a bar naming the app and some style), `json` (any value) or `redirect` (a path in the app, such as `"/"`; the browser is sent there with 303), and optionally `status` (200, 400, 403, 404, 405, 409, 422, 429 or 500). Every page is sent with a policy that blocks scripts and anything loaded from elsewhere: use plain HTML and forms, and escape what people typed (`layouts/lib/html.lua` has `esc`).

Fonts: `sans18`, `sans24`, `bold24`, `bold32`, `bold48`, `digits128` (`digits128` has only digits and `% - . : ? °`).

Available Lua libraries: base (without dofile, loadfile, load), table, string, math, utf8.
