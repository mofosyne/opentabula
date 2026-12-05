//! An optional room temperature and humidity sensor on I²C: what to send and how to read the
//! answer, for the Sensirion SHT4x (from its datasheet, version 7.3, sections 4.4 to 4.6) and
//! the Aosong AHT20 (from the open-source `aht20-driver` crate's description of it; the
//! datasheet was not read). Neither has been tried on hardware. Pure: the host does the bus.

pub const SHT4X_ADDRESS: u8 = 0x44;
/// Measure with high repeatability; the answer is ready within 10 ms.
pub const SHT4X_MEASURE: [u8; 1] = [0xFD];

pub const AHT20_ADDRESS: u8 = 0x38;
/// Measure; the answer is ready within 80 ms.
pub const AHT20_MEASURE: [u8; 3] = [0xAC, 0x33, 0x00];
/// Needed if the status byte lacks [`AHT20_CALIBRATED`].
pub const AHT20_INITIALIZE: [u8; 3] = [0xBE, 0x08, 0x00];
pub const AHT20_CALIBRATED: u8 = 0x08;
const AHT20_BUSY: u8 = 0x80;

/// A reading of the room.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Climate {
    /// Tenths of a degree Celsius.
    pub temperature: i16,
    /// Tenths of a percent of relative humidity.
    pub humidity: u16,
}

impl Climate {
    fn new(celsius: f32, percent: f32) -> Climate {
        Climate {
            temperature: (celsius * 10.0).round() as i16,
            humidity: (percent.clamp(0.0, 100.0) * 10.0).round() as u16,
        }
    }
}

/// CRC-8, polynomial 0x31, start 0xFF: both sensors use it.
fn crc(bytes: &[u8]) -> u8 {
    bytes.iter().fold(0xFF, |mut crc, byte| {
        crc ^= byte;
        for _ in 0..8 {
            crc = if crc & 0x80 != 0 { (crc << 1) ^ 0x31 } else { crc << 1 };
        }
        crc
    })
}

/// The SHT4x's six bytes: temperature, its check, humidity, its check.
pub fn sht4x(answer: &[u8; 6]) -> Option<Climate> {
    let word = |at: usize| {
        (crc(&answer[at..at + 2]) == answer[at + 2])
            .then(|| f32::from(u16::from_be_bytes([answer[at], answer[at + 1]])))
    };
    let (t, h) = (word(0)?, word(3)?);
    Some(Climate::new(-45.0 + 175.0 * t / 65535.0, -6.0 + 125.0 * h / 65535.0))
}

/// The AHT20's seven bytes: status, 20 bits of humidity, 20 of temperature, a check.
pub fn aht20(answer: &[u8; 7]) -> Option<Climate> {
    if answer[0] & AHT20_BUSY != 0 || crc(&answer[..6]) != answer[6] {
        return None;
    }
    let [_, a, b, c, d, e, _] = answer.map(u32::from);
    let humidity = a << 12 | b << 4 | c >> 4;
    let temperature = (c & 0x0F) << 16 | d << 8 | e;
    let full = (1u32 << 20) as f32;
    Some(Climate::new(temperature as f32 / full * 200.0 - 50.0, humidity as f32 / full * 100.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_as_the_datasheet_does() {
        assert_eq!(crc(&[0xBE, 0xEF]), 0x92);
    }

    #[test]
    fn reads_an_sht4x() {
        // 0x6666 is two fifths of full scale.
        let word = [0x66, 0x66, crc(&[0x66, 0x66])];
        let mut answer = [0; 6];
        answer[..3].copy_from_slice(&word);
        answer[3..].copy_from_slice(&word);
        assert_eq!(sht4x(&answer), Some(Climate { temperature: 250, humidity: 440 }));
        answer[2] ^= 1;
        assert_eq!(sht4x(&answer), None);
        // Below nothing is shown as nothing.
        let dry = [0, 0, crc(&[0, 0]), 0, 0, crc(&[0, 0])];
        assert_eq!(sht4x(&dry), Some(Climate { temperature: -450, humidity: 0 }));
    }

    #[test]
    fn reads_an_aht20() {
        // Humidity half of full scale; temperature 0x60000 of 0x100000, which is 25 degrees.
        let mut answer = [AHT20_CALIBRATED, 0x80, 0x00, 0x06, 0x00, 0x00, 0];
        answer[6] = crc(&answer[..6]);
        assert_eq!(aht20(&answer), Some(Climate { temperature: 250, humidity: 500 }));
        answer[0] |= AHT20_BUSY;
        answer[6] = crc(&answer[..6]);
        assert_eq!(aht20(&answer), None, "still measuring");
        assert_eq!(aht20(&[0; 7]), None);
    }
}
