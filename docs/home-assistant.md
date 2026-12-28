# Show Home Assistant data on OpenTabula

OpenTabula is a display that **polls**. It asks Home Assistant for the state of a few entities,
and its own Lua widgets draw them. Home Assistant needs no add-on and no integration for this: it
only has to answer its normal REST API. If you want Home Assistant to push finished pictures to a
display instead, that is a different kind of device: see [opendisplay.md](boards/seeed-ee04/opendisplay.md).

**Status:** the source (`layouts/sources/homeassistant.lua`) is tested against made-up answers in the
emulator. It has **not been tried against a real Home Assistant**. The Home Assistant side below is
from its documentation. Tell us what you find.

## What you get

- Up to four entities (a temperature, a door, a power meter), re-read every 15 minutes.
- Drawn by the `readings` widget: a name, a value and a unit per row, and "n/a" for an
  unavailable entity. If a fetch fails it keeps the last values and marks them stale.
- The ready-made **Home** screen in the device's web page (`layouts/screens.json`) is the starting
  point.

## 1. Make a token in Home Assistant

A long-lived access token lets the device read states. In Home Assistant, open your profile, go to
the Security tab, and create a long-lived access token near the bottom. Copy it at once; Home
Assistant shows it only then.

A token can do what its user can do. The OpenTabula source only reads, but anyone who gets the token
could use it for more. A separate Home Assistant user for the display is a sensible precaution.

## 2. Find the entity ids

In Home Assistant: Settings, Devices & services, Entities, or Developer tools, States. An id looks
like `sensor.living_room_temperature` or `binary_sensor.front_door`. The source accepts lower-case
letters, digits and underscores, with one dot.

## 3. Choose the address

- On your local network: `http://homeassistant.local:8123`, or its IP address and port. Plain
  `http://` is allowed here, and **the token then travels unencrypted**: others on your network
  could read it.
- From outside: `https://` with no port (Home Assistant Cloud, or your own reverse proxy with a
  certificate). Do not expose Home Assistant to the internet only for this.

## 4. Set it up on the device

1. Connect to the device (see [the install page](../site/install.html) for Wi-Fi) and open its web
   page, then choose the **Home** screen.
2. In the source's settings, enter the Home Assistant address and up to four entity ids.
3. Enter the token. It is never typed into the scene and never shows again. Either:
   - open the website's [helper page](../site/helper.html) over USB, choose "USB console" and use "A source's secret address
     or token": Source `home`, Setting `token`, the token as the value; or
   - enter it over the device's own access point (middle button, then top), or with the admin
     password.
4. The device fetches within a few minutes. A refused token shows "the token was refused", and a
   wrong address or entity shows "missing" or "n/a" on that row.

(Steps 2 to 3 follow the settings forms described in [app-contract.md](app-contract.md); the exact
screens have not been checked against a real Home Assistant.)

## Try it without a Home Assistant

The emulator fakes the answers, with a made-up token:

```bash
E=rust/emulator/target/release/opentabula-emu
$E fetch layouts/sources/homeassistant.lua --time 2026-11-28T10:40 \
  --set url=https://ha.example.com --set entity1=sensor.living_room_temperature \
  --secret token=abc123 \
  --bearer https://ha.example.com/api/states/sensor.living_room_temperature=abc123 \
  --http https://ha.example.com/api/states/sensor.living_room_temperature=tests/fixtures/homeassistant/temperature.json
$E render layouts/preview/home.json -o /tmp/home.png
```

## Limits

- Four entities per source, and a refresh every 15 minutes. That is deliberate, to keep Wi-Fi use
  low; it is not instant.
- Each refresh wakes the Wi-Fi radio. Battery life with polling is unmeasured: deep sleep on battery
  is new ([sleep.md](sleep.md)).
- Entity states only: no history graphs, no pictures, no Lovelace dashboards. Home Assistant renders
  none of those for polling displays, so OpenTabula draws its own.
- For a value that must appear the moment it changes, Home Assistant can push instead
  (`POST /data/<source>`); that needs server mode and mains power. See
  [opentabula-terminal.md](opentabula-terminal.md).
