//! The web server: routes come from `opentabula_core::webapi::ROUTES`, so the
//! server and the API document cannot drift apart.

use opentabula_script::scene::{self, SCENE_SLOTS};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use esp_idf_svc::http::server::{Configuration, EspHttpConnection, EspHttpServer, Request};
use esp_idf_svc::http::Method;
use esp_idf_svc::io::Write;

use opentabula_core::canvas::Canvas;
use opentabula_core::encoding::base64;
use opentabula_core::firmware;
use opentabula_core::json::from_json;
use opentabula_core::json::to_json;
use opentabula_core::pages::{hide_access_point_secrets, hide_settings_secrets};
use opentabula_core::png::encode_png;
use opentabula_core::settings::{
    accept_change, allow_reading, approved_reply, check_change, is_setup, Change, Form, PackageChange, Reply,
};
use opentabula_core::slots::Value;
use opentabula_core::webapi::{api_document, Endpoint, Route, ROUTES};
use opentabula_script::authoring;

use crate::{apps, render_main, update, Secrets, Shared};
use opentabula_core::dailylog;
use opentabula_core::sensorlog;

type Error = Box<dyn std::error::Error>;

// The pages, gzipped by build.rs; the editors have the device page's header in them.
const PAGE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/index.html.gz"));
// A static, as main.rs reads it too: a const was in the image twice.
pub static SCREENS: &str = include_str!("../../../layouts/screens.json");
// For picking a location without any outside service (tools/places.py --device).
const PLACES: &[u8] = include_bytes!("../../../firmware/web/places.json.gz");
const BINS_SCRIPT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/bins.js.gz"));
const ZONES: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/zones.json.gz"));
const WORLD: &[u8] = include_bytes!("../../../firmware/web/world.svg.gz");
/// The first setup, one question at a time.
const WELCOME: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/welcome.html.gz"));
/// The same scene editor the emulator serves.
const EDITOR: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/editor.html.gz"));
/// The same package editor the emulator serves.
const CODE_PAGE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/code.html.gz"));
/// A custom header: another site's page cannot send it without a CORS preflight,
/// which this server does not answer.
const CODE_HEADER: &str = "X-Code";
/// `X-Approve: 1`, with the admin password in `X-Code`, answers yes to the question the request
/// makes the device ask (a new address, a package, server mode), as holding the top button does.
const APPROVE_HEADER: &str = "X-Approve";
/// Fits the longest calendar address, encoded, or a full scene.
const BODY_LIMIT: usize = 4096;

fn reply(request: Request<&mut EspHttpConnection>, status: u16, content_type: &str, body: &[u8]) -> Result<(), Error> {
    let headers =
        [("Content-Type", content_type), ("Cache-Control", "no-store"), ("X-Content-Type-Options", "nosniff")];
    request.into_response(status, None, &headers)?.write_all(body)?;
    Ok(())
}

/// A page kept gzipped in the firmware: the browser unpacks it. Never one from before an update.
fn reply_page(request: Request<&mut EspHttpConnection>, content_type: &str, body: &[u8]) -> Result<(), Error> {
    reply_gzipped(request, content_type, body, "no-store")
}

fn reply_gzipped(
    request: Request<&mut EspHttpConnection>,
    content_type: &str,
    body: &[u8],
    cache: &str,
) -> Result<(), Error> {
    let headers = [
        ("Content-Type", content_type),
        ("Content-Encoding", "gzip"),
        ("Cache-Control", cache),
        ("X-Content-Type-Options", "nosniff"),
    ];
    request.into_response(200, None, &headers)?.write_all(body)?;
    Ok(())
}

fn refuse(request: Request<&mut EspHttpConnection>, refusal: Reply) -> Result<(), Error> {
    reply(request, refusal.status, "text/plain; charset=utf-8", format!("{}\n", refusal.message).as_bytes())
}

