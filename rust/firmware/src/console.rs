//! The USB console: one command per line, as the C++ firmware takes them and
//! the website's helper sends them. Fields are separated by tabs, or by spaces
//! when typed by hand.

//!
//! The port is read by its own thread, so the helper's requests for web pages (tunnel.rs) are
//! answered while the main loop fetches or draws. Commands wait for the main loop as before.

use std::sync::mpsc::{sync_channel, Receiver, SyncSender};

use esp_idf_svc::sys;

use crate::tunnel;

/// Fits the longest calendar address.
pub const LINE_LIMIT: usize = 1100;
/// Commands waiting for the main loop. When it is full the thread stops reading, and what more
/// comes stays in the driver.
const WAITING: usize = 4;

pub struct Console {
    lines: Option<Receiver<String>>,
}

impl Console {
    /// Takes over the USB port, for reading and writing.
    pub fn start() -> Console {
        let mut config = sys::usb_serial_jtag_driver_config_t {
            tx_buffer_size: 4096,
            rx_buffer_size: 2 * LINE_LIMIT as u32,
        };
        unsafe {
            if sys::usb_serial_jtag_driver_install(&mut config) != sys::ESP_OK {
                return Console { lines: None };
            }
            // Writes then go through the driver too, which drops output when
            // no computer reads it instead of waiting.
            sys::esp_vfs_usb_serial_jtag_use_driver();
        }
        let (sender, lines) = sync_channel(WAITING);
        let thread = std::thread::Builder::new().name("console".into()).stack_size(8 * 1024);
        match thread.spawn(move || read(&sender)) {
            Ok(_) => Console { lines: Some(lines) },
            Err(e) => {
                println!("console: cannot start: {e}");
                Console { lines: None }
            }
        }
    }

    /// The next complete command, if one has arrived. Never waits.
    pub fn poll(&mut self) -> Option<String> {
        self.lines.as_ref()?.try_recv().ok()
    }
}

fn read(commands: &SyncSender<String>) {
    let mut line: Vec<u8> = Vec::new();
    let mut too_long = false;
    let mut chunk = [0u8; 256];
    loop {
        // Waits up to 10 ticks (0.1 s at the default rate) for the first byte.
        let n = unsafe { sys::usb_serial_jtag_read_bytes(chunk.as_mut_ptr() as *mut _, chunk.len() as u32, 10) };
        if n < 0 {
            std::thread::sleep(std::time::Duration::from_millis(100));
            continue;
        }
        for &c in &chunk[..n as usize] {
            if c == b'\n' || c == b'\r' {
                let whole = core::mem::take(&mut line);
                if core::mem::take(&mut too_long) {
                    // Not cut: half an address must not be saved.
                    println!("line too long, ignored");
                } else if let Some(request) = whole.strip_prefix(b"web ") {
                    tunnel::line(&String::from_utf8_lossy(request));
                } else if !whole.is_empty() && commands.send(String::from_utf8_lossy(&whole).into_owned()).is_err() {
                    return;
                }
            } else if line.len() < LINE_LIMIT {
                line.push(c);
            } else {
                too_long = true;
            }
        }
    }
}

/// Writes a line in one piece, so no log line lands inside it; `false` if the computer does not
/// read. It starts on a line of its own, whatever was being printed.
pub fn write_line(line: &str) -> bool {
    let text = format!("\n{line}\n");
    let sent = unsafe { sys::usb_serial_jtag_write_bytes(text.as_ptr() as *const _, text.len(), 100) };
    sent == text.len() as i32
}

/// Splits at the first separator; the rest keeps its own spaces.
pub fn take_word<'a>(rest: &mut &'a str, separator: char) -> &'a str {
    match rest.split_once(separator) {
        Some((word, after)) => {
            *rest = after;
            word
        }
        None => core::mem::take(rest),
    }
}
