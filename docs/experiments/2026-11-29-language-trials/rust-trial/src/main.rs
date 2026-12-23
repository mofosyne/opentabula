//! Trial: can Rust do what the firmware needs on this board? It runs Lua under
//! limits, draws on the panel, joins the saved Wi-Fi and makes one HTTPS request.

mod frame;
mod lua;
mod panel;

use core::ffi::CStr;
use core::time::Duration;

use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::delay::FreeRtos;
use esp_idf_svc::hal::gpio::{PinDriver, Pull};
use esp_idf_svc::hal::peripherals::Peripherals;
use esp_idf_svc::hal::spi::config::{Config as SpiConfig, DriverConfig};
use esp_idf_svc::hal::spi::{Dma, SpiDeviceDriver, SpiDriver};
use esp_idf_svc::hal::units::FromValueType;
use esp_idf_svc::http::client::{Configuration as HttpConfig, EspHttpConnection};
use esp_idf_svc::http::Method;
use esp_idf_svc::sntp::{EspSntp, SyncStatus};
use esp_idf_svc::sys;
use esp_idf_svc::wifi::{BlockingWifi, ClientConfiguration, Configuration, EspWifi};
use log::info;

// The same forecast the firmware fetches, for its default coordinates.
const URL: &str = "https://api.open-meteo.com/v1/forecast?latitude=-37.81&longitude=144.96\
                   &daily=temperature_2m_max&timezone=auto&forecast_days=1";

// A border and a staircase, drawn by calling back into Rust.
const DRAWING: &str = "rect(0, 0, 800, 480) rect(8, 8, 784, 464, 1)\n\
                       for i = 0, 9 do rect(40 + 72 * i, 400 - 32 * i, 64, 40 + 32 * i) end";

fn memory(label: &str) {
    unsafe {
        info!(
            "trial: memory {label}: {} internal, {} PSRAM free",
            sys::heap_caps_get_free_size(sys::MALLOC_CAP_INTERNAL),
            sys::heap_caps_get_free_size(sys::MALLOC_CAP_SPIRAM)
        );
    }
}

fn verdict(name: &str, passed: bool, detail: &str) {
    info!("trial: {} {name}: {detail}", if passed { "PASS" } else { "FAIL" });
}

fn lua_checks(frame: &mut frame::Frame) {
    let limits = || lua::Limits { memory: 512 * 1024, instructions: 2_000_000 };
    let start = unsafe { sys::esp_timer_get_time() };
    let report = lua::run(DRAWING, frame, limits());
    let ms = unsafe { sys::esp_timer_get_time() - start } / 1000;
    let black = frame.black_pixels();
    verdict(
        "lua draws",
        report.error.is_none() && black > 10_000,
        &format!("{ms} ms, {} bytes peak, {black} black pixels, error {:?}", report.peak_memory, report.error),
    );
    // Each must come back as an error, with the program still running.
    let cases = [
        ("endless loop", "while true do end", "instruction limit"),
        ("loop inside pcall", "while true do pcall(function() while true do end end) end", "instruction limit"),
        ("memory bomb", "local t = {} while true do t[#t+1] = string.rep('x', 10000) .. #t end", "memory"),
        ("bad argument to Rust", "rect('a')", "number expected"),
        ("script error", "error('boom')", "boom"),
        ("syntax error", "function (", "trial:1:"),
    ];
    memory("before 300 failing scripts");
    for round in 0..50 {
        for (name, script, expected) in cases {
            let report = lua::run(script, &mut frame::Frame::white(), limits());
            let error = report.error.unwrap_or_default();
            let passed = error.contains(expected);
            if round == 0 || !passed {
                verdict(name, passed, &error);
            }
        }
        FreeRtos::delay_ms(1);
    }
    memory("after 300 failing scripts");
}

/// A string saved by the current firmware. Read only; nothing is ever erased.
fn saved(namespace: &CStr, key: &CStr) -> Option<String> {
    unsafe {
        let mut handle = 0;
        if sys::nvs_open(namespace.as_ptr(), sys::nvs_open_mode_t_NVS_READONLY, &mut handle) != sys::ESP_OK {
            return None;
        }
        let mut buffer = [0u8; 128];
        let mut len = buffer.len();
        let read = sys::nvs_get_str(handle, key.as_ptr(), buffer.as_mut_ptr() as *mut _, &mut len);
        sys::nvs_close(handle);
        if read != sys::ESP_OK || len == 0 {
            return None;
        }
        String::from_utf8(buffer[..len - 1].to_vec()).ok()
    }
}

