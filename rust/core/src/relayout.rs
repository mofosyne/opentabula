//! After the flash was laid out anew (`rust/firmware/partitions.csv`) and installed without
//! erasing: the parts that hold data then start with bytes of what was there before. What to
//! erase at the first start is decided here. A mark in flash says it was done, so it is never
//! done again, least of all after someone has set the device up.

/// At the start of the last sector of the "oem" part, which neither a reset nor an update touches.
pub const MARK: [u8; 8] = *b"OTflash2";

/// What the store of settings holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Settings {
    /// The firmware's own: someone uses this device as it is.
    Ours,
    /// It reads, but nothing was ever saved, or it is no such store.
    None,
    /// It could not be read for another reason, which may pass.
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// Erase settings, kept data, the OEM setup and packages.
    pub storage: bool,
    /// Erase the second program slot: old kept data, with tokens in it, can lie there.
    pub second_slot: bool,
    /// Then write the mark.
    pub mark: bool,
}

/// `mark` is what is where [`MARK`] goes. `slot_free`: the second program slot is not the one
/// running and holds no firmware, so nothing there is of use for going back.
pub fn plan(mark: &[u8], settings: Settings, slot_free: bool) -> Plan {
    if mark == MARK || settings == Settings::Unknown {
        return Plan::default();
    }
    Plan { storage: settings == Settings::None, second_slot: slot_free, mark: true }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn erases_once_and_never_what_is_in_use() {
        let blank = [0xFF; 8];
        // Installed without erasing: leftovers everywhere.
        assert_eq!(plan(&blank, Settings::None, true), Plan { storage: true, second_slot: true, mark: true });
        // Set up already, before there was a mark: only the slot nobody uses.
        assert_eq!(plan(&blank, Settings::Ours, true), Plan { storage: false, second_slot: true, mark: true });
        // Updated over Wi-Fi: the other slot is the way back.
        assert_eq!(plan(&blank, Settings::Ours, false), Plan { storage: false, second_slot: false, mark: true });
        // Marked: nothing, also after a reset has emptied the settings.
        for settings in [Settings::Ours, Settings::None, Settings::Unknown] {
            assert_eq!(plan(&MARK, settings, true), Plan::default());
        }
        // Not sure: nothing, and it is looked at again at the next start.
        assert_eq!(plan(&blank, Settings::Unknown, true), Plan::default());
        // Bytes of something else are no mark.
        assert!(plan(b"OTflash1", Settings::None, true).storage);
    }
}
