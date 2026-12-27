//! Screens drawn by the firmware itself: they must work even when the layout
//! script is broken.

use crate::canvas::{Align, Black, Canvas, White, HEIGHT, WIDTH};
use crate::font::{self, Font};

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
        centred(canvas, font::sans18(), 96 + height + 10, "Scan to open");
    }
    if !info.code.is_empty() {
        centred(canvas, font::sans18(), 344, "Code for changes");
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

pub fn draw_settings(canvas: &mut Canvas, info: &SettingsInfo) {
    let edge = WIDTH - MARGIN;
    canvas.clear(White);
    put(canvas, font::bold32(), MARGIN, 20, "Settings", edge);
    canvas.fill_rect(MARGIN, 70, WIDTH - 2 * MARGIN, 2, Black);

    let right = draw_secrets(canvas, info);
    let connected = !info.ip.is_empty();
    put(canvas, font::sans18(), MARGIN, 88, "IP address", edge);
    if connected {
        put(canvas, font::bold48(), MARGIN, 116, &info.ip, right);
        put(canvas, font::sans24(), MARGIN, 180, &format!("http://{}.local/", info.hostname), right);
    } else {
        put(canvas, font::bold48(), MARGIN, 116, "Not connected", edge);
        let advice = if info.ssid.is_empty() {
            "Press the top button to set up Wi-Fi"
        } else {
            "Press the top button to change Wi-Fi"
        };
        put(canvas, font::sans24(), MARGIN, 180, advice, edge);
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

    canvas.fill_rect(MARGIN, HEIGHT - 52, WIDTH - 2 * MARGIN, 1, Black);
    let footer = "Top: access point     Middle: back     Bottom: fetch now, hold to update";
    put(canvas, font::sans18(), MARGIN, HEIGHT - 40, footer, edge);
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

/// In place of the default scene while no network has been set and no scene chosen.
pub fn draw_not_set_up(canvas: &mut Canvas) {
    canvas.clear(White);
    let width = WIDTH - 2 * MARGIN;
    centred_at(canvas, font::bold32(), WIDTH / 2, 150, "Not set up yet", width);
    centred_at(canvas, font::sans24(), WIDTH / 2, 218, "Hold the middle button for 2 seconds to start setup.", width);
    centred_at(
        canvas,
        font::sans18(),
        WIDTH / 2,
        268,
        "You need a phone or a computer, and your Wi-Fi password.",
        width,
    );
}

/// The same, as a note under a scene that was chosen.
pub const NO_NETWORK_NOTE: &str = "No Wi-Fi set: hold the middle button for 2 seconds";

/// Paints over the QR code and the password.
pub fn hide_access_point_secrets(canvas: &mut Canvas) {
    canvas.fill_rect(0, AP_TOP, WIDTH, AP_BOTTOM - AP_TOP, White);
    centred_at(canvas, font::sans24(), WIDTH / 2, 240, "QR code and password hidden on the web", WIDTH - 2 * MARGIN);
}
