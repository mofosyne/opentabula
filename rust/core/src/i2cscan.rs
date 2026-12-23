//! The `i2c` console command's logic: which pins may be tried, and what the addresses that
//! answer may be. The firmware does the reading.
//!
//! Why: boards from 2025/11/21 have the SY6974B charger, which is controlled over I²C (address
//! 0x6B in Zephyr's binding) and could say whether USB power is there; whether its bus reaches
//! the ESP32-S3, and on which pins, is not known (docs/CONTEXT.md). A scan of the room sensor's
//! bus (J4) and of pins that look pulled up finds out without the newer schematic.

/// GPIOs the firmware and the board leave alone, as far as docs/CONTEXT.md says: not the panel,
/// buttons, battery, J4, USB (19, 20), the SPI1 pins (11 to 13, 39, 40), the console (43, 44)
/// or the flash and octal PSRAM (26 to 37). Driving any of these low is safe for the chip;
/// what else is on them on a newer board is not known.
pub const FREE_PINS: [i32; 12] = [0, 8, 14, 15, 16, 17, 18, 21, 45, 46, 47, 48];

/// The room sensor's header: SDA, SCL.
pub const J4: (i32, i32) = (41, 42);

/// Addresses a scan tries: 0x08 to 0x77 (0x00 to 0x07 and 0x78 to 0x7F are reserved by the
/// I²C specification).
pub const FIRST: u8 = 0x08;
pub const LAST: u8 = 0x77;

/// What usually answers at `address`. A guess: many chips share addresses.
pub fn name(address: u8) -> Option<&'static str> {
    Some(match address {
        0x23 => "BH1750 light sensor?",
        0x38 => "AHT20 room sensor",
        0x3C | 0x3D => "SSD1306 display?",
        0x44 | 0x45 => "SHT4x room sensor",
        0x51 => "PCF8563 clock?",
        0x68 => "DS3231 clock or MPU-6050?",
        0x6B => "SY6974B charger?",
        0x76 | 0x77 => "BME280/BMP280?",
        _ => return None,
    })
}

/// The answer as one line: "0x38 (AHT20 room sensor), 0x6b (SY6974B charger?)".
pub fn describe(found: &[u8]) -> String {
    if found.is_empty() {
        return "nothing answers".into();
    }
    let each: Vec<String> = found
        .iter()
        .map(|&a| match name(a) {
            Some(n) => format!("{a:#04x} ({n})"),
            None => format!("{a:#04x}"),
        })
        .collect();
    each.join(", ")
}

/// "SDA SCL" for `i2c scan`: two different pins from [`FREE_PINS`], or J4's pair.
pub fn parse_pins(text: &str) -> Result<(i32, i32), String> {
    let mut words = text.split_whitespace().map(|w| w.trim_start_matches("gpio").parse::<i32>());
    let (Some(Ok(sda)), Some(Ok(scl)), None) = (words.next(), words.next(), words.next()) else {
        return Err("two pin numbers: SDA SCL".into());
    };
    if (sda, scl) == J4 {
        return Ok(J4);
    }
    if sda == scl {
        return Err("SDA and SCL must differ".into());
    }
    for pin in [sda, scl] {
        if !FREE_PINS.contains(&pin) {
            return Err(format!("GPIO{pin} is in use or not to be driven; free: {FREE_PINS:?}"));
        }
    }
    Ok((sda, scl))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_describes() {
        assert_eq!(describe(&[]), "nothing answers");
        assert_eq!(describe(&[0x38, 0x6B, 0x12]), "0x38 (AHT20 room sensor), 0x6b (SY6974B charger?), 0x12");
        assert_eq!(name(crate::room::AHT20_ADDRESS), Some("AHT20 room sensor"));
        assert_eq!(name(crate::room::SHT4X_ADDRESS), Some("SHT4x room sensor"));
    }

    #[test]
    fn takes_only_free_pins() {
        assert_eq!(parse_pins("14 15"), Ok((14, 15)));
        assert_eq!(parse_pins("gpio47 gpio48"), Ok((47, 48)));
        assert_eq!(parse_pins("41 42"), Ok(J4));
        assert!(parse_pins("14 14").is_err());
        assert!(parse_pins("19 20").unwrap_err().contains("GPIO19"), "USB");
        assert!(parse_pins("33 14").is_err(), "PSRAM");
        assert!(parse_pins("2 14").is_err(), "a button");
        assert!(parse_pins("14").is_err() && parse_pins("14 15 16").is_err() && parse_pins("a b").is_err());
    }
}
