//! The `i2c` console command on pins other than J4 (which `sensors::Sensors::scan` reads with
//! the I²C peripheral): looking for pins held high by a pull-up, and scanning a pair by hand,
//! the lines only ever pulled low or let go (open drain), never driven high. The pins are left
//! as inputs with no pulls afterwards. Which pins may be used is in `opentabula_core::i2cscan`.
//!
//! `pulled_high` was tried on the board (2026-12-23). `scan` was not: no pair of pins to try.

use esp_idf_svc::sys::*;
use opentabula_core::i2cscan::{FIRST, LAST};

/// Half a clock: about 50 kHz, slow enough for the chip's own 45 kΩ pull-ups.
const HALF_US: u32 = 10;
const SETTLE_US: u32 = 1000;

fn release(pin: i32) {
    unsafe {
        gpio_set_direction(pin, gpio_mode_t_GPIO_MODE_DISABLE);
        gpio_set_pull_mode(pin, gpio_pull_mode_t_GPIO_FLOATING);
    }
}

/// The pins of `pins` that read high against the chip's pull-down: something holds them up,
/// such as an I²C pull-up (a few kΩ), or drives them.
pub fn pulled_high(pins: &[i32]) -> Vec<i32> {
    let mut high = Vec::new();
    for &pin in pins {
        let up = unsafe {
            esp_rom_gpio_pad_select_gpio(pin as u32);
            gpio_set_direction(pin, gpio_mode_t_GPIO_MODE_INPUT);
            gpio_set_pull_mode(pin, gpio_pull_mode_t_GPIO_PULLDOWN_ONLY);
            esp_rom_delay_us(SETTLE_US);
            gpio_get_level(pin) == 1
        };
        release(pin);
        if up {
            high.push(pin);
        }
    }
    high
}

struct Lines {
    sda: i32,
    scl: i32,
}

impl Lines {
    /// `high`: let go, so the pull-up takes it up; else pulled low.
    fn set(&self, pin: i32, high: bool) {
        unsafe {
            gpio_set_level(pin, u32::from(high));
            esp_rom_delay_us(HALF_US);
        }
    }

    fn sda_high(&self) -> bool {
        unsafe { gpio_get_level(self.sda) == 1 }
    }

    fn start(&self) {
        self.set(self.sda, true);
        self.set(self.scl, true);
        self.set(self.sda, false);
        self.set(self.scl, false);
    }

    fn stop(&self) {
        self.set(self.sda, false);
        self.set(self.scl, true);
        self.set(self.sda, true);
    }

    /// Sends `byte`, highest bit first; whether it was acknowledged (SDA pulled low on the
    /// ninth clock).
    fn send(&self, byte: u8) -> bool {
        for bit in (0..8).rev() {
            self.set(self.sda, (byte >> bit) & 1 == 1);
            self.set(self.scl, true);
            self.set(self.scl, false);
        }
        self.set(self.sda, true);
        self.set(self.scl, true);
        let ack = !self.sda_high();
        self.set(self.scl, false);
        ack
    }
}

/// The addresses that answer on SDA `sda`, SCL `scl`, each sent with nothing after it. An error
/// if a line has no pull-up of its own, or is held low.
pub fn scan(sda: i32, scl: i32) -> Result<Vec<u8>, String> {
    // A line with nothing on it floats, and could read as an acknowledgement from every
    // address: only lines held up against the chip's pull-down are scanned.
    let held = pulled_high(&[sda, scl]);
    if held.len() < 2 {
        let loose: Vec<i32> = [sda, scl].into_iter().filter(|p| !held.contains(p)).collect();
        return Err(format!("GPIO {loose:?} not held high against a pull-down: no I2C pull-up there"));
    }
    let lines = Lines { sda, scl };
    unsafe {
        for pin in [sda, scl] {
            esp_rom_gpio_pad_select_gpio(pin as u32);
            gpio_set_level(pin, 1);
            gpio_set_direction(pin, gpio_mode_t_GPIO_MODE_INPUT_OUTPUT_OD);
            // The board's pull-ups hold the lines up; the chip's stay off.
            gpio_set_pull_mode(pin, gpio_pull_mode_t_GPIO_FLOATING);
        }
        esp_rom_delay_us(SETTLE_US);
    }
    let idle = unsafe { (gpio_get_level(sda), gpio_get_level(scl)) };
    if idle != (1, 1) {
        release(sda);
        release(scl);
        return Err(format!(
            "SDA {} and SCL {} when let go: not an I2C bus with pull-ups",
            if idle.0 == 1 { "high" } else { "low" },
            if idle.1 == 1 { "high" } else { "low" }
        ));
    }
    let mut found = Vec::new();
    for address in FIRST..=LAST {
        lines.start();
        let ack = lines.send(address << 1);
        lines.stop();
        if ack {
            found.push(address);
        }
    }
    release(sda);
    release(scl);
    Ok(found)
}
