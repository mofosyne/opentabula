//! Wi-Fi (joining a network, or the device's own access point), network time
//! and HTTPS.

use core::time::Duration;

use esp_idf_svc::eventloop::EspSystemEventLoop;
use esp_idf_svc::hal::modem::Modem;
use esp_idf_svc::http::client::{Configuration as HttpConfig, EspHttpConnection};
use esp_idf_svc::http::Method;
use esp_idf_svc::sntp::{EspSntp, SyncStatus};
use esp_idf_svc::sys;
use esp_idf_svc::wifi::{AccessPointConfiguration, AuthMethod, BlockingWifi, ClientConfiguration, Configuration, EspWifi};

pub type Error = Box<dyn std::error::Error>;

pub struct Net {
    wifi: BlockingWifi<EspWifi<'static>>,
    _clock: Option<EspSntp<'static>>,
    clock_set: bool,
    /// The network last given to `join`, while joined.
    joined: Option<(String, String)>,
    ap: bool,
}

/// Certificates need the date; any time before this means the clock is not set.
const CLOCK_SET_AFTER: u64 = 1_700_000_000;

pub fn unix_time() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Unpredictable once the radio is on.
pub fn random() -> u32 {
    unsafe { sys::esp_random() }
}

/// Since this start or wake: when the radio came on, if it is, and how long it was on before,
/// in milliseconds. For the log: the radio costs the most charge.
static RADIO: std::sync::Mutex<(Option<i64>, i64)> = std::sync::Mutex::new((None, 0));

fn radio_is(on: bool) {
    let now = crate::sleep::awake_ms();
    let mut radio = RADIO.lock().unwrap();
    match (on, radio.0) {
        (true, None) => radio.0 = Some(now),
        (false, Some(since)) => *radio = (None, radio.1 + now - since),
        _ => {}
    }
}

/// How long the radio has been on since this start or wake, in milliseconds.
pub fn radio_ms() -> i64 {
    let radio = RADIO.lock().unwrap();
    radio.1 + radio.0.map_or(0, |since| crate::sleep::awake_ms() - since)
}

impl Net {
    /// Sets up the radio, off. The network interfaces exist from here on, so a
    /// web server can be started.
    pub fn new(modem: Modem<'static>, hostname: &str) -> Result<Net, Error> {
        let events = EspSystemEventLoop::take()?;
        let wifi = EspWifi::new(modem, events.clone(), None)?;
        let name = std::ffi::CString::new(hostname).unwrap_or_default();
        let netif = unsafe { sys::esp_netif_get_handle_from_ifkey(c"WIFI_STA_DEF".as_ptr()) };
        if netif.is_null() || unsafe { sys::esp_netif_set_hostname(netif, name.as_ptr()) } != sys::ESP_OK {
            log::info!("wifi: cannot set the host name");
        }
        let wifi = BlockingWifi::wrap(wifi, events)?;
        Ok(Net { wifi, _clock: None, clock_set: false, joined: None, ap: false })
    }

    pub fn connected(&self) -> bool {
        !self.ap && self.joined.is_some() && self.wifi.is_connected().unwrap_or(false)
    }

    /// Joins the network, unless already on it.
    pub fn join(&mut self, ssid: &str, password: &str) -> Result<(), Error> {
        if self.connected() && self.joined.as_ref().is_some_and(|(s, p)| s == ssid && p == password) {
            return Ok(());
        }
        self.radio_off();
        self.wifi.set_configuration(&Configuration::Client(ClientConfiguration {
            ssid: ssid.try_into().map_err(|_| "network name too long")?,
            password: password.try_into().map_err(|_| "password too long")?,
            auth_method: if password.is_empty() { AuthMethod::None } else { AuthMethod::WPA2Personal },
            ..Default::default()
        }))?;
        self.wifi.start()?;
        radio_is(true);
        let joined = self.wifi.connect().and_then(|_| self.wifi.wait_netif_up());
        if let Err(e) = joined {
            self.radio_off();
            return Err(e.into());
        }
        self.joined = Some((ssid.into(), password.into()));
        Ok(())
    }

    /// Off the network and the access point; the radio stops.
    pub fn radio_off(&mut self) {
        if self.wifi.is_started().unwrap_or(false) {
            let _ = self.wifi.disconnect();
            let _ = self.wifi.stop();
        }
        radio_is(false);
        self.joined = None;
        self.ap = false;
    }

    /// The device's own network, WPA2 with `password`. Leaves any other network.
    pub fn start_access_point(&mut self, ssid: &str, password: &str) -> Result<(), Error> {
        self.radio_off();
        self.wifi.set_configuration(&Configuration::AccessPoint(AccessPointConfiguration {
            ssid: ssid.try_into().map_err(|_| "network name too long")?,
            password: password.try_into().map_err(|_| "password too long")?,
            auth_method: AuthMethod::WPA2Personal,
            channel: 6,
            // One at a time: whoever has joined may change settings without the code.
            max_connections: 1,
            ..Default::default()
        }))?;
        self.wifi.start()?;
        radio_is(true);
        self.ap = true;
        Ok(())
    }

