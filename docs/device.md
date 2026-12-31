# Using the device

## First start

A new device, or one after a reset, shows a welcome with two choices:

- **Set up from a phone** starts the [access point](#access-point). The phone then asks one question at a
  time: Wi-Fi (picked from the networks in reach), location, a screen, and what that screen still needs,
  such as [bin days](#bin-days) or a calendar address. Each can be left with "Not now", and **Skip setup** leaves for the normal pages.
  Wi-Fi is sent last, because joining it closes the access point.
- **Look around first** shows the ready-made screens with made-up data, marked "Sample data" at the bottom.
  The top and bottom buttons go through them. Set up whenever you like: hold the middle button for 2 seconds.

As soon as a phone or computer opens the setup (over the access point, or the helper page over USB), its browser tells the
device the time, its time zone and, from that, roughly where it is: the zone's main place, looked up in a list the page
brings along. No other service is asked. The welcome shows it at once, so the device has a clock before it has Wi-Fi.
All of it gives way to something better: the internet's time once online, the time zone of a forecast, a location someone
chose. Until then the place is shown as "near Melbourne", and once on Wi-Fi the forecast is fetched for that position, which
the weather service then sees; the device's page asks whether the guess is right. Without power the time is lost, and
without a forecast the change to or from daylight saving is not known. Fire danger never uses a guess: it waits until a
district is chosen.

On battery the device sleeps under the welcome, which stays on the screen; any button wakes it. What a chosen
screen still needs is listed at the top of every page of the device, after "Still to set", each a link to where it is
set. The display itself does not ask: a widget only says that it has no data. The same
questions come over a USB cable: connect on the website's helper page, and a device without Wi-Fi asks them.

## Fire district

For fire danger and total fire bans in Victoria, Australia: **Settings, Fire district**, or the setup if the chosen screen
shows them. It goes for every screen that shows fire danger. The CFA's
[list of districts](https://www.cfa.vic.gov.au/warnings-restrictions/find-your-fire-district) says which councils are in
which. **Until one is chosen, the calendar widgets say nothing of fire danger**, which is not the same as no ban.

## Bin days

A screen that shows bin days needs them once, in the setup or later under Settings, Bin days (for all your screens), or at
the Bin days source in the editor. There are two ways:

- **Look up my address** (Australia): the device sends the address to <https://bindays.au> each time it looks, twice a day.
  That service passes it on to OpenStreetMap's address search and to your council. The address is kept as a secret, not in
  the screen. Not every council is covered. Once the device has looked, the page shows which address and council it was
  taken for, or similar addresses to choose from. Compare the next bin day once with your council's website or your usual
  day: a wrong address gives believable dates too.
- **Type them in**: the collection day, what goes out every week, and which bins take turns. Nothing is sent, and the
  device lets the source contact nobody. A collection moved for a public holiday is not known.

## Buttons and the settings menu

A short press of the middle button opens the settings menu, with a QR code for the web page
beside it. Under the code is the same address to type: the IP address, and this device's own name
(such as `opentabula-1a2b.local`, or the name you chose). In the menu the top button moves up, the
bottom button moves down and the middle button chooses:

| Row | What it does |
|---|---|
| Fetch now | Goes to the home screen and fetches its data (at most once a minute). When that is done, the menu closes by itself after a few seconds |
| Set up from a phone | Starts the [access point](#access-point) |
| Update firmware | Asks the project's website for newer firmware, downloads it, and installs it once you hold the top button |
| Device details | IP address, name, Wi-Fi, signal, location, last update, battery, firmware version |
| Sensors | Graphs of the temperature, the battery and, with a room sensor, the humidity: the last 2 days, or with the top or bottom button the last 30 |
| Reset... | Opens the [reset page](#reset) |
| Close | Back to your screen |

"Fetch now" is the first row, so pressing the middle button twice goes home and fetches. Without a saved
network the menu opens on "Set up from a phone".

The device's web page has the same **Fetch now** at the top right. It is also the test of the Wi-Fi: it says whether the
device got online, how strong the signal is, and which sources did not answer and why (at most once a minute).

The top and bottom buttons go through your saved screens, five at most, with home in the middle:
4, 5, **1 (home)**, 2, 3. The boxes in the status bar show where you are. After 10 minutes the home screen
comes back by itself; choose an hour or never under Settings, Buttons. Home is screen 1, or the one the
schedule has put up. A screen chosen on the web page stays until a button is used.

Each move takes about a second. Several quick presses are taken together.
Holding the middle button for 2 seconds starts the access point from any screen but the reset page.

### Reset

"Reset to OpenTabula defaults" erases everything saved on the device: Wi-Fi, location, screens,
calendar, addresses, passwords, packages, fetched data, sensor readings and any crash report. The
firmware stays. It cannot be undone. The page opens on "Cancel"; to reset, press the bottom button
once, then hold the middle one for 2 seconds. The device restarts, erases, and shows the
[welcome](#first-start) as when new. If the power goes meanwhile, the next start does it again from the beginning.
Left alone for a minute, the page goes back to the menu. There is deliberately no web page for a
reset. While new firmware is on trial or an update is under way, a reset is refused.

### OEM setup

For preparing a display for someone else. On the device's page, Settings, "OEM setup" keeps a copy of your
screens (and their order), the schedule, the status bar and button settings, and when the device sleeps, fetches and
logs. It lies in a part of the flash that a reset leaves alone.

- **Never in it:** Wi-Fi, the calendar address, tokens and other secrets, the admin password, the device's name,
  allowed addresses.
- **Only when ticked:** the location; and what was typed into the screens (bin days, a fire district, feed addresses,
  titles). A source's name in the scene is kept, so do not put anything private in one.
- **Not yet:** packages. A screen that uses one is refused.

While you prepare it, the device can be on your own Wi-Fi, so that everything can be tried with real data: the reset
below erases it. Bin days by address can be tried with yours, but the new owner types in their own.

To hand the device over, open Settings, Reset on it: with an OEM setup there is a second row, "Reset to the setup by
...". Mark it and hold the middle button for 2 seconds. Everything of yours is erased and the welcome shows who
prepared the device and their message. The phone steps then ask only for Wi-Fi and what the screens still need. Once on
its own Wi-Fi, the device asks its new owner to allow any addresses typed into the screens.

"Reset to OpenTabula defaults" ignores the OEM setup but leaves it there. Installing over USB with "erase" removes it,
as does "Remove it" on the web page. Anyone with the board can read it from the flash. A device still on the flash layout
from before 29 December 2026 has no room for one.

If no update succeeds for 2 hours, a bar across the top of the weather screen
says it is out of date and when it was last updated.

## Web interface

Once on Wi-Fi, the board serves `http://opentabula.local/`. A bar at the top leads to **Home**
(the image currently on the panel and the device status), **Screens** (your screens, up to
five, in the order of the buttons: add a ready-made one, choose the home screen, or copy one to change it), **Editor** (the scene editor),
**Sensors**, **Code** (the package editor, Rust firmware only) and **Settings**. Changing anything
needs the settings page open on the device (middle button) or the admin password; over the device's own
[access point](#access-point) it needs neither. The same is available to programs and LLMs,
described at `/api.md` (also [api.md](api.md)):

| Path | Returns |
|---|---|
| `/screen.png` | What is on the panel now |
| `/status.json` | Network, battery, last update, script result |
| `/slots.json` | The data the layout script can read |

Reading needs no password: **anyone on the same network can see the screen and
status**. The access code is blanked from the web copy of the screen.

### Changing settings

Open the settings page with the middle button, then scan its QR code, or type the
address and the code shown. The location and Wi-Fi network can be changed there.
For the location, type coordinates or paste them from a maps app.
A new network is saved only if the board can join it; otherwise it goes back to
the old one. Leaving the settings page ends the code, and ten wrong codes lock it
until the page is reopened. The web page is plain HTTP, so **a Wi-Fi password
sent from it is readable by others on the current network**; use
`tools/set_wifi.py` over USB if that matters.

## Firmware updates

With the Rust firmware, the settings page takes a new app image (`firmware.bin`), or
fetches the one the project website publishes when you ask it to. Neither is signed yet, so it is installed only when you hold the top button on the device, and if it does
not start properly the device goes back to the one before. A board flashed before 2026-12-05
needs one more USB flash first ([updates.md](updates.md)). USB flashing always works.

## Access point

For setup without USB, or away from a known network. The panel shows a QR
code that joins the board's own Wi-Fi (a new name and password each time). A Wi-Fi QR code cannot
also open a page, but the phone's own check for internet is sent to the settings page, so most phones
offer to open it ("Sign in to network"). If not, go to the address on the panel (`http://192.168.71.1/` on the board, 2026-12-27). It starts by itself when no network has been set.

**Nothing needs a code there:** joining already took the password shown on the panel, the device is on
no other network meanwhile, and one phone or computer can join at a time. Wi-Fi is all that has to be
filled in. A scene, the location, a calendar or a source's secrets can be set first, without any network; do
those before Wi-Fi, because joining closes the access point. What needs the internet (a package by address,
firmware from the website) waits until then. Whoever
joins can therefore also see private data, such as the calendar, and set the admin password. Built 2026-12-27, not yet tried on the board.

The weather does not update while it is on. It closes with the middle button, or when a new network has
been joined. It also closes by itself:

- **No network set yet, on power:** it stays open until one is. A charger that the device cannot tell from
  the battery counts as battery ([docs/sleep.md](sleep.md)).
- **Otherwise** after 10 minutes unused. A change or a preview counts as use, and so does a page of the device
  open on the phone, but that alone for an hour at most.

Closed with no network set, the screen says "Not set up yet" and how to start again: hold the middle button
for 2 seconds. A scene that was already chosen stays, with a line at the bottom instead, as some work without
Wi-Fi. Built 2026-12-27, not yet tried on the board.

## Over USB

The website's helper (<https://mofosyne.github.io/opentabula/helper.html>, Chrome or Edge on a desktop) can show
the device's own pages over the USB cable: choose "The device's pages", then connect; its other modes are the quick
setup (a few questions, for a new device) and the USB console (direct commands and the log). It needs no Wi-Fi and no code, like the
USB console. A service worker on the helper's page takes each request the pages make and sends it as console
lines; the device asks its own web server and sends the answer back in checked parts
(`rust/core/src/tunnel.rs` describes the lines). Nothing of it goes to the website. Not over USB: the pages of
installed packages, which would run beside the helper's USB connection and could press the approval button; and
firmware uploads (512 KB at most), for which there is the installer. Built 2026-12-27, tried in a browser against a
stand-in (`tools/test-tunnel.js`), not yet on the board.

If the device does not answer over USB, its **Log** tab (over Wi-Fi) tells which way is broken: "usb: heard from a
computer" means the computer's lines arrive, "usb: the computer does not read" or "usb: output had stopped" that the
answers did not leave. None of these: nothing arrives. The e-paper keeps its picture in download mode, so a screen that
looks right does not mean that the firmware runs.

## When the installer fails

The [installer page](https://mofosyne.github.io/opentabula/install.html) has a **Debug log**: what the flashing
tool said and each opening and closing of the USB port, to copy or save. It has no passwords, but it has the
board's MAC address. "The port is already open" meant that the same page still held the port, from its setup
section or a failed install; the page now gives it back (`tools/test-port.js`).

"Failed to set control signals" (Chrome) or "Failed to set signals" (Firefox), seen on 2026-12-27 with a long
cable and not with a very short one: the computer could not restart the board into download mode. The installer now goes on without, which works
only if the board is already in that mode: hold **BOOT**, tap **RESET**, release **BOOT**, connect again, and tap
**RESET** once it is installed. Not yet tried on the board.

## Known gaps

- Deep sleep is new; battery life in normal use is not measured ([sleep.md](sleep.md)).
- The access point does not start by itself when the saved network is missing:
  hold the middle button for 2 seconds (or choose "Set up from a phone" in the settings menu).
- A phone's location cannot be read by the page: browsers allow that only over
  HTTPS.
- The settings page, and its code, stay valid until you leave it.
- The web server does not limit request sizes, so a device on the same network
  can disrupt it.
- The Wi-Fi password is stored unencrypted on the device.
- A script is limited in memory, instructions and time, but one long call inside
  Lua's own C code (such as a pathological string pattern) is not interrupted.
