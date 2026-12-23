# Installing OpenDisplay firmware on the TRMNL 7.5" kit

This is **not OpenTabula**. It replaces OpenTabula on the board with
[OpenDisplay](https://opendisplay.org/) firmware, so that Home Assistant (or another sender) pushes
finished pictures over Bluetooth. Choose it if you want a display that something else draws on.
Choose OpenTabula if you want the display to look after itself (Wi-Fi, Lua widgets, no hub).
To keep OpenTabula and still feed it from Home Assistant, see
[opentabula-terminal.md](../../opentabula-terminal.md) instead.

**Status: not tried on this board.** The board and panel choices below come from the owner's reading
of the OpenDisplay setup page. The steps for Home Assistant come from its documentation. Nobody has
yet flashed the kit and watched it work. Tell us what you find.

## What you need

- The kit: XIAO ePaper Display Board with XIAO ESP32-S3 Plus, 7.5" mono panel, 800 x 480
  (see [the board](README.md)).
- Chrome or Edge on a computer with a USB cable (the OpenDisplay tools use the browser's USB and
  Bluetooth access).
- For Home Assistant: version 2026.4 or later (the Home Assistant pages now also ask for 2026.12.2 or
  later, for a security fix), and a Bluetooth adapter or an
  [ESPHome Bluetooth proxy](https://esphome.io/components/bluetooth_proxy/) that supports active
  connections. Home Assistant's page says Shelly proxies cannot upload images.

## 1. Install OpenDisplay

1. Open the [setup page](https://opendisplay.org/firmware/toolbox/index.html?mode=setup).
2. The kit has no ready-made entry. Choose **Something else / building your own**, then:
   - Driver board: **Seeed XIAO ePaper Driver Board ESP32-S3**
   - Display: **7.5'' Monochrome (800x480)**
3. If asked, put the board in the bootloader (hold BOOT on the XIAO module while pressing RESET).
4. Click the USB install button and pick the board's serial port.
5. The page offers to save your current settings first. OpenTabula's settings are separate, so this
   only matters if you already ran OpenDisplay.

To go back, use the [OpenTabula installer](https://mofosyne.github.io/opentabula/).

Not confirmed: that the panel draws correctly (our panel controller is the UC8179, see
[the panel](panel.md)), and that the toolbox's ESP32-S3 entry works with Home Assistant's Bluetooth
integration. Seeed's own wiki documents only nRF52840 boards for OpenDisplay.

## 2. Add it to Home Assistant

1. Power the board and keep it within Bluetooth range of the adapter or proxy.
2. Settings, Devices & services. The display should appear as discovered: click Add. If not, Add
   Integration and search "OpenDisplay".
3. If the device uses encryption, Home Assistant asks for a 32-character hex key. The device shows it
   at startup, and its QR code opens a page with the key. Keep that key private.

## 3. Send a picture

Put a PNG in Home Assistant's local media folder, then call the action:

```yaml
action: opendisplay.upload_image
data:
  device_id: "<your device id>"
  image:
    media_content_id: "media-source://media_source/local/daily.png"
    media_content_type: "image/png"
  fit_mode: contain
  dither_mode: burkes
```

Home Assistant resizes and dithers the picture to the panel. Options (from the
[action page](https://www.home-assistant.io/actions/opendisplay.upload_image/)): `rotation` (0, 90,
180, 270), `dither_mode`, `refresh_mode` (`full` clears ghosting; `fast` is not supported on every
display), `fit_mode` (`contain`, `cover`, `stretch`, `crop`) and `tone_compression`.

For a 800 x 480 black and white panel, `dither_mode: none` suits text and line art; the default
`burkes` suits photos. This is a suggestion, not tested here.

An automation can send a new picture on a time or sun trigger. A new upload cancels one still in
progress. Bluetooth range is short.

## Limits

- No Wi-Fi display transport is described in the Home Assistant or Seeed pages. Updates arrive over
  Bluetooth. (The OpenDisplay setup page has a "Send images over Wi-Fi" option; we have not looked at
  what it does.)
- You lose OpenTabula's widgets, scenes and connectors while OpenDisplay is installed.
- Where the media folder sits on disk is not stated by the Home Assistant pages. It is usually
  `/config/media`; check yours.

## Sources

- [Home Assistant: OpenDisplay](https://www.home-assistant.io/integrations/opendisplay/)
- [Action: opendisplay.upload_image](https://www.home-assistant.io/actions/opendisplay.upload_image/)
- [Seeed wiki: OpenDisplay](https://wiki.seeedstudio.com/EN04_opendisplay/)
- [OpenDisplay toolbox](https://opendisplay.org/firmware/toolbox/index.html)