    /// The networks in reach: name, signal in dBm and whether a password is needed, strongest
    /// first, each name once, hidden ones left out. Not while the access point is up. A radio
    /// started only for this is stopped again.
    pub fn scan(&mut self) -> Result<Vec<(String, i8, bool)>, Error> {
        if self.ap {
            return Err("not while the access point is on".into());
        }
        let started_here = !self.wifi.is_started().unwrap_or(false);
        self.warm_up_radio();
        let found = self.wifi.scan();
        if started_here {
            self.radio_off();
        }
        let mut list: Vec<(String, i8, bool)> = Vec::new();
        for ap in found? {
            let name = ap.ssid.to_string();
            let secured = !matches!(ap.auth_method, None | Some(AuthMethod::None));
            match list.iter_mut().find(|(n, _, _)| *n == name) {
                Some(seen) if seen.1 < ap.signal_strength => *seen = (name, ap.signal_strength, secured),
                Some(_) => {}
                None if !name.is_empty() => list.push((name, ap.signal_strength, secured)),
                None => {}
            }
        }
        list.sort_by_key(|n| std::cmp::Reverse(n.1));
        Ok(list)
    }

    /// Starts the radio so `random` is unpredictable, without joining anything.
    pub fn warm_up_radio(&mut self) {
        if !self.wifi.is_started().unwrap_or(false) {
            let _ = self.wifi.set_configuration(&Configuration::Client(Default::default()));
            if self.wifi.start().is_ok() {
                radio_is(true);
            }
        }
    }

    pub fn ip(&self) -> String {
        let netif = if self.ap { self.wifi.wifi().ap_netif() } else { self.wifi.wifi().sta_netif() };
        if !self.ap && !self.connected() {
            return String::new();
        }
        netif.get_ip_info().map(|i| i.ip.to_string()).unwrap_or_default()
    }

    pub fn rssi(&self) -> i32 {
        if !self.connected() {
            return 0;
        }
        let mut info: sys::wifi_ap_record_t = Default::default();
        if unsafe { sys::esp_wifi_sta_get_ap_info(&mut info) } == sys::ESP_OK {
            info.rssi as i32
        } else {
            0
        }
    }

    /// Power saving makes the web page slow; it is off while settings show.
    pub fn power_save(&self, on: bool) {
        if self.connected() {
            let mode = if on { sys::wifi_ps_type_t_WIFI_PS_MIN_MODEM } else { sys::wifi_ps_type_t_WIFI_PS_NONE };
            unsafe { sys::esp_wifi_set_ps(mode) };
        }
    }

