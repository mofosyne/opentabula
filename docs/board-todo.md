# For a session with the board

A note from sessions without the board (cloud, no Xtensa toolchain) to a session on the owner's
machine with the board on `/dev/ttyACM0`. Everything below was written without the board: CI
compiles the firmware, nobody has run it. Build and flash with `rust/firmware/flash.sh`. Say in the
commit what was tried on the device and what was not. When something works, move it out of this
file and fix the "not compiled or tried" notes in `docs/app-contract.md` and `docs/plan.md`.

## Try on the device (written, not tried)

1. to 3. **Admin password, `X-Approve`, secret settings, private sources:** tried 2026-12-04 with
   made-up values; results in `docs/app-contract.md`. Fixed: a source given another script or server
   under the same id got the old secrets; now they are disconnected until reconnected. Also fixed:
   a failed connection logged a secret address's host over USB, and approved requests were told to
   hold the button. **To try:** the web secret form by hand (and the relink screen on
   the panel); update a package that has a secret (the approval screen should name it, and it should
   be kept); setting the password and secrets over the access point; `X-Approve` on a package.
4. **`ical.parse` and the `ics` source.** Run `layouts/sources/ics.lua` on the device with a real
   calendar address (never commit it). Compare with the built-in calendar connector. Then decide
   whether to retire the Rust calendar connector in favour of the source.
5. **ROMFS packages:** tried 2026-12-05 (`docs/romfs.md`, "On the device"), from the local
   network with a temporary build, with the file-hash record since removed. ZIP stays the default.
   **Not tried:** a plain ROMFS package on the device, or over the normal `https://` download.
6. **Home Assistant source.** Needs a real instance (local `http://` with a port works since
   2026-12-04, tried only against a stand-in). Check the REST
   answer matches `tests/fixtures/homeassistant/` and the token never shows.
7. **JSON Feed and ntfy** sources against real servers; note any header or size problem.
8. **Ready-made screens** (`layouts/screens.json`): on the board 2026-12-05, by script: the four
   previewed and applied with the admin password (News fetched the sample feed), and a made-up
   calendar address set `calendar_set`, hid the screen without the password, and was removed.
   **To try:** the "Screen" list and calendar form in a browser against the board, over the
   access point, News allowed with the top button, and a real calendar (never commit it).