/// Decodes `application/x-www-form-urlencoded` text.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let hex = |b: u8| (b as char).to_digit(16);
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() && hex(bytes[i + 1]).is_some() && hex(bytes[i + 2]).is_some() => {
                out.push((hex(bytes[i + 1]).unwrap_or(0) * 16 + hex(bytes[i + 2]).unwrap_or(0)) as u8);
                i += 2;
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_form(body: &str) -> Form {
    let mut form = Form::default();
    for pair in body.split('&') {
        let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
        let value = decode(value);
        match decode(key).as_str() {
            "latitude" => form.latitude = value,
            "longitude" => form.longitude = value,
            "place" => form.place = value,
            "ssid" => form.ssid = value,
            "password" => form.password = value,
            "url" => form.url = value,
            "key" => form.key = value,
            "relink" => form.relink = value,
            "schedule" => form.schedule = value,
            "keep" => form.keep = value,
            "mode" => form.mode = value,
            "remove" => form.remove = value,
            "name" => form.name = value,
            "action" => form.action = value,
            "id" => form.id = value,
            "by" => form.by = value,
            "message" => form.message = value,
            "location" => form.location = value,
            "details" => form.details = value,
            "time" => form.time = value,
            "offset" => form.offset = value,
            "zone" => form.zone = value,
            _ => {}
        }
    }
    form
}

fn read_body(request: &mut Request<&mut EspHttpConnection>) -> Result<Option<String>, Error> {
    read_up_to(request, BODY_LIMIT)
}

fn read_up_to(request: &mut Request<&mut EspHttpConnection>, limit: usize) -> Result<Option<String>, Error> {
    Ok(read_bytes(request, limit)?.and_then(|body| String::from_utf8(body).ok()))
}

/// The body, or `None` when it is over `limit`.
fn read_bytes(request: &mut Request<&mut EspHttpConnection>, limit: usize) -> Result<Option<Vec<u8>>, Error> {
    let mut body = Vec::new();
    let mut chunk = [0u8; 512];
    loop {
        let n = request.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        if body.len() + n > limit {
            return Ok(None);
        }
        body.extend_from_slice(&chunk[..n]);
    }
    Ok(Some(body))
}

/// What the web may see of the panel: never the access code or its QR code, and
/// the main screen only with the code once it holds private data.
fn screen(shared: &Mutex<Shared>, code: &str, setup: bool) -> Result<Vec<u8>, Reply> {
    let mut s = shared.lock().unwrap();
    if s.private_data() && (!code.is_empty() || s.secrets == Secrets::None) {
        let private = s.private_data();
        allow_reading(private && !setup, &mut s.access, code)?;
        // With the code, the main screen as it would be drawn now: the panel
        // itself shows the settings page for as long as the code works.
        let slots = s.slots_for_drawing();
        let data = s.data.clone();
        let context = s.context();
        let placed = s.scene.clone();
        drop(s);
        let mut frame = vec![0xFF; crate::PLANES];
        render_main(&mut frame, &slots, &data, context, &placed);
        return Ok(encode_png(&frame));
    }
    let mut copy = s.shown.clone();
    let secrets = s.secrets;
    drop(s);
    match secrets {
        Secrets::None => {}
        Secrets::Settings => hide_settings_secrets(&mut Canvas::planes(&mut copy)),
        Secrets::AccessPoint => hide_access_point_secrets(&mut Canvas::planes(&mut copy)),
    }
    Ok(encode_png(&copy))
}

/// Whether this request came over USB (tunnel.rs).
fn over_usb(request: &Request<&mut EspHttpConnection>) -> bool {
    crate::tunnel::is_ours(request.header(crate::tunnel::HEADER))
}

/// Whether this request is part of setting up over USB or the device's own access point, where
/// nothing needs a code. Locks `shared`.
fn setting_up(shared: &Mutex<Shared>, request: &Request<&mut EspHttpConnection>) -> bool {
    if over_usb(request) {
        return true;
    }
    let s = shared.lock().unwrap();
    let names = [s.hostname.as_str(), s.chosen_name.as_deref().unwrap_or("")];
    is_setup(s.access_point, request.header("Host"), &s.ip, &names)
}

/// Notes that someone has a page open over the access point, which keeps it up a while longer.
/// The phone's own checks for internet ask for other hosts, and do not count.
fn note_seen(shared: &Mutex<Shared>, request: &Request<&mut EspHttpConnection>) {
    let mut s = shared.lock().unwrap();
    let names = [s.hostname.as_str(), s.chosen_name.as_deref().unwrap_or("")];
    let ours = is_setup(s.access_point, request.header("Host"), &s.ip, &names);
    if ours {
        s.ap_seen_at = Instant::now();
    }
}

fn change(shared: &Mutex<Shared>, endpoint: Endpoint, code: &str, form: &Form, approve: bool, setup: bool) -> Reply {
    let mut s = shared.lock().unwrap();
    // Said at once: the main loop would only note it on the console.
    if endpoint == Endpoint::Update && s.firmware_busy {
        if let Err(refusal) = check_change(&mut s.access, code, setup) {
            return refusal;
        }
        return Reply {
            status: 409,
            message: "An update is already under way, or waiting for an answer on the device.",
        };
    }
    let own_link = s.access_point;
    let answer = accept_change(endpoint, &mut s.access, code, form, own_link || setup, setup);
    let reply = match answer {
        Ok((change, mut reply)) => {
            let approved = approve && s.access.used_password();
            let approved_message = approved_reply(&change).filter(|_| approved);
            s.pending = Some(change);
            s.pending_approved = approved;
            s.ap_used_at = Instant::now();
            if own_link {
                // There is no internet here to talk about.
                reply.message = match endpoint {
                    Endpoint::Wifi => {
                        "Trying the network. This access point closes while it tries, and comes back if that fails."
                    }
                    Endpoint::Location => "Saved. The forecast updates after the access point is closed.",
                    Endpoint::Calendar if form.remove.is_empty() && form.keep.is_empty() => {
                        "Saved. The calendar loads after the access point is closed."
                    }
                    _ => reply.message,
                };
            }
            if let Some(message) = approved_message {
                reply.message = message;
            }
            reply
        }
        Err(refusal) => refusal,
    };
    log::info!("web: change request, {} {}", reply.status, reply.message);
    reply
}

/// Fills `buffer` from the body, unless it ends first; returns how much came.
fn fill(request: &mut Request<&mut EspHttpConnection>, buffer: &mut [u8]) -> Result<usize, Error> {
    let mut have = 0;
    while have < buffer.len() {
        let n = request.read(&mut buffer[have..])?;
        if n == 0 {
            break;
        }
        have += n;
    }
    Ok(have)
}

/// Writes an uploaded image into the unused slot as it arrives. Nothing is switched here: the
/// main loop asks the owner.
fn receive_firmware(
    shared: &Mutex<Shared>,
    request: &mut Request<&mut EspHttpConnection>,
    code: &str,
) -> Result<(u16, String), Error> {
    // The code first: nothing is written for someone who may not.
    let setup = setting_up(shared, request);
    {
        let mut s = shared.lock().unwrap();
        if let Err(refusal) = check_change(&mut s.access, code, setup) {
            return Ok((refusal.status, refusal.message.into()));
        }
        // A signed release would be read from the request here.
        let trust = match firmware::admit(None) {
            Ok(trust) => trust,
            Err(why) => return Ok((400, why.into())),
        };
        debug_assert!(!trust.password_may_approve());
        if let Err(why) = firmware::may_install(s.on_mains, s.battery.map(|v| crate::battery::percent(v) as u8)) {
            return Ok((409, why.into()));
        }
        if s.firmware_busy {
            return Ok((409, "An update is already under way, or waiting for an answer on the device.".into()));
        }
        if s.pending.is_some() {
            return Ok((409, "The device is busy with another change. Try again.".into()));
        }
        // The slot is this upload's until it fails or the owner has answered.
        s.firmware_busy = true;
    }
    let outcome = write_upload(shared, request);
    if !matches!(outcome, Ok((202, _))) {
        shared.lock().unwrap().firmware_busy = false;
    }
    outcome
}

fn write_upload(shared: &Mutex<Shared>, request: &mut Request<&mut EspHttpConnection>) -> Result<(u16, String), Error> {
    if update::on_trial() {
        return Ok((409, "The firmware just installed is still on trial. Try again in a minute or two.".into()));
    }
    let Some(size) = request.header("Content-Length").and_then(|v| v.trim().parse::<usize>().ok()) else {
        return Ok((411, "Send the length of the file (Content-Length).".into()));
    };
    if let Err(why) = firmware::check_size(size, update::slot_size()) {
        return Ok((413, why.into()));
    }
    let mut buffer = vec![0u8; 4096];
    let have = fill(request, &mut buffer[..firmware::HEAD_LEN])?;
    let mut writer = match update::Writer::begin(&buffer[..have], Some(size)) {
        Ok(writer) => writer,
        Err(why) => return Ok((400, format!("Not installed: {why}"))),
    };
    while writer.missing() > 0 {
        let want = writer.missing().min(buffer.len());
        let have = fill(request, &mut buffer[..want])?;
        if have == 0 {
            break;
        }
        if let Err(why) = writer.write(&buffer[..have]) {
            return Ok((500, format!("Not installed: {why}")));
        }
    }
    match writer.finish() {
        Ok(offer) => {
            log::info!("update: {} bytes received and checked", offer.size);
            let mut s = shared.lock().unwrap();
            s.pending = Some(Change::Firmware(offer));
            s.pending_approved = false;
            s.ap_used_at = Instant::now();
            Ok((202, "Received and checked. It is not signed: hold the top button on the device to install it.".into()))
        }
        Err(why) => Ok((400, format!("Not installed: {why}"))),
    }
}

/// The other devices heard recently, nearest name first.
fn devices(shared: &Shared) -> Value {
    let mut peers: Vec<_> =
        shared.peers.iter().filter(|(_, seen)| seen.elapsed() < crate::mdns::FORGET_AFTER).map(|(p, _)| p).collect();
    peers.sort_by(|a, b| a.instance.cmp(&b.instance));
    let list = peers
        .into_iter()
        .map(|peer| {
            let ip = peer.ip.map(|[a, b, c, d]| format!("{a}.{b}.{c}.{d}"));
            let at = ip.clone().unwrap_or_else(|| peer.host.clone());
            let url = if peer.port == 80 { format!("http://{at}/") } else { format!("http://{at}:{}/", peer.port) };
            let mut device = Value::map();
            device
                .set("name", peer.instance.as_str())
                .set("host", peer.host.as_str())
                .set("ip", ip)
                .set("place", peer.note("place").unwrap_or(""))
                .set("url", url);
            device
        })
        .collect::<Vec<_>>();
    Value::from(list)
}

/// The package editor's requests. Opening, previewing and building need no code: they keep
/// nothing, a preview never reaches the network, and the calendar it sees is made up. The
/// Lua runs with the same time and memory limits as a scene's. Installing needs the code or
/// password, and then the top button.
fn authoring_request(
    shared: &Mutex<Shared>,
    route: &Route,
    mut request: Request<&mut EspHttpConnection>,
    code: &str,
) -> Result<(), Error> {
    // For an install, the code first: nothing is read for someone who may not.
    if route.endpoint == Endpoint::CodeInstall {
        let setup = setting_up(shared, &request);
        let checked = check_change(&mut shared.lock().unwrap().access, code, setup);
        if let Err(refusal) = checked {
            return refuse(request, refusal);
        }
    }
    let Some(body) = read_up_to(&mut request, authoring::MAX_BODY)? else {
        return refuse(request, Reply { status: 413, message: "Request too large." });
    };
    let text = "text/plain; charset=utf-8";
    let installed = crate::builtin::packages();
    let answer: Result<(u16, &str, Vec<u8>), String> = match route.endpoint {
        Endpoint::CodeOpen => authoring::open_request(&body)
            .and_then(|what| match what {
                authoring::Open::List => Ok(authoring::list_reply(
                    crate::builtin::widget_names().map(|(name, _)| name),
                    crate::builtin::source_names()
                        .filter(|(name, _)| {
                            let manifest = crate::builtin::manifest(&format!("../sources/{name}.lua"));
                            authoring::copyable_source(manifest.as_deref())
                        })
                        .map(|(name, _)| name),
                    installed.iter().filter(|p| authoring::writable(p).is_ok()).map(|p| p.id.as_str()),
                    crate::builtin::library_names(),
                )),
                authoring::Open::Library(name) => crate::builtin::library("", &name)
                    .map(|lua| authoring::library_reply(&name, &lua))
                    .ok_or_else(|| "there is no such library".to_string()),
                authoring::Open::Widget(name) => {
                    let (_, lua) =
                        crate::builtin::widget_names().find(|(n, _)| *n == name).ok_or("there is no such widget")?;
                    let manifest = crate::builtin::manifest(&format!("../widgets/{name}.lua"));
                    authoring::copy_widget(&name, lua, manifest.as_deref())
                }
                authoring::Open::Source(name) => {
                    let (_, lua) =
                        crate::builtin::source_names().find(|(n, _)| *n == name).ok_or("there is no such source")?;
                    let manifest = crate::builtin::manifest(&format!("../sources/{name}.lua"));
                    authoring::copy_source(&name, lua, manifest.as_deref())
                }
                authoring::Open::Package(id) => {
                    let package = installed.iter().find(|p| p.id == id).ok_or("there is no such package")?;
                    authoring::open_package(package)
                }
            })
            .map(|reply| (200, route.content_type, to_json(&reply).into_bytes())),
        Endpoint::CodePreview => {
            let (slots, context) = {
                let s = shared.lock().unwrap();
                (s.slots_for_drawing(), s.context())
            };
            let built_in = |name: &str| crate::builtin::library("", name);
            authoring::preview(&body, &slots, context, &installed, &built_in)
                .map(|reply| (200, route.content_type, to_json(&reply).into_bytes()))
        }
        Endpoint::CodePackage => authoring::build(&body).map(|(bytes, _)| (200, route.content_type, bytes)),
        _ => authoring::build(&body).map(|(bytes, package)| {
            // Nothing would be asked, so the reply must not say to look at the device.
            if installed.iter().any(|p| p.id == package.id && p.hash == package.hash) {
                return (409, text, b"That is exactly what is installed: nothing to do.\n".to_vec());
            }
            let mut s = shared.lock().unwrap();
            if bytes.len() > crate::pkgstore::MAX_FILE {
                (413, text, b"The package is too large to keep.\n".to_vec())
            } else if s.pending.is_some() {
                (409, text, b"The device is busy with another change. Try again.\n".to_vec())
            } else {
                s.pending = Some(Change::Package(PackageChange::Write(bytes)));
                // Never answered by the request, password or not: it takes the button.
                s.pending_approved = false;
                s.ap_used_at = Instant::now();
                (202, text, b"Look at the device: hold the top button to install it.\n".to_vec())
            }
        }),
    };
    match answer {
        Ok((status, content_type, body)) => reply(request, status, content_type, &body),
        Err(e) => reply(request, 400, text, format!("{e}\n").as_bytes()),
    }
}

fn serve(shared: &Mutex<Shared>, route: &Route, mut request: Request<&mut EspHttpConnection>) -> Result<(), Error> {
    let code = request.header(CODE_HEADER).unwrap_or("").to_string();
    let approve = request.header(APPROVE_HEADER) == Some("1");
    note_seen(shared, &request);
    // Which requests arrive, never their contents: helps when a phone cannot
    // reach the page. The status page polls every 10 s and the Log tab every 5 s, so those are
    // left out, as are the pictures the home tab reloads.
    if !matches!(route.endpoint, Endpoint::Status | Endpoint::Log | Endpoint::Screen) {
        log::info!("web: {}", route.path);
    }
    match route.endpoint {
        // The access point's DNS answers any name; the page works without a code only at its own.
        Endpoint::Page => {
            let on_ap = shared.lock().unwrap().access_point;
            if on_ap && !setting_up(shared, &request) {
                return connectivity_check(shared, request);
            }
            reply_page(request, route.content_type, PAGE)
        }
        Endpoint::Screen => match screen(shared, &code, setting_up(shared, &request)) {
            Ok(png) => reply(request, 200, route.content_type, &png),
            Err(refusal) => refuse(request, refusal),
        },
        Endpoint::Status => {
            let mut status = shared.lock().unwrap().status();
            status.set("setup", setting_up(shared, &request)).set("usb", over_usb(&request));
            let json = to_json(&status);
            reply(request, 200, route.content_type, json.as_bytes())
        }
        Endpoint::SensorLog => {
            let waiting = shared.lock().unwrap().readings.clone();
            let mut readings = crate::keep::readings();
            readings.extend(waiting);
            let csv = format!("{}{}", sensorlog::CSV_HEADER, sensorlog::csv(&readings));
            reply(request, 200, route.content_type, csv.as_bytes())
        }
        Endpoint::SensorDays => {
            let days = crate::keep::days();
            let csv = format!("{}{}", dailylog::CSV_HEADER, dailylog::csv(&days));
            reply(request, 200, route.content_type, csv.as_bytes())
        }
        Endpoint::Log => reply(request, 200, route.content_type, crate::logbook::text().as_bytes()),
        Endpoint::DataSets => {
            let setup = setting_up(shared, &request);
            let mut s = shared.lock().unwrap();
            // Without a code the private sets come locked; a code given is checked, and a wrong
            // one refused, as everywhere.
            let private = !setup && (s.private_data() || s.holds_private_source());
            let unlocked = !private || !code.is_empty();
            if let Err(refusal) = allow_reading(private && unlocked, &mut s.access, &code) {
                drop(s);
                return refuse(request, refusal);
            }
            // What a source says of its settings may name an address: only for who may change them.
            let says = |set: &Value| set.get("_check").is_some() || set.get("_near").is_some();
            let checks = s.sources.iter().any(|spec| s.data.get(&spec.id).is_some_and(says));
            let trusted = setup || (checks && !code.is_empty() && allow_reading(true, &mut s.access, &code).is_ok());
            let json = to_json(&data_sets(&s, unlocked, trusted));
            drop(s);
            reply(request, 200, route.content_type, json.as_bytes())
        }
        Endpoint::FetchNow => {
            let Some(body) = read_body(&mut request)? else {
                return refuse(request, Reply { status: 413, message: "Request too large." });
            };
            let asked = from_json(&body).and_then(|v| v.get("source").and_then(Value::as_str).map(String::from));
            let mut s = shared.lock().unwrap();
            let id = asked.unwrap_or_default();
            if !id.is_empty() && !s.sources.iter().any(|spec| spec.id == id) {
                drop(s);
                return refuse(request, Reply { status: 404, message: "No such source in the scene." });
            }
            if s.fetch_asked_at.is_some_and(|at| at.elapsed().as_secs() < 60) {
                drop(s);
                return refuse(request, Reply { status: 429, message: "Fetched less than a minute ago: try again shortly." });
            }
            s.fetch_asked_at = Some(Instant::now());
            // So that whoever asks how it went is not told of the run before.
            if id.is_empty() {
                if !s.sources.is_empty() {
                    s.last_update = "waiting to fetch".into();
                    s.source_times = Value::map();
                }
                if s.calendar_set && !s.access_point {
                    s.last_calendar = "not yet".into();
                }
            } else if s.source_times.get(&id).is_some() {
                s.last_update = "waiting to fetch".into();
                s.source_times.set(&id, Value::map());
            }
            s.fetch_asked = Some(id);
            drop(s);
            reply(request, 202, route.content_type, b"Fetching now. The page shows the result in a moment.")
        }
        Endpoint::SlotData => {
            let setup = setting_up(shared, &request);
            let mut s = shared.lock().unwrap();
            let private = s.private_data() && !setup;
            match allow_reading(private, &mut s.access, &code) {
                Ok(()) => {
                    // As a drawing would see them, the sensors' and the page's included.
                    let json = to_json(&s.slots_for_drawing());
                    drop(s);
                    reply(request, 200, route.content_type, json.as_bytes())
                }
                Err(refusal) => {
                    drop(s);
                    refuse(request, refusal)
                }
            }
        }
        Endpoint::Welcome => reply_page(request, route.content_type, WELCOME),
        Endpoint::Networks => {
            if !setting_up(shared, &request) {
                return refuse(request, Reply { status: 403, message: "Only over the device's own access point, or USB." });
            }
            let list: Vec<Value> = shared
                .lock()
                .unwrap()
                .networks
                .iter()
                .map(|(name, signal, secured)| {
                    let mut item = Value::map();
                    item.set("name", name.as_str()).set("signal", i64::from(*signal)).set("open", !secured);
                    item
                })
                .collect();
            reply(request, 200, route.content_type, to_json(&Value::from(list)).as_bytes())
        }
        Endpoint::Editor => reply_page(request, route.content_type, EDITOR),
        Endpoint::Code => reply_page(request, route.content_type, CODE_PAGE),
        Endpoint::CodeOpen | Endpoint::CodePreview | Endpoint::CodePackage | Endpoint::CodeInstall => {
            authoring_request(shared, route, request, &code)
        }
        Endpoint::PackageFile => {
            // The code first: nothing is read for someone who may not.
            let setup = setting_up(shared, &request);
            let checked = check_change(&mut shared.lock().unwrap().access, &code, setup);
            if let Err(refusal) = checked {
                return refuse(request, refusal);
            }
            let Some(bytes) = read_bytes(&mut request, crate::pkgstore::MAX_FILE)? else {
                return refuse(request, Reply { status: 413, message: "The package is too large to keep." });
            };
            let mut s = shared.lock().unwrap();
            if s.pending.is_some() {
                drop(s);
                return refuse(
                    request,
                    Reply { status: 409, message: "The device is busy with another change. Try again." },
                );
            }
            s.pending = Some(Change::Package(PackageChange::Write(bytes)));
            s.pending_approved = false;
            s.ap_used_at = Instant::now();
            drop(s);
            let message =
                "Sent. Look at the device: it says what the package may do; hold the top button to install it.\n";
            reply(request, 202, route.content_type, message.as_bytes())
        }
        Endpoint::Widgets => {
            let approved = crate::builtin::packages();
            let mut list: Vec<Value> = crate::builtin::widget_names()
                .map(|(name, source)| {
                    let manifest = crate::builtin::manifest(&format!("../widgets/{name}.lua"));
                    opentabula_script::scene::widget_info(name, source, manifest.as_deref())
                })
                .collect();
            // Approved packages, named "pkg:ID" in the editor; a scene says package:ID/widget.
            for package in approved.iter() {
                if let Some(part) = &package.widget {
                    list.push(opentabula_script::scene::widget_info(
                        &format!("pkg:{}", package.id),
                        &part.lua,
                        Some(&part.manifest_text),
                    ));
                }
            }
            // Sources that fetch, serve pages or take pushes.
            let sources: Vec<Value> = crate::builtin::source_names()
                .filter_map(|(name, source)| {
                    let manifest = crate::builtin::manifest(&format!("../sources/{name}.lua"));
                    let parsed =
                        opentabula_script::manifest::Manifest::parse(manifest.as_deref().unwrap_or("")).ok()?;
                    (parsed.fetch || parsed.pages || parsed.push)
                        .then(|| opentabula_script::scene::source_info(name, source, manifest.as_deref()))
                })
                .chain(approved.iter().filter_map(|package| {
                    let part = package
                        .source
                        .as_ref()
                        .filter(|part| part.manifest.fetch || part.manifest.pages || part.manifest.push)?;
                    Some(opentabula_script::scene::source_info(
                        &format!("pkg:{}", package.id),
                        &part.lua,
                        Some(&part.manifest_text),
                    ))
                }))
                .collect();
            let builtin: Vec<Value> = opentabula_script::scene::BUILTIN_SLOTS
                .iter()
                // No room sensor yet; the forecast comes from a source.
                .filter(|(id, _)| *id != "room" && *id != "weather")
                .map(|(id, kind)| {
                    let mut item = Value::map();
                    item.set("id", *id).set("kind", *kind);
                    item
                })
                .collect();
            let mut out = Value::map();
            out.set("widgets", Value::from(list))
                .set("sources", Value::from(sources))
                .set("builtin", Value::from(builtin))
                .set("scene", "")
                .set("needs_code", true);
            // The tree is thousands of small allocations in internal memory, which sending
            // needs too: let it go first, or the reply stalls after the first segments.
            let body = to_json(&out);
            drop(out);
            reply(request, 200, route.content_type, body.as_bytes())
        }
        Endpoint::SceneData => {
            let json = {
                let s = shared.lock().unwrap();
                opentabula_script::scene::format_scene(&s.sources, &s.scene)
            };
            reply(request, 200, route.content_type, json.as_bytes())
        }
        Endpoint::Places => reply_gzipped(request, route.content_type, PLACES, "max-age=86400"),
        Endpoint::BinsScript => reply_gzipped(request, route.content_type, BINS_SCRIPT, "no-cache"),
        Endpoint::Zones => reply_gzipped(request, route.content_type, ZONES, "max-age=86400"),
        Endpoint::WorldMap => reply_gzipped(request, route.content_type, WORLD, "max-age=86400"),
        Endpoint::Scenes => {
            let (slot, texts) = {
                let s = shared.lock().unwrap();
                (s.slot, s.scene_texts.clone())
            };
            let scenes: Vec<Value> = texts
                .iter()
                .enumerate()
                .map(|(i, text)| match text.is_empty() {
                    // Slot 0 with no text is the built-in default scene.
                    true if i == 0 => crate::builtin::scene(crate::builtin::DEFAULT_SCENE).and_then(from_json).unwrap_or(Value::Nil),
                    // The names of today, whichever way the text got here.
                    _ => from_json(text).map_or(Value::Nil, |v| scene::use_current_sources(&v).unwrap_or(v)),
                })
                .collect();
            let mut out = Value::map();
            out.set("slot", slot as i64).set("scenes", scenes);
            reply(request, 200, route.content_type, to_json(&out).as_bytes())
        }
        Endpoint::Screens => reply(request, 200, route.content_type, SCREENS.as_bytes()),
        Endpoint::Preview => {
            let Some(body) = read_body(&mut request)? else {
                return refuse(request, Reply { status: 413, message: "Request too large." });
            };
            let value = from_json(&body);
            let asked = value.clone().unwrap_or(Value::Nil);
            let checked = value.ok_or("not JSON".to_string()).and_then(|v| crate::check_scene(&v));
            // A source new to the scene has fetched nothing yet: its widgets say so.
            let (sources, mut placed) = match checked {
                Ok(scene) => scene,
                Err(e) => return reply(request, 400, "text/plain; charset=utf-8", e.as_bytes()),
            };
            let setup = setting_up(shared, &request);
            let (mut slots, mut data, mut context, sampled) = {
                let mut s = shared.lock().unwrap();
                // The preview draws the current data sets by source id, so it needs the code when
                // the screen is private, when any source now on the device is, or when the
                // scene being previewed reads private data. With samples nothing of the device's
                // is drawn, so that needs no code.
                let sampled = opentabula_script::authoring::wants_samples(&asked, &s.context());
                let private = s.private_data()
                    || s.holds_private_source()
                    || opentabula_script::scene::reads_private(&sources, &placed, &crate::builtin::manifest);
                if let Err(refusal) = allow_reading(private && !sampled && !setup, &mut s.access, &code) {
                    drop(s);
                    return refuse(request, refusal);
                }
                // Someone is making a scene: the access point stays up for them.
                s.ap_used_at = Instant::now();
                (s.slots_for_drawing(), s.data.clone(), s.context(), sampled)
            };
            if sampled {
                let made_up = opentabula_script::authoring::made_up(&sources, &mut placed, &crate::builtin::manifest);
                (slots, data, context) = (made_up.slots, made_up.data, made_up.context);
            } else {
                // Inputs linked to nothing show made-up data in a preview, never on the screen.
                opentabula_script::authoring::add_sample_inputs(
                    &mut placed,
                    &mut data,
                    &context,
                    &crate::builtin::manifest,
                );
            }
            let mut frame = vec![0xFF; crate::PLANES];
            let (status, uses) = render_main(&mut frame, &slots, &data, context, &placed);
            let mut out = Value::map();
            out.set("image", format!("data:image/png;base64,{}", base64(&encode_png(&frame))))
                .set("ok", status.starts_with("ok"))
                .set("status", status)
                .set("clock", uses.clock)
                .set("sampled", sampled);
            reply(request, 200, route.content_type, to_json(&out).as_bytes())
        }
        Endpoint::Scene => {
            let Some(body) = read_body(&mut request)? else {
                return refuse(request, Reply { status: 413, message: "Request too large." });
            };
            let setup = setting_up(shared, &request);
            let mut s = shared.lock().unwrap();
            if let Err(refusal) = check_change(&mut s.access, &code, setup) {
                drop(s);
                return refuse(request, refusal);
            }
            let value = from_json(&body);
            let slot = value.as_ref().and_then(|v| v.get("slot")).and_then(Value::as_int);
            let (show, share) = (crate::shows(value.as_ref()), crate::shares(value.as_ref()));
            if slot.is_some_and(|n| !(0..SCENE_SLOTS as i64).contains(&n)) {
                drop(s);
                return reply(request, 400, route.content_type, b"\"slot\" is 0 to 4\n");
            }
            let checked =
                value.ok_or("not JSON".to_string()).and_then(|v| crate::check_scene(&v)).and_then(|checked| {
                    // A source id that another saved scene uses for something else is refused here,
                    // where the sender hears of it.
                    let into = slot.map_or(s.slot, |n| n as usize);
                    let mut texts = s.scene_texts.clone();
                    if share {
                        for (i, text) in crate::share_settings(&texts, into, &checked.0)? {
                            texts[i] = text;
                        }
                    }
                    let lists: Vec<_> = texts
                        .iter()
                        .enumerate()
                        .map(|(i, text)| match i == into {
                            true => checked.0.clone(),
                            false => from_json(text)
                                .and_then(|v| opentabula_script::scene::parse_sources(&v).ok())
                                .unwrap_or_default(),
                        })
                        .collect();
                    opentabula_script::scene::merge_sources(&lists)?;
                    Ok(checked)
                });
            match checked {
                Ok((sources, placed)) => {
                    let waiting = crate::new_hosts(&sources, &s.approved_hosts).len();
                    let mut text = opentabula_script::scene::format_scene(&sources, &placed);
                    if let Some(n) = slot {
                        text = text.replacen('{', &format!("{{\"slot\": {n}, \"show\": {show}, \"share\": {share},"), 1);
                    }
                    s.pending = Some(Change::Scene(text));
                    s.ap_used_at = Instant::now();
                    let approved = approve && s.access.used_password();
                    s.pending_approved = approved;
                    drop(s);
                    log::info!("web: scene accepted, {} widgets", placed.len());
                    let message = if waiting > 0 && approved {
                        "Accepted. It uses an address not allowed yet, which the password approves.\n"
                    } else if waiting > 0 {
                        "Accepted. It uses an address not allowed yet: hold the top button on the device to allow it.\n"
                    } else if !show {
                        "Added. The top and bottom buttons on the device go to it.\n"
                    } else {
                        "Saved. It shows when the settings page on the device is closed.\n"
                    };
                    reply(request, 202, route.content_type, message.as_bytes())
                }
                Err(e) => {
                    drop(s);
                    reply(request, 400, route.content_type, format!("{e}\n").as_bytes())
                }
            }
        }
        Endpoint::Devices => {
            let json = to_json(&devices(&shared.lock().unwrap()));
            reply(request, 200, route.content_type, json.as_bytes())
        }
        Endpoint::Api => {
            let doc = api_document(&opentabula_script::api_markdown());
            reply(request, 200, route.content_type, doc.as_bytes())
        }
        Endpoint::Secrets => {
            let setup = setting_up(shared, &request);
            let mut s = shared.lock().unwrap();
            if let Err(refusal) = check_change(&mut s.access, &code, setup) {
                drop(s);
                return refuse(request, refusal);
            }
            let json = to_json(&s.secrets_info);
            drop(s);
            reply(request, 200, route.content_type, json.as_bytes())
        }
        Endpoint::Export => {
            let setup = setting_up(shared, &request);
            if let Err(refusal) = check_change(&mut shared.lock().unwrap().access, &code, setup) {
                return refuse(request, refusal);
            }
            match crate::apps::export(shared) {
                Some(json) => reply(request, 200, route.content_type, json.as_bytes()),
                None => refuse(request, Reply { status: 404, message: "Nothing on the screen holds data of its own." }),
            }
        }
        Endpoint::Import => {
            // The code first: a large body is read only for someone who may import.
            let setup = setting_up(shared, &request);
            if let Err(refusal) = check_change(&mut shared.lock().unwrap().access, &code, setup) {
                return refuse(request, refusal);
            }
            // The export wraps a data set in a little more.
            let Some(body) = read_up_to(&mut request, opentabula_script::fetch::MAX_DATA_BYTES + 4096)? else {
                return refuse(request, Reply { status: 413, message: "Request too large." });
            };
            match crate::apps::import(shared, &body) {
                Ok(done) => reply(request, 200, route.content_type, format!("{done}\n").as_bytes()),
                Err(e) => reply(request, 400, route.content_type, format!("{e}\n").as_bytes()),
            }
        }
        Endpoint::Firmware => {
            let (status, message) = receive_firmware(shared, &mut request, &code)?;
            log::info!("web: firmware upload, {status} {message}");
            reply(request, status, route.content_type, format!("{message}\n").as_bytes())
        }
        Endpoint::Packages => {
            let json = to_json(&shared.lock().unwrap().packages_info);
            reply(request, 200, route.content_type, json.as_bytes())
        }
        Endpoint::Location
        | Endpoint::Wifi
        | Endpoint::Calendar
        | Endpoint::Secret
        | Endpoint::Password
        | Endpoint::Name
        | Endpoint::StatusBar
        | Endpoint::HomeAfter
        | Endpoint::HomeScene
        | Endpoint::Oem
        | Endpoint::Here
        | Endpoint::Welcomed
        | Endpoint::FindNetworks
        | Endpoint::Schedule
        | Endpoint::Update
        | Endpoint::Package
        | Endpoint::ServerMode => {
            let Some(body) = read_body(&mut request)? else {
                return refuse(request, Reply { status: 413, message: "Request too large." });
            };
            let setup = setting_up(shared, &request);
            let answer = change(shared, route.endpoint, &code, &parse_form(&body), approve, setup);
            reply(request, answer.status, route.content_type, format!("{}\n", answer.message).as_bytes())
        }
    }
}

/// Pages phones fetch to check for internet (Android, Apple, Windows, Firefox).
/// On the access point they are sent to the device's page, so the phone offers
/// to open it; elsewhere they do not exist.
const CONNECTIVITY_CHECKS: [&str; 9] = [
    "/generate_204",
    "/gen_204",
    "/hotspot-detect.html",
    "/library/test/success.html",
    "/connecttest.txt",
    "/ncsi.txt",
    "/redirect",
    "/canonical.html",
    "/success.txt",
];

/// Sends a page app's reply: its headers (a policy that blocks scripts), and where to go
/// for a redirect.
fn send_page(request: Request<&mut EspHttpConnection>, page: &opentabula_script::pages::Reply) -> Result<(), Error> {
    let mut headers: Vec<(&str, &str)> = vec![("Content-Type", page.content_type)];
    headers.extend(opentabula_script::pages::Reply::headers());
    if let Some(location) = &page.location {
        headers.push(("Location", location.as_str()));
    }
    request.into_response(page.status, None, &headers)?.write_all(&page.body)?;
    Ok(())
}

/// The request body, up to the page apps' limit and one byte more, so the host can say 413.
fn read_app_body(request: &mut Request<&mut EspHttpConnection>) -> Result<Vec<u8>, Error> {
    let limit = opentabula_script::pages::BODY_LIMIT + 1;
    let mut body = Vec::new();
    let mut chunk = [0u8; 512];
    while body.len() < limit {
        let n = request.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n.min(limit - body.len())]);
    }
    Ok(body)
}

