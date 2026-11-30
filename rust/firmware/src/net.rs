//! Wi-Fi, network time and HTTPS.

use core::time::Duration;

use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::modem::Modem;
use esp_idf_svc::http::client::{Configuration as HttpConfig, EspHttpConnection};
use esp_idf_svc::http::Method;
use esp_idf_svc::sntp::{EspSntp, SyncStatus};
use esp_idf_svc::sys;
use esp_idf_svc::wifi::{BlockingWifi, ClientConfiguration, Configuration, EspWifi};

pub type Error = Box<dyn std::error::Error>;

pub struct Net {
    wifi: BlockingWifi<EspWifi<'static>>,
    _clock: Option<EspSntp<'static>>,
    clock_set: bool,
}

/// Certificates need the date; any time before this means the clock is not set.
const CLOCK_SET_AFTER: u64 = 1_700_000_000;

pub fn unix_time() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl Net {
    pub fn new(modem: Modem<'static>, ssid: &str, password: &str) -> Result<Net, Error> {
        let events = EspSystemEventLoop::take()?;
        let mut wifi = BlockingWifi::wrap(EspWifi::new(modem, events.clone(), None)?, events)?;
        wifi.set_configuration(&Configuration::Client(ClientConfiguration {
            ssid: ssid.try_into().map_err(|_| "network name too long")?,
            password: password.try_into().map_err(|_| "password too long")?,
            ..Default::default()
        }))?;
        wifi.start()?;
        Ok(Net { wifi, _clock: None, clock_set: false })
    }

    /// Joins the network if not already on it.
    pub fn connect(&mut self) -> Result<(), Error> {
        if self.wifi.is_connected()? {
            return Ok(());
        }
        self.wifi.connect()?;
        self.wifi.wait_netif_up()?;
        Ok(())
    }

    pub fn ip(&self) -> String {
        self.wifi.wifi().sta_netif().get_ip_info().map(|i| i.ip.to_string()).unwrap_or_default()
    }

    pub fn rssi(&self) -> i32 {
        let mut info: sys::wifi_ap_record_t = Default::default();
        if unsafe { sys::esp_wifi_sta_get_ap_info(&mut info) } == sys::ESP_OK {
            info.rssi as i32
        } else {
            0
        }
    }

    pub fn sync_clock(&mut self) -> Result<(), Error> {
        if self.clock_set || unix_time() > CLOCK_SET_AFTER {
            self.clock_set = true;
            return Ok(());
        }
        let clock = EspSntp::new_default()?;
        // Reading the status "completed" resets it, so remember what was read.
        for _ in 0..150 {
            std::thread::sleep(Duration::from_millis(100));
            if clock.get_sync_status() == SyncStatus::Completed || unix_time() > CLOCK_SET_AFTER {
                self.clock_set = true;
                break;
            }
        }
        self._clock = Some(clock);
        if self.clock_set {
            Ok(())
        } else {
            Err("cannot get the time".into())
        }
    }
}

/// GETs an https:// address; fails above `limit` bytes. The address is never
/// put in an error, so a private one cannot leak through the status page.
pub fn https_get(url: &str, limit: usize) -> Result<String, Error> {
    let mut http = EspHttpConnection::new(&HttpConfig {
        crt_bundle_attach: Some(sys::esp_crt_bundle_attach),
        timeout: Some(Duration::from_secs(15)),
        ..Default::default()
    })?;
    http.initiate_request(Method::Get, url, &[])?;
    http.initiate_response()?;
    let status = http.status();
    if status != 200 {
        return Err(format!("HTTP {status}").into());
    }
    let mut body = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let n = http.read(&mut chunk)?;
        if n == 0 {
            break;
        }
        if body.len() + n > limit {
            return Err("answer too large".into());
        }
        body.extend_from_slice(&chunk[..n]);
    }
    String::from_utf8(body).map_err(|_| "answer is not text".into())
}
