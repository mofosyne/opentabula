//! OpenTabula firmware in Rust: proof of concept.
//!
//! Joins the Wi-Fi saved by the C++ firmware, fetches the Open-Meteo forecast,
//! draws `weather.lua` through the Lua host, shows it on the panel and serves
//! the screen and status on the network. Not yet: access point, changing
//! settings, calendar, `.local` name, QR code, battery, deep sleep.

mod net;
mod panel;
mod store;
mod web;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use esp_idf_svc::hal::delay::FreeRtos;
use esp_idf_svc::hal::gpio::{AnyIOPin, PinDriver, Pull};
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::hal::spi::config::{Config as SpiConfig, DriverConfig};
use esp_idf_svc::hal::spi::{Dma, SpiDeviceDriver, SpiDriver};
use esp_idf_svc::hal::units::FromValueType;
use log::info;

use opentabula_core::canvas::{Align, Black, Canvas, White, FRAME_BYTES};
use opentabula_core::font::find_font;
use opentabula_core::pages::{draw_settings, SettingsInfo};
use opentabula_core::press::{Press, PressEvent};
use opentabula_core::slots::Value;
use opentabula_core::weather::{open_meteo_url, parse_open_meteo};
use opentabula_script::{run, Context, Limits};

const LAYOUT: &str = include_str!("../../../firmware/scripts/weather.lua");
const HOSTNAME: &str = "opentabula";
const FORECAST_DAYS: u32 = 5;
const UPDATE_EVERY: Duration = Duration::from_secs(30 * 60);
const RETRY_EVERY: Duration = Duration::from_secs(2 * 60);
const STALE_AFTER: Duration = Duration::from_secs(2 * 60 * 60);
const REFRESH_AT_MOST: Duration = Duration::from_secs(60);

/// What the web pages read, shared with the drawing loop.
pub struct Shared {
    /// The frame on the panel.
    pub shown: Vec<u8>,
    pub slots: Value,
    pub screen_version: u32,
    pub ip: String,
    pub ssid: String,
    pub rssi: i32,
    pub place: String,
    pub last_update: String,
    pub stale: bool,
    pub script: String,
    pub page: &'static str,
    pub started: Instant,
}

impl Shared {
    pub fn status(&self) -> Value {
        let mut status = Value::map();
        status
            .set("firmware", "rust proof of concept")
            .set("page", self.page)
            .set("screen_version", self.screen_version as i64)
            .set("hostname", HOSTNAME)
            .set("ip", self.ip.as_str())
            .set("ssid", self.ssid.as_str())
            .set("rssi", self.rssi as i64)
            .set("place", self.place.as_str())
            .set("last_update", self.last_update.as_str())
            .set("stale", self.stale)
            .set("script", self.script.as_str())
            .set("uptime_s", self.started.elapsed().as_secs() as i64);
        status
    }
}

/// Days since 1970 to (year, month, day), and the weekday (0 = Sunday).
fn civil(days: i64) -> (i64, u32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = yoe + era * 400 + i64::from(month <= 2);
    let weekday = (days + 4).rem_euclid(7) as u32;
    (year, month, day, weekday)
}

/// "09:30" and "Sat 28 Nov" for a local time.
fn updated_strings(local: i64) -> (String, String) {
    const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (_, month, day, weekday) = civil(local.div_euclid(86_400));
    let seconds = local.rem_euclid(86_400);
    (
        format!("{:02}:{:02}", seconds / 3600, seconds % 3600 / 60),
        format!("{} {} {}", DAYS[weekday as usize], day, MONTHS[month as usize - 1]),
    )
}

struct Device {
    config: store::Config,
    shared: Arc<Mutex<Shared>>,
    frame: Vec<u8>,
    utc_offset: i64,
    fetched_at: Option<Instant>,
    drawn_stale: bool,
    show_settings: bool,
}

impl Device {
    fn stale(&self) -> bool {
        self.fetched_at.is_some_and(|at| at.elapsed() >= STALE_AFTER)
    }