fn serve_app(shared: &Mutex<Shared>, mut request: Request<&mut EspHttpConnection>) -> Result<(), Error> {
    let method = match request.method() {
        Method::Get => "GET",
        Method::Post => "POST",
        _ => "OTHER",
    };
    let target = request.uri().to_string();
    let content_type = request.header("Content-Type").unwrap_or("").to_string();
    let body = read_app_body(&mut request)?;
    // Which page, never what was sent.
    log::info!("web: {method} {}", target.split('?').next().unwrap_or(""));
    let page = apps::answer(shared, method, &target, &content_type, &body);
    send_page(request, &page)
}

fn serve_push(shared: &Mutex<Shared>, mut request: Request<&mut EspHttpConnection>) -> Result<(), Error> {
    let id = request.uri().split('?').next().unwrap_or("").strip_prefix("/data/").unwrap_or("").to_string();
    let key = request.header("X-Key").map(str::to_string);
    let body = read_app_body(&mut request)?;
    log::info!("web: push to a source");
    let page = apps::push(shared, &id, key.as_deref(), &body);
    send_page(request, &page)
}

fn connectivity_check(shared: &Mutex<Shared>, request: Request<&mut EspHttpConnection>) -> Result<(), Error> {
    let (on_ap, ip) = {
        let s = shared.lock().unwrap();
        (s.access_point, s.ip.clone())
    };
    if !on_ap {
        return reply(request, 404, "text/plain", b"Not found. See /api.md\n");
    }
    log::info!("web: phone's connectivity check, sent to the page");
    let location = format!("http://{ip}/");
    request.into_response(302, None, &[("Location", location.as_str()), ("Cache-Control", "no-store")])?;
    Ok(())
}

