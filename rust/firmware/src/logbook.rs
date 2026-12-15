//! The console's last lines, kept in RAM for the device page's Log tab (`GET /log.txt`), so a
//! problem can be read without a USB cable. Lost on a reset. Every `println!` and every
//! `info!`-level log line of the firmware is kept; a line that must stay on the cable (a push
//! key) is printed with `std::println!` instead.

use std::collections::VecDeque;
use std::sync::Mutex;

use esp_idf_svc::log::{EspIdfLogFilter, EspIdfLogger};

/// About 60 KB at most.
const LINES: usize = 300;
const LINE_BYTES: usize = 200;

static KEPT: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

/// Keeps `text`, one entry per line, each with the seconds since the start.
pub fn keep(text: &str) {
    let ms = unsafe { esp_idf_svc::sys::esp_timer_get_time() } / 1000;
    let Ok(mut kept) = KEPT.lock() else { return };
    for line in text.lines().map(str::trim_end).filter(|line| !line.is_empty()) {
        let mut end = line.len().min(LINE_BYTES);
        while !line.is_char_boundary(end) {
            end -= 1;
        }
        if kept.len() == LINES {
            kept.pop_front();
        }
        kept.push_back(format!("{}.{} {}", ms / 1000, ms % 1000 / 100, &line[..end]));
    }
}

/// The kept lines, oldest first.
pub fn text() -> String {
    let Ok(kept) = KEPT.lock() else { return String::new() };
    let mut out = String::with_capacity(kept.iter().map(|line| line.len() + 1).sum());
    for line in kept.iter() {
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// ESP-IDF's logger, which also keeps what it prints at info level or above.
struct Keeper(EspIdfLogger<EspIdfLogFilter>);

static KEEPER: Keeper = Keeper(EspIdfLogger::new(EspIdfLogFilter::new()));

impl log::Log for Keeper {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        self.0.enabled(metadata)
    }

    fn log(&self, record: &log::Record) {
        self.0.log(record);
        if record.level() <= log::Level::Info && self.0.enabled(record.metadata()) {
            keep(&record.args().to_string());
        }
    }

    fn flush(&self) {
        self.0.flush();
    }
}

/// In place of `EspLogger::initialize_default`.
pub fn init() {
    if log::set_logger(&KEEPER).is_ok() {
        KEEPER.0.filter().initialize();
    }
}
