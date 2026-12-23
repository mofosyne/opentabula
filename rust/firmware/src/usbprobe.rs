//! The `usbprobe` console command's readings of the USB data lines: GPIO19 is D−, GPIO20 is D+
//! (ESP32-S3 datasheet; these pins cannot be moved). For a moment the USB Serial/JTAG
//! peripheral lets go of the pads, the lines are read as plain GPIOs with the chip's own pulls,
//! and everything is put back as it was. A computer on the port sees the device leave and come
//! back, so this runs on its own only when no computer is seen. What the readings mean is in
//! `opentabula_core::usbprobe`.
//!
//! The addresses and the bit were checked against ESP-IDF 5.5's `usb_serial_jtag_reg.h`,
//! `io_mux_reg.h` and `reg_base.h` for the ESP32-S3. Tried on the board (2026-12-23) with a
//! computer, two chargers and nothing connected: the results are in `docs/boards/seeed-ee04/power.md`.

use esp_idf_svc::sys::*;
use opentabula_core::usbprobe::Lines;

const DM: i32 = 19;
const DP: i32 = 20;
/// USB_SERIAL_JTAG_CONF0_REG: DR_REG_USB_SERIAL_JTAG_BASE (0x6003_8000) + 0x18.
const CONF0: usize = 0x6003_8000 + 0x18;
/// USB_SERIAL_JTAG_USB_PAD_ENABLE: set, the USB PHY has the pads.
const PAD_ENABLE: u32 = 1 << 14;
/// USB_SERIAL_JTAG_DP_PULLUP (set after a reset) and USB_SERIAL_JTAG_PAD_PULL_OVERRIDE (clear).
const DP_PULLUP: u32 = 1 << 9;
const PULL_OVERRIDE: u32 = 1 << 8;
/// IO_MUX_GPIOn_REG: DR_REG_IO_MUX_BASE (0x6000_9000) + 0x04 + 4 × n. Kept and put back whole:
/// the pin's function and its pulls.
const fn io_mux(pin: i32) -> usize {
    0x6000_9000 + 0x04 + 4 * pin as usize
}
/// Long enough for the lines and a cable to settle through the 45 kΩ pulls.
const SETTLE_US: u32 = 2000;

/// Takes the pads from the USB peripheral, for the sleep that watches them.
pub fn release_pads() {
    let conf0 = CONF0 as *mut u32;
    unsafe { conf0.write_volatile(conf0.read_volatile() & !PAD_ENABLE) }
}

/// Gives them to it, as after a reset. ESP-IDF's pull functions, used on GPIO20, also take over
/// the D+ pull-up that tells a computer a device is there: without it back, the port is dead.
pub fn take_pads() {
    let conf0 = CONF0 as *mut u32;
    unsafe { conf0.write_volatile(conf0.read_volatile() & !PULL_OVERRIDE | DP_PULLUP | PAD_ENABLE) }
}

/// Reads the lines and gives the pads back to USB.
pub fn probe() -> Lines {
    unsafe {
        let conf0 = CONF0 as *mut u32;
        let mux = [io_mux(DM) as *mut u32, io_mux(DP) as *mut u32];
        let before = conf0.read_volatile();
        let mux_before = [mux[0].read_volatile(), mux[1].read_volatile()];
        conf0.write_volatile(before & !PAD_ENABLE);
        for pin in [DM, DP] {
            esp_rom_gpio_pad_select_gpio(pin as u32);
            gpio_set_direction(pin, gpio_mode_t_GPIO_MODE_INPUT);
        }
        let read = |pin: i32| gpio_get_level(pin) == 1;
        let pulls = |mode: gpio_pull_mode_t| {
            gpio_set_pull_mode(DM, mode);
            gpio_set_pull_mode(DP, mode);
            esp_rom_delay_us(SETTLE_US);
            (read(DP), read(DM))
        };
        let pulled_down = pulls(gpio_pull_mode_t_GPIO_PULLDOWN_ONLY);
        let pulled_up = pulls(gpio_pull_mode_t_GPIO_PULLUP_ONLY);

        // D+ driven, D− read against the opposite pull: D− follows only through a short.
        gpio_set_pull_mode(DP, gpio_pull_mode_t_GPIO_FLOATING);
        gpio_set_level(DP, 1);
        gpio_set_direction(DP, gpio_mode_t_GPIO_MODE_OUTPUT);
        gpio_set_pull_mode(DM, gpio_pull_mode_t_GPIO_PULLDOWN_ONLY);
        esp_rom_delay_us(SETTLE_US);
        let dm_with_dp_high = read(DM);
        gpio_set_level(DP, 0);
        gpio_set_pull_mode(DM, gpio_pull_mode_t_GPIO_PULLUP_ONLY);
        esp_rom_delay_us(SETTLE_US);
        let dm_with_dp_low = read(DM);

        // Nothing driven or pulled, then the pads back to the USB PHY as they were.
        for pin in [DM, DP] {
            gpio_set_direction(pin, gpio_mode_t_GPIO_MODE_DISABLE);
            gpio_set_pull_mode(pin, gpio_pull_mode_t_GPIO_FLOATING);
        }
        mux[0].write_volatile(mux_before[0]);
        mux[1].write_volatile(mux_before[1]);
        conf0.write_volatile(before);
        Lines { pulled_down, pulled_up, dm_with_dp_high, dm_with_dp_low }
    }
}