const APP_METHODS: [Method; 2] = [Method::Get, Method::Post];
const APP_PATHS: [&str; 2] = ["/apps", "/apps/*"];

pub fn start(shared: Arc<Mutex<Shared>>) -> Result<EspHttpServer<'static>, Error> {
    // The Lua parser recurses, and the private screen is drawn here.
    // Wildcard paths for the page apps and pushes; the other routes stay exact.
    // One handler too many and the server does not start at all, so the room is counted from the
    // same lists as the handlers below.
    let mut server = EspHttpServer::new(&Configuration {
        stack_size: 32 * 1024,
        uri_match_wildcard: true,
        max_uri_handlers: ROUTES.len() + APP_METHODS.len() * APP_PATHS.len() + 1 + CONNECTIVITY_CHECKS.len(),
        ..Default::default()
    })?;
    for route in ROUTES.iter() {
        let s = shared.clone();
        let method = if route.post { Method::Post } else { Method::Get };
        server.fn_handler(route.path, method, move |request| serve(&s, route, request))?;
    }
    for method in APP_METHODS {
        for path in APP_PATHS {
            let s = shared.clone();
            server.fn_handler(path, method, move |request| serve_app(&s, request))?;
        }
    }
    {
        let s = shared.clone();
        server.fn_handler("/data/*", Method::Post, move |request| serve_push(&s, request))?;
    }
    for path in CONNECTIVITY_CHECKS {
        let s = shared.clone();
        server.fn_handler(path, Method::Get, move |request| connectivity_check(&s, request))?;
    }
    Ok(server)
}

