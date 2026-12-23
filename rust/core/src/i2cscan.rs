//! The `i2c` console command's logic: which pins may be tried, and what the addresses that
//! answer may be. The firmware does the reading, and knows the board's pins.
//!
//! Why: boards from 2025/11/21 have the SY6974B charger, which is controlled over I²C (address
//! 0x6B in Zephyr's binding) and could say whether USB power is there. The v1.2 schematic, found
//! after this was written, shows its bus does not reach the ESP32-S3 (docs/boards/seeed-ee04), as the
//! scan found; it is kept for sensors on J4 and boards that were modified.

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

/// "SDA SCL" for `i2c scan`: two different pins of the board's `free` ones, or its `sensors` pair.
pub fn parse_pins(text: &str, free: &[i32], sensors: (i32, i32)) -> Result<(i32, i32), String> {
    let mut words = text.split_whitespace().map(|w| w.trim_start_matches("gpio").parse::<i32>());
    let (Some(Ok(sda)), Some(Ok(scl)), None) = (words.next(), words.next(), words.next()) else {
        return Err("two pin numbers: SDA SCL".into());
    };
    if (sda, scl) == sensors {
        return Ok(sensors);
    }
    if sda == scl {
        return Err("SDA and SCL must differ".into());
    }
    for pin in [sda, scl] {
        if !free.contains(&pin) {
            return Err(format!("GPIO{pin} is in use or not to be driven; free: {free:?}"));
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
        let parse = |text| parse_pins(text, &[0, 8, 14, 15, 47, 48], (41, 42));
        assert_eq!(parse("14 15"), Ok((14, 15)));
        assert_eq!(parse("gpio47 gpio48"), Ok((47, 48)));
        assert_eq!(parse("41 42"), Ok((41, 42)));
        assert!(parse("14 14").is_err());
        assert!(parse("19 20").unwrap_err().contains("GPIO19"), "USB");
        assert!(parse("33 14").is_err(), "PSRAM");
        assert!(parse("2 14").is_err(), "a button");
        assert!(parse("14").is_err() && parse("14 15 16").is_err() && parse("a b").is_err());
    }
}
