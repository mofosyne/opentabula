//! Firmware updates (docs/updates.md): writes a new image into the unused app slot with
//! ESP-IDF's update functions, switches to it when the owner has allowed it, and keeps new
//! firmware only once it has proved itself; a reset before then goes back to the previous one
//! (the bootloader's rollback). The rules are in `opentabula_core::firmware`.

use esp_idf_svc::sys;

use opentabula_core::firmware::{self, Image};
use opentabula_core::sha256::{hex, Sha256};
use opentabula_core::settings::FirmwareOffer;

fn check(code: sys::esp_err_t) -> Result<(), String> {
    if code == sys::ESP_OK {
        return Ok(());
    }
    let name = unsafe { core::ffi::CStr::from_ptr(sys::esp_err_to_name(code)) };
    Err(name.to_string_lossy().into_owned())
}

fn unused_slot() -> Result<*const sys::esp_partition_t, String> {
    let slot = unsafe { sys::esp_ota_get_next_update_partition(core::ptr::null()) };
    if slot.is_null() {
        return Err("there is no second app slot (flash the partition table: ./flash.sh full)".into());
    }
    Ok(slot)
}

/// The size of a slot.
pub fn slot_size() -> usize {
    unused_slot().map_or(0, |slot| unsafe { (*slot).size as usize })
}

/// An image being written into the unused slot.
pub struct Writer {
    handle: sys::esp_ota_handle_t,
    slot: *const sys::esp_partition_t,
    image: Image,
    /// The length announced, if any, and the most that may come.
    announced: Option<usize>,
    limit: usize,
    written: usize,
    hash: Sha256,
    done: bool,
}

impl Writer {
    /// Starts writing an image that begins with `head`, of `announced` bytes if that is known.
    pub fn begin(head: &[u8], announced: Option<usize>) -> Result<Writer, String> {
        let image = firmware::inspect(head)?;
        let slot = unused_slot()?;
        let room = unsafe { (*slot).size as usize };
        if let Some(size) = announced {
            firmware::check_size(size, room)?;
        }
        let mut handle = 0;
        // Without a length, the flash is erased as the image arrives rather than all at once.
        let erase = announced.unwrap_or(sys::OTA_WITH_SEQUENTIAL_WRITES as usize);
        check(unsafe { sys::esp_ota_begin(slot, erase, &mut handle) }).map_err(|e| format!("cannot start ({e})"))?;
        let limit = announced.unwrap_or(room);
        let mut writer =
            Writer { handle, slot, image, announced, limit, written: 0, hash: Sha256::new(), done: false };
        writer.write(head)?;
        Ok(writer)
    }

    pub fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        if self.written + bytes.len() > self.limit {
            return Err("more than was announced, or than a slot holds".into());
        }
        check(unsafe { sys::esp_ota_write(self.handle, bytes.as_ptr() as *const _, bytes.len()) })
            .map_err(|e| format!("cannot write ({e})"))?;
        self.hash.update(bytes);
        self.written += bytes.len();
        Ok(())
    }

    /// How much of the announced length has yet to come.
    pub fn missing(&self) -> usize {
        self.announced.map_or(0, |size| size - self.written)
    }

    /// Has ESP-IDF check the whole image. Nothing is switched yet.
    pub fn finish(mut self) -> Result<FirmwareOffer, String> {
        if self.missing() != 0 {
            return Err("the image was cut short".into());
        }
        self.done = true; // esp_ota_end frees the handle, whatever it returns
        check(unsafe { sys::esp_ota_end(self.handle) }).map_err(|e| format!("the image is damaged ({e})"))?;
        Ok(FirmwareOffer {
            version: self.image.version.clone(),
            size: self.written,
            sha256: hex(&self.hash.clone().finish()),
            slot: unsafe { (*self.slot).address },
        })
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        if !self.done {
            unsafe { sys::esp_ota_abort(self.handle) };
        }
    }
}

/// An image of unknown length arriving in pieces, as a download does.
#[derive(Default)]
pub struct Incoming {
    head: Vec<u8>,
    writer: Option<Writer>,
    problem: Option<String>,
}

impl Incoming {
    /// Takes the next piece. After a problem the rest is ignored; `finish` reports it.
    pub fn take(&mut self, piece: &[u8]) {
        if self.problem.is_some() {
            return;
        }
        let done = match &mut self.writer {
            Some(writer) => writer.write(piece),
            None => {
                self.head.extend_from_slice(piece);
                if self.head.len() < firmware::HEAD_LEN {
                    return;
                }
                Writer::begin(&self.head, None).map(|writer| {
                    self.writer = Some(writer);
                    self.head = Vec::new();
                })
            }
        };
        self.problem = done.err();
    }

    pub fn finish(self) -> Result<FirmwareOffer, String> {
        if let Some(why) = self.problem {
            return Err(why);
        }
        self.writer.ok_or("what came is too small to be firmware")?.finish()
    }
}

/// Makes the offered image the one that starts next. ESP-IDF checks it again.
pub fn switch_to(offer: &FirmwareOffer) -> Result<(), String> {
    let slot = unused_slot()?;
    if unsafe { (*slot).address } != offer.slot {
        return Err("the offered image is no longer there".into());
    }
    check(unsafe { sys::esp_ota_set_boot_partition(slot) })
}

pub fn restart() -> ! {
    unsafe { sys::esp_restart() }
}

/// The running firmware's version, from its app description, and its slot's name.
pub fn running() -> (String, String) {
    let text = |field: &[core::ffi::c_char]| {
        field.iter().take_while(|&&c| c != 0).map(|&c| char::from(c)).collect::<String>()
    };
    let version = unsafe { sys::esp_app_get_description().as_ref() }.map(|d| text(&d.version)).unwrap_or_default();
    let slot = unsafe { sys::esp_ota_get_running_partition().as_ref() }.map(|p| text(&p.label)).unwrap_or_default();
    (version, slot)
}

/// Whether the running firmware is still on trial.
pub fn on_trial() -> bool {
    let mut state: sys::esp_ota_img_states_t = 0;
    let running = unsafe { sys::esp_ota_get_running_partition() };
    let read = unsafe { sys::esp_ota_get_state_partition(running, &mut state) };
    read == sys::ESP_OK && state == sys::esp_ota_img_states_t_ESP_OTA_IMG_PENDING_VERIFY
}

/// Whether the last update was given up and this is the firmware from before it.
pub fn last_update_failed() -> bool {
    !unsafe { sys::esp_ota_get_last_invalid_partition() }.is_null()
}

pub fn keep() -> Result<(), String> {
    check(unsafe { sys::esp_ota_mark_app_valid_cancel_rollback() })
}

/// Back to the previous firmware, and restart. Returns only if that cannot be done.
pub fn go_back() -> String {
    check(unsafe { sys::esp_ota_mark_app_invalid_rollback_and_reboot() }).err().unwrap_or_default()
}

/// New firmware that hangs, so that the main loop never judges it, would stay: a task of its
/// own restarts the board, and the bootloader then goes back.
pub fn guard_trial() {
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_secs(firmware::GIVE_UP_AFTER_SECONDS + 60));
        if on_trial() {
            log::info!("update: the new firmware never finished its trial, restarting to go back");
            restart();
        }
    });
}