fn network(modem: esp_idf_svc::hal::modem::Modem) -> anyhow_lite::Result {
    // Not esp-idf-svc's wrapper, which may erase the store when it cannot open it.
    sys::esp!(unsafe { sys::nvs_flash_init() })?;
    let (Some(ssid), Some(password)) = (saved(c"ot", c"ssid"), saved(c"ot", c"pass")) else {
        return Err("no saved Wi-Fi".into());
    };
    let events = EspSystemEventLoop::take()?;
    let mut wifi = BlockingWifi::wrap(EspWifi::new(modem, events.clone(), None)?, events)?;
    wifi.set_configuration(&Configuration::Client(ClientConfiguration {
        ssid: ssid.as_str().try_into().map_err(|_| "network name too long")?,
        password: password.as_str().try_into().map_err(|_| "password too long")?,
        ..Default::default()
    }))?;
    let start = unsafe { sys::esp_timer_get_time() };
    wifi.start()?;
    wifi.connect()?;
    wifi.wait_netif_up()?;
    let ms = unsafe { sys::esp_timer_get_time() - start } / 1000;
    verdict("wifi", true, &format!("joined in {ms} ms"));

    // Certificates need the date.
    let clock = EspSntp::new_default()?;
    // Reading the status "completed" resets it, so remember what was read.
    let synced = (0..150).any(|_| {
        FreeRtos::delay_ms(100);
        clock.get_sync_status() == SyncStatus::Completed
    });
    let year_ok = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .is_ok_and(|since| since.as_secs() > 1_700_000_000);
    verdict("clock", synced && year_ok, "network time");

    let mut http = EspHttpConnection::new(&HttpConfig {
        crt_bundle_attach: Some(sys::esp_crt_bundle_attach),
        timeout: Some(Duration::from_secs(15)),
        ..Default::default()
    })?;
    http.initiate_request(Method::Get, URL, &[])?;
    http.initiate_response()?;
    let status = http.status();
    let mut body = Vec::new();
    let mut chunk = [0u8; 512];
    loop {
        let n = http.read(&mut chunk)?;
        if n == 0 || body.len() > 8192 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    let found = String::from_utf8_lossy(&body).contains("temperature_2m_max");
    verdict("https", status == 200 && found, &format!("status {status}, {} bytes", body.len()));
    memory("with Wi-Fi up");
    Ok(())
}

// A boxed error is all the trial needs.
mod anyhow_lite {
    pub type Result = core::result::Result<(), Box<dyn std::error::Error>>;
}

fn main() -> anyhow_lite::Result {
    sys::link_patches();
    esp_idf_svc::log::EspLogger::initialize_default();
    FreeRtos::delay_ms(3000); // let the host open the USB port
    info!("trial: start");
    memory("at start");

    let peripherals = Peripherals::take()?;
    let pins = peripherals.pins;

    // The panel's power rail.
    let mut power = PinDriver::output(pins.gpio43)?;
    power.set_high()?;

    let mut picture = frame::Frame::white();
    lua_checks(&mut picture);

    let spi = SpiDriver::new(
        peripherals.spi2,
        pins.gpio7,
        pins.gpio9,
        None::<panel::AnyPin>,
        &DriverConfig::new().dma(Dma::Auto(4096)),
    )?;
    let mut panel = panel::Panel {
        spi: SpiDeviceDriver::new(spi, None::<panel::AnyPin>, &SpiConfig::new().baudrate(4.MHz().into()))?,
        cs: PinDriver::output(pins.gpio44)?,
        dc: PinDriver::output(pins.gpio10)?,
        reset: PinDriver::output(pins.gpio38)?,
        busy: PinDriver::input(pins.gpio4, Pull::Floating)?,
    };
    match panel.show(&picture.0)? {
        Some(ms) => verdict("panel", true, &format!("refresh took {ms} ms")),
        None => verdict("panel", false, "no completion signal on BUSY"),
    }

    if let Err(error) = network(peripherals.modem) {
        verdict("network", false, &error.to_string());
    }
    info!("trial: done");
    loop {
        FreeRtos::delay_ms(1000);
    }
}
