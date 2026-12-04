# App contract (draft 10)

**Status: a proposal, mostly not built.** Matches [plan.md](plan.md): Lua
only on the device, built-in Rust modules, widgets on a grid. Draft 8 (phase 0)
lined draft 7 up with what the Lua host and emulator already do; see
[What exists today](#what-exists-today). Draft 9 (2026-12-01) replaces slots,
results and stores with one idea, [sources and their data
sets](#sources-widgets-and-data), adds pushing data, keeping it in flash, and
page apps. Draft 10 (2026-12-01): [one page app per
device](#one-page-app-per-device), named by the device's chosen `.local` name,
backed up by export and import, readable by overview displays. Draft 11
(2026-12-02): [request runs](#as-built-on-the-pc), built and tested on the PC.
Limits are starting guesses. Draft 6,
with WebAssembly modules and server apps, is in the git history.

There is no binary interface: a capability is a set of Lua functions and values,
so nothing here depends on pointers or memory layout.

## Principles

1. **Lua first.** Protocols and service glue are packages; the host provides
   building blocks, plus modules for very common standards too heavy for Lua.
2. **Data flows one way:** sources fill data sets, widgets draw them, and nothing
   goes back. A run that touches the network never sees private data.
3. **The host owns the device:** waking, buttons, approvals, privacy and its own
   pages.
4. **A lean core:** one script language, modules as build-time switches; build
   only what a real layout needs.

## Decisions to confirm

| # | Proposed | Why |
|---|---|---|
| 1 | **Code not approved before** runs only after holding the top button (button layout agreed 2026-11-29) | The web page is plain HTTP, so what is sent there can be changed on the way |
| 2 | Many widgets installed; **one scene** on screen, made of widgets; the host switches scenes | Runs happen one at a time |
| 3 | **A fresh Lua state for every run**; only data sets carry over | Fits deep sleep, keeps fetch and draw apart |
| 4 | **No files, OS or debug access**; everything a script can do is in the capability list | You can see what a package can do |
| 5 | Each kind of network access is **its own capability** | You can see what a package may reach |
| 6 | **Shared values** are set only by you | Packages cannot use them to pass data to each other |
| 7 | **Buttons belong to the host**; packages never receive them (agreed 2026-11-29) | Predictable; the same inputs draw the same picture |
| 8 | **Sensors are built-in connectors**, not Lua drivers: an optional `room` connector fills a data set | The host owns the pins and the power budget; no new run type or bus capability. Sensing is a side feature of a display |
| 9 | **One kind of data: a source's data set.** Built-in connectors, Lua fetches and pushes all fill one; widgets draw the data sets you link them to | One idea instead of slots, results and stores; one source can feed many widgets (headlines and a ticker; a room's bookings on several screens) |
| 10 | **Data sets are kept in flash**, written only when they change | The screen can be redrawn after deep sleep or a reboot without Wi-Fi; few writes spare the flash and the battery |
| 11 | **Data can be pushed** to a source while the device is awake, with that source's key | Inventory lists, room status and other data a system of yours already has; nothing to poll |
| 12 | **A source may serve pages** from the device (a page app), on mains power only | A meeting room display that takes its own bookings, with no other system; still writes only its own data set |
| 13 | **One page app per device**; the device's chosen `.local` name opens it | A meeting room has one calendar and a shed one inventory; one device, one data set, one name keeps everything simple |
| 14 | **Export and import are the only backup**; the data is also served as a read-only local feed (iCal, CSV, JSON) for overview displays and phones | Data sovereignty without a server: shared spaces rarely have room for one |
| 15 | **Server mode is off until switched on and confirmed on the device**, stays on across restarts, adds a removable page widget with a QR code to the scene (a small mark stays if it is removed), and turns off on battery | Serving changes power use and who can write to the device; it should never start as a side effect |

## Words

| Word | Meaning | Example |
|---|---|---|
| **Module** | Built into the firmware, in Rust, loaded with `require` | `json`, `time`, `text` |
| **Package** | One file loaded onto the device, identified by its hash | |
| **Library package** | Lua code other packages `require` | `feed` |
| **Source** | Something that fills one data set: a built-in connector, a Lua fetch, pushes from outside, or its own pages | weather, "ABC News", "Stock room", "Room 2 bookings" |
| **Data set** | A source's data: named values, kept in flash, each with the time it was set | `items`, `updated` |
| **Widget** | A draw script plus your settings, drawing the data sets you link it to | "Headlines", "Room 2 status" |
| **Scene** | A grid of widgets shown together | "Morning" |
| **Shared value** | A setting any source or widget may ask for | location, units, language |

## Sources, widgets and data

```
built-in connector ─┐
Lua fetch run ──────┤
push to the device ─┼──> data set ──> widgets linked to it ──> their boxes on the scene
page app request ───┘    (in flash)   (draw runs; write nothing)
```

| | Source | Widget |
|---|---|---|
| Kinds | Built-in connector (`weather`, `cal`, `room`); Lua fetch run `fetch(ctx)`; push; page app request run `handle(req)` | Lua draw run `render(ctx)` |
| Happens | When due, on refresh, when data is pushed, or on a request to its pages | When its scene is shown and an input changed |
| Network | A fetch run: its listed capabilities. A request run: none, it only answers | **Never** |
| Reads | Its own data set, `_` values included, and settings; shared values that are not private | The data sets you link it to (without `_` values), private ones included; its settings; shared values |
| Writes | **Only its own data set** | **Nothing**; pixels inside its box |

- **A source's own area:** its data set is read-write for that source. Values
  whose names start with `_` stay with the source: widgets never get them (the
  admin page still shows them). For working data: a feed's last item seen, a
  booking app's names and contact details behind the "busy until 14:00" it
  shows.
- **One way:** sources never read another source's data set, and widgets write
  nothing. So private data (a `cal` data set) reaches widgets only, never a run
  that can send.
- **Linking:** a widget names its inputs in its manifest (`"inputs"`), each with
  the kind of data it accepts; you pick a source for each input, and the form
  offers only sources of that kind. A package cannot pick a source itself.
- **One source, many widgets:** a headlines list and a ticker from one feed; one
  room's bookings in a status tile and a day plan. The source is fetched once.
- **Kinds of data** are named and versioned like capabilities: `weather/1`,
  `calendar/1`, `room/1` from the built-in connectors, and kinds packages
  declare, such as `feed-items/1`. A kind says which names a data set holds and
  their shape.
- **A package** may hold a source, a widget, or both (a headlines package that
  fetches a feed and draws it; adding it makes both, already linked). A layout
  is a widget with one input or none.
- Each function is defined at the top level of its entry file
  (`function render(ctx) ... end`); see [strict globals](#the-lua-environment).

## Packages

A package is a ZIP file, stored uncompressed, holding `manifest.json`, its Lua
files and any static files. A package with a source and a widget:

```json
{
  "kind": "widget",
  "id": "headlines",
  "name": "Headlines",
  "version": "1.0.0",
  "uses": ["feed@1"],
  "source": {
    "entry": "fetch.lua",
    "provides": "feed-items/1",
    "requires": ["core/1", "data/1", "http/1"],
    "modules": ["json/1", "xml/1"],
    "hosts": [],
    "every_minutes": 60,
    "tolerance_minutes": 15,
    "settings": [{ "key": "url", "label": "Feed", "type": "site" }]
  },
  "widget": {
    "entry": "draw.lua",
    "sizes": [[2, 1], [4, 2], [4, 4]],
    "inputs": [{ "name": "news", "accepts": "feed-items/1" }],
    "requires": ["core/1", "draw/1", "slots/1"],
    "modules": ["json/1", "text/1"],
    "shared": ["language"],
    "settings": [{ "key": "count", "label": "Headlines", "type": "number", "default": 5 }]
  }
}
```

- `provides` is the kind of data the source fills; `inputs` are the data sets
  the widget draws, each with the kind it accepts.
- `sizes` are the grid sizes the widget can draw, in cells, smallest first.
- `uses` names library packages, by id and major version.
- `modules` names the built-in modules each run may `require`.
- A push-only source has `"push": true` and no `entry`.
- A library package has `"kind": "library"`, an `entry` returning a table, and
  its own `modules`; it gets no capabilities beyond those of the run that loads
  it.
- Only source is accepted; Lua bytecode is refused.

### As built

On the PC (`rust/core`, `rust/script`, the emulator) and, since 2026-12-03, on the
device (see below). `rust/core` has `sha256` (checked
against the published vectors, streaming) and `zip` (a reader that accepts only stored
files and refuses compression, encryption, ZIP64, comments, split archives, unsafe or
repeated names, overlapping files, bad checksums; at most 32 files, 128 KB each, 512 KB
together; and a writer that makes the same bytes for the same files). `rust/script` has
`package` (reads and checks `manifest.json` and the Lua files; unknown keys are refused;
compiled Lua is refused; the source and widget halves go through the existing manifest
reader; `permissions()` gives the lines for the approval screen) and `library` (the list
of packages and approvals: a new hash cannot run until approved with the button held,
an update needs a new approval, unloading keeps the approval, and `open` runs a package
only when the stored bytes hash to the approved value). Differences from the sketch:
a `site` setting needs a `default` (empty is fine), `pages` names the Lua file for the
page app, and a source's `requires` must list `data/1` when it fetches or serves pages
and `http/1` when it has hosts. `opentabula-emu package build DIR` and `package check
FILE` try it (sample: `layouts/packages/hello`).

**On the device** (tried on the board with the sample at
`https://mofosyne.github.io/opentabula/packages/hello.zip`): `package add URL`
on the console, or `POST /settings/package` with the code and fields `action`
(`add`, `update`, `remove`), `url` and `id`; `GET /packages.json` lists them (the
host, never the address). The download is only shown: the panel gives name,
version, where it came from, the start of the hash and `permissions()`, and the
file is kept, the approval recorded and the package made usable only when the
top button is held (any other button says no; a question left alone for 10
minutes lapses). Files go in the `packages` partition in 16 raw slots of up to
400 KB, header last; the library is kept in the data store; at start each
approved file is read back and checked against its approved hash
(`Library::open`). A scene names a package's halves `package:ID/widget` and
`package:ID/source`; the editor shows them as `pkg:ID`. A package that `uses` a
library that is not installed (same major version) shows that in its box
instead of running; a library package is reached with `require("name")`, `_` in
the name standing for `-` in the id, after the built-in libraries. Differences
from the sketch: the host does not yet limit `require` to what a package's
`uses` lists (it checks that those are installed); a package's `hosts` count as
approved with the package, and its `site` settings ask for approval like any
source's. Removing a package leaves scenes that use it with an error in the
widget's box. Not yet: unload and load, updating several at once, packages
reading data of other devices, page apps and pushes on the device.

## Library and loading

The device keeps a list of packages:

```json
{ "id": "headlines", "kind": "widget", "version": "1.0.0",
  "url": "https://example.com/headlines-1.0.zip",
  "hash": "sha256:41ab...", "loaded": true }
```

| Action | What happens |
|---|---|
| Add by URL | The host downloads it, hashes it, shows its name and permissions. After you approve it on the device, the hash is locked in |
| Unload | The file is removed; the entry, approval and widgets stay, shown as unavailable |
| Load | Downloaded again; refused unless the hash matches |
| Update | Only when you ask. A new hash needs approval; widgets move to it when you say |
| Remove | The entry and its approval go |

- The host downloads, over HTTPS, only when you ask. Packages cannot install
  anything.
- A matching hash shows it is the same file, **not that it is safe**. The server
  sees your public address and what you download.
- Layouts built into the firmware are always available.

## Approval

A new package hash runs only after you **hold the top button**, whether it came
from a URL or was edited on the web page. The panel shows its name, version,
start of the hash, and what it asks for: what it can **send where**, and which
private data it reads. Browser preview needs no approval. Arranging approved
widgets needs no press, unless a setting adds a new site.

## Scenes and widgets

```json
{
  "sources": [
    { "id": "s1", "package": "headlines", "settings": { "url": "https://example.com/rss" } },
    { "id": "s2", "package": "inventory", "settings": {} }
  ],
  "widgets": [
    { "id": "w1", "package": "weather", "inputs": { "forecast": "weather" } },
    { "id": "w2", "package": "headlines", "inputs": { "news": "s1" }, "settings": { "count": 5 } },
    { "id": "w3", "package": "ticker", "inputs": { "news": "s1" } },
    { "id": "w4", "package": "stock-list", "inputs": { "stock": "s2" } }
  ],
  "scenes": [
    { "name": "Morning", "place": [
      { "widget": "w1", "at": [0, 0], "size": [4, 2] },
      { "widget": "w2", "at": [0, 2], "size": [2, 2] },
      { "widget": "w3", "at": [2, 2], "size": [2, 1] },
      { "widget": "w4", "at": [2, 3], "size": [2, 1] } ] }
  ]
}
```

- **Grid:** 4 × 4 cells of 200 × 120 pixels; a widget takes one of its `sizes`.
- **Boxes:** a draw run sees `(0, 0)` at its box's corner, and `WIDTH` and
  `HEIGHT` are its box's size (800 × 480 for a full-screen layout). Drawing
  outside is clipped; pixels cannot be read.
- **No overlap**, so a widget cannot cover or fake another.
- **Data per source:** a widget in two scenes, or several widgets on one source,
  share that source's data set; it is fetched once.
- **Failure:** a failed draw run leaves its box with a short error; the others
  draw.
- **Arranging:** on the web page, by dragging widgets onto the grid, resizing by
  cell, and clicking one for its settings, with a live preview.
- The top and bottom buttons move between scenes. Only sources that a widget on
  a scene in the order reads are fetched.

## Buttons

| Screen | Top | Middle | Bottom |
|---|---|---|---|
| A scene | Previous scene | Short: settings. Hold: access point | Next scene |
| Settings | Start access point | Back | Not used |
| Approving new code | **Hold** to approve | Cancel | Cancel |

With one scene, top and bottom refresh it, at most once a minute; the package is
not told why. Any button wakes the board.

## Web addresses

| Address | Shows | Needs the code |
|---|---|---|
| `http://opentabula-XXXX.local/` | Device name, current screen unless private. Also `opentabula.local`, which any device may answer when there are several | No |
| `http://<name>.local/` | The device's chosen name: its page app, or its own page if it has none | That app's code, if set |
| `/admin` | Status, settings, packages, sources, scene editor, and all stored data | **Yes** |
| `/admin/data.json` | The same data for programs and LLMs | **Yes** |
| `POST /data/<source>` | Replaces values in a push source's data set | That source's key |

Pages are unencrypted and open to anyone on your network; not for the internet.

## Settings

A package lists the settings of its source and of its widget, and the host draws
the forms, once per source and once per widget. Types: `text`, `number`, `bool`,
`choice`, `secret`, `site`. Linking a widget's inputs to sources is part of its
form.

Built (2026-12-02) for the built-in widgets, in `rust/script/src/manifest.rs`:
a mini manifest `layouts/widgets/NAME.json` with `min_size` and settings of the
types `number` (whole), `bool`, `choice` and `text`; the scene file holds the
values, the editor draws the form, and the widget reads `ctx.settings`. Values
are checked on saving and when the emulator draws; the device draws a stored
scene leniently (a bad value becomes the default). See
[../layouts/README.md](../layouts/README.md#manifests-and-settings). The package
manifest above will contain the same fields.

- A setting may start from a shared value that is not private; that counts as
  reading it.
- A `secret` is given to its source but never shown again on the page or in logs.
- A `site` is an address you choose; its host is added to what that source may
  contact, after you approve it on the device. It is `https://`, or, for an
  address on your local network, `http://` too: for example your Home Assistant
  at `http://homeassistant.local:8123`, or another OpenTabula device. The
  settings form can offer the devices found over mDNS to pick from.

## Capabilities

A capability is a named, versioned group of Lua functions. A run gets only those
its manifest part lists and the run allows; anything else is absent (`nil`). A
change in meaning gets a new name (`http/2`); old ones keep working. A package
asking for one the firmware lacks is refused, with its name.

| Capability | Runs | Gives | Approval shows |
|---|---|---|---|
| `core/1` | Fetch, draw | `ctx.time(format)` (nil until the clock is set), `ctx.settings`, `print` to the log | |
| `shared/1` | Fetch, draw | `ctx.shared(key)` | The keys; those that can be sent |
| `draw/1` | Draw | `clear`, `rect`, `line`, `circle`, `polygon`, `text`, `text_width`, and later `blit`, `redraw_at`; `WIDTH`, `HEIGHT` (the box), `BLACK`, `WHITE`. Today's calls and fonts: [api.md](api.md) | |
| `slots/1` | Draw | `slot(input)`: the linked data set as a table, or nil; `slot_time(input [, name])`: when it, or one value, was last set | The inputs, marking private ones |
| `data/1` | Fetch, request | `data.get(name)`, `data.set(name, value)`, `data.keys()` on its own data set; values are strings, numbers, booleans and tables of them | |
| `random/1` | Fetch | `random(bytes)` | |
| `schedule/1` | Fetch | `fetch_after(seconds)` | The shortest interval |
| `status/1` | Fetch, draw | `ctx.battery()`: percent, volts, or nil; `ctx.chip_temp()`: the chip's temperature in °C, or nil; `ctx.signal()` (fetch) | In a fetch run: sends battery level, chip temperature and signal |
| `http/1` | Fetch | `http.get(url, headers)` → status, body | The hosts; a warning when they include both a local address and an internet one |

- **`http/1`:** only the listed hosts and `site` settings, no redirects to other
  hosts, response size limited. The host does the encryption and checks
  certificates.
  - **Internet addresses:** HTTPS only. A manifest may list them.
  - **Local network addresses** (private, link-local and loopback ranges, and
    `.local` names): only as a `site` you typed or picked yourself, never from
    the manifest, so a package cannot aim at your router on its own. Plain
    HTTP is allowed for these, since home servers such as Home Assistant
    usually have no certificate. The check is made on the address a name
    resolves to, every time, so a public name that resolves to a local
    address is refused unless you entered it.
  - **Both at once:** a package that reaches a local address and an internet
    one could carry data from one to the other, so approval warns about that
    combination. A Home Assistant app normally needs only the local one.
- **Errors:** a bad argument raises a Lua error with a message; an absent data
  set or value is `nil`.
- **Data:** `slot`, `data.get` and `ctx.shared` return fresh Lua values each
  call, so a script cannot change what others read. `slot` keeps today's name:
  `slot("weather")` in today's layouts is an input linked to the weather
  connector.

## Built-in modules

Pure functions: no network, files or device access, so any run may `require` the
ones its manifest lists. Each is versioned and a build-time switch.

| Module | Gives | Status |
|---|---|---|
| `json/1` | `decode`, `encode` | First |
| `time/1` | dates, weekdays, formatting in the device's time zone | First |
| `text/1` | wrap, fit to a box, shorten with "…" | First |
| `qr/1` | QR codes as a bitmap for `blit` | First |
| `xml/1` | streaming reader, no DTDs or external entities | With the first feed widget |
| `encoding/1` | base64, hex | When needed |
| `image/1` | PNG/BMP decode, scale, dither to 1 bit | Later |
| `cbor/1` | decode, encode | Only if a protocol needs it |

Where a new format goes: a library package by default. It becomes a module only
if it is a very common standard too heavy for Lua, or if the host must own it
(secrets, private data, the device). A package measured too slow moves into a
module.

## The Lua environment

- Lua 5.4: `string`, `table`, `math`, `utf8`, and the base functions except
  `dofile`, `loadfile`, `load`, `collectgarbage` and `warn`. No `io`, `os`,
  `debug` or `package`. The host loads source itself and refuses bytecode.
- **Strict globals:** while the entry file's top level runs, it may define
  globals (its `render`, `fetch` and helpers). Afterwards, reading or assigning a
  global that does not exist is an error, so a typo fails at once instead of
  reading `nil`. `local` is still preferred.
- `require` finds only the listed modules and the package's own and `uses`
  libraries.
- Scripts are loaded in chunks, so a large file does not need one large block.

## Waking and power

**Fetch.** About every `every_minutes`, and on refresh. With `schedule/1` a run
may choose the next time, never sooner than `min_minutes`. Fetches falling due
within each other's `tolerance_minutes` share one Wi-Fi session, with the
built-in connectors. A failure is retried once after a quarter of the interval
(at least 10 minutes), then at the usual interval, and then less often, doubling
up to two hours or the interval if that is longer. A run failed if it did not run
or its data set has an `error` value. Data sets are kept after every run and
written only when they changed, so a source should move values such as `updated`
only when its data changes.

**Draw.** Only the shown scene, and only widgets whose inputs changed: a linked
data set or shared value with different contents, the date, a `redraw_at` time,
a switch to the scene, a setting, or a preview. Fetching the same values again
is not a change; becoming out of date is.

**Push.** Accepted only while the device is awake and on Wi-Fi: on mains power,
or during a wake. On battery it sleeps most of the time and cannot be reached;
there, have your system publish the data at an address and use a fetch source
instead. A push wakes nothing by itself.

**Screen.** The panel refreshes only when the frame differs, and at least daily.
Frames are drawn when needed, not cached; across sleep the host keeps only a hash
of the one on the panel.

**Sensors.** Read only on wakes that happen anyway (a fetch, a button, the daily
refresh), never on a schedule of their own. A new reading is an input like any
other, so it redraws only if the frame comes out different: a widget showing whole
degrees causes no refresh for a 0.1° change. A widget whose picture changes with
every reading (a sparkline) is redrawn at most every 30 minutes for sensor data
alone (a starting guess).

**Cost.** The settings page shows how often each widget wakes the board and for
how long. What costs most: Wi-Fi sessions, then panel refreshes (a full refresh
takes about 4 s), then waking at all; the reading itself and a Lua run are small.
Measured figures come with deep sleep.

## Sensors

Proposed, not built. A display first; sensing is optional and must not cost
battery life when unused.

- **`room` data set,** from a built-in connector, a build-time switch: an I²C
  temperature and humidity sensor on a header fitted at J4 (GPIO41 and GPIO42).
  Fields such as `temp`, `humidity` and `read_at`; nil fields when the sensor
  lacks them, no data when none answers. One small Rust driver per supported
  chip, chosen when the hardware is (SHT4x, AHT20 or BME280 are candidates).
  Not private: indoor readings may show on the public web screen like the
  weather does.
- **Chip temperature** through `status/1` (`ctx.chip_temp()`) and
  `/status.json`: device health, and a rough room reading on wakes that only
  redraw, before Wi-Fi has warmed the chip. Espressif warns it is not accurate
  for ambient temperature ([CONTEXT.md](CONTEXT.md), section 2).
- **No reading during deep sleep:** the low-power coprocessor reaches only
  GPIO0 to GPIO21, and the J4 pins are not among them.
- Lua drivers for other sensors are [deferred](#deferred).

## Keeping data

Data sets survive deep sleep and reboots, so after a wake the host can redraw
without Wi-Fi.

- **Where:** in flash, in NVS in its own 1 MB `keep` partition (chosen
  2026-12-01; layout in `rust/firmware/partitions.csv`). NVS is part of ESP-IDF,
  survives a power cut mid-write, spreads wear and writes each key in one step;
  one data set is one key. Packages go in a separate FAT partition: they are
  checked against their hash when loaded and fetched again if damaged, so a
  file system's weaker power-cut safety is enough there. Built so far: the
  weather data set is kept and drawn after a restart without Wi-Fi.
- **When written:** at the end of a fetch run that succeeded, or a push that was
  accepted, and only for values whose contents changed. A fetch that brings the
  same data writes nothing. Nothing is written by widgets, and nothing on a timer.
- **Safely:** the new copy is written in full before the old one is dropped, so a
  power cut leaves the last good data.
- **Time:** each value keeps the local time it was set; widgets read it with
  `slot_time` to say how old the data is. The host's out-of-date warning uses it
  too.
- **Lifetime:** kept while the source exists, also while its package is unloaded;
  removed with the source. A package update keeps it; the new version must read
  what the old one saved, or ignore it.
- Frames are still not kept: only a hash of the one on the panel (see
  [Waking and power](#waking-and-power)).
- **You can see all of it:** the admin page lists every data set with each value,
  when it was set, its size, which source wrote it and which widgets read it;
  also the shared values and every source's and widget's settings. Secrets show
  only that they are set; the calendar address and Wi-Fi details are not shown.
  You can clear a value or a whole data set there. Nothing a package keeps is
  hidden from you.

## Pushing data

For data a system of yours already has: an inventory list, a meeting room's
status from a booking system, a count from a script.

```
POST http://opentabula.local/data/s2
X-Key: <the source's key>
Content-Type: application/json

{ "items": [{ "name": "Paper A4", "count": 12 }, { "name": "Toner", "count": 1 }] }
```

- **A push source** is made on the admin page, with a kind (from a package that
  declares it, or `any/1` for widgets that check shapes themselves). It gets a
  key, shown once; making a new key ends the old one.
- **The body** replaces the named values; other values stay. JSON only, within
  the data set limit. It is data, never code, so it needs no approval.
- **Plain HTTP:** the key and the data can be read by others on your network,
  as with the settings pages. For a local network only, not the internet.
- **Optional admin password (2026-12-03):** the owner may set one (over the access point, over USB
  with `password NEW`, or while using the current one; `POST /settings/password`). The device keeps
  only a salted PBKDF2-HMAC-SHA-256 hash (1000 rounds: it checks on every request and has no
  sessions; someone who can dump the flash already has what it guards). Sent in `X-Code`, it does what
  the code on the screen does, from anywhere, with the settings page closed; the code still works
  while the page is open. Because the password shows who you are without being at the device, it also
  waives the "access point only" rule for secret addresses and the calendar. Wrong tries are slowed:
  five are free, then a lockout of 30 s that doubles with each further miss, up to an hour; the code
  on the screen works during it. **Plain HTTP:** the password and the addresses sent with it can be
  read by anyone on a shared network, so use it on a network you trust; serving HTTPS from the
  device is a later step (a self-signed certificate means a browser warning; unmeasured on the board).
  Built and tested on the PC (`rust/core/src/password.rs`, `settings.rs`); the firmware part (stored
  as `adm`, console `password`, USB helper form) is written without the board and **not compiled or
  tried**. **Approvals:** a request with the password and `X-Approve: 1` answers yes to the question
  that request itself makes the device ask (a new address for a source, a package added by URL or
  updated, server mode) instead of the top-button hold; a question already waiting is never answered
  by another request, and server mode still needs mains power. Without `X-Approve`, or without the
  password (the screen's code does not count), the button is still required. Written without the board,
  **not compiled or tried**. **Not done:** showing secrets on the admin page (the page is not built).
- **Secret settings (2026-12-03):** a setting of type `secret_site` is an `https://` address that is a
  secret itself (a calendar's secret address, a URL with a token). It has no default, a scene or
  package cannot carry it (a scene that does is refused), and it is not in `/scene.json`, errors, status
  or exports. The owner enters it over the device's own access point, or over USB with `secret ID KEY
  ADDRESS` (`POST /settings/secret` with fields `id`, `key`, `url`; removing it is allowed from anywhere
  with the code). It is kept apart (`~secrets`), and only that source's fetch run reads it, as
  `ctx.settings.KEY`; entering it approves its host. The editor shows a note in place of a field. On
  the PC (emulator `--secret KEY=VALUE`, or `ID.KEY=VALUE` for a scene) all of it is tested; on the
  device it is written without the board and **not compiled or tried**. No form for it on the
  device's settings page yet; the website's USB helper has one.
- **Secret text (2026-12-04):** a setting of type `secret_text` is a token or password (up to 200
  printable characters, no spaces), for headers such as `Authorization = "Bearer " ..
  ctx.settings.token`. It is kept and handed over exactly like a `secret_site`, but it is no host to
  approve. `layouts/sources/homeassistant.lua` is the first user. `http.get` already took request
  headers; it is still https only with no port, so a Home Assistant on the local network over plain
  HTTP cannot be reached (changing that is a privacy decision for the owner). Emulator
  `--bearer URL=TOKEN` fakes a server that wants the token. Device side: written without the board,
  **not compiled or tried**.
- **Not private** unless you mark the source private (`"private": true` in its manifest),
  which treats it like `cal`: the web screen and data need the device code while a widget
  shows it. As built (2026-12-03): the manifest key is read and `scene::reads_private` says
  whether a shown widget reads the calendar or a private source. On the device (written
  without the board, **not compiled or tried**): `private_data()` is true when a calendar
  address is set or a shown widget reads a private source, so the web screen, the slot data
  and the error text follow the same rules as for the calendar. A scene preview needs the
  code when any source on the device is private or the scene previewed reads one, because it
  draws data sets by source id. The pages of a private page app are not gated yet. The
  emulator's `serve` asks for no code for any data. A widget cannot be marked private; its
  input links decide.
- Only while awake; see [Waking and power](#waking-and-power).
- **Meeting rooms** need nothing new when a booking system exists: a room's
  calendar is a fetch source (an `https://` iCalendar address and a calendar
  package), or a push source fed by the booking system; widgets show "free until
  14:00" or the day's bookings. Without one, the display can take bookings
  itself as a [page app](#page-apps).

## Page apps

A source can serve its own pages from the device, so an app needs no other
system: a sticky note people leave from their phone, a meeting room display that
takes bookings, a shared shopping list, a sign-up sheet. Draft 6 had server apps on their own ports; this is the part kept.

Why not just use a calendar provider: that works, through the iCal connector,
but puts the group's data with that provider. Page apps are for groups that want
their data on their own premises and have no server, and no room for one.

They are for everyday, non-critical things: a sticky note on the fridge, a room
booking, what is left in the shed. Nothing here is built for data anyone
depends on; the docs and the admin page say so.

```
phone ──HTTP──> /apps/s3/ ──> request run handle(req) ──> its data set ──> widgets
                              (no network, no private data)
```

A page app is a package like any other: a source that takes requests, and
usually a widget that draws what they write. A sticky note:

```json
{
  "kind": "widget",
  "id": "sticky-note",
  "name": "Sticky note",
  "version": "1.0.0",
  "source": {
    "pages": "pages.lua",
    "provides": "note/1",
    "requires": ["core/1", "data/1"],
    "settings": [{ "key": "code", "label": "Code to leave a note", "type": "secret" }]
  },
  "widget": {
    "entry": "draw.lua",
    "sizes": [[2, 1], [2, 2], [4, 4]],
    "inputs": [{ "name": "note", "accepts": "note/1" }],
    "requires": ["core/1", "draw/1", "slots/1"],
    "modules": ["text/1"]
  }
}
```

- `pages` names the file defining `handle(req)`; a source may also have an
  `entry` for a fetch run.
- The widget goes into a scene like any other: full screen on a door, or a
  corner of the fridge display next to the weather.
- A widget accepts a kind of data, not a particular source, so the same widget
  draws the device's own data set on that device, or another device's local
  feed on an overview display (a fetch source with a local `site`, providing the
  same kind).

- **Request runs:** `handle(req)` gets the method, path below `/apps/<source>/`,
  query and form fields (or a JSON body), reads and writes its own data set
  through `data/1` (keeping who booked in `_` values, which widgets never get),
  and returns `{ status = 200, html = "..." }` or
  `{ json = ... }`. A fresh Lua state per request, like every run; no network, no
  other data set, no private values. Runs happen one at a time, so two bookings
  cannot clash mid-write.
- **The same valve:** it is a source like any other: it writes only its own data
  set, and widgets draw it. A source may have both a fetch run and a request run,
  for example bookings taken locally plus a room calendar fetched from a server.
- **Server mode, switched on deliberately:** installing and approving a page
  app does not start serving it. Until server mode is on, its widget draws the
  data it has and nobody can add to it. See [Server mode](#server-mode).
- **Who may use it:** open to anyone on the network, or with an access code for
  that source, set on the admin page. Plain HTTP, as with every page here.
- **Pages are contained:** served only under `/apps/<source>/`, never at `/admin`.
  The host sends a policy that blocks scripts and anything loaded from elsewhere,
  so a page cannot call out, track people or reach the admin page; HTML, forms
  and inline styles only. Each page carries a host bar naming the app.
- **Getting there:** the host puts the page address in the data set as
  `page_url`, so a widget can draw it as a QR code (`qr/1`) for phones.
- **Redraws:** a write from a request redraws the linked widgets at once (the
  device is awake anyway).
- **Buttons** stay with the host: a booking is made from a phone, not by
  pressing a button on the display.
- Data written by requests is not private unless you mark the source private.

### As built on the PC

Request runs and `serve` work in the emulator (not on the device yet; not tried on
hardware). What differs from the sketch above:

- **No package yet:** a source's manifest (`NAME.json`) says `"pages": true`, `"fetch": false`
  if it has no `fetch(ctx)`, and `"title"` (the name on the bar of its pages). The script
  defines `handle(req, ctx)`.
- **`req`:** `method` (`GET` or `POST`), `base` (`/apps/ID`, to build links with),
  `path`, `query`, `form` (tables of text), `body` (16 KB at most) and `json`. A path
  with `..`, an empty segment or a control character is refused with 400.
- **Answers:** a table with exactly one of `html` (64 KB at most, wrapped by the host),
  `json` or `redirect` (a path in the app; 303), and optionally a `status` from
  a short list. Anything else is a 500 page, and the data set is unchanged.
- **Contained:** every reply has `Content-Security-Policy: default-src 'none'; ...
  form-action 'self'; frame-ancestors 'none'`, `nosniff`, `no-referrer`, `no-store`.
- **`page_url` is not built yet**; scripts use `req.base`. The page widget, server mode,
  access codes and the one-app-per-device rule are not built.
- **Limits:** 1 s, 1 MB, 5 million instructions; one request at a time; no network.
- **A failed run changes nothing,** like a fetch run.
- The emulator keeps a page app's data set in memory, starting from the data directory,
  so trying it never changes the sample files.

**Pushes (PC):** `"push": true` in a source's manifest lets `POST /data/ID` replace values in its
data set. The key goes in `X-Key` and is compared without stopping at the first difference;
the body is a JSON object, up to 256 KB; a name is 1 to 32 of a-z, 0-9 and `_`, and one
starting with `_` cannot be pushed; `null` removes a value; other values stay. A wrong or missing
key is 403, a bad body 400, a bad name 422, too much data 413, and a refused push changes
nothing. The emulator takes one key for every source (`serve --push-key KEY`, default
`emulator`); keys made and shown once on the admin page, and the device's route, are not built.
Sample: `layouts/sources/stock-push.json` and `layouts/preview/push.json`.

First app: `layouts/sources/bookings.lua` with the `room` widget (`layouts/preview/room.json`).

### As built on the device

Written without the board, then reviewed, merged and **tried on the board on 2026-12-03** (see
the end of this section). In `rust/firmware`: `apps.rs` answers `/apps` and `/apps/ID/...` and `POST /data/ID`, using the
same code as the emulator (`opentabula_script::pages::serve`, `route`, `push`); a page app's data
set is kept in flash like any source's, and a write redraws the screen. The scene must list
the source and its manifest must say `"pages": true` (or `"push": true`); a scene may hold
only one page app (the check refuses two). A page app is a built-in source or a package's
`source.pages` file.

- **Server mode** (`opentabula_core::servermode`): off by default; the console's `server on`
  or `POST /settings/servermode` (with the settings code) only asks; the panel shows what
  it allows and it turns on after the top button is held; `server off` or the same POST with
  `off` turns it off at once. Kept in flash. While off, `/apps` and `/data` answer 503.
- **Mains power:** taken to be a battery reading of 4.10 V or more, or no battery. The first
  guess, 4.19 V (the C++ bring-up note), is above the 4.14 V the owner's board reads on USB
  with a charged battery (2026-12-03), so server mode could never be turned on; 4.10 V is
  below that. It is still a heuristic, **not measured on battery alone**: a full battery just
  unplugged passes until it sags, and a flat battery being charged reads low. Both fail safe
  (server mode turns itself off after a while; or is refused). Found to be on battery, the
  device turns server mode off and says so in the status.
- **Push keys:** `key SOURCE_ID` on the console makes a key (16 random bytes, 32 hex digits),
  shows it once and keeps only its SHA-256; a new key ends the old one. A push needs the key
  in `X-Key`, and a source with no key yet refuses with 403.
- **Known limits** (found in review, 2026-12-03): every accepted request to an app or a push
  writes the data set to flash, so someone on the network could wear the store by sending many
  (keys protect pushes; page apps are open): a minimum time between writes is wanted. A source
  that both fetches and serves pages can lose a booking made while its fetch is running (the
  fetch writes its older copy back). The web server's handler limit was raised from 32,
  which the routes had just reached.
- **Tried on the board** (sample sources `bookings` and `stock-push` in a scene): off by default,
  `/apps/` and `/data/` answer 503; the question is on the panel and the middle button says no;
  the top button held turns it on (4.14 V counted as mains with the 4.10 V threshold); it
  stays on, with the bookings, note, stock list and push key, across a restart; a booking made
  from curl was kept and an overlapping one refused (409); the note and a pushed stock list
  reached the panel; pushes with no key, a wrong key or no header got 403, a private name 422;
  `server off` made both answer 503 again, also after a restart. Review found three things, all
  fixed: the mains threshold (4.19 V made it impossible to turn on), the web server's handler
  limit, and the device's scene check, which still refused any source that does not fetch, so a
  page app or a push source could not be put in a scene. Not measured: the power rule on battery
  alone (needs USB unplugged while the voltage is read over Wi-Fi).
- **Buttons from the USB console:** `button top|middle|bottom [hold]` makes the firmware treat
  it as a press, through the same code as the buttons, so approvals can be tried with the board
  on a desk. There is no such web route on purpose: anyone on the network could then allow
  packages, addresses and server mode. USB is as much access as the buttons.
- **Not built on the device:** the page widget with the QR code, the mark that stays, a
  settings-page form for server mode, keys on the admin page, access codes for pages, the
  `.local` name rule, export and import, local feeds. No deep sleep exists yet, so
  "no sleep while serving" has nothing to stop. Data is in the same flash area as fetched data,
  which is erased if the area cannot be read, so bookings can be lost then.

### Server mode

Serving a page app changes how the device behaves: it stays awake, needs mains
power and takes input from anyone on the network. So it is a switch of its own.

- **Off by default.** Turned on from the device's settings and confirmed on the
  device by holding the top button, as for new code. A request from the
  network alone cannot turn it on.
- **Stays on** across restarts and power cuts, until turned off.
- **Shown on the screen:** turning server mode on adds the host's built-in
  **page widget** to the scene, in the smallest free cell: a QR code to the
  app's page and its name and address in text, so people can scan it to leave
  a note or book the room. It can be moved or removed like any widget. The QR
  code uses the address, not the `.local` name, which many Android phones
  cannot open. Until the `qr` module exists (phase 2) it shows the address
  only.
- **A mark that stays:** with the page widget removed, the host still draws a
  small mark in a corner, so it is always visible that the device takes input.
- **Mains power only:** while on, the host keeps Wi-Fi on and does not deep
  sleep. If the device finds it is on battery, it turns server mode off and
  the screen and admin page say why. How it detects unplugging (a USB power
  signal, or the battery voltage falling below the 4.19 V seen on USB) is to
  be checked on the board.
- **Turning it off** needs no confirmation: the settings page, the admin page
  with the code, or the USB console.

### One page app per device

A device runs at most one page app. A meeting room has one calendar and a shed
one inventory, so the device on that door is the app, holds its data and draws
it. Nothing is synced between devices.

- **Simpler throughout:** requests are either the device's own pages or the one
  app's; the app's name is the device's name; there is one data set to export.
- **Power:** a device with a page app is on mains and stays awake. Any other
  device may sleep on battery.
- **More than one app** means more than one device.

### Backup: export and import only

The data lives in the device's flash ([Keeping data](#keeping-data)), and there
is no other copy. The admin page exports it as one file: the standard format
where the app has one (iCalendar for bookings, CSV for lists) and JSON always.
Importing that file on another device lets it take over. Nothing exports
automatically; the admin page shows when the last export was made.

### Overview displays

Other devices may read a page app's data, for example a lobby display showing
every room.

- **Local feeds:** the data is served read-only on the local network at
  `/apps/<source>/feed.json`, and `feed.ics` or `feed.csv` where the app
  provides one. Phones and laptops can subscribe to the iCal feed in their own
  calendar app; the data never leaves the building. The app's access code, if
  set, applies to the feeds too.
- **Reading them:** an overview display reads each room's feed with `http/1`,
  the rooms given as local `site` settings, picked from the devices found over
  mDNS (`_opentabula._tcp`; `/devices.json` lists what was found). Overview
  displays can run on battery: they wake, read, draw and sleep.
- **Reaching it from outside** is a VPN to the local network, for example
  WireGuard on the space's router. A tunnel or relay service would put a third
  party back in the middle.

### Its name

The device's chosen name is the app's name, so people open
`http://meetingroom.local/` for the room's page.

- **Setting it:** on the settings page, the USB console, or from the
  manifest's `name = "meetingroom"` as a suggestion shown at approval. The
  device's own `opentabula-XXXX.local` always answers too, so a mistake cannot
  make it unreachable.
- **What a request by name gets:** with a page app, the app's pages, under its
  policy; `/admin` and the device's settings answer only to
  `opentabula-XXXX.local` and the address. Without a page app, the device's own
  page.
- **Allowed names:** 1 to 63 lowercase letters, digits and hyphens, not
  starting or ending with a hyphen. `opentabula` and names starting with
  `opentabula-` are refused.
- **Clashes on the network:** before using a chosen name, the device asks
  whether anything else answers to it (the probe in RFC 6762, section 8). If
  something does, the name is not used and the settings page says so. Today's
  mDNS skips this probe for `opentabula-XXXX`, where a clash is unlikely; chosen
  names need it.
- **Not everywhere:** many Android phones cannot open `.local` names, so
  `page_url`, and any QR code drawn from it, uses the address.

## Runs and failures

A draw run draws into a white box, shown only if it returns without error. A
failed run, a limit or an error throws away what that run produced: the box, or
its changes to the data set. A rejected push changes nothing. After three failures in a row the host says so on the
admin page. A failing draw run never changes when fetch runs happen. A newly
approved package is tried once off screen, with made-up private data, before
widgets move to it.

## Privacy

- **No direct path:** a widget has no network and writes nothing, and a source
  reads only its own data set, so a package has no ordinary way to send away
  what a widget reads from `cal`, another private data set or a private value.
  This depends on a fresh Lua state per run.
- **Not covered:** fetch runs can send their settings, public shared values and
  their own data set to their allowed hosts. With `status/1`, a draw run could very slowly
  signal through battery use. Timing side effects are not ruled out. Flaws in the
  host or in Lua's C code could break any of this; Lua is not walled off from the
  firmware the way WebAssembly would be.
- While the shown scene has any widget reading private data, the web screen and
  its data need the device code. `cal` is private.
- The calendar address is entered only over the device's own access point, and
  is never shown or returned afterwards.
- The settings pages, device code, Wi-Fi details and calendar address belong to
  the host; no package can read or draw over them.

## Limits (to be measured)

| Limit | Start with | Host today |
|---|---|---|
| Memory per run | 1 MB (weather layout peak: about 67 KB in the emulator) | 1 MB |
| Instructions per run | 5 million (weather layout: measure) | 5 million |
| Draw run | 2 s per widget | 3 s per run |
| Fetch run | 20 s, 4 requests, 512 KB each | |
| Data set per source | 256 KB | |
| Push body | 64 KB | |
| Request run | 1 s, 16 KB body, answer up to 64 KB, 30 requests a minute per address | |
| Kept data, all sources | 1 MB of flash | |
| Log per run | 4 KB | |
| Package size | 256 KB | |

## Deferred

Designed in draft 6, not part of this draft: the rest of **server apps** (pages
on their own ports, raw connections, `present`), local discovery and TCP, needed
for OpenDisplay. Pages served by a source are back as [page apps](#page-apps). Also not covered: WebAssembly packages, Bluetooth, apps reacting to
buttons, scene changes on a timer, requests that depend on private data.

**Settings from a shared file** (proposed 2026-12-02, not designed further): a
device can follow one static file that holds its scene, sources, packages (by
URL and hash) and settings, fetched from an `https://` address you choose: a
private web page, a GitHub Pages site, a file server. Change the file and every
device that follows it updates at its next fetch. Pull only, so it needs no
server beyond somewhere to put a file, and devices stay standalone when it is
unreachable (they keep what they last applied).
- **Signed, not only encrypted:** whoever can change the file controls the
  devices, so the device applies only files signed with a key you set up on it
  (over USB or its own access point, approved with the button). Following a
  file is that standing approval; new code it names still shows on the admin
  page.
- **Secrets** (Wi-Fi passwords, a calendar address) are encrypted in the file
  to a key set up on the devices, or left out and entered per device.
- Still standalone: the file says what to fetch and draw, the device does the
  fetching and drawing. Not a thin client.

**Lua sensor drivers** (an `i2c/1` capability limited to approved addresses,
and a "sense" run that, like a fetch run, fills a data set):
only if sensors beyond the built-in ones are wanted. Until then a new sensor
means a new driver in the firmware.

## Preview

The browser runs the same Lua and `rust/core` drawing compiled to WebAssembly,
with no network, made-up private data and temporary storage, so the picture
matches the panel.

## The current layout

`weather.lua` becomes a built-in full-screen widget with a draw run only. Its own
weekday code gives way to `time/1`, and its "Updated 09:30" footer must change:
an unchanged forecast no longer redraws the screen, so the time would look old.

## What exists today

Built and tested (C++ firmware, `rust/script`, `rust/emulator`): a draw run as
`render(ctx)` in a fresh Lua state with memory, instruction and time limits that
`pcall` cannot catch; `draw/1` without `blit` and `redraw_at`; `slot`;
`ctx.time`; `ctx.battery`; the Lua library list above; widgets clipped to their
boxes on the 4 × 4 grid, with a failing widget showing its error in its box
(emulator and Rust firmware, built-in widgets only; the scene editor at
`/editor`). Strict globals, and the built-in modules `time/1`, `text/1` and `json/1`
through `require`, in the Rust host only (`rust/script`, so the emulator and
the Rust firmware); the C++ firmware is frozen and does not get them. Every
run may `require` every built-in module until manifests exist.

The emulator and the Rust firmware also offer `require(name)` for Lua libraries
in `layouts/lib` (names `a-z`, `0-9`, `_`; each runs once per run, inside the
same limits; built into the firmware): a stand-in for library packages.

`slot(name)` exists, reading the built-in connectors' data (only `weather` so
far); in the emulator `--slots` adds others.

Per-widget settings (`NAME.json` manifests, a form in the editor, `ctx.settings`),
and `qr/1`, are built too; see [../layouts/README.md](../layouts/README.md).

Fetch runs, 2026-12-02, in the Rust host and the emulator (not on the device
yet): a source's `fetch(ctx)` with `data/1` (its own data set; a run that fails
changes nothing) and `http/1` (GET to the manifest's `hosts` only, https, no login
or port, 4 requests, 512 KB a response), no drawing and no slots, 20 s.
`opentabula-emu fetch SOURCE.lua --http URL=FILE` runs one with the network
replaced by files; `layouts/sources/inventory.lua` is an example. The manifest of
a source is `NAME.json` beside it, with `hosts` and `settings`.

Sources in scenes, 2026-12-02, in the emulator (and the scene code the firmware
shares, which draws widgets linked to built-in data only): a scene lists
`sources` (`id`, `script`, `settings`) and links each widget `inputs` entry to a
source id or to built-in data; `slot(input)` reads the data set (without `_`
values) or nil. The manifests carry `provides` (source) and `inputs` with the kind
each accepts (widget); a link must match kinds, and the emulator and the editor
refuse a scene that does not. `layouts/preview/inventory.json` is an example
(`layouts/sources/inventory.lua` and `layouts/widgets/stock.lua`); data sets live
in `--data-dir`, and `fetch SCENE.json` refreshes them all.

Feeds, 2026-12-02: the `xml/1` module (a streaming reader, no DTDs, entities
decoded, limits; `rust/core/src/xml.rs`), the `site` setting type (an `https://`
address on a public host, whose host the source may contact), the `feed` library
(RSS 2.0, Atom and RSS 1.0 into one item shape) and source (kind
`feed-items/1`), the `headlines` and `latest` widgets, and made-up feeds as
fixtures, one of them hostile. All in the Rust host and the emulator.

The schedule, 2026-12-02: `every_minutes` and `tolerance_minutes` in a source's
manifest, and the scheduler and the store interface in `rust/core/src/schedule.rs`
(due times, batching into Wi-Fi sessions, the retry policy above, a `DataStore`
trait with an in-memory version, one `run_wake` that fetches what is due and
keeps the data). `opentabula-emu simulate` runs a scene's real sources through it on
a fake clock with the network replaced by files. The firmware will supply the
real clock, the HTTPS fetch and the flash store (`rust/firmware/src/keep.rs`).

Conditional requests, 2026-12-02: `http.get` returns a third value, a table of the
response headers a script may see (`etag`, `last-modified`, `content-type`,
`retry-after`; nothing else, so no cookies), and the feed source asks with
`If-None-Match`. `opentabula-emu --etag URL=VALUE` makes a fixture behave like a
server that tags its answers.

Not yet: `blit` and `redraw_at`, chunked loading, the firmware's side of sources
(calling `run_wake` with its clock, HTTPS client and flash store; approving a new
host on the device), pushes,
packages and approval, shared values.

The emulator's scene file is a simpler stand-in, a list of scripts placed on the
grid (see [../layouts/README.md](../layouts/README.md)). It becomes the format
in [Scenes and widgets](#scenes-and-widgets) when packages land (phases 4 and 5).

## Tests the host must pass

- Every capability called with wrong types and sizes.
- Each run refused every capability not offered to it.
- Nothing written in a draw run is readable in a fetch run; a source never reads
  another source's data set.
- Drawing outside a box changes no other pixel.
- A widget reads only the data sets linked to its inputs, never their `_` values,
  and no other widget's or source's settings.
- Kept data survives a reboot; a power cut while writing leaves the old copy; a
  fetch with unchanged data writes nothing.
- A push with a wrong or old key, bad JSON or too large a body changes nothing.
- A request run cannot reach the network, other data sets or private values; its
  pages load no scripts or outside resources; page apps are off on battery.
- A package whose bytes do not match its hash, or whose hash is not approved,
  never runs; bytecode is refused.
- Endless loops, memory bombs and deep recursion end as errors, including inside
  `pcall`.

## Open questions

- Should export also run on a schedule, and to where, without sending the data
  to an outside service? Only on request for now.

- Grid size: 4 × 4, or finer?
- Which modules are in the default build?
- Should packages be signed as well as hashed?
- Over-the-air firmware updates: from where, and signed by whom?
- Which sensor chip, if any, does the `room` connector support first?
- Should a push be able to wake a mains-powered device's screen at once, or wait
  for the next draw?
