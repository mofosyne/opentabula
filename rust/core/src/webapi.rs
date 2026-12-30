//! The device's HTTP endpoints. The web server registers its routes from this
//! table, and the API document is generated from it, so the two cannot drift.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Endpoint {
    Page,
    Screen,
    Status,
    SlotData,
    SensorLog,
    SensorDays,
    Log,
    DataSets,
    FetchNow,
    Api,
    Devices,
    Editor,
    Widgets,
    SceneData,
    Screens,
    Preview,
    Scene,
    Packages,
    Package,
    ServerMode,
    Location,
    Wifi,
    Calendar,
    Secret,
    Secrets,
    Password,
    Name,
    StatusBar,
    HomeAfter,
    HomeScene,
    Oem,
    Here,
    Zones,
    Export,
    Import,
    Firmware,
    Update,
    Code,
    CodeOpen,
    CodePreview,
    CodePackage,
    CodeInstall,
    PackageFile,
    Scenes,
    Schedule,
    Places,
    WorldMap,
    Welcome,
    Networks,
    FindNetworks,
    Welcomed,
}

pub struct Route {
    pub endpoint: Endpoint,
    pub post: bool,
    pub path: &'static str,
    pub content_type: &'static str,
    pub doc: &'static str,
}

pub const ROUTES: [Route; 51] = [
    Route {
        endpoint: Endpoint::Page,
        post: false,
        path: "/",
        content_type: "text/html; charset=utf-8",
        doc: "Web page: the current screen, status and settings.",
    },
    Route {
        endpoint: Endpoint::Screen,
        post: false,
        path: "/screen.png",
        content_type: "image/png",
        doc: "What is on the panel now: 800x480, 1-bit. On the settings page the QR code and access code are blanked. With a calendar set, the main screen is private: send the code in `X-Code` to get it, as it would be drawn now.",
    },
    Route {
        endpoint: Endpoint::Status,
        post: false,
        path: "/status.json",
        content_type: "application/json",
        doc: "Network, battery, last update and script result. `last_update` says how the last run of the sources went (`ok`, or which failed); each source's own is in `sources`. `calendar_set` says whether a calendar address is saved. `screen_version` changes when the screen does. `sleep` is when the device sleeps (`auto`, `always`, `never`), `awake_because` what keeps it awake, `woke` what started it; the wake counts are since the last reset. `quiet` is the hours without Wi-Fi, and `charge` how the battery stands (`fine`, `low`, `empty`). `panel_celsius` is the panel controller's temperature (whole degrees, ± 2 °C), `chip_celsius` the chip's own (not the room's), `room_celsius` and `room_humidity` the room sensor's if there is one; `sensor_every_s` and `calendar_every_s` are the chosen intervals, and `sensor_wakes` counts wakes for a reading alone. `todo` lists what the scene on the screen still needs: `{what}` is `wifi`, `location` (never set), `calendar`, `setting` (a source's blank address, set in the editor; with `id` and `label`) or `secret` (with `id`, `key`, `label` and `token`). `busy` says that a change is still being applied. A sleeping device does not answer.",
    },
    Route {
        endpoint: Endpoint::SlotData,
        post: false,
        path: "/slots.json",
        content_type: "application/json",
        doc: "Every slot with its current value, as `slot(name)` returns it. `{}` when there is no data. With a calendar set, needs the code in `X-Code`.",
    },
    Route {
        endpoint: Endpoint::SensorLog,
        post: false,
        path: "/sensors.csv",
        content_type: "text/csv; charset=utf-8",
        doc: "The sensor log, oldest first: time (UTC, empty if the clock was not set), battery volts, chip temperature, room temperature and humidity if there is a room sensor, why the reading was taken, and how long the device was awake before the sleep it ended, the time since Wi-Fi was on, and the panel controller's temperature (`panel_celsius`, empty in readings from before it was logged).",
    },
    Route {
        endpoint: Endpoint::SensorDays,
        post: false,
        path: "/sensors-daily.csv",
        content_type: "text/csv; charset=utf-8",
        doc: "The daily summary of the sensor log, oldest first, kept for about 15 months: the local date, the temperature's low, high and mean (the room sensor's, else the panel's; empty for days with neither), mean humidity with a room sensor, the last battery reading, and how many wakes. A day is added once it is over, from the readings still in the log.",
    },
    Route {
        endpoint: Endpoint::Log,
        post: false,
        path: "/log.txt",
        content_type: "text/plain; charset=utf-8",
        doc: "The console's last 300 lines, oldest first, each after the seconds since the device started. Kept in memory only: a reset or a sleep empties it. Push keys are not kept.",
    },
    Route {
        endpoint: Endpoint::DataSets,
        post: false,
        path: "/data.json",
        content_type: "application/json",
        doc: "The data sets the scene's sources hold, one per source, and the device's own slots: `{sets: [{id, script, kind, private, locked, fetches, every_s, status, last_try, last_ok, due, bytes, data, hidden, widgets}], builtin: [{name, private, locked, bytes, data}]}`. `data` is what widgets see; `hidden` names the source's own `_` values, without them. `last_try`, `last_ok` and `due` are Unix seconds, null when not known (or the clock is not set); `widgets` are the shown ones that read the set. Private sets (a private source's, the calendar) come `locked`, without their data, unless the code is in `X-Code`; a wrong code is refused.",
    },
    Route {
        endpoint: Endpoint::FetchNow,
        post: true,
        path: "/settings/fetch",
        content_type: "text/plain; charset=utf-8",
        doc: "Body `{source?: ID}`: runs that source now, or every source and the calendar without one. At most once a minute. Needs no code: it fetches only what the scene already fetches.",
    },
    Route {
        endpoint: Endpoint::Api,
        post: false,
        path: "/api.md",
        content_type: "text/markdown; charset=utf-8",
        doc: "This document.",
    },
    Route {
        endpoint: Endpoint::Devices,
        post: false,
        path: "/devices.json",
        content_type: "application/json",
        doc: "Other OpenTabula devices on the network, found over mDNS: a list of `{name, host, ip, place, url}`. A device drops off 3 minutes after it was last heard.",
    },
    Route {
        endpoint: Endpoint::Export,
        post: false,
        path: "/export.json",
        content_type: "application/json",
        doc: "Backup of the device's own data: each source on the screen that serves pages or takes pushes, private values included. Needs the code or password in `X-Code`.",
    },
    Route {
        endpoint: Endpoint::Packages,
        post: false,
        path: "/packages.json",
        content_type: "application/json",
        doc: "The packages on the device: `{id, kind, version, host, hash, loaded, approved, problem}` each. Only the host of the address they came from, not the address.",
    },
    Route {
        endpoint: Endpoint::Editor,
        post: false,
        path: "/editor",
        content_type: "text/html; charset=utf-8",
        doc: "Scene editor: drag the device's widgets onto the 20 x 20 grid, resize them, preview, save (with the code).",
    },
    Route {
        endpoint: Endpoint::Widgets,
        post: false,
        path: "/widgets.json",
        content_type: "application/json",
        doc: "The widgets built into the firmware: `{widgets: [{name, about, min_size, settings, inputs, reads}], sources: [{name, title, provides, hosts, private, push, settings}], builtin, scene, needs_code}`. An input with `optional` can do without data. `reads` is the device data a widget asks for by name in its Lua (found by reading it, so a name built at run time is missed); the editor draws the data graph from it, the links and the sources' hosts.",
    },
    Route {
        endpoint: Endpoint::SceneData,
        post: false,
        path: "/scene.json",
        content_type: "application/json",
        doc: "The scene on the screen: `{widgets: [{script, at, size}]}`, scripts as `../widgets/NAME.lua`. No widgets means the full-screen layout.",
    },
    Route {
        endpoint: Endpoint::Places,
        post: false,
        path: "/places.json",
        content_type: "application/json",
        doc: "For picking a location: `[[country, [[city, latitude, longitude], ...]], ...]`, the capital and largest cities of each country (GeoNames, CC BY 4.0). Sent gzipped.",
    },
    Route {
        endpoint: Endpoint::Zones,
        post: false,
        path: "/zones.json",
        content_type: "application/json",
        doc: "The main place of each time zone, for a rough guess of the location: `{\"Area/Place\": [latitude, longitude], \"Other/Name\": \"Area/Place\"}` (IANA time zone database, public domain). Sent gzipped.",
    },
    Route {
        endpoint: Endpoint::WorldMap,
        post: false,
        path: "/world.svg",
        content_type: "image/svg+xml",
        doc: "A rough world map for picking a location, 360 by 180 units: x is longitude + 180, y is 90 - latitude (Natural Earth). Sent gzipped.",
    },
    Route {
        endpoint: Endpoint::Scenes,
        post: false,
        path: "/scenes.json",
        content_type: "application/json",
        doc: "The saved scenes: `{slot, scenes: [SCENE or null, 5 of them]}`; `slot` is the one shown. A scene posted to `/settings/scene` with `\"slot\": N` (0 to 4) is kept there and shown (with `\"show\": false` too, kept without leaving the scene on the display); without it, it replaces the shown one. No widgets removes slot 1 to 4, and puts slot 0 back to the default scene (Indoors and out). The top and bottom buttons switch between saved scenes.",
    },
    Route {
        endpoint: Endpoint::Schedule,
        post: true,
        path: "/settings/schedule",
        content_type: "text/plain; charset=utf-8",
        doc: "Field `schedule`: rules joined by `;`, each `DAYS HH:MM SCENE` (days 1 Monday to 7 Sunday, scene 1 to 5), 8 at most; empty removes them. The scene stays until the next rule, and a button press holds until then. Read back as `schedule` in `status.json`.",
    },
    Route {
        endpoint: Endpoint::Screens,
        post: false,
        path: "/screens.json",
        content_type: "application/json",
        doc: "The ready-made screens the page offers: `[{id, name, about, needs, scene}]`. A `scene` goes to `/preview` or `/settings/scene` as it is; `needs` lists what the owner still has to give: `location`, `calendar`, `feed` (the address of the source `news`), `home assistant` (the source `home`), `ntfy` (the source `house`) or `server mode`.",
    },
    Route {
        endpoint: Endpoint::Location,
        post: true,
        path: "/settings/location",
        content_type: "text/plain; charset=utf-8",
        doc: "Fields `latitude` and `longitude` (both, or neither to keep them) and `place` (a label up to 40 bytes; blank keeps it). Saves it, and sources given the device's location (the forecast) fetch again for it.",
    },
    Route {
        endpoint: Endpoint::Wifi,
        post: true,
        path: "/settings/wifi",
        content_type: "text/plain; charset=utf-8",
        doc: "Fields `ssid`, `password` (empty for an open network). Tries the network and saves it only if it can join.",
    },
    Route {
        endpoint: Endpoint::Calendar,
        post: true,
        path: "/settings/calendar",
        content_type: "text/plain; charset=utf-8",
        doc: "Field `url` (an iCalendar `https://` or `webcal://` address), accepted only over the device's own access point; or `remove=1`, accepted from anywhere; or `keep=1` (or `0`), accepted from anywhere: keep the calendar's events in flash so they outlast a reset or power cut (off by default; anyone with the board and a USB cable could read them), or stop and erase them. Read back as `calendar_keep` in `status.json`. The address is never returned.",
    },
    Route {
        endpoint: Endpoint::Secret,
        post: true,
        path: "/settings/secret",
        content_type: "text/plain; charset=utf-8",
        doc: "Fields `id` (a source of the scene), `key` (one of its `secret_site` or `secret_text` settings) and `url` (an `https://` or `webcal://` address, an `http://` one on the local network, or a token for a `secret_text`), accepted only over the device's own access point; or `remove=1`, accepted from anywhere; or `relink=1`, which asks on the device to give a saved, disconnected secret to the source as it is now (top button held, or the password with `X-Approve: 1`). The value is never returned and is not in the scene.",
    },
    Route {
        endpoint: Endpoint::Secrets,
        post: false,
        path: "/secrets.json",
        content_type: "application/json",
        doc: "For the secret form, never any value: `{settings: [{id, key, label, token, set, reuse}], saved: [{id, key, entered_for}]}`. `settings` are the secret settings of the scene's sources; `reuse` says what a saved secret that could be reused was entered for. `saved` are those no source gets at present. Needs the code or password in `X-Code`.",
    },
    Route {
        endpoint: Endpoint::Password,
        post: true,
        path: "/settings/password",
        content_type: "text/plain; charset=utf-8",
        doc: "Field `password` (8 to 64 characters), the optional admin password: send it in `X-Code` instead of the code on the screen, from anywhere on the network. Setting it is accepted over the device's own access point, or while using the current password; `remove=1` removes it. Plain HTTP: use it only on a network you trust. Never returned.",
    },
    Route {
        endpoint: Endpoint::Name,
        post: true,
        path: "/settings/name",
        content_type: "text/plain; charset=utf-8",
        doc: "Field `name`: the device's chosen name, so it also answers to `<name>.local` (1 to 63 letters, digits and hyphens; not `opentabula`). Empty removes it. Its own `opentabula-XXXX.local` always answers too. `status.json` says whether the name is in use: `name_state`.",
    },
    Route {
        endpoint: Endpoint::Welcome,
        post: false,
        path: "/welcome",
        content_type: "text/html; charset=utf-8",
        doc: "The first setup, one question at a time. `/` leads there over the device's own access point while no Wi-Fi is set.",
    },
    Route {
        endpoint: Endpoint::Networks,
        post: false,
        path: "/networks.json",
        content_type: "application/json",
        doc: "The Wi-Fi networks last looked for, strongest first: `[{name, signal, open}]`. Only over the device's own access point and over USB, as they tell where the device is.",
    },
    Route {
        endpoint: Endpoint::FindNetworks,
        post: true,
        path: "/settings/networks",
        content_type: "text/plain; charset=utf-8",
        doc: "Looks for Wi-Fi networks, a few seconds; `/networks.json` has them once `busy` in `status.json` is false. No fields. The device also looks just before it opens its own access point, and cannot while that is open: the earlier list stays.",
    },
    Route {
        endpoint: Endpoint::Welcomed,
        post: true,
        path: "/settings/welcome",
        content_type: "text/plain; charset=utf-8",
        doc: "Skips the first setup: the device shows sample screens in place of its welcome until something is set. No fields.",
    },
    Route {
        endpoint: Endpoint::StatusBar,
        post: true,
        path: "/settings/status-bar",
        content_type: "text/plain; charset=utf-8",
        doc: "Field `mode`: when the status bar shows across the bottom row of the screen, over the scene: `press` (for a while after a button press on the main screen), `always` (the default), or `off`. A low or empty battery says so there whatever the mode. Read back as `status_bar` in `status.json`.",
    },
    Route {
        endpoint: Endpoint::HomeAfter,
        post: true,
        path: "/settings/home-after",
        content_type: "text/plain; charset=utf-8",
        doc: "Field `mode`: how long after a press of the top or bottom button the home screen (scene 1, or the one the schedule has put up) comes back by itself: `10` (minutes, the default), `60`, or `never`. Read back as `home_after` in `status.json`.",
    },
    Route {
        endpoint: Endpoint::Here,
        post: true,
        path: "/settings/here",
        content_type: "text/plain; charset=utf-8",
        doc: "What a browser knows by itself, so that a new device shows something at once. Fields: `time` (seconds since 1970), `offset` (seconds east of UTC), `zone` (such as `Australia/Melbourne`), and as a rough guess `latitude`, `longitude` and `place`. Each is used only while the device has nothing better: the internet's time, a forecast's time zone and a location someone chose always win. A guess shows as \"near PLACE\", and as `location_guess` in `status.json` until someone confirms it (`/settings/location` with `mode` `right`) or sets a location.",
    },
    Route {
        endpoint: Endpoint::HomeScene,
        post: true,
        path: "/settings/home-scene",
        content_type: "text/plain; charset=utf-8",
        doc: "Field `mode`: `2` to `5`, the saved scene to make the home screen. It changes places with scene 1 and is shown. The numbers in a schedule stay as they are.",
    },
    Route {
        endpoint: Endpoint::Oem,
        post: true,
        path: "/settings/oem",
        content_type: "text/plain; charset=utf-8",
        doc: "Saves the screens and settings as the OEM setup, which a reset leaves in place and can start from. Fields: `by` (who made it, up to 40 bytes) and `message` (up to 160), both shown on the welcome; `location` `1` to include the position; `details` `1` to include what was typed into the screens (bin days, a fire district, feed addresses). Wi-Fi, the calendar address, secrets and passwords are never in it, and a screen with a package is refused. `action` `remove` removes it. Read back as `oem` and `oem_note` in `status.json`. The reset itself is only on the device.",
    },
    Route {
        endpoint: Endpoint::Preview,
        post: true,
        path: "/preview",
        content_type: "application/json",
        doc: "Body: a scene as JSON. Draws it with the current data without showing it: `{image (a PNG data URL), ok, status, clock, sampled}`; `clock` is true when it shows the time of day, so the device redraws it every minute plugged in, every 3 minutes or less often on battery. With `\"sample\": true` in it (the editor's widget list and ready-made screens), everything is made up: sources, calendar, sensors and clock. `\"sample\": \"auto\"` does that only while the clock is not set, before the device was ever online; `sampled` says whether it did. Needs the code only while a calendar is set, and never for a sampled picture. Changes nothing.",
    },
    Route {
        endpoint: Endpoint::Scene,
        post: true,
        path: "/settings/scene",
        content_type: "text/plain; charset=utf-8",
        doc: "Body: a scene as JSON, widgets from `/widgets.json` only. Saves it and shows it. `{\"widgets\": []}` goes back to the full-screen layout.",
    },
    Route {
        endpoint: Endpoint::Import,
        post: true,
        path: "/settings/import",
        content_type: "text/plain; charset=utf-8",
        doc: "Body: a file from `/export.json` (JSON). Replaces the data of the matching sources: the same id and kind, else the only source of that kind. All or nothing.",
    },
    Route {
        endpoint: Endpoint::Firmware,
        post: true,
        path: "/settings/firmware",
        content_type: "text/plain; charset=utf-8",
        doc: "Body: a firmware app image (`firmware.bin`), as it is, with `Content-Length`. It is written to the unused app slot and checked; it starts only after the owner holds the top button on the device (`X-Approve` does not do for an unsigned image). New firmware that does not start properly gives way to the previous one at the next restart. Needs mains power or enough battery.",
    },
    Route {
        endpoint: Endpoint::Update,
        post: true,
        path: "/settings/update",
        content_type: "text/plain; charset=utf-8",
        doc: "Field `action`: `check` asks the project's website (over `https://`) which firmware it publishes; `install` also downloads it into the unused slot, to be allowed with the top button as an upload is. The device contacts the website only when asked, and the site then sees its IP address. The outcome is in `status.json`: `firmware_note`.",
    },
    Route {
        endpoint: Endpoint::Package,
        post: true,
        path: "/settings/package",
        content_type: "text/plain; charset=utf-8",
        doc: "Fields `action` (`add`, `update`, `remove`, `unload` or `load`), `url` (https, for add) and `id` (for the others). Unload deletes the file and keeps the approval and saved data; load downloads it again and takes only the approved file. The device downloads the package and shows what it asks for; it runs only after the owner holds the top button on the device.",
    },
    Route {
        endpoint: Endpoint::PackageFile,
        post: true,
        path: "/settings/package/file",
        content_type: "text/plain; charset=utf-8",
        doc: "Body: a package ZIP file. The device checks it and shows what it asks for; it runs only after the owner holds the top button (`X-Approve` does not do). Like a package written on the device, it has no address to load or update it from.",
    },
    Route {
        endpoint: Endpoint::ServerMode,
        post: true,
        path: "/settings/servermode",
        content_type: "text/plain; charset=utf-8",
        doc: "Field `action`: `off` turns server mode off at once; `on` asks, and it turns on only after the owner holds the top button on the device, and only on mains power. While on, the device serves its page apps under `/apps/` and takes `POST /data/<source>`, and does not deep sleep.",
    },
    Route {
        endpoint: Endpoint::Code,
        post: false,
        path: "/code",
        content_type: "text/html; charset=utf-8",
        doc: "Package editor: write a package (`manifest.json` and Lua: a source that fetches, a widget that draws, or both), preview it, download it or install it.",
    },
    Route {
        endpoint: Endpoint::CodeOpen,
        post: true,
        path: "/code/open",
        content_type: "application/json",
        doc: "Body `{}`: `{widgets, sources, packages}`, what can be opened. `{\"widget\": NAME}` or `{\"source\": NAME}` (a built-in one, copied as a new package) or `{\"package\": ID}` (installed): `{files: {NAME: TEXT}}`. Needs no code. Changes nothing.",
    },
    Route {
        endpoint: Endpoint::CodePreview,
        post: true,
        path: "/code/preview",
        content_type: "application/json",
        doc: "Body `{files: {NAME: TEXT}, source?: {settings?, secrets?, http?: {URL: BODY or {status?, headers?, body?}}, data?}, size?: [columns, rows], settings?: {}, data?: {INPUT: DATA SET}}`: tries the draft without keeping it. A source is run with its requests answered from `source.http`: it never uses the network, and sees only the secrets and starting data set sent here. A widget is then drawn; the calendar it sees is made up. `{ok, status, log, id, version, permissions, hash}`, with `source: {ok, status, log, requests, data}` for a source and `image`, `box`, `inputs` for a widget. `log` is what each half printed, by half (`source`, `widget`); `inputs` each slot the widget read, with what it got (the made-up calendar, never the real one). Needs no code. Changes nothing.",
    },
    Route {
        endpoint: Endpoint::CodePackage,
        post: true,
        path: "/code/package",
        content_type: "application/zip",
        doc: "Body `{files: {NAME: TEXT}}`: the package as a ZIP, the same bytes installing it would keep. Needs no code. Changes nothing.",
    },
    Route {
        endpoint: Endpoint::CodeInstall,
        post: true,
        path: "/settings/code",
        content_type: "text/plain; charset=utf-8",
        doc: "Body `{files: {NAME: TEXT}}`: asks to keep this package: a source that fetches, a widget or both. It runs only after the owner holds the top button on the device (`X-Approve` does not do), and the panel shows every address it sends to. Refused: sources with pages or pushes, libraries, more than the panel can show, and (409) exactly the file already installed.",
    },
];

