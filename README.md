# OpenTabula

Open firmware for the Seeed TRMNL 7.5" (OG) DIY Kit, an 800 × 480 e-paper display. It fetches the
weather, a calendar or a feed itself and draws them with Lua widgets. No server, cloud or account.

![An OpenTabula display on a wall showing the date, the weather now, a graph of the temperature inside and six days of forecast](site/photo.jpg)

**Status: early, and subject to change.** Screens, settings and saved data can change or stop working with any update. If you
rely on it and want it kept stable, [open an issue](https://github.com/mofosyne/opentabula/issues/new?title=Please%20keep%20this%20stable)
and say so; until someone does, it keeps changing. Tried on one board. Battery life in normal use is not yet measured.

## Install

Use the [web installer](https://mofosyne.github.io/opentabula/install.html) in Chrome or Edge, with
the board on USB. It can also set up Wi-Fi, your location and a screen. If the device is asleep,
press its middle button first.

## Screens

Pick one on the device's web page (`http://opentabula.local/`), or place widgets yourself in its
editor. Drawn with made-up data:

| Indoors and out (default) | Weather |
|---|---|
| ![Indoors and out: the date, the weather now and for the week, and the temperature inside](docs/screens/indoors.png) | ![Weather screen](docs/screens/weather.png) |
| **Home** | **Agenda** |
| ![Home screen: calendar and weather](docs/screens/home.png) | ![Calendar screen: mostly calendar](docs/screens/agenda.png) |

More, and every widget: [the website](https://mofosyne.github.io/opentabula/).

## Buttons

- **Middle:** opens the settings page, with its address and a QR code. Hold it for the device's own
  Wi-Fi, for setup away from your network.
- **Top and bottom:** switch between saved screens.

Changing settings from the web needs the settings page open, or an admin password. Anyone on your
network can see the screen and status. More: [docs/device.md](docs/device.md).

## Is this for you?

It suits a display that looks after itself on your Wi-Fi. It fetches on a schedule (the forecast
every 30 minutes to 3 hours, by screen), so changes are not instant. It can read entity states from
[Home Assistant](docs/home-assistant.md) without an add-on.

If you want pictures pushed to a battery display the moment something changes,
[OpenDisplay](https://opendisplay.org/) may suit you better ([on this board](docs/boards/seeed-ee04/opendisplay.md)).

## More

- [Using the device](docs/device.md): web interface, settings, updates, known gaps
- [The board](docs/boards/seeed-ee04/README.md): pins, schematic, and how to modify it
- [Building from source](docs/building.md), and the emulator for layouts without a board
- [Widgets and layouts](layouts/README.md), [API](docs/api.md), [design notes](docs/CONTEXT.md)

## Licence

GPL-3.0-or-later: see [LICENSE](LICENSE). Third-party material: [docs/licenses.md](docs/licenses.md).
To help, see [CONTRIBUTING.md](CONTRIBUTING.md).