9. **Deep sleep** ([power.md](boards/seeed-ee04/power.md#not-tried)). Unplug USB with `sleep always` set: does it
   sleep, wake on time and wake on each button (top and bottom refresh, middle opens settings, held
   middle the access point)? Leave it over midnight and with quiet hours set. Then measure the sleep
   current and the charge of a wake, and check the low and empty voltages as the battery runs down.

10. **Sensors and fetch schedule** ([sensors.md](boards/seeed-ee04/sensors.md#to-try-on-the-board)): wakes for a
   reading alone tried on USB power; not on the battery, and with no room sensor. A wake takes about
   1 s, mostly starting up.

11. **Package editor** (`/code`, [app-contract.md](app-contract.md), "Writing a package on the
    device"): tried twice 2026-12-05 on USB power, by script; the page in a browser only against the
    emulator. **Left:** the page in a browser against the board, using the code from the screen;
    physical buttons; a preview with a real calendar set; over the access point; on battery. The two
    misleading replies found then are fixed (tried 2026-12-06). **Also to try, by hand:** hold the
    top button while a second draft replaces the question; nothing should be installed until it is
    pressed again.

12. **Tabs on the device page** (Home, Scenes, Sensors, Code, Settings): looked at on the board
    2026-12-06 in a desktop browser, with the settings window closed and open; phone width only
    against a stand-in. Nothing was saved from the new tabs. **To try:** on a phone, from the QR
    code, saving a setting and applying a screen, and over the access point.

13. **Sources in the package editor.** On the board 2026-12-06, by script with a temporary admin
    password: a preview of a new source and widget ran; an endless loop in `fetch` previewed as
    an error without a restart; the approval screen showed five hosts and a `secret_text` in full
    (the eighth line, "and 2 more", sits close above the rule), and another button declined it.
    **To try:** hold top to install, place it with a widget, enter the secret over the access
    point, watch it fetch; install a changed draft with one more host and check "(new)" and the
    kept-secret line; a copy of `feed`; the `/code` page in a browser against the board.

14. **Data graph in the scene editor** (2026-12-06): viewed on the board in a desktop browser with the
    scene on it (calendar and weather to five widgets). The cases with a source, a source's hosts, an
    unlinked input and an unused source were tried against the emulator only. **To try:** on a phone,
    and with a source added and linked on the board.

15. **Setting up over the access point without the code** (2026-12-27, host tests and a browser against a
    stand-in only). **To try:** after scanning the one QR code, the phone's "Sign in to network" page opens (iPhone and Android) on Wi-Fi and joins a network with
    no code typed; a scene, a location and a calendar set first are there after joining; a wrong Wi-Fi password
    brings the access point back and the phone can rejoin (it now takes one client); on the home network a
    change still needs the code; the status bar shows by default.

16. **Screens tab** (2026-12-27, a browser against a stand-in only). **To try:** the pictures, one after another,
    on the device (how long, and whether the page stays usable); Add, Make home, Show and Remove on the Screens tab; "Copy and
    edit" and save; Show with a schedule set; a calendar set: pictures come without the code and show made-up
    events only.

17. **The device's pages over USB** (2026-12-27, a browser against a stand-in only). **To try:** the helper's
    "The device's pages" with no Wi-Fi set, on Wi-Fi, and with the access point on; how long a page takes; while a
    fetch or a redraw runs; the console commands and sending a package as before (the port is now read by its own
    thread); unplugging in the middle; a change over the network still needs the code.
18. **When the access point closes** (2026-12-27, the rule tested on a PC only). **To try:** with no Wi-Fi set, on a
    computer or charger it stays up past 10 minutes; unplugged, it closes 10 minutes later and the screen says
    "Not set up yet"; holding the middle button for 2 seconds then opens it, also from sleep; on battery with the
    page open on a phone it stays up, for an hour at most; with a scene chosen, that scene comes back with the
    line at the bottom; after joining Wi-Fi both messages go.
19. **Logs over USB** (2026-12-28, not tried on the board). **To try:** after a tap of RESET, the helper's Status; if it
    stays silent, the device's Log tab for lines that start with "usb:" ([device.md](device.md)).
20. **Fire danger, air quality and bin days** (2026-12-28, real answers read in the emulator only). **To try:** the three
    sources over the device's own HTTPS; the street address entered as a secret over USB and over the access point,
    and that it is not in the log; the widgets the day after, with and without Wi-Fi.
21. **Settings menu and reset** (2026-12-28, pictures and logic checked in the emulator and host tests only).
    **To try:** each row; quick presses during a move; ghosting where the mark was; the time a move takes;
    the reset, that nothing is left (`status`, `sensors log`, the package list), how long it takes, and pulling
    the power during it.
22. **Welcome and first setup** (2026-12-29, pictures, host tests and a phone-sized browser against a stand-in
    only). **To try** after a reset: the welcome and its two rows; that it sleeps on battery and a button
    wakes it into the menu; the sample screens and how long each takes; how long opening the access point
    takes now that it looks for networks first; whether a phone's sign-in window runs the steps to the end;
    a wrong Wi-Fi password, then the right one; the same steps over USB; **Skip setup**.
23. **Secrets typed in the editor** (2026-12-29, a browser against a stand-in only). **To try:** a street address
    typed at the bin days source, then Save, over USB and over the access point; unsaved changes after a look at
    another page; the Bins widget in the preview, with and without a day set.

24. **Weather and notices, home screen, fetch first** (2026-12-29, the emulator and host tests only). **To try:** the
    ready-made "Weather and notices" screens with real data; middle button twice (goes home, fetches, closes by
    itself, also when the fetch fails); a button press, then home after 10 minutes, awake and through deep sleep on
    battery; a power cut while away from home; the new partition table: install from the website with
    "erase" on, or `flash.sh erase`; set up, save five screens, add a package, restart; install again without
    erasing and find it all there; the same firmware over Wi-Fi on a board with the older table; a reset. Also **the clean-up of an install without erasing** (`relayout.rs`): from the older
    table, without "erase": the log says "flash: no settings here", then "flash: checked", and set-up works; at the next
    start it says neither. Over a set-up device with the new table: settings, screens and packages stay. Also
    on the Screens tab: adding a screen leaves the display where it is, with one more box in the status bar; Make
    home, with the default screen at home and with another; Remove.
25. **OEM setup** (2026-12-29, host tests, pictures and a browser against a stand-in only). **To try:** save one with
    nothing ticked, and look for "oem: Saved" in the log; reset to it: the screens and the welcome with the name are there,
    Wi-Fi, calendar and location are gone; the phone steps; unplug during the reset and start again; reset to the
    defaults and see the setup still offered; one with a feed address ticked must ask for the top button once on Wi-Fi.
26. **Time and a rough place from the browser** (2026-12-30, host tests, pictures and browsers against a stand-in only).
    **To try:** on an erased device connect the helper: within seconds the welcome says when it was connected and "near" which
    city, and the log "here: thank you"; the same from a phone on its access point; restart it on battery and see the clock
    after a sleep; join Wi-Fi and see the time corrected; set a location, connect again and see it kept ("nothing new").
27. **Finding networks from the pages over USB** (2026-12-30, browsers against a stand-in only). **To try:** helper, the
    device's pages, setup: the networks appear within some seconds; "Find networks" again, also from the Wi-Fi form in the
    settings, once with the device already on Wi-Fi (it must stay connected).
28. **One Bin days source, and the setup over the cable** (2026-12-30, host tests, pictures and browsers against a stand-in
    only). **To try:** the helper's setup from start to end, with the city already chosen; its bin days step both ways;
    a real address at bindays.au against the council's own calendar; Settings, Bin days, with several saved screens; a screen
    saved with bin days before this version (`bin-weeks`), on display and not, whose Bin days source must open in the editor; the mode changed in the editor.
29. **Fetch now on the web pages** (2026-12-31, browsers against a stand-in only). **To try:** on Wi-Fi; with the router's
    internet unplugged; with a wrong Wi-Fi password; over USB. The schedule, now under Screens: a rule that switches screens
    at its time, awake and asleep on battery.
30. **Sensors in the settings menu** (2026-12-31, emulator pictures only). **To try:** both spans with the board's own
    readings, on mains and after a day on battery; the menu's lower rows, whether they read well and still move quickly.
31. **What a bin days address was taken for** (2026-12-31, host tests and a browser against a stand-in only). **To try:** a
    real address under Settings, Bin days: the matched address and next day, against the council's website; one mistyped
    (does bindays.au send similar ones?); "Fetch now" with a calendar set, working and with a wrong link.
32. **The setup over USB joins Wi-Fi at its first step** (2026-12-31, a browser against a stand-in only). **To try:** the helper's
    setup on an erased device: a wrong password, then the right one; the steps after it, while the device is fetching
    (each "Next" must be taken); the bin days step with an address. From a phone it must still join at the end.
33. **The button at the top right without Wi-Fi** (2026-12-31, a browser against a stand-in only). **To try:** skip the setup: it
    says "Finish setup" and opens the setup again, also in the helper; what was set before must stay with "Next" and "Not now".
    After joining it says "Fetch now", and what failed is a link.

34. **What is left to set, in the web pages only** (2026-12-31, a browser against a stand-in and the emulator only; the firmware
    side is compiled by CI, not run). **To try:** add the Victorian "Weather and notices": "Still to set: bin days, fire district" at the top
    of each page; Settings, Fire district, with **two** screens that show fire danger: both change, the one on the display is
    fetched again at once. The same with bin days on two screens (was refused before). In the editor, changing a source that
    another screen has asks whether to change it there too.
35. **Whether a bin address is saved** (2026-12-31, a browser against a stand-in only; the firmware side compiled by CI). **To try:** save
    one: Settings says "Bin days · address saved", the form "An address is saved", also after a restart and with another screen
    on the display; saving with the box left blank keeps it.
36. **Bin names and the air's number under the days** (2026-12-31, emulator only). **To try:** "Household waste" reads "Rubbish"; "AQI 72"
    under each day for about five days, then "AQI -"; it is left out when a day's bins and warnings need the room.

## Build next (needs the board)

0. **Firmware updates** (`docs/updates.md`): upload, rollback and updating from the website
   are built. **To try:** the Firmware box in a browser, over the access point, on battery, a
   build that hangs. **To build:** signing.
1. **Sockets.** A TCP client and server for the Lua host, one module for several users:
   - **OpenDisplay LAN receiver and sender** (`docs/` has no spec copy; read
     <https://opendisplay.org/protocol/standard.html>): TCP port 2446, mDNS `_opendisplay._tcp`,
     frames of a 2-byte little-endian length plus the BLE command blob; image push `0x0070`,
     `0x0071` chunks, `0x0072`, wait for `0x0073`; a 1-bit 800 x 480 frame is 48,000 bytes, MSB
     first, 1 = white. The header `opendisplay_protocol.h` wins over the web pages, which disagree
     on chunk size and timeouts; read it first. The frame decoder and command state machine can be
     host-tested in `rust/core`. Optional AES-128 session encryption comes later.
   - **MQTT** client for a source.
2. **HTTPS serving** from the device (see `docs/plan.md`): measure the RAM and time on the board
   before deciding. It would let the password and secrets travel encrypted.
3. **Settings page form** for the admin password. Secrets have one (shown once a password is set);
   the password is still set only over USB, the access point request or the website's helper page.
4. **The rest of the local address rules** (`docs/app-contract.md`, `http/1`): check the address a
   name resolves to, and warn when one source reaches both the local network and the internet.
5. **CalDAV** needs `PROPFIND` and `REPORT` in `http`.

## Rules that still hold

Privacy first (calendar data never reaches code that can use the network), Lua first, no new
downloads without the owner's approval, the C++ firmware is frozen, work on a branch.
