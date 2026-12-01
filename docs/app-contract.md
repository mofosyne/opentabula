# App contract (draft 8)

**Status: a proposal, mostly not built.** Matches [plan.md](plan.md): Lua
only on the device, built-in Rust modules, widgets on a grid. Draft 8 (phase 0)
lines draft 7 up with what the Lua host and emulator already do; see
[What exists today](#what-exists-today). Limits are starting guesses. Draft 6,
with WebAssembly modules and server apps, is in the git history.

There is no binary interface: a capability is a set of Lua functions and values,
so nothing here depends on pointers or memory layout.

## Principles

1. **Lua first.** Protocols and service glue are packages; the host provides
   building blocks, plus modules for very common standards too heavy for Lua.
2. **Data flows one way:** a run that touches the network never sees what a draw
   run reads.
3. **The host owns the device:** waking, buttons, approvals, privacy and its own
   pages.
4. **A lean core:** one script language, modules as build-time switches; build
   only what a real layout needs.

## Decisions to confirm

| # | Proposed | Why |
|---|---|---|
| 1 | **Code not approved before** runs only after holding the top button (button layout agreed 2026-11-29) | The web page is plain HTTP, so what is sent there can be changed on the way |
| 2 | Many widgets installed; **one scene** on screen, made of widgets; the host switches scenes | Runs happen one at a time |
| 3 | **A fresh Lua state for every run**; only kept data (results and store) carries over | Fits deep sleep, keeps fetch and draw apart |
| 4 | **No files, OS or debug access**; everything a script can do is in the capability list | You can see what a package can do |
| 5 | Each kind of network access is **its own capability** | You can see what a package may reach |
| 6 | **Shared values** are set only by you | Packages cannot use them to pass data to each other |
| 7 | **Buttons belong to the host**; packages never receive them (agreed 2026-11-29) | Predictable; the same inputs draw the same picture |
| 8 | **Sensors are built-in connectors**, not Lua drivers: an optional `room` connector fills a slot | The host owns the pins and the power budget; no new run type or bus capability. Sensing is a side feature of a display |
| 9 | **Results and store are kept in flash**, written only when they change | The screen can be redrawn after deep sleep or a reboot without Wi-Fi; few writes spare the flash and the battery |
| 10 | **A widget may draw another widget's results**, if you choose that widget in its settings | One poller can feed several displays. Results never hold private data, and draw runs cannot send, so data still flows one way |

## Words

| Word | Meaning | Example |
|---|---|---|
| **Module** | Built into the firmware, in Rust, loaded with `require` | `json`, `time`, `text` |
| **Package** | One file loaded onto the device, identified by its hash | |
| **Widget package** | A package that fetches and draws | headlines |
| **Library package** | Lua code other packages `require` | `feed` |
| **Widget** | A widget package plus your settings, with its own data | "Headlines: ABC News" |
| **Scene** | A grid of widgets shown together | "Morning" |
| **Slot** | Read-only data from a built-in connector; some are private | `weather`, `cal`, `room` |
| **Shared value** | A setting any widget may ask for | location, units, language |

## Runs

A widget package defines up to two functions. Each call is a separate run in a
**fresh Lua state**, and the host decides which capabilities work in it.

| | Fetch run: `fetch(ctx)` | Draw run: `render(ctx)` |
|---|---|---|
| Happens | When due, or on refresh | When its scene is shown and something changed |
| Network | Its listed capabilities | **Never** |
| Slots, including private ones | **Never** | The ones it lists |
| Shared values | Listed, not private | Listed |
| Saved storage | The widget's store | None (agreed 2026-11-29) |
| Output | Named results | Pixels inside its box |

Each function is defined at the top level of its entry file
(`function render(ctx) ... end`); see [strict globals](#the-lua-environment).

```
connectors (Rust) ------> slots ------------------------\
fetch run (Lua) --------> results -----------------------> draw run (Lua) --> its box on the scene
   ^                                                        (nothing flows back)
   '-- settings, store, public shared values, approved hosts
```

The built-in weather and calendar connectors fill the `weather` and `cal` slots.
An optional sensor connector fills `room` (see [Sensors](#sensors)).
A layout is a widget package with a draw run only.

## Packages

A package is a ZIP file, stored uncompressed, holding `manifest.json`, its Lua
files and any static files. A widget package's manifest:

```json
{
  "kind": "widget",
  "id": "headlines",
  "name": "Headlines",
  "version": "1.0.0",
  "sizes": [[2, 1], [4, 2], [4, 4]],
  "uses": ["feed@1"],
  "fetch": {
    "entry": "fetch.lua",
    "requires": ["core/1", "publish/1", "http/1", "storage/1"],
    "modules": ["json/1", "xml/1"],
    "publishes": ["feed-items/1"],
    "hosts": [],
    "every_minutes": 60,
    "tolerance_minutes": 15
  },
  "draw": {
    "entry": "draw.lua",
    "requires": ["core/1", "draw/1", "results/1"],
    "modules": ["json/1", "text/1"],
    "shared": ["language"]
  },
  "settings": [
    { "key": "url", "label": "Feed", "type": "site" },
    { "key": "count", "label": "Headlines", "type": "number", "default": 5 }
  ]
}
```

- `sizes` are the grid sizes it can draw, in cells, smallest first.
- `uses` names library packages, by id and major version.
- `modules` names the built-in modules each run may `require`.
- `publishes` names the kinds of results other widgets may draw (see
  [Sharing results](#sharing-results)).
- A library package has `"kind": "library"`, an `entry` returning a table, and
  its own `modules`; it gets no capabilities beyond those of the run that loads
  it.
- Only source is accepted; Lua bytecode is refused.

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
  "widgets": [
    { "id": "w1", "package": "weather", "settings": {} },
    { "id": "w2", "package": "calendar", "settings": { "days": 3 } },
    { "id": "w3", "package": "headlines", "settings": { "url": "https://example.com/rss" } }
  ],
  "scenes": [
    { "name": "Morning", "place": [
      { "widget": "w1", "at": [0, 0], "size": [4, 2] },
      { "widget": "w2", "at": [0, 2], "size": [2, 2] },
      { "widget": "w3", "at": [2, 2], "size": [2, 2] } ] }
  ]
}
```

- **Grid:** 4 × 4 cells of 200 × 120 pixels; a widget takes one of its `sizes`.
- **Boxes:** a draw run sees `(0, 0)` at its box's corner, and `WIDTH` and
  `HEIGHT` are its box's size (800 × 480 for a full-screen layout). Drawing
  outside is clipped; pixels cannot be read.
- **No overlap**, so a widget cannot cover or fake another.
- **Data per widget:** results, store and settings belong to the widget, so the
  same widget in two scenes fetches once and shares them. Another widget may
  also draw those results; see [Sharing results](#sharing-results).
- **Failure:** a failed draw run leaves its box with a short error; the others
  draw.
- **Arranging:** on the web page, by dragging widgets onto the grid, resizing by
  cell, and clicking one for its settings, with a live preview.
- The top and bottom buttons move between scenes. Only widgets on scenes in the
  order are fetched.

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
| `http://opentabula.local/` | Device name, current screen unless private | No |
| `/admin` | Status, settings, packages, scene editor | **Yes** |

Pages are unencrypted and open to anyone on your network; not for the internet.

## Settings

A package lists its settings and the host draws the form, once per widget. Types:
`text`, `number`, `bool`, `choice`, `secret`, `site`, `widget`.

- A setting may start from a shared value that is not private; that counts as
  reading it.
- A `secret` is given to its widget but never shown again on the page or in logs.
- A `site` is an `https://` address you choose; its host is added to what that
  widget may contact, after you approve it on the device.
- A `widget` setting is another widget you choose, whose results this widget may
  draw (see [Sharing results](#sharing-results)). It names a kind of results,
  such as `"accepts": "feed-items/1"`, and the form offers only widgets whose
  package says it publishes that kind.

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
| `slots/1` | Draw | `slot(name)` | The slots, marking private ones |
| `results/1` | Draw | `result(name [, from])`, `result_time(name [, from])`: the local time it was published | Widgets it may read, if any |
| `publish/1` | Fetch | `publish(name, text)` | |
| `storage/1` | Fetch | `store.load`, `store.save`, `store.keys` | |
| `random/1` | Fetch | `random(bytes)` | |
| `schedule/1` | Fetch | `fetch_after(seconds)` | The shortest interval |
| `status/1` | Fetch, draw | `ctx.battery()`: percent, volts, or nil; `ctx.chip_temp()`: the chip's temperature in °C, or nil; `ctx.signal()` (fetch) | In a fetch run: sends battery level, chip temperature and signal |
| `http/1` | Fetch | `http.get(url, headers)` → status, body | The hosts |

- **`http/1`:** HTTPS only, only the listed hosts and `site` settings, no
  redirects to other hosts, no local network addresses, response size limited.
  The host does the encryption and checks certificates.
- **Errors:** a bad argument raises a Lua error with a message; an absent slot,
  result or stored value is `nil`.
- **Data:** `slot`, `result` and `ctx.shared` return fresh Lua values each call,
  so a script cannot change what others read.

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
built-in connectors. Repeated failures are retried less often.

**Draw.** Only the shown scene, and only widgets whose inputs changed: a result,
listed slot or shared value with different contents, the date, a `redraw_at`
time, a switch to the scene, a setting, or a preview. Fetching the same values
again is not a change; becoming out of date is.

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

- **`room` slot,** from a built-in connector, a build-time switch: an I²C
  temperature and humidity sensor on a header fitted at J4 (GPIO41 and GPIO42).
  Fields such as `temp`, `humidity` and `read_at`; nil fields when the sensor
  lacks them, no slot when none answers. One small Rust driver per supported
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

Results and store survive deep sleep and reboots, so after a wake the host can
redraw without Wi-Fi.

- **Where:** in flash, in a wear-levelled store (NVS or a small file system, to be
  chosen with the partition table).
- **When written:** at the end of a fetch run that succeeded, and only for results
  or a store whose contents changed. A fetch that brings the same data writes
  nothing. Nothing is written in draw runs, and nothing on a timer.
- **Safely:** the new copy is written in full before the old one is dropped, so a
  power cut leaves the last good data.
- **Time:** each result keeps the local time it was published; draw runs read it
  with `result_time` to say how old the data is. The host's out-of-date warning
  uses it too.
- **Lifetime:** kept while the widget exists, also while its package is unloaded;
  removed with the widget. A package update keeps them; the new version must
  read what the old one saved, or ignore it.
- Frames are still not kept: only a hash of the one on the panel (see
  [Waking and power](#waking-and-power)).

## Sharing results

One fetching widget can feed several drawing widgets: a headlines widget and a
ticker from one feed, or a graph and a number from one service.

```json
{ "id": "w4", "package": "ticker", "settings": { "source": "w3" } }
```

- **You choose it:** the reader's package has a `widget` setting, and you pick
  the source in that widget's settings. A package cannot pick a source itself.
- **Draw runs only:** `result(name, ctx.settings.source)` reads the source's
  results. Fetch runs never read another widget's results, and nobody reads
  another widget's store or settings.
- **Still one way:** results come from fetch runs, which never see private data,
  and a draw run cannot send or write anything. So sharing adds readers, not a
  path back.
- **A known shape:** results are text, so the two packages agree on a format. A
  package lists what it publishes (`"publishes": ["feed-items/1"]`) and a reader
  what it accepts; versioned like capabilities.
- **Redraws:** a reader redraws when the source's results change.
- **Fetching:** the source is fetched while any widget on a scene in the order
  shows it or reads from it.
- If the source is removed or fails, the reader gets `nil` and says so in its box.

## Runs and failures

A draw run draws into a white box, shown only if it returns without error. A
failed run, a limit or an error throws away what that run produced: the box, or
its saves and results. After three failures in a row the host says so on the
admin page. A failing draw run never changes when fetch runs happen. A newly
approved package is tried once off screen, with made-up private data, before
widgets move to it.

## Privacy

- **No direct path:** a draw run has no network and writes nothing a fetch run
  can read, so a package has no ordinary way to send away what it reads from
  `cal`, another slot or a private value. This depends on a fresh Lua state per
  run.
- **Not covered:** fetch runs can send settings, public shared values and their
  store to their allowed hosts. With `status/1`, a draw run could very slowly
  signal through battery use. Timing side effects are not ruled out. Flaws in the
  host or in Lua's C code could break any of this; Lua is not walled off from the
  firmware the way WebAssembly would be.
- While the shown scene has any widget reading private data, the web screen and
  slot data need the device code. `cal` is private.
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
| Results per widget | 256 KB | |
| Store per widget | 16 KB | |
| Kept data, all widgets | 1 MB of flash | |
| Log per run | 4 KB | |
| Package size | 256 KB | |

## Deferred

Designed in draft 6, not part of this draft: **server apps** (pages on their own
ports, raw connections, `present`), local discovery and TCP, needed for
OpenDisplay. Also not covered: WebAssembly packages, Bluetooth, apps reacting to
buttons, scene changes on a timer, requests that depend on private data.

**Lua sensor drivers** (an `i2c/1` capability limited to approved addresses,
and a "sense" run that, like a fetch run, publishes results for the draw run):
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
(emulator only).

The emulator also offers `require(name)` for Lua libraries in `layouts/lib`
(names `a-z`, `0-9`, `_`; each runs once per run, inside the same limits): a
stand-in for library packages. The firmware does not offer it yet.

Not yet: strict globals, chunked loading, fetch runs, packages and approval,
modules, settings, shared values, results, storage.

The emulator's scene file is a simpler stand-in, a list of scripts placed on the
grid (see [../layouts/README.md](../layouts/README.md)). It becomes the format
in [Scenes and widgets](#scenes-and-widgets) when packages land (phases 4 and 5).

## Tests the host must pass

- Every capability called with wrong types and sizes.
- Each run refused every capability not offered to it.
- Nothing written in a draw run is readable in a fetch run.
- Drawing outside a box changes no other pixel.
- No widget reads another's store or settings, nor its results unless that
  widget is chosen in its `widget` setting; fetch runs never read other results.
- Kept data survives a reboot; a power cut while writing leaves the old copy; a
  fetch with unchanged data writes nothing.
- A package whose bytes do not match its hash, or whose hash is not approved,
  never runs; bytecode is refused.
- Endless loops, memory bombs and deep recursion end as errors, including inside
  `pcall`.

## Open questions

- Grid size: 4 × 4, or finer?
- Which modules are in the default build?
- Should packages be signed as well as hashed?
- Over-the-air firmware updates: from where, and signed by whom?
- Which sensor chip, if any, does the `room` connector support first?
- NVS or a small file system for kept data?
