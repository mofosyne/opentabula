//! Reads the pin that says whether USB power is there, on a board that has one; the logic is in
//! `opentabula_core::powerpin`.

use esp_idf_svc::sys::*;
use opentabula_core::powerpin::{judge, PowerPin, Reading};

use crate::board;

/// Long enough for the pin to follow the chip's 45 kΩ pull.
const PULL_US: u32 = 50;
/// Let go: through 60 kΩ the pin gets to its level in a few µs. Short, as a bare pin drifts.
const LET_GO_US: u32 = 20;

pub fn read() -> PowerPin {
    look(i32::from(board::USB_POWER))
}

fn look(pin: i32) -> PowerPin {
    let after = |pull: gpio_pull_mode_t| unsafe {
        gpio_set_pull_mode(pin, pull);
        esp_rom_delay_us(PULL_US);
        gpio_set_pull_mode(pin, gpio_pull_mode_t_GPIO_FLOATING);
        esp_rom_delay_us(LET_GO_US);
        gpio_get_level(pin) == 1
    };
    unsafe {
        esp_rom_gpio_pad_select_gpio(pin as u32);
        gpio_set_direction(pin, gpio_mode_t_GPIO_MODE_INPUT);
    }
    let readings = [(); 3].map(|_| Reading {
        after_low: after(gpio_pull_mode_t_GPIO_PULLDOWN_ONLY),
        after_high: after(gpio_pull_mode_t_GPIO_PULLUP_ONLY),
    });
    unsafe { gpio_set_direction(pin, gpio_mode_t_GPIO_MODE_DISABLE) };
    judge(&readings)
}