/// What `/data.json` lists: each source of the scene with its data set and schedule. `trusted`: with
/// what a source says of its settings, its `_check` and `_near`.
fn data_sets(s: &Shared, unlocked: bool, trusted: bool) -> Value {
    let mut sets = Vec::new();
    for spec in &s.sources {
        let manifest = crate::builtin::manifest(&spec.script).and_then(|text| opentabula_script::manifest::Manifest::parse(&text).ok());
        let set = s.data.get(&spec.id).cloned().unwrap_or(Value::Nil);
        let (mut shown, mut hidden) = (Value::map(), Vec::new());
        if let Value::Map(entries) = &set {
            for (key, value) in entries {
                if key.starts_with('_') {
                    hidden.push(Value::from(key.as_str()));
                } else {
                    shown.set(key, value.clone());
                }
            }
        }
        let widgets: Vec<Value> = s
            .scene
            .iter()
            .filter(|p| p.inputs.iter().any(|(_, source)| *source == spec.id))
            .map(|p| Value::from(opentabula_script::scene::widget_name(&p.script).unwrap_or(p.script.as_str())))
            .collect();
        let times = s.source_times.get(&spec.id).cloned().unwrap_or_else(Value::map);
        let time = |key: &str| times.get(key).cloned().unwrap_or(Value::Nil);
        let private = manifest.as_ref().is_some_and(|m| m.private);
        let locked = private && !unlocked;
        if locked {
            shown = Value::Nil;
            hidden.clear();
        }
        let mut entry = Value::map();
        entry
            .set("id", spec.id.as_str())
            .set("script", spec.script.as_str())
            .set("kind", manifest.as_ref().and_then(|m| m.provides.clone()).map_or(Value::Nil, Value::from))
            .set("private", private)
            .set("locked", locked)
            .set("fetches", manifest.as_ref().is_some_and(|m| m.fetch))
            .set(
                "every_s",
                manifest
                    .as_ref()
                    .map_or(Value::Nil, |m| Value::from(spec.every(m.every_minutes, 0).0 as i64 * 60)),
            )
            .set("status", s.source_status.get(&spec.id).cloned().unwrap_or(Value::Nil))
            .set("last_try", time("last_try"))
            .set("last_ok", time("last_ok"))
            .set("due", time("due"))
            .set("bytes", if set == Value::Nil { 0 } else { to_json(&set).len() as i64 })
            .set("data", if set == Value::Nil { Value::Nil } else { shown })
            .set("hidden", hidden)
            .set("widgets", widgets);
        if trusted {
            for (name, key) in [("check", "_check"), ("near", "_near")] {
                entry.set(name, set.get(key).cloned().unwrap_or(Value::Nil));
            }
        }
        sets.push(entry);
    }
    // The device's own slots, as widgets read them: the calendar is private.
    let mut builtin = Vec::new();
    if let Value::Map(slots) = s.slots_for_drawing() {
        for (name, value) in slots {
            let locked = name == "cal" && !unlocked;
            let mut entry = Value::map();
            entry
                .set("name", name.as_str())
                .set("private", name == "cal")
                .set("locked", locked)
                .set("bytes", to_json(&value).len() as i64)
                .set("data", if locked { Value::Nil } else { value });
            builtin.push(entry);
        }
    }
    let mut out = Value::map();
    out.set("sets", sets).set("builtin", builtin);
    out
}
