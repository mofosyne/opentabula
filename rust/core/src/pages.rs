//! Screens drawn by the firmware itself: they must work even when the layout
//! script is broken.

use crate::canvas::{text_width, Align, Black, Canvas, White, HEIGHT, WIDTH};
use crate::font::{self, Font};
use crate::menu::{Item, Menu, Page};
use crate::slots::Value;
use crate::text::wrap;

#[derive(Clone, Debug, Default)]
pub struct QrCode {
    /// Modules per side; 0 draws no code.
    pub size: usize,
    /// `size * size`, row by row, true = dark.
    pub modules: Vec<bool>,
}

#[derive(Default)]
pub struct SettingsInfo {
    /// Empty when Wi-Fi is not set up.
    pub ssid: String,
    /// Empty when not connected.
    pub ip: String,
    /// Without ".local".
    pub hostname: String,
    /// dBm, meaningful when connected.
    pub rssi: i32,
    pub place: String,
    pub last_update: String,
    /// Percent and volts.
    pub battery: Option<(u8, f32)>,
    /// The running version, and briefly how the last update went.
    pub firmware: String,
    pub qr: QrCode,
    /// Access code for changes; empty shows none.
    pub code: String,
    /// Why a reset cannot be done now; empty when it can.
    pub no_reset: String,
    /// Who made the OEM setup; empty when there is none.
    pub oem_by: String,
    /// Its message, for the welcome of a device that starts from it.
    pub oem_message: String,
    /// For the welcome: when a browser first said hello (local time); empty before. `place` is then
    /// where it guessed the device is, or empty.
    pub met: String,
    /// For the sensors page: [`crate::sensorlog::history`] and [`crate::dailylog::slot`].
    pub history: Value,
    pub days: Value,
}

#[derive(Default)]
pub struct AccessPointInfo {
    pub ssid: String,
    pub password: String,
    /// Joins the network.
    pub join: QrCode,
    /// "http://192.168.4.1/"
    pub address: String,
    /// For example why the last network was not joined.
    pub message: String,
    pub closes_after_min: u64,
    /// No network is set yet: on power it then stays open.
    pub first_setup: bool,
}

const MARGIN: i32 = 32;
const VALUE_X: i32 = 230;
/// Pixels per side, on the settings page.
const QR_MAX: usize = 200;
/// The access point page has only one, so it is larger.
const AP_QR_MAX: usize = 232;

// Everything secret on the settings page is drawn inside this rectangle, and
// nothing else is.
const SECRET_LEFT: i32 = 548;
const SECRET_TOP: i32 = 90;
const SECRET_HEIGHT: i32 = 334;
const SECRET_CENTER: i32 = 664;

// The access point page: everything secret lies between these rows.
const AP_TOP: i32 = 100;
const AP_BOTTOM: i32 = 400;
const AP_QR_CENTER: i32 = 180;
const AP_QR_WIDTH: i32 = 2 * (AP_QR_CENTER - MARGIN);
const AP_STEPS: i32 = 372;

fn put(canvas: &mut Canvas, font: &Font, x: i32, y: i32, text: &str, right: i32) {
    canvas.text(font, x, y, text, Black, Align::Left, right - x);
}

fn row(canvas: &mut Canvas, y: i32, label: &str, value: &str, right: i32) {
    put(canvas, font::sans24(), MARGIN, y, label, WIDTH - MARGIN);
    put(canvas, font::sans24(), VALUE_X, y, value, right);
}

fn centred_at(canvas: &mut Canvas, font: &Font, x: i32, y: i32, text: &str, max_width: i32) {
    canvas.text(font, x, y, text, Black, Align::Center, max_width);
}

/// Centred in the secret column, and never leaving it.
fn centred(canvas: &mut Canvas, font: &Font, y: i32, text: &str) {
    centred_at(canvas, font, SECRET_CENTER, y, text, 2 * (SECRET_CENTER - SECRET_LEFT));
}

/// Draws a code centred on x, at most `most` pixels wide. Returns its height.
fn draw_qr(canvas: &mut Canvas, qr: &QrCode, x: i32, top: i32, most: usize) -> i32 {
    let n = qr.size;
    if n == 0 || n > most || qr.modules.len() < n * n {
        return 0;
    }
    let scale = (most / n) as i32;
    let left = x - n as i32 * scale / 2;
    for (i, _) in qr.modules.iter().take(n * n).enumerate().filter(|(_, &dark)| dark) {
        let (row, column) = ((i / n) as i32, (i % n) as i32);
        canvas.fill_rect(left + column * scale, top + row * scale, scale, scale, Black);
    }
    n as i32 * scale
}