/// HTTP endpoints, followed by the layout host's own document.
pub fn api_document(layout_api: &str) -> String {
    let table = |post: bool| -> String {
        ROUTES.iter().filter(|r| r.post == post).map(|r| format!("| `{}` | {} |\n", r.path, r.doc)).collect()
    };
    let mut out = String::from(
        "# HTTP API\n\nGenerated from the route table in `rust/core/src/webapi.rs` by `opentabula-emu api`. Do not edit.\n\nReading is open to anyone on the same network, except what is marked private below.\n\n| GET | Returns |\n|---|---|\n",
    );
    out.push_str(&table(false));
    out.push_str(
        "\n## Changing settings\n\nOnly while the settings page is open on the device (middle button), or its access point page (hold the middle button). Send the code shown there in an `X-Code` header, and the fields as `application/x-www-form-urlencoded`. The reply is plain text: 202 accepted, 400 bad field, 401 wrong code, 403 settings page closed or not allowed over this link, 429 too many wrong codes. Over the device's own access point, opened by its own address or `.local` name, and over USB through the website's helper, nothing needs a code: send `X-Code: setup` (`setup` is true in `status.json` then). With an admin password set (`/settings/password`), send it in `X-Code` instead: changes then work with the settings page closed. Add `X-Approve: 1` with the password to answer yes to the question the change makes the device ask (a new address for a source, a package, server mode), in place of holding the top button; only a question that request itself caused is answered, and server mode still needs mains power. Traffic is not encrypted.\n\n| POST | What it does |\n|---|---|\n",
    );
    out.push_str(&table(true));
    out.push('\n');
    out.push_str(layout_api);
    out
}

/// The device page (`firmware/web/index.html`) holds the header every page shares, between
/// `<!--header-->` and `<!--/header-->`. The editor and code pages have `<!--header-->` where
/// it goes; `current` is the address of the link that names this page.
pub fn with_header(page: &str, index: &str, current: &str) -> String {
    const START: &str = "<!--header-->";
    let header = index.split_once(START).and_then(|(_, rest)| rest.split_once("<!--/header-->")).map_or("", |(h, _)| h);
    let link = format!("href=\"{current}\"");
    let marked = header.replacen(&link, &format!("{link} aria-current=\"page\""), 1);
    page.replacen(START, &marked, 1)
}