    /// Draws the layout script's picture of the slots as they are now.
    fn draw_main(&mut self) {
        let stale = self.stale();
        self.drawn_stale = stale;
        let mut slots = self.shared.lock().unwrap().slots.clone();
        if let Some(weather) = slots.get_mut("weather") {
            weather.set("stale", stale);
        }
        let now = net::unix_time() as i64;
        let local_time = if self.fetched_at.is_some() && now > 1_700_000_000 { now + self.utc_offset } else { 0 };
        let context = Context { local_time, battery_volts: 0.0, battery_percent: -1 };
        let outcome = run(LAYOUT, "weather.lua", &mut self.frame, &slots, context, Limits::default());
        let summary = if outcome.ok {
            format!("ok, {} ms, {} bytes", outcome.milliseconds, outcome.peak_memory)
        } else {
            // Never leave a blank or half-drawn screen.
            let mut canvas = Canvas::new(&mut self.frame);
            canvas.clear(White);
            canvas.text(find_font("bold32").unwrap(), 24, 24, "Script error", Black, Align::Left, 0);
            canvas.text(find_font("sans18").unwrap(), 24, 90, &outcome.error, Black, Align::Left, 752);
            format!("error: {}", outcome.error)
        };
        info!("script: {summary}");
        let mut shared = self.shared.lock().unwrap();
        shared.script = summary;
        shared.stale = stale;
        shared.page = "weather";
    }

    fn draw_settings_page(&mut self) {
        let shared = self.shared.lock().unwrap();
        let info = SettingsInfo {
            ssid: self.config.ssid.clone(),
            ip: shared.ip.clone(),
            hostname: HOSTNAME.into(),
            rssi: shared.rssi,
            place: self.config.place.clone(),
            last_update: shared.last_update.clone(),
            battery: None,
            qr: Default::default(),
            code: String::new(),
        };
        drop(shared);
        draw_settings(&mut Canvas::new(&mut self.frame), &info);
        self.shared.lock().unwrap().page = "settings";
    }

    fn draw(&mut self) {
        if self.show_settings {
            self.draw_settings_page();
        } else {
            self.draw_main();
        }
    }

    fn update(&mut self, net: &mut Option<net::Net>) -> bool {
        let result = (|| -> Result<(), net::Error> {
            let net = net.as_mut().ok_or("Wi-Fi not set")?;
            net.connect().map_err(|_| "cannot join Wi-Fi")?;
            {
                let mut shared = self.shared.lock().unwrap();
                shared.ip = net.ip();
                shared.rssi = net.rssi();
            }
            net.sync_clock()?;
            let url = open_meteo_url(self.config.latitude, self.config.longitude, FORECAST_DAYS);
            let body = net::https_get(&url, 32 * 1024)?;
            let forecast = parse_open_meteo(&body, &self.config.place).ok_or("no forecast in the answer")?;
            self.utc_offset = forecast.utc_offset;
            let (updated, updated_day) = updated_strings(net::unix_time() as i64 + forecast.utc_offset);
            let mut weather = forecast.slot;
            weather.set("updated", updated).set("updated_day", updated_day).set("stale", false);
            self.shared.lock().unwrap().slots.set("weather", weather);
            self.fetched_at = Some(Instant::now());
            Ok(())
        })();
        let text = match &result {
            Ok(()) => "ok".to_string(),
            Err(e) => e.to_string(),
        };
        info!("update: {text}");
        self.shared.lock().unwrap().last_update = text;
        result.is_ok()
    }
}

