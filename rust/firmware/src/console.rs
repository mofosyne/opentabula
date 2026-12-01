//! The USB console: one command per line, as the C++ firmware takes them and
//! the website's helper sends them. Fields are separated by tabs, or by spaces
//! when typed by hand.

use esp_idf_svc::sys;

/// Fits the longest calendar address.
pub const LINE_LIMIT: usize = 1100;

pub struct Console {
    line: Vec<u8>,
    too_long: bool,
}

impl Console {
    /// Takes over the USB port, for reading and writing.
    pub fn start() -> Console {
        let mut config = sys::usb_serial_jtag_driver_config_t {
            tx_buffer_size: 1024,
            rx_buffer_size: 2 * LINE_LIMIT as u32,
        };
        unsafe {
            if sys::usb_serial_jtag_driver_install(&mut config) == sys::ESP_OK {
                // Writes then go through the driver too, which drops output when
                // no computer reads it instead of waiting.
                sys::esp_vfs_usb_serial_jtag_use_driver();
            }
        }
        Console { line: Vec::new(), too_long: false }
    }

    /// The next complete line, if one has arrived. Never waits.
    pub fn poll(&mut self) -> Option<String> {
        let mut c = 0u8;
        // A byte at a time, so what follows a line stays in the driver.
        while unsafe { sys::usb_serial_jtag_read_bytes(&mut c as *mut u8 as *mut _, 1, 0) } == 1 {
            if c == b'\n' || c == b'\r' {
                let line = core::mem::take(&mut self.line);
                if core::mem::take(&mut self.too_long) {
                    // Not cut: half an address must not be saved.
                    println!("line too long, ignored");
                } else if !line.is_empty() {
                    return Some(String::from_utf8_lossy(&line).into_owned());
                }
            } else if self.line.len() < LINE_LIMIT {
                self.line.push(c);
            } else {
                self.too_long = true;
            }
        }
        None
    }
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
