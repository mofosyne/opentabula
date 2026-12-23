//! UC8179 full and partial refresh, as in firmware/src/hw/epd_uc8179.cpp. The partial
//! refresh's command values follow Seeed's UC8179_Defines.h (docs/boards/seeed-ee04/panel.md, "Partial refresh").

use esp_idf_svc::hal::delay::FreeRtos;
use esp_idf_svc::hal::gpio::{Input, Output, PinDriver};
use esp_idf_svc::hal::spi::{SpiDeviceDriver, SpiDriver};
use esp_idf_svc::sys::{esp_timer_get_time, EspError};
use opentabula_core::clock::Window;

pub struct Panel<'d> {
    pub spi: SpiDeviceDriver<'d, SpiDriver<'d>>,
    pub cs: PinDriver<'d, Output>,
    pub dc: PinDriver<'d, Output>,
    pub reset: PinDriver<'d, Output>,
    pub busy: PinDriver<'d, Input>,
}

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

    /// A hardware reset, which also wakes the controller from deep sleep.
    fn wake(&mut self) -> Result<(), EspError> {
        self.cs.set_high()?;
        self.reset.set_high()?;
        FreeRtos::delay_ms(20);
        self.reset.set_low()?;
        FreeRtos::delay_ms(10);
        self.reset.set_high()?;
        FreeRtos::delay_ms(20);
        self.wait_idle();
        Ok(())
    }

    /// Refreshes, then powers off and puts the controller to deep sleep. How long BUSY was
    /// held, in ms, or None if it never signalled a completed refresh.
    fn refresh_and_sleep(&mut self) -> Result<Option<i64>, EspError> {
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

    /// The window's rows of a whole frame, after the command that selects a buffer.
    fn send_window(&mut self, command: u8, frame: &[u8], window: Window) -> Result<(), EspError> {
        const STRIDE: usize = 800 / 8;
        self.command(command, &[])?;
        let (x, w) = (window.x as usize / 8, window.w as usize / 8);
        for row in window.y as usize..(window.y + window.h) as usize {
            let start = row * STRIDE + x;
            self.transfer(true, &frame[start..start + w])?;
        }
        Ok(())
    }

    /// Changes only `window` from `previous` (what the panel shows) to `frame`, with the
    /// partial waveform: about a second, but it leaves faint ghosts, so a full refresh must
    /// follow now and then. Both are whole frames. As [`Panel::show`] for the result.
    pub fn show_partial(&mut self, previous: &[u8], frame: &[u8], window: Window) -> Result<Option<i64>, EspError> {
        let fits = window.x >= 0
            && window.y >= 0
            && window.w > 0
            && window.h > 0
            && window.x % 8 == 0
            && window.w % 8 == 0
            && window.x + window.w <= 800
            && window.y + window.h <= 480
            && previous.len() == 48_000
            && frame.len() == 48_000;
        if !fits {
            return Ok(None);
        }
        self.wake()?;
        self.command(0x00, &[0x1F])?; // black and white, waveforms from OTP
        self.command(0x04, &[])?; // power on
        self.wait_idle();
        self.command(0xE0, &[0x02])?; // use the temperature given next
        self.command(0xE5, &[0x6E])?; // the value that selects the partial waveform
        self.command(0x50, &[0xA9, 0x07])?; // 1 = white, border left floating
        let (right, bottom) = (window.x + window.w - 1, window.y + window.h - 1);
        self.command(0x91, &[])?; // partial mode
        self.command(
            0x90,
            &[
                (window.x >> 8) as u8,
                window.x as u8,
                (right >> 8) as u8,
                right as u8,
                (window.y >> 8) as u8,
                window.y as u8,
                (bottom >> 8) as u8,
                bottom as u8,
                0x01,
            ],
        )?;
        self.send_window(0x10, previous, window)?; // the reset lost the controller's copy
        self.send_window(0x13, frame, window)?;
        self.refresh_and_sleep()
    }

    /// Shows the frame with a full refresh. Returns how long the refresh kept the panel busy,
    /// in ms, or None if it never signalled a completed refresh.
    pub fn show(&mut self, frame: &[u8]) -> Result<Option<i64>, EspError> {
        self.wake()?;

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
        self.refresh_and_sleep()
    }

    /// 4 grey levels, with waveforms of our own (no table from elsewhere): the controller
    /// takes a pixel's level from two bits, its bit in the 0x10 buffer (`old`) and in the 0x13
    /// buffer (`new`), and runs one of four tables, 0x21 (1,1), 0x22 (0,1), 0x23 (1,0) and
    /// 0x24 (0,0). Each table is 7 groups of 6 bytes: the four phases' levels (2 bits each, 01
    /// toward black, 10 toward white, as TRMNL's blog post on custom LUTs gives them), four
    /// frame counts and a repeat count. Each table here pushes toward black for `drive` less
    /// its grey push, clears (black, white, twice), drives to white for `drive` frames, then
    /// pushes toward black for `frames[i]` of 24 frames (0 white, 24 black); white instead
    /// ends pushed toward white for 24, with 24 more toward black first. So it pushes as
    /// long toward black as toward white (balanced), and every table takes the same time.
    /// `vcom` goes to 0x82. Tried on one board (docs/grey.md).
    pub fn show_grey(
        &mut self,
        old: &[u8],
        new: &[u8],
        frames: [u8; 4],
        vcom: u8,
        drive: u8,
    ) -> Result<Option<i64>, EspError> {
        const T: u8 = 24;
        const BLACK: u8 = 0x40; // phase A toward black
        let drive = drive.max(T);
        // White ends pushed toward white, not idle: held at 0 V against VCOM it greys a little.
        // It pushes as much more toward black at the start.
        let table = |vcom_table: bool, push: u8| -> [u8; 42] {
            let push = push.min(T);
            let finish = if push == 0 { T } else { 0 };
            let level = |l: u8| if vcom_table { 0 } else { l };
            let mut t = [0u8; 42];
            t[..6].copy_from_slice(&[level(BLACK), drive - push + finish, push + T - finish, 0, 0, 1]);
            t[6..12].copy_from_slice(&[level(0x60), 10, 10, 0, 0, 2]);
            t[12..18].copy_from_slice(&[level(0x80), drive, 0, 0, 0, 1]);
            let last = if push > 0 { BLACK } else { 0x80 };
            t[18..24].copy_from_slice(&[level(last), push.max(finish), T - push.max(finish), 0, 0, 1]);
            t
        };
        self.wake()?;
        self.command(0x01, &[0x07, 0x07, 0x3F, 0x3F])?;
        self.command(0x04, &[])?;
        self.wait_idle();
        self.command(0x00, &[0x3F])?; // waveforms from the registers, black and white
        self.command(0x61, &[0x03, 0x20, 0x01, 0xE0])?;
        self.command(0x15, &[0x00])?;
        self.command(0x50, &[0x29, 0x07])?;
        self.command(0x60, &[0x22])?;
        self.command(0x82, &[vcom])?;
        self.command(0x20, &table(true, 0))?; // VCOM: held at VCOM DC throughout
        for (register, push) in [(0x21, frames[0]), (0x22, frames[1]), (0x23, frames[2]), (0x24, frames[3])] {
            self.command(register, &table(false, push))?;
        }
        self.command(0x10, &[])?;
        self.transfer(true, old)?;
        self.command(0x13, &[])?;
        self.transfer(true, new)?;
        self.refresh_and_sleep()
    }

    /// Reads `out.len()` bytes back on the data line, bit by bit, after a command that answers:
    /// the SPI bus here only sends. The controller puts each bit out for the host to sample while
    /// the clock is high, the first right after chip select falls (UC8179 datasheet v0.6, "4 wire
    /// SPI format"). The pins go back to the SPI peripheral afterwards.
    fn read_back(&mut self, out: &mut [u8]) -> Result<(), EspError> {
        use esp_idf_svc::sys::*;
        const SCK: i32 = crate::board::PANEL_CLOCK as i32;
        const SDA: i32 = crate::board::PANEL_DATA as i32;
        unsafe {
            esp_rom_gpio_connect_out_signal(SCK as u32, SIG_GPIO_OUT_IDX, false, false);
            gpio_set_level(SCK, 0);
            gpio_set_direction(SCK, gpio_mode_t_GPIO_MODE_OUTPUT);
            gpio_set_direction(SDA, gpio_mode_t_GPIO_MODE_INPUT);
            // With nothing driving the line it reads all ones.
            gpio_set_pull_mode(SDA, gpio_pull_mode_t_GPIO_PULLUP_ONLY);
        }
        self.dc.set_high()?;
        self.cs.set_low()?;
        for byte in out.iter_mut() {
            for _ in 0..8 {
                unsafe {
                    esp_rom_delay_us(2);
                    gpio_set_level(SCK, 1);
                    esp_rom_delay_us(2);
                    *byte = (*byte << 1) | (gpio_get_level(SDA) as u8 & 1);
                    gpio_set_level(SCK, 0);
                }
            }
        }
        self.cs.set_high()?;
        unsafe {
            gpio_set_pull_mode(SDA, gpio_pull_mode_t_GPIO_FLOATING);
            gpio_set_direction(SDA, gpio_mode_t_GPIO_MODE_OUTPUT);
            esp_rom_gpio_connect_out_signal(SDA as u32, FSPID_OUT_IDX, false, false);
            esp_rom_gpio_connect_out_signal(SCK as u32, FSPICLK_OUT_IDX, false, false);
        }
        Ok(())
    }

    /// Wakes the controller, sends `command` and reads `n` bytes of its answer, then puts the
    /// controller back to deep sleep. With `power_on`, the power-on command first, which also
    /// has the temperature sensor take a reading (datasheet, "Power ON").
    pub fn read_command(&mut self, command: u8, n: usize, power_on: bool) -> Result<Vec<u8>, EspError> {
        self.wake()?;
        if power_on {
            self.command(0x04, &[])?;
            self.wait_idle();
        }
        self.command(command, &[])?;
        self.wait_idle();
        let mut out = vec![0u8; n];
        self.read_back(&mut out)?;
        if power_on {
            self.command(0x02, &[])?;
            self.wait_idle();
        }
        self.command(0x07, &[0xA5])?;
        Ok(out)
    }

    /// The controller's own temperature sensor (TSC, 0x40), as two bytes: whole degrees Celsius,
    /// signed, then a byte only an external sensor fills (datasheet, "Temperature Sensor
    /// Calibration"); `opentabula_core::sensorlog::panel_tenths` reads them. A reset leaves the
    /// internal sensor selected (TSE, 0x41).
    pub fn read_temperature(&mut self, power_on: bool) -> Result<[u8; 2], EspError> {
        let bytes = self.read_command(0x40, 2, power_on)?;
        Ok([bytes[0], bytes[1]])
    }
}
