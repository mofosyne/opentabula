//! What is particular to this board: Seeed's EE04 with a XIAO ESP32-S3 Plus, as in the TRMNL 7.5"
//! (OG) DIY Kit (docs/boards/seeed-ee04). Its pins, its battery and what it draws; the code that
//! uses them takes them from here. The emulator reads this file too, for the battery.
//!
//! Not here: the panel (UC8179, 800 x 480: `panel.rs`), and what belongs to the ESP32-S3 on any
//! board, such as its USB pins.

use opentabula_core::power::Battery;

/// Top to bottom; low when pressed, with pull-ups on the board. RTC GPIOs, so each can wake it.
pub const BUTTONS: [u8; 3] = [2, 3, 5];

/// High: the panel's power is on.
pub const PANEL_POWER: u8 = 43;
pub const PANEL_CLOCK: u8 = 7;
pub const PANEL_DATA: u8 = 9;
pub const PANEL_SELECT: u8 = 44;
pub const PANEL_DC: u8 = 10;
pub const PANEL_RESET: u8 = 38;
/// Low while the panel is busy.
pub const PANEL_BUSY: u8 = 4;

/// High: the battery's divider is on. The voltage itself is read on GPIO1: an analogue pin has a
/// type of its own, so `battery.rs` names it.
pub const BATTERY_ENABLE: u8 = 6;
/// The divider halves the voltage.
pub const BATTERY_DIVIDER: f32 = 2.0;

/// Where a room sensor goes, SDA and SCL: J4.
pub const ROOM_SENSOR: (u8, u8) = (41, 42);

/// Says whether there is USB power, on a board where it is wired (`opentabula_core::powerpin`).
/// Not connected as sold (v1.2 schematic); able to wake the chip.
pub const USB_POWER: u8 = 8;

/// GPIOs the board and the firmware leave alone, for the `i2c` command: not those above, USB
/// (19, 20), the extra flash and font chip (11 to 13, 39, 40), or the chip's own flash and PSRAM
/// (26 to 37). Pulling any of these low is safe for the chip.
pub const FREE_PINS: [i32; 12] = [0, 8, 14, 15, 16, 17, 18, 21, 45, 46, 47, 48];

/// The kit's battery, from one drain test of one cell (docs/boards/seeed-ee04/experiments/2026-12-20-battery-drain).
pub const BATTERY: Battery = Battery {
    // The share of run time left at each voltage, read while awake and drawing about 60 mA, which
    // is when the device reads it. Full is 4.15 V, where this board's charger stops (4.16 V seen
    // plugged in), not the 4.20 V a cell can reach.
    curve: &[
        (3.40, 0),
        (3.46, 5),
        (3.55, 13),
        (3.60, 20),
        (3.70, 38),
        (3.80, 47),
        (3.90, 68),
        (4.00, 80),
        (4.09, 95),
        (4.15, 100),
    ],
    // Came about 4 hours before empty in the test, which drew far more than normal use.
    low_volts: 3.55,
    empty_volts: 3.40,
    // As sold with the kit, not measured.
    capacity_mah: 2000.0,
    // From the test.
    awake_ma: 60.0,
    // A guess, not measured. The website shows 50 and 500 µA either side.
    asleep_ma: 0.2,
    // Estimates in the test's write-up.
    redraw_s: 3.3,
    fetch_s: 10.0,
    sensor_s: 1.0,
};