/// Draws the QR code and access code, and returns where other text must end.
fn draw_secrets(canvas: &mut Canvas, info: &SettingsInfo) -> i32 {
    let height = draw_qr(canvas, &info.qr, SECRET_CENTER, 96, QR_MAX);
    if height == 0 && info.code.is_empty() {
        return WIDTH - MARGIN;
    }
    if height > 0 {
        // Where the code leads, to type instead. Under the largest one it ends just above 344.
        centred(canvas, font::sans24(), 96 + height + 2, &info.ip);
        let name = format!("{}.local", info.hostname);
        // Half an address is of no use: a long one is on the details page.
        if !info.hostname.is_empty() && text_width(font::sans18(), &name) <= 2 * (SECRET_CENTER - SECRET_LEFT) {
            centred(canvas, font::sans18(), 96 + height + 28, &name);
        }
    }
    if !info.code.is_empty() {
        centred(canvas, font::sans18(), 350, "Code for changes");
        centred(canvas, font::bold24(), 374, &info.code); // the widest code fits whole
    }
    SECRET_LEFT - 8 // keeps the QR code's quiet zone clear
}

/// A small, nearly empty battery in the top right corner of the main screen: small, so that
/// it covers little of what a layout drew there.
pub fn mark_low_battery(canvas: &mut Canvas) {
    canvas.fill_rect(774, 0, 26, 12, White);
    canvas.fill_rect(776, 1, 20, 10, Black);
    canvas.fill_rect(778, 3, 16, 6, White);
    canvas.fill_rect(796, 4, 3, 4, Black);
    canvas.fill_rect(779, 4, 3, 4, Black);
}

/// Height of the status line, at the bottom of the screen.
pub const STATUS_LINE: i32 = 26;

/// The firmware's status line: one line of text across the bottom of any scene, drawn over it,
/// only when there is something to say (a low or empty battery, a clock slowed to save it).
pub fn draw_status_line(canvas: &mut Canvas, text: &str) {
    let top = HEIGHT - STATUS_LINE;
    canvas.fill_rect(0, top, WIDTH, STATUS_LINE, White);
    canvas.fill_rect(0, top, WIDTH, 1, Black);
    canvas.text(font::sans18(), WIDTH / 2, top + 3, text, Black, Align::Center, WIDTH - 2 * MARGIN);
}

/// The settings menu and the pages it opens. Black and white only: one grey pixel would cost
/// every move of the mark a whole refresh (docs/grey.md).
pub fn draw_settings(canvas: &mut Canvas, info: &SettingsInfo, menu: &Menu) {
    canvas.clear(White);
    let title = match menu.page {
        Page::Main => "Settings",
        Page::Details => "Device details",
        Page::Sensors => "Sensors",
        Page::Reset => "Reset",
        Page::Welcome => "Welcome to OpenTabula",
    };
    put(canvas, font::bold32(), MARGIN, 20, title, WIDTH - MARGIN);
    canvas.fill_rect(MARGIN, 66, WIDTH - 2 * MARGIN, 2, Black);
    let footer = match menu.page {
        Page::Main => {
            draw_menu(canvas, info, menu);
            "Top: up     Bottom: down     Middle: choose"
        }
        Page::Welcome => {
            draw_welcome(canvas, info, menu);
            "Top: up     Bottom: down     Middle: choose"
        }
        Page::Details => {
            draw_details(canvas, info);
            "Middle: back"
        }
        Page::Sensors => {
            draw_sensors(canvas, info, menu.marked() == Item::Month);
            "Top or bottom: 2 days / 30 days     Middle: back"
        }
        Page::Reset => {
            draw_reset(canvas, info, menu);
            match menu.marked() {
                Item::Oem | Item::Defaults if info.no_reset.is_empty() => {
                    "Top: up     Bottom: down     Hold middle 2 s: reset"
                }
                _ => "Top: up     Bottom: down     Middle: choose",
            }
        }
    };
    canvas.fill_rect(MARGIN, HEIGHT - 52, WIDTH - 2 * MARGIN, 1, Black);
    put(canvas, font::sans18(), MARGIN, HEIGHT - 40, footer, WIDTH - MARGIN);
}

