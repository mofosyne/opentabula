//! Deep sleep (the rules are in `opentabula_core::sleep`): why the board started, what is
//! carried across sleep in RTC memory, and going to sleep with the timer and the buttons set
//! to wake it. Waking is a fresh start of the program.

use core::ptr::addr_of_mut;

use esp_idf_svc::hal::delay::FreeRtos;
use esp_idf_svc::sys;
use opentabula_core::sleep::Carried;

/// RTC slow memory keeps its contents in deep sleep; the bootloader sets it afresh on any
/// other start. 8 KB in all, some of it ESP-IDF's.
const ROOM: usize = 6 * 1024;
#[link_section = ".rtc.data.opentabula"]
static mut CARRIED: [u8; ROOM] = [0; ROOM];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cause {
    /// Power-on, reset or restart.
    Start,
    Timer,
    /// With the pins that were low.
    Buttons(u64),
    /// Something was plugged into the USB port: a computer, or a charger that joins the lines.
    Usb,
}

/// The USB data lines, both RTC GPIOs. Asleep, D+ is held high by the chip's weak pull-up and
/// D- low, and D+ going low wakes the device: a computer pulls it down (15 kΩ), and a charger
/// that joins the lines ties it to D-. A charger that leaves them open does not wake it.
const USB_DM: sys::gpio_num_t = 19;
const USB_DP: sys::gpio_num_t = 20;

/// Sets the USB lines up to wake the device, and returns D+'s place in the wake mask; 0, with
/// the lines let go, if D+ is low already (still plugged in), which would wake it at once.
fn watch_usb() -> u64 {
    unsafe {
        crate::usbprobe::release_pads();
        sys::rtc_gpio_init(USB_DM);
        sys::rtc_gpio_set_level(USB_DM, 0);
        sys::rtc_gpio_set_direction(USB_DM, sys::rtc_gpio_mode_t_RTC_GPIO_MODE_OUTPUT_ONLY);
        sys::rtc_gpio_init(USB_DP);
        sys::rtc_gpio_set_direction(USB_DP, sys::rtc_gpio_mode_t_RTC_GPIO_MODE_INPUT_ONLY);
        sys::rtc_gpio_pulldown_dis(USB_DP);
        sys::rtc_gpio_pullup_en(USB_DP);
    }
    FreeRtos::delay_ms(5);
    if unsafe { sys::rtc_gpio_get_level(USB_DP) } == 0 {
        let_go_of_usb();
        return 0;
    }
    // Kept as they are while the rest of the chip is off; ESP-IDF does the same for D+, as a
    // wake pin.
    unsafe { sys::rtc_gpio_hold_en(USB_DM) };
    1 << USB_DP
}

/// Gives the USB lines back after a sleep that watched them. First thing in every start: until
/// then a computer cannot see the device.
pub fn let_go_of_usb() {
    unsafe {
        for pin in [USB_DM, USB_DP] {
            sys::rtc_gpio_hold_dis(pin);
            sys::rtc_gpio_pullup_dis(pin);
            sys::rtc_gpio_pulldown_dis(pin);
            sys::rtc_gpio_deinit(pin);
        }
    }
    crate::usbprobe::take_pads();
}

pub fn cause() -> Cause {
    if unsafe { sys::esp_reset_reason() } != sys::esp_reset_reason_t_ESP_RST_DEEPSLEEP {
        return Cause::Start;
    }
    match unsafe { sys::esp_sleep_get_wakeup_cause() } {
        sys::esp_sleep_source_t_ESP_SLEEP_WAKEUP_EXT1 => match unsafe { sys::esp_sleep_get_ext1_wakeup_status() } {
            pins if pins == 1 << USB_DP => Cause::Usb,
            pins => Cause::Buttons(pins),
        },
        _ => Cause::Timer,
    }
}

/// Seconds on the clock that runs through sleep: the system time, set or not.
pub fn clock() -> i64 {
    crate::net::unix_time() as i64
}

/// Milliseconds since this start or wake, the bootloader's time not included.
pub fn awake_ms() -> i64 {
    unsafe { sys::esp_timer_get_time() / 1000 }
}

/// A computer on the USB port. A charger without data does not count: the board has no
/// signal for USB power.
pub fn usb_host() -> bool {
    unsafe { sys::usb_serial_jtag_is_connected() }
}

/// What the last sleep carried; nothing after a reset or power cut.
pub fn recall() -> Option<Carried> {
    // Only the main task touches this memory.
    let room = unsafe { &*addr_of_mut!(CARRIED) };
    Carried::unpack(room)
}

fn keep(carried: &Carried) {
    let room = unsafe { &mut *addr_of_mut!(CARRIED) };
    if !carried.pack(room) {
        log::info!("sleep: too much to carry across sleep, waking afresh");
    }
}

/// Sleeps for `seconds`, or until one of the pins in `buttons` goes low or USB is plugged in. The caller has
/// turned off the radio and the panel's power. Returns only if sleep cannot be set up.
pub fn enter(carried: &Carried, seconds: i64, buttons: u64) -> Result<(), sys::EspError> {
    keep(carried);
    unsafe {
        sys::esp_sleep_disable_wakeup_source(sys::esp_sleep_source_t_ESP_SLEEP_WAKEUP_ALL);
        sys::esp!(sys::esp_sleep_enable_timer_wakeup(seconds.max(1) as u64 * 1_000_000))?;
    }
    FreeRtos::delay_ms(100); // let the last words leave over USB
    let pins = buttons | watch_usb();
    if pins != 0 {
        let any_low = sys::esp_sleep_ext1_wakeup_mode_t_ESP_EXT1_WAKEUP_ANY_LOW;
        if let Err(e) = sys::esp!(unsafe { sys::esp_sleep_enable_ext1_wakeup_io(pins, any_low) }) {
            let_go_of_usb();
            return Err(e);
        }
    }
    unsafe { sys::esp_deep_sleep_start() }
}