    pub fn sync_clock(&mut self) -> Result<(), Error> {
        if self.clock_set || unix_time() > CLOCK_SET_AFTER {
            self.clock_set = true;
            // The clock ran on through sleep, and drifts: set it again while online,
            // without waiting.
            if self._clock.is_none() {
                self._clock = EspSntp::new_default().ok();
            }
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

/// Sets the clock from a browser's, if nothing has set it yet. The internet's time replaces it
/// once online ([`Net::sync_clock`]).
pub fn set_clock_if_unset(time: i64) -> bool {
    if unix_time() > CLOCK_SET_AFTER {
        return false;
    }
    let now = sys::timeval { tv_sec: time as _, tv_usec: 0 };
    unsafe { sys::settimeofday(&now, core::ptr::null()) == 0 }
}

/// `https_read_within` 90 seconds.
pub fn https_read(url: &str, limit: usize, sink: impl FnMut(&[u8])) -> Result<(), Error> {
    https_read_within(url, limit, Duration::from_secs(90), sink)
}

/// GETs an https:// address, handing the body to `sink` piece by piece; fails
/// above `limit` bytes or after `longest`. Redirects are followed. The address
/// is never put in an error, so a private one cannot leak through the status
/// page or the log.
pub fn https_read_within(
    url: &str,
    limit: usize,
    longest: Duration,
    mut sink: impl FnMut(&[u8]),
) -> Result<(), Error> {
    if !url.starts_with("https://") {
        return Err("not an https address".into());
    }
    let mut http = EspHttpConnection::new(&HttpConfig {
        crt_bundle_attach: Some(sys::esp_crt_bundle_attach),
        timeout: Some(Duration::from_secs(15)),
        buffer_size: Some(4096),    // some servers send long headers
        buffer_size_tx: Some(2048), // and calendar addresses can be long
        ..Default::default()
    })?;
    // Error codes only: they never contain the address.
    http.initiate_request(Method::Get, url, &[]).map_err(|e| format!("cannot connect ({})", e.code()))?;
    http.initiate_response().map_err(|e| format!("no response ({})", e.code()))?;
    let status = http.status();
    if status != 200 {
        return Err(format!("HTTP {status}").into());
    }
    let started = std::time::Instant::now();
    let mut total = 0;
    let mut chunk = [0u8; 1024];
    loop {
        let n = http.read(&mut chunk).map_err(|_| "answer cut short")?;
        if n == 0 {
            return Ok(());
        }
        total += n;
        if total > limit {
            return Err("answer too large".into());
        }
        if started.elapsed() > longest {
            return Err("answer too slow".into());
        }
        sink(&chunk[..n]);
    }
}

/// A source's address may be a secret, and ESP-IDF prints it when a request fails: `esp-tls` the
/// host name ("couldn't get hostname for"), `HTTP_CLIENT` the whole address ("Error parse url").
/// Both are silenced; our own errors carry an error code and no address.
pub fn keep_addresses_out_of_the_log() {
    for tag in [c"esp-tls", c"HTTP_CLIENT"] {
        unsafe { sys::esp_log_level_set(tag.as_ptr(), sys::esp_log_level_t_ESP_LOG_NONE) };
    }
}

/// `https_read` into a string.
pub fn https_get(url: &str, limit: usize) -> Result<String, Error> {
    let mut body = Vec::new();
    https_read(url, limit, |piece| body.extend_from_slice(piece))?;
    String::from_utf8(body).map_err(|_| "answer is not text".into())
}

/// What a script's HTTP GET came back with, for `http/1`.
pub fn http_get(
    url: &str,
    headers: &[(String, String)],
    hosts: &[String],
    limit: usize,
    any_host: bool,
) -> Result<opentabula_script::fetch::HttpReply, String> {
    use esp_idf_svc::http::client::FollowRedirectsPolicy;
    let mut url = url.to_string();
    // A redirect is followed only to another approved host, never elsewhere.
    for _ in 0..4 {
        let mut http = EspHttpConnection::new(&HttpConfig {
            crt_bundle_attach: Some(sys::esp_crt_bundle_attach),
            timeout: Some(Duration::from_secs(15)),
            buffer_size: Some(4096),
            buffer_size_tx: Some(2048),
            follow_redirects_policy: FollowRedirectsPolicy::FollowNone,
            ..Default::default()
        })
        .map_err(|e| format!("cannot start ({})", e.code()))?;
        let sent: Vec<(&str, &str)> = headers.iter().map(|(n, v)| (n.as_str(), v.as_str())).collect();
        // Error codes only: they never contain the address.
        http.initiate_request(Method::Get, &url, &sent).map_err(|e| format!("cannot connect ({})", e.code()))?;
        http.initiate_response().map_err(|e| format!("no response ({})", e.code()))?;
        let status = http.status();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let location = http.header("Location").ok_or("a redirect without a place")?.to_string();
            let next = if location.starts_with('/') {
                let start = url.find("://").map_or(0, |i| i + 3);
                let authority_end = url[start..].find('/').map_or(url.len(), |i| i + start);
                format!("{}{location}", &url[..authority_end])
            } else {
                location
            };
            // A script's request follows a redirect only to a host it may reach. A
            // package's download may go on to any https host: the file is shown
            // and approved by its hash, whoever serves it.
            if any_host && !next.starts_with("https://") {
                return Err("redirect refused: a package comes over https://".into());
            }
            let allowed: Vec<String> = if any_host { vec![host_of(&next)] } else { hosts.to_vec() };
            opentabula_script::fetch::check_url(&next, &allowed).map_err(|e| format!("redirect refused: {e}"))?;
            url = next;
            continue;
        }
        log::info!("http: status {status}");
        let mut reply_headers = Vec::new();
        for name in ["etag", "last-modified", "content-type", "retry-after"] {
            if let Some(value) = http.header(name) {
                reply_headers.push((name.to_string(), value.to_string()));
            }
        }
        let started = std::time::Instant::now();
        let mut body = Vec::new();
        let mut chunk = [0u8; 1024];
        loop {
            let n = http.read(&mut chunk).map_err(|_| "answer cut short".to_string())?;
            if n == 0 {
                break;
            }
            if body.len() + n > limit {
                return Err("answer too large".into());
            }
            if started.elapsed() > Duration::from_secs(60) {
                return Err("answer too slow".into());
            }
            body.extend_from_slice(&chunk[..n]);
        }
        return Ok(opentabula_script::fetch::HttpReply { status, body, headers: reply_headers });
    }
    Err("too many redirects".into())
}

/// The host of an https:// address, lower case; empty if it has none.
pub fn host_of(url: &str) -> String {
    let rest = url.strip_prefix("https://").unwrap_or("");
    rest.split(['/', '?', '#']).next().unwrap_or("").to_ascii_lowercase()
}