fn main() {
    esp_idf_svc::sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    info!("opentabula: rust firmware starting");
    if let Err(e) = store::init() {
        info!("store: {e}");
    }
    let config = store::load();

    let peripherals = Peripherals::take().expect("peripherals");
    let pins = peripherals.pins;
    // The panel's power rail.
    let mut power = PinDriver::output(pins.gpio43).expect("power pin");
    power.set_high().ok();
    let spi = SpiDriver::new(peripherals.spi2, pins.gpio7, pins.gpio9, None::<AnyIOPin>, &DriverConfig::new().dma(Dma::Auto(4096)))
        .expect("spi");
    let mut panel = panel::Panel {
        spi: SpiDeviceDriver::new(spi, None::<AnyIOPin>, &SpiConfig::new().baudrate(4.MHz().into())).expect("spi device"),
        cs: PinDriver::output(pins.gpio44).expect("cs"),
        dc: PinDriver::output(pins.gpio10).expect("dc"),
        reset: PinDriver::output(pins.gpio38).expect("reset"),
        busy: PinDriver::input(pins.gpio4, Pull::Floating).expect("busy"),
    };
    let top = PinDriver::input(pins.gpio2, Pull::Floating).expect("button");
    let middle = PinDriver::input(pins.gpio3, Pull::Floating).expect("button");
    let bottom = PinDriver::input(pins.gpio5, Pull::Floating).expect("button");

    let shared = Arc::new(Mutex::new(Shared {
        shown: vec![0xFF; FRAME_BYTES],
        slots: Value::map(),
        screen_version: 0,
        ip: String::new(),
        ssid: config.ssid.clone(),
        rssi: 0,
        place: config.place.clone(),
        last_update: "not yet".into(),
        stale: false,
        script: "not run".into(),
        page: "weather",
        started: Instant::now(),
    }));
    let mut net = if config.ssid.is_empty() {
        None
    } else {
        match net::Net::new(peripherals.modem, &config.ssid, &config.password) {
            Ok(net) => Some(net),
            Err(e) => {
                info!("wifi: {e}");
                None
            }
        }
    };
    let mut device = Device {
        config,
        shared: shared.clone(),
        frame: vec![0xFF; FRAME_BYTES],
        utc_offset: 0,
        fetched_at: None,
        drawn_stale: false,
        show_settings: false,
    };

    let mut server = None;
    let mut next_update = Instant::now();
    let mut last_refresh = Instant::now() - REFRESH_AT_MOST;
    let mut presses = [Press::default(); 3];
    let mut drawn_once = false;
    let start = Instant::now();
    loop {
        let mut redraw = false;
        if Instant::now() >= next_update {
            let ok = device.update(&mut net);
            next_update = Instant::now() + if ok { UPDATE_EVERY } else { RETRY_EVERY };
            if server.is_none() && net.is_some() && !shared.lock().unwrap().ip.is_empty() {
                server = web::start(shared.clone()).map_err(|e| info!("web: {e}")).ok();
            }
            redraw = ok || !drawn_once;
        }
        if !device.show_settings && device.stale() && !device.drawn_stale {
            redraw = true;
        }
        let now_ms = start.elapsed().as_millis() as u32;
        let events = [top.is_low(), middle.is_low(), bottom.is_low()];
        for (i, down) in events.into_iter().enumerate() {
            match (i, presses[i].sample(down, now_ms)) {
                (1, Some(PressEvent::Short)) => {
                    device.show_settings = !device.show_settings;
                    info!("button: {}", if device.show_settings { "settings" } else { "back" });
                    redraw = true;
                }
                (0 | 2, Some(PressEvent::Short)) if !device.show_settings => {
                    if last_refresh.elapsed() >= REFRESH_AT_MOST {
                        info!("button: refresh");
                        last_refresh = Instant::now();
                        next_update = Instant::now();
                    }
                }
                _ => {}
            }
        }
        if redraw {
            device.draw();
            drawn_once = true;
            let differs = shared.lock().unwrap().shown != device.frame;
            if differs {
                let started = Instant::now();
                match panel.show(&device.frame) {
                    Ok(Some(ms)) => info!("panel: refreshed, busy {ms} ms, {} ms in all", started.elapsed().as_millis()),
                    Ok(None) => info!("panel: no completion signal"),
                    Err(e) => info!("panel: {e}"),
                }
                let mut s = shared.lock().unwrap();
                s.shown.copy_from_slice(&device.frame);
                s.screen_version = s.screen_version.wrapping_add(1);
            } else {
                info!("panel: unchanged, not refreshed");
            }
        }
        FreeRtos::delay_ms(20);
    }
}
