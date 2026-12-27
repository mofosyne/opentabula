//! The device's web pages over the USB console, for the website's helper: the lines are
//! `opentabula_core::tunnel`, and each request goes to the device's own web server.
//!
//! Such a request needs no code, as the console needs none: both take the board in hand. The
//! server knows it by a header with a value made anew at each start, which nothing else is told.

use std::net::TcpStream;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use opentabula_core::settings::same_text;
use opentabula_core::sha256::{hex, sha256};
use opentabula_core::tunnel::{exchange, refusal, Next, Tunnel};

use crate::{console, net};

pub const HEADER: &str = "X-Usb";
/// A preview or a large page on a busy device.
const TIMEOUT: Duration = Duration::from_secs(60);

static TUNNEL: Mutex<Option<Tunnel>> = Mutex::new(None);

fn pass() -> &'static str {
    static PASS: OnceLock<String> = OnceLock::new();
    PASS.get_or_init(|| {
        // With the radio off the chip's random numbers may be weaker, so many are mixed.
        let mut seed = Vec::with_capacity(264);
        for _ in 0..64 {
            seed.extend_from_slice(&net::random().to_le_bytes());
        }
        seed.extend_from_slice(&unsafe { esp_idf_svc::sys::esp_timer_get_time() }.to_le_bytes());
        hex(&sha256(&seed))
    })
}

/// Whether a request's [`HEADER`] says it came through here.
pub fn is_ours(given: Option<&str>) -> bool {
    given.is_some_and(|given| same_text(given, pass()))
}

/// Handles a line that began with `web `, on the console's thread.
pub fn line(rest: &str) {
    let next = with(|tunnel| tunnel.line(rest));
    match next {
        Next::Nothing => {}
        Next::Say(line) => {
            console::write_line(&line);
        }
        Next::Send(offsets) => {
            for offset in offsets {
                let part = with(|tunnel| tunnel.part(offset));
                // Not read: the computer asks again for what it lacks.
                if !part.is_some_and(|line| console::write_line(&line)) {
                    break;
                }
            }
        }
        Next::Run { say, id, request } => {
            console::write_line(&say);
            let thread = std::thread::Builder::new().name("tunnel".into()).stack_size(8 * 1024);
            let name = id.clone();
            if let Err(e) = thread.spawn(move || finish(&name, ask(&request))) {
                finish(&id, refusal(503, &format!("The device is short of memory: {e}")));
            }
        }
    }
}

fn with<T>(act: impl FnOnce(&mut Tunnel) -> T) -> T {
    act(TUNNEL.lock().unwrap().get_or_insert_with(Tunnel::default))
}

fn finish(id: &str, answer: Vec<u8>) {
    if let Some(line) = with(|tunnel| tunnel.finish(id, answer)) {
        console::write_line(&line);
    }
}

fn ask(request: &[u8]) -> Vec<u8> {
    let stream = TcpStream::connect(("127.0.0.1", 80)).and_then(|stream| {
        stream.set_read_timeout(Some(TIMEOUT))?;
        stream.set_write_timeout(Some(TIMEOUT))?;
        Ok(stream)
    });
    match stream {
        Ok(stream) => exchange(stream, request, (HEADER, pass())),
        Err(e) => refusal(503, &format!("The device's web server is not running: {e}")),
    }
}
