//! UC8179 full refresh, as in firmware/src/hw/epd_uc8179.cpp.

use esp_idf_svc::hal::delay::FreeRtos;
use esp_idf_svc::hal::gpio::{AnyIOPin, Input, Output, PinDriver};
use esp_idf_svc::hal::spi::{SpiDeviceDriver, SpiDriver};
use esp_idf_svc::sys::{esp_timer_get_time, EspError};

pub struct Panel<'d> {
    pub spi: SpiDeviceDriver<'d, SpiDriver<'d>>,
    pub cs: PinDriver<'d, Output>,
    pub dc: PinDriver<'d, Output>,
    pub reset: PinDriver<'d, Output>,
    pub busy: PinDriver<'d, Input>,
}

/// Only to keep the pin types in one place.
pub type AnyPin<'d> = AnyIOPin<'d>;

fn now_ms() -> i64 {
    unsafe { esp_timer_get_time() / 1000 }
}

impl Panel<'_> {
    fn transfer(&mut self, data: bool, bytes: &[u8]) -> Result<(), EspError> {
        if data {
            self.dc.set_high()?;
        } else {
            self.dc.set_low()?;
        }
        self.cs.set_low()?;
        for chunk in bytes.chunks(4000) {
            self.spi.write(chunk)?;
        }
        self.cs.set_high()
    }

    fn command(&mut self, command: u8, arguments: &[u8]) -> Result<(), EspError> {
        self.transfer(false, &[command])?;
        if !arguments.is_empty() {
            self.transfer(true, arguments)?;
        }
        Ok(())
    }

    /// BUSY is low while the controller works.
    fn wait_idle(&mut self) {
        FreeRtos::delay_ms(10);
        let start = now_ms();
        while self.busy.is_low() && now_ms() - start < 5000 {
            FreeRtos::delay_ms(10);
        }
    }

    /// Shows the frame. Returns how long the refresh kept the panel busy, in ms,
    /// or None if it never signalled a completed refresh.
    pub fn show(&mut self, frame: &[u8]) -> Result<Option<i64>, EspError> {
        self.cs.set_high()?;
        self.reset.set_high()?;
        FreeRtos::delay_ms(20);
        self.reset.set_low()?;
        FreeRtos::delay_ms(10);
        self.reset.set_high()?;
        FreeRtos::delay_ms(20);
        self.wait_idle();

        self.command(0x01, &[0x07, 0x07, 0x3F, 0x3F])?;
        self.command(0x04, &[])?;
        self.wait_idle();
        self.command(0x00, &[0x1F])?;
        self.command(0x61, &[0x03, 0x20, 0x01, 0xE0])?;
        self.command(0x15, &[0x00])?;
        self.command(0x50, &[0x29, 0x07])?;
        self.command(0x60, &[0x22])?;
        self.command(0x10, &[])?;
        let white = [0xFFu8; 100];
        for _ in 0..frame.len() / white.len() {
            self.transfer(true, &white)?;
        }
        self.command(0x13, &[])?;
        self.transfer(true, frame)?;

        self.command(0x12, &[])?;
        let start = now_ms();
        let mut was_busy = false;
        let mut done = None;
        while now_ms() - start < 15000 {
            let busy = self.busy.is_low();
            if was_busy && !busy {
                done = Some(now_ms() - start);
                break;
            }
            was_busy |= busy;
            FreeRtos::delay_ms(10);
        }
        self.command(0x02, &[])?;
        self.wait_idle();
        self.command(0x07, &[0xA5])?;
        Ok(done)
    }
}
