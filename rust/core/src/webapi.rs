//! The device's HTTP endpoints. The web server registers its routes from this
//! table, and the API document is generated from it, so the two cannot drift.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Endpoint {
    Page,
    Screen,
    Status,
    SlotData,
    Api,
    Devices,
    Editor,
    Widgets,
    SceneData,
    Preview,
    Scene,
    Packages,
    Package,
    ServerMode,
    Location,
    Wifi,
    Calendar,
    Secret,
    Password,
    Name,
}

pub struct Route {
    pub endpoint: Endpoint,
    pub post: bool,
    pub path: &'static str,
    pub content_type: &'static str,
    pub doc: &'static str,
}

pub const ROUTES: [Route; 20] = [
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
        doc: "Network, battery, last update and script result. `screen_version` changes when the screen does.",
    },
    Route {
        endpoint: Endpoint::SlotData,
        post: false,
        path: "/slots.json",
        content_type: "application/json",
        doc: "Every slot with its current value, as `slot(name)` returns it. `{}` when there is no data. With a calendar set, needs the code in `X-Code`.",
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
        doc: "Scene editor: drag the device's widgets onto the 4 x 4 grid, resize them, preview, save (with the code).",
    },
    Route {
        endpoint: Endpoint::Widgets,
        post: false,
        path: "/widgets.json",
        content_type: "application/json",
        doc: "The widgets built into the firmware: `{widgets: [{name, about}], scene, needs_code}`.",
    },
    Route {
        endpoint: Endpoint::SceneData,
        post: false,
        path: "/scene.json",
        content_type: "application/json",
        doc: "The scene on the screen: `{widgets: [{script, at, size}]}`, scripts as `../widgets/NAME.lua`. No widgets means the full-screen layout.",
    },
    Route {
        endpoint: Endpoint::Location,
        post: true,
        path: "/settings/location",
        content_type: "text/plain; charset=utf-8",
        doc: "Fields `latitude` and `longitude` (both, or neither to keep them) and `place` (a label up to 40 bytes; blank keeps it). Saves and fetches a new forecast.",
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
        doc: "Field `url` (an iCalendar `https://` or `webcal://` address), accepted only over the device's own access point; or `remove=1`, accepted from anywhere. The address is never returned.",
    },
    Route {
        endpoint: Endpoint::Secret,
        post: true,
        path: "/settings/secret",
        content_type: "text/plain; charset=utf-8",
        doc: "Fields `id` (a source of the scene), `key` (one of its `secret_site` or `secret_text` settings) and `url` (an `https://` or `webcal://` address, or a token for a `secret_text`), accepted only over the device's own access point; or `remove=1`, accepted from anywhere. The value is never returned and is not in the scene.",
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
        endpoint: Endpoint::Preview,
        post: true,
        path: "/preview",
        content_type: "application/json",
        doc: "Body: a scene as JSON. Draws it with the current data without showing it: `{image (a PNG data URL), ok, status}`. Needs the code only while a calendar is set. Changes nothing.",
    },
    Route {
        endpoint: Endpoint::Scene,
        post: true,
        path: "/settings/scene",
        content_type: "text/plain; charset=utf-8",
        doc: "Body: a scene as JSON, widgets from `/widgets.json` only. Saves it and shows it. `{\"widgets\": []}` goes back to the full-screen layout.",
    },
    Route {
        endpoint: Endpoint::Package,
        post: true,
        path: "/settings/package",
        content_type: "text/plain; charset=utf-8",
        doc: "Fields `action` (`add`, `update` or `remove`), `url` (https, for add) and `id` (for update and remove). The device downloads the package and shows what it asks for; it runs only after the owner holds the top button on the device.",
    },
    Route {
        endpoint: Endpoint::ServerMode,
        post: true,
        path: "/settings/servermode",
        content_type: "text/plain; charset=utf-8",
        doc: "Field `action`: `off` turns server mode off at once; `on` asks, and it turns on only after the owner holds the top button on the device, and only on mains power. While on, the device serves its page apps under `/apps/` and takes `POST /data/<source>`, and does not deep sleep.",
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
        "\n## Changing settings\n\nOnly while the settings page is open on the device (middle button, or its access point page: top button there, or hold the middle one). Send the code shown there in an `X-Code` header, and the fields as `application/x-www-form-urlencoded`. The reply is plain text: 202 accepted, 400 bad field, 401 wrong code, 403 settings page closed or not allowed over this link, 429 too many wrong codes. With an admin password set (`/settings/password`), send it in `X-Code` instead: changes then work with the settings page closed. Add `X-Approve: 1` with the password to answer yes to the question the change makes the device ask (a new address for a source, a package, server mode), in place of holding the top button; only a question that request itself caused is answered, and server mode still needs mains power. Traffic is not encrypted.\n\n| POST | What it does |\n|---|---|\n",
    );
    out.push_str(&table(true));
    out.push('\n');
    out.push_str(layout_api);
    out
}