/// Tick marks and names under a graph: how far along, and what it says there.
type Ticks = [(f64, &'static str); 3];
const TWO_DAYS: Ticks = [(0.0, "2 days ago"), (0.5, "1 day ago"), (1.0, "now")];
const MONTH: Ticks = [(0.0, "30 days ago"), (0.5, "15 days ago"), (1.0, "yesterday")];

struct Graph<'a> {
    title: &'a str,
    unit: &'a str,
    decimals: usize,
    /// The least the graph spans from bottom to top, so that noise does not look like a change.
    least: f64,
    low: Vec<Option<f64>>,
    /// The highs, for a bar a day; empty for a line through `low`.
    high: Vec<Option<f64>>,
}

/// A number of a list; `None` for the `false` that stands for no reading.
fn real(value: &Value) -> Option<f64> {
    match value {
        Value::Int(n) => Some(*n as f64),
        Value::Number(n) => Some(*n),
        _ => None,
    }
}

/// The board's own readings as graphs: temperature, battery and, with a room sensor, humidity.
fn draw_sensors(canvas: &mut Canvas, info: &SettingsInfo, month: bool) {
    let from = if month { &info.days } else { &info.history };
    let list = |name: &str| -> Vec<Option<f64>> {
        from.get(name).map_or(Vec::new(), |v| v.items().iter().map(real).collect())
    };
    let (temp, high) = if month { (list("low"), list("high")) } else { (list("temp"), Vec::new()) };
    let mut graphs = vec![
        Graph { title: "Temperature", unit: "°", decimals: 0, least: 4.0, low: temp, high },
        Graph { title: "Battery", unit: " V", decimals: 2, least: 0.2, low: list("volts"), high: Vec::new() },
    ];
    let humidity = list("humidity");
    if humidity.iter().any(Option::is_some) {
        graphs.push(Graph { title: "Humidity", unit: "%", decimals: 0, least: 10.0, low: humidity, high: Vec::new() });
    }
    let span = if month { "The last 30 days" } else { "The last 2 days" };
    canvas.text(font::sans18(), WIDTH - MARGIN, 34, span, Black, Align::Right, 300);
    let height = (SENSORS_BOTTOM - SENSORS_TOP) / graphs.len() as i32;
    for (i, graph) in graphs.iter().enumerate() {
        draw_graph(canvas, graph, SENSORS_TOP + i as i32 * height, height, if month { &MONTH } else { &TWO_DAYS });
    }
}

const SENSORS_TOP: i32 = 74;
const SENSORS_BOTTOM: i32 = 426;
/// Room for the numbers left of a graph.
const GRAPH_LEFT: i32 = MARGIN + 72;

fn draw_graph(canvas: &mut Canvas, graph: &Graph, y: i32, height: i32, ticks: &Ticks) {
    let edge = WIDTH - MARGIN;
    let number = |v: f64| format!("{v:.*}{}", graph.decimals, graph.unit);
    put(canvas, font::bold24(), MARGIN, y + 2, graph.title, edge);
    let all: Vec<f64> = graph.low.iter().chain(&graph.high).flatten().copied().collect();
    let least = all.iter().copied().fold(f64::INFINITY, f64::min);
    let most = all.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    if all.is_empty() {
        put(canvas, font::sans18(), MARGIN, y + 40, "No readings yet. One is taken every hour or so.", edge);
        return;
    }
    // The newest value, when it is recent enough to be one, and the range.
    let range = format!("{} to {}", number(least), number(most));
    let summary = match graph.low.last() {
        Some(Some(now)) if graph.high.is_empty() => format!("{}   ({range})", number(*now)),
        _ => range,
    };
    canvas.text(font::sans18(), edge, y + 6, &summary, Black, Align::Right, edge - MARGIN - 180);

    let (top, bottom) = (y + 43, y + height - 28);
    let extra = ((graph.least - (most - least)) / 2.0).max(0.0);
    let (floor, ceiling) = (least - extra, most + extra);
    let at_y = |v: f64| bottom - ((v - floor) / (ceiling - floor) * f64::from(bottom - top)).round() as i32;
    let at_x = |along: f64| GRAPH_LEFT + (along * f64::from(edge - GRAPH_LEFT)).round() as i32;
    for (value, line) in [(ceiling, top), (floor, bottom)] {
        canvas.text(font::sans18(), GRAPH_LEFT - 8, line - 11, &number(value), Black, Align::Right, 64);
    }
    // Dots, as grey would cost a slow refresh.
    for x in (GRAPH_LEFT..=edge).step_by(6) {
        canvas.fill_rect(x, top, 1, 1, Black);
        canvas.fill_rect(x, (top + bottom) / 2, 1, 1, Black);
    }
    canvas.fill_rect(GRAPH_LEFT, bottom, edge - GRAPH_LEFT + 1, 1, Black);
    for &(along, name) in ticks {
        let x = at_x(along);
        canvas.fill_rect(x, bottom, 1, 5, Black);
        let align = if along == 0.0 {
            Align::Left
        } else if along == 1.0 {
            Align::Right
        } else {
            Align::Center
        };
        canvas.text(font::sans18(), x, bottom + 5, name, Black, align, 200);
    }
    let along = |i: usize| i as f64 / (graph.low.len().max(2) - 1) as f64;
    if !graph.high.is_empty() {
        for (i, day) in graph.low.iter().zip(&graph.high).enumerate() {
            if let (Some(low), Some(high)) = day {
                let x = (at_x(along(i)) - 5).clamp(GRAPH_LEFT + 1, edge - 10);
                canvas.fill_rect(x, at_y(*high), 10, (at_y(*low) - at_y(*high)).max(2), Black);
            }
        }
        return;
    }
    let mut before: Option<(i32, i32)> = None;
    for (i, value) in graph.low.iter().enumerate() {
        let point = value.map(|v| (at_x(along(i)), at_y(v)));
        match (before, point) {
            (Some((x0, y0)), Some((x1, y1))) => canvas.line(x0, y0, x1, y1, 2, Black),
            (None, Some((x, y))) => canvas.fill_rect(x - 1, y - 1, 3, 3, Black),
            _ => {}
        }
        before = point;
    }
}

/// One row of a menu: white on black when marked.
fn menu_row(canvas: &mut Canvas, y: i32, height: i32, right: i32, marked: bool, name: &str, detail: &str) {
    if marked {
        canvas.fill_rect(MARGIN - 8, y, right - MARGIN + 8, height - 2, Black);
    }
    let color = if marked { White } else { Black };
    let (x, room) = (MARGIN + 4, right - MARGIN - 12);
    // A lower row has its two lines closer together.
    let gap = (height - MAIN_ROW) / 2;
    let name_y = if detail.is_empty() { y + (height - 32) / 2 } else { y + gap };
    canvas.text(font::bold24(), x, name_y, name, color, Align::Left, room);
    canvas.text(font::sans18(), x, y + 25 + gap + gap / 2, detail, color, Align::Left, room);
}

const MENU_TOP: i32 = 78;
const MENU_ROW: i32 = 57;
/// The main menu has more rows, the last of one line.
const MAIN_ROW: i32 = 52;
const CLOSE_ROW: i32 = 38;
/// Where the menu's rows end, clear of the QR code.
const MENU_RIGHT: i32 = SECRET_LEFT - 24;

fn draw_menu(canvas: &mut Canvas, info: &SettingsInfo, menu: &Menu) {
    if info.ip.is_empty() {
        centred(canvas, font::bold24(), 180, "Not connected");
        centred(canvas, font::sans18(), 214, "To set up Wi-Fi, choose");
        centred(canvas, font::sans18(), 238, "\"Set up from a phone\"");
    } else {
        draw_secrets(canvas, info);
    }
    let fetched = match info.last_update.as_str() {
        now if now.starts_with("fetching") => now.to_string(),
        last => format!("Last: {last}"),
    };
    for (i, item) in menu.items().iter().enumerate() {
        let (name, detail) = match item {
            Item::Phone if info.ssid.is_empty() => ("Set up from a phone", "Wi-Fi is not set up"),
            Item::Phone => ("Set up from a phone", "Wi-Fi, location, screens"),
            Item::Fetch => ("Fetch now", fetched.as_str()),
            Item::Update => ("Update firmware", info.firmware.as_str()),
            Item::Details => ("Device details", "Signal, battery, location, firmware"),
            Item::Sensors => ("Sensors", "Graphs of temperature and battery"),
            Item::Reset => ("Reset...", "Erase everything and start again"),
            Item::Close => ("Close", ""),
            Item::Back | Item::Oem | Item::Defaults | Item::Look | Item::Month => continue,
        };
        menu_row(
            canvas,
            MENU_TOP - 6 + i as i32 * MAIN_ROW,
            if detail.is_empty() { CLOSE_ROW } else { MAIN_ROW },
            MENU_RIGHT,
            i == menu.at,
            name,
            detail,
        );
    }
}

fn draw_welcome(canvas: &mut Canvas, info: &SettingsInfo, menu: &Menu) {
    let edge = WIDTH - MARGIN;
    let prepared = !info.oem_by.is_empty();
    if !info.met.is_empty() {
        for (y, line) in [(12, format!("Connected {}", info.met)), (38, info.place.clone())] {
            canvas.text(font::sans18(), edge, y, &line, Black, Align::Right, 280);
        }
    }
    for (i, item) in menu.items().iter().enumerate() {
        let (name, detail) = match item {
            Item::Phone if prepared => ("Set up from a phone", "Your Wi-Fi, and what else it still needs"),
            Item::Phone => ("Set up from a phone", "A few questions, each can be skipped"),
            _ if prepared => ("Look around first", "Its screens as they are; set up whenever you like"),
            _ => ("Look around first", "Sample screens; set up whenever you like"),
        };
        menu_row(canvas, MENU_TOP + i as i32 * MENU_ROW, MENU_ROW, edge, i == menu.at, name, detail);
    }
    let mut y = 220;
    if prepared {
        put(canvas, font::bold24(), MARGIN, 208, &format!("Prepared for you by {}", info.oem_by), edge);
        for (i, line) in wrap(font::sans18(), &info.oem_message, edge - MARGIN, 2).iter().enumerate() {
            put(canvas, font::sans18(), MARGIN, 240 + 26 * i as i32, line, edge);
        }
        y = 304;
    }
    put(canvas, font::bold24(), MARGIN, y, "To set up, you need:", edge);
    let lines = [
        "a phone or a computer with Wi-Fi, and your Wi-Fi password.",
        "Or a USB cable, and Quick setup on the website's helper page.",
        "Until then this device connects to nothing.",
    ];
    for (i, line) in lines.into_iter().enumerate() {
        put(canvas, font::sans18(), MARGIN, y + 34 + 26 * i as i32, line, edge);
    }
    if !prepared {
        put(canvas, font::sans18(), MARGIN, 366, "If it is asleep, any button wakes it.", edge);
    }
}

fn draw_reset(canvas: &mut Canvas, info: &SettingsInfo, menu: &Menu) {
    let edge = WIDTH - MARGIN;
    let to_oem = format!("Reset to the setup by {}", info.oem_by);
    let below = MENU_ROW * (menu.items().len() as i32 - 2);
    for (i, item) in menu.items().iter().enumerate() {
        let (name, detail) = match item {
            Item::Back => ("Cancel", "Change nothing"),
            Item::Oem => (to_oem.as_str(), "Its screens and settings again; you add your Wi-Fi"),
            _ => ("Reset to OpenTabula defaults", "Then set it up again, as when new"),
        };
        menu_row(canvas, MENU_TOP + i as i32 * MENU_ROW, MENU_ROW, edge, i == menu.at, name, detail);
    }
    put(canvas, font::bold24(), MARGIN, 220 + below, "This erases everything saved on the device:", edge);
    let lines = [
        "Wi-Fi, location, screens, calendar, addresses, passwords,",
        "packages, fetched data and sensor readings.",
        if menu.oem {
            "The firmware and the prepared setup stay. A reset cannot be undone."
        } else {
            "The firmware stays as it is. A reset cannot be undone."
        },
    ];
    for (i, line) in lines.into_iter().enumerate() {
        put(canvas, font::sans18(), MARGIN, 256 + below + 26 * i as i32, line, edge);
    }
    put(canvas, font::bold24(), MARGIN, 360 + below / 2, &info.no_reset, edge);
}

fn draw_details(canvas: &mut Canvas, info: &SettingsInfo) {
    let edge = WIDTH - MARGIN;
    let connected = !info.ip.is_empty();
    let right = if connected { draw_secrets(canvas, info) } else { edge };
    put(canvas, font::sans18(), MARGIN, 88, "IP address", edge);
    if connected {
        put(canvas, font::bold48(), MARGIN, 116, &info.ip, right);
        put(canvas, font::sans24(), MARGIN, 180, &format!("http://{}.local/", info.hostname), right);
    } else {
        put(canvas, font::bold48(), MARGIN, 116, "Not connected", edge);
    }

    row(canvas, 226, "Wi-Fi", if info.ssid.is_empty() { "not set up" } else { &info.ssid }, right);
    let signal = if connected { format!("{} dBm", info.rssi) } else { "-".into() };
    row(canvas, 258, "Signal", &signal, right);
    row(canvas, 290, "Location", &info.place, right);
    row(canvas, 322, "Last update", &info.last_update, right);
    let battery = match info.battery {
        Some((percent, volts)) => format!("{percent}%  ({volts:.2} V)"),
        None => "unknown".into(),
    };
    row(canvas, 354, "Battery", &battery, right);
    row(canvas, 386, "Firmware", if info.firmware.is_empty() { "-" } else { &info.firmware }, right);
}

/// Paints over the QR code and access code of a drawn settings page, for copies
/// that leave the device.
pub fn hide_settings_secrets(canvas: &mut Canvas) {
    canvas.fill_rect(SECRET_LEFT, SECRET_TOP, WIDTH - SECRET_LEFT, SECRET_HEIGHT, White);
    canvas.rect(SECRET_CENTER - 100, 100, 200, 200, Black);
    centred(canvas, font::sans18(), 176, "QR and code");
    centred(canvas, font::sans18(), 202, "hidden on the web");
}

pub fn draw_access_point(canvas: &mut Canvas, info: &AccessPointInfo) {
    canvas.clear(White);
    put(canvas, font::bold32(), MARGIN, 20, "Access point", WIDTH - MARGIN);
    canvas.fill_rect(MARGIN, 70, WIDTH - 2 * MARGIN, 2, Black);
    draw_qr(canvas, &info.join, AP_QR_CENTER, 104, AP_QR_MAX);
    centred_at(canvas, font::sans18(), AP_QR_CENTER, 344, &info.ssid, AP_QR_WIDTH);
    centred_at(canvas, font::bold24(), AP_QR_CENTER, 368, &info.password, AP_QR_WIDTH);

    // The QR code can only join; the phone then opens the page itself (its check for internet is
    // sent there), or the person types the address.
    let edge = WIDTH - MARGIN;
    put(canvas, font::bold24(), AP_STEPS, 120, "1. Scan to join this Wi-Fi", edge);
    put(canvas, font::sans18(), AP_STEPS, 154, "Or use the name and password below it.", edge);
    put(canvas, font::bold24(), AP_STEPS, 212, "2. The setup page opens", edge);
    put(canvas, font::sans18(), AP_STEPS, 246, "Tap \"Sign in\" if the phone asks. If not, go to:", edge);
    put(canvas, font::bold24(), AP_STEPS, 280, &info.address, edge);

    centred_at(canvas, font::sans18(), WIDTH / 2, 404, &info.message, WIDTH - 2 * MARGIN);
    canvas.fill_rect(MARGIN, HEIGHT - 52, WIDTH - 2 * MARGIN, 1, Black);
    let closes = if info.first_setup { "On battery it closes" } else { "It closes by itself" };
    let footer = format!("Middle button: close. {closes} after {} minutes unused.", info.closes_after_min);
    put(canvas, font::sans18(), MARGIN, HEIGHT - 40, &footer, WIDTH - MARGIN);
}

/// The status line under a sample screen: which one, and that nothing on it is real.
pub fn sample_note(shown: usize, count: usize) -> String {
    format!("Sample data, screen {shown} of {count}.  Top, bottom: more.  Hold middle 2 s: set up")
}

/// On the status line while no network is set, under a scene that was chosen.
pub const NO_NETWORK_NOTE: &str = "No Wi-Fi set: hold the middle button for 2 seconds";

/// Paints over the QR code and the password.
pub fn hide_access_point_secrets(canvas: &mut Canvas) {
    canvas.fill_rect(0, AP_TOP, WIDTH, AP_BOTTOM - AP_TOP, White);
    centred_at(canvas, font::sans24(), WIDTH / 2, 240, "QR code and password hidden on the web", WIDTH - 2 * MARGIN);
}
