//! The sensors beside the battery: the chip's own temperature, and an optional room sensor
//! on I²C at J4 (SDA GPIO41, SCL GPIO42; docs/sensors.md). The bus is only set up if the
//! owner turns the room sensor on. What the bytes mean is in `opentabula_core::room`.

use esp_idf_svc::hal::delay::FreeRtos;
use esp_idf_svc::hal::gpio::{Gpio41, Gpio42};
use esp_idf_svc::hal::i2c::{I2cConfig, I2cDriver, I2C0};
use esp_idf_svc::hal::units::FromValueType;
use esp_idf_svc::sys;
use opentabula_core::i2cscan;
use opentabula_core::room::{self, Climate};

/// How long a transfer may take, in 10 ms ticks.
const TIMEOUT: u32 = 10;

pub struct Sensors {
    /// Taken when the bus is first needed.
    pins: Option<(I2C0<'static>, Gpio41<'static>, Gpio42<'static>)>,
    bus: Option<I2cDriver<'static>>,
}

impl Sensors {
    pub fn new(i2c: I2C0<'static>, sda: Gpio41<'static>, scl: Gpio42<'static>) -> Sensors {
        Sensors { pins: Some((i2c, sda, scl)), bus: None }
    }

    /// The bus, set up the first time.
    fn bus(&mut self) -> Option<&mut I2cDriver<'static>> {
        if let Some((i2c, sda, scl)) = self.pins.take() {
            let config = I2cConfig::new().baudrate(100.kHz().into()).sda_enable_pullup(true).scl_enable_pullup(true);
            self.bus = I2cDriver::new(i2c, sda, scl, &config).map_err(|e| log::info!("room: no I2C bus: {e}")).ok();
        }
        self.bus.as_mut()
    }

    /// The room, from whichever supported sensor answers.
    pub fn room(&mut self) -> Option<Climate> {
        let bus = self.bus()?;
        sht4x(bus).or_else(|| aht20(bus))
    }

    /// The addresses that answer on J4: each sent with nothing after it (a write of no
    /// bytes, as ESP-IDF's i2cdetect does), which no chip takes as a command. `None` without
    /// a bus.
    pub fn scan(&mut self) -> Option<Vec<u8>> {
        self.bus()?;
        // The bus is always made on I2C0.
        let port: sys::i2c_port_t = 0;
        let mut found = Vec::new();
        for address in i2cscan::FIRST..=i2cscan::LAST {
            let answered = unsafe {
                let cmd = sys::i2c_cmd_link_create();
                sys::i2c_master_start(cmd);
                sys::i2c_master_write_byte(cmd, address << 1, true);
                sys::i2c_master_stop(cmd);
                let result = sys::i2c_master_cmd_begin(port, cmd, TIMEOUT);
                sys::i2c_cmd_link_delete(cmd);
                result == sys::ESP_OK
            };
            if answered {
                found.push(address);
            }
        }
        Some(found)
    }
}

/// Delays are whole 10 ms ticks and the first may end at once: one more than needed.
fn wait(ms: u32) {
    FreeRtos::delay_ms(ms + 10);
}

fn sht4x(bus: &mut I2cDriver) -> Option<Climate> {
    bus.write(room::SHT4X_ADDRESS, &room::SHT4X_MEASURE, TIMEOUT).ok()?;
    wait(10);
    let mut answer = [0; 6];
    bus.read(room::SHT4X_ADDRESS, &mut answer, TIMEOUT).ok()?;
    room::sht4x(&answer)
}

fn aht20(bus: &mut I2cDriver) -> Option<Climate> {
    let mut status = [0; 1];
    bus.read(room::AHT20_ADDRESS, &mut status, TIMEOUT).ok()?;
    if status[0] & room::AHT20_CALIBRATED == 0 {
        wait(40); // it may only just have been powered
        bus.write(room::AHT20_ADDRESS, &room::AHT20_INITIALIZE, TIMEOUT).ok()?;
        wait(10);
    }
    bus.write(room::AHT20_ADDRESS, &room::AHT20_MEASURE, TIMEOUT).ok()?;
    wait(80);
    let mut answer = [0; 7];
    bus.read(room::AHT20_ADDRESS, &mut answer, TIMEOUT).ok()?;
    room::aht20(&answer)
}

/// The chip's temperature in tenths of a degree Celsius. It is the chip's, which its own
/// work and Wi-Fi warm; read early in a wake it is nearer the room's (not measured how near).
pub fn chip_temperature() -> Option<i16> {
    unsafe {
        // The driver announces its range at every set-up: every 30 s while awake.
        sys::esp_log_level_set(c"temperature_sensor".as_ptr(), sys::esp_log_level_t_ESP_LOG_WARN);
        let mut config = sys::temperature_sensor_config_t { range_min: -10, range_max: 80, ..Default::default() };
        config.clk_src = sys::soc_periph_temperature_sensor_clk_src_t_TEMPERATURE_SENSOR_CLK_SRC_DEFAULT;
        let mut handle = core::ptr::null_mut();
        sys::esp!(sys::temperature_sensor_install(&config, &mut handle)).ok()?;
        let mut celsius = 0.0f32;
        let read = sys::esp!(sys::temperature_sensor_enable(handle)).and_then(|()| {
            let read = sys::esp!(sys::temperature_sensor_get_celsius(handle, &mut celsius));
            sys::temperature_sensor_disable(handle);
            read
        });
        sys::temperature_sensor_uninstall(handle);
        read.ok()?;
        Some((celsius * 10.0).round() as i16)
    }
}
