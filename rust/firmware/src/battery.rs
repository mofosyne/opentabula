//! Battery voltage: GPIO1 through a 10 kΩ/10 kΩ divider that GPIO6 switches on
//! only while reading (Seeed's schematic, docs/CONTEXT.md). As the C++
//! firmware: the average of 16 readings, doubled.

use esp_idf_svc::hal::adc::attenuation::DB_12;
use esp_idf_svc::hal::adc::oneshot::config::{AdcChannelConfig, Calibration};
use esp_idf_svc::hal::adc::oneshot::{AdcChannelDriver, AdcDriver};
use esp_idf_svc::hal::adc::ADC1;
use esp_idf_svc::hal::delay::FreeRtos;
use esp_idf_svc::hal::gpio::{Gpio1, Gpio6, Output, PinDriver};

/// At least 20 ms: three ticks.
const SETTLE_MS: u32 = 30;

pub struct Battery {
    read: Box<dyn FnMut() -> Option<u16>>,
    enable: PinDriver<'static, Output>,
}

impl Battery {
    pub fn new(adc: ADC1<'static>, pin: Gpio1<'static>, enable: Gpio6<'static>) -> Option<Battery> {
        let adc = AdcDriver::new(adc).ok()?;
        let config = AdcChannelConfig { attenuation: DB_12, calibration: Calibration::Curve, ..Default::default() };
        let mut channel = AdcChannelDriver::new(adc, pin, &config).ok()?;
        let mut enable = PinDriver::output(enable).ok()?;
        enable.set_low().ok()?;
        Some(Battery { read: Box::new(move || channel.read().ok()), enable })
    }

    /// Volts at the battery, or `None` when no battery is read (below 2.5 V).
    pub fn volts(&mut self) -> Option<f32> {
        self.enable.set_high().ok()?;
        // The divider takes a few milliseconds to come up (seen on the board), and a delay
        // of 10 ms here is one 10 ms tick, which can end at once.
        FreeRtos::delay_ms(SETTLE_MS);
        let readings: Vec<u32> = (0..16).filter_map(|_| (self.read)().map(u32::from)).collect();
        let _ = self.enable.set_low();
        if readings.is_empty() {
            return None;
        }
        let millivolts = readings.iter().sum::<u32>() / readings.len() as u32;
        let volts = millivolts as f32 * 2.0 / 1000.0;
        (volts > 2.5).then_some(volts)
    }
}

/// Rough: linear from 3.30 V (empty) to 4.15 V (full), as the C++ firmware.
pub fn percent(volts: f32) -> i32 {
    (((volts - 3.30) / 0.85) * 100.0).round().clamp(0.0, 100.0) as i32
}
