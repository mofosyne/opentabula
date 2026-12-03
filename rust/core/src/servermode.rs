//! Server mode (docs/app-contract.md, "Server mode"): whether the device answers requests
//! to its page apps (`/apps/...`) and takes pushed data (`/data/...`). It is off by default,
//! turned on only with the top button held on the device, and only while the device is on
//! mains power, because a serving device stays awake and takes input from the network.
//! Pure rules: the host keeps the flag and does the asking and the power sensing.

/// An HTTP status and a sentence for the person.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Refusal {
    pub status: u16,
    pub message: &'static str,
}

/// Whether a request to an app or a push may be answered now.
pub fn serving(on: bool, on_mains: bool) -> Result<(), Refusal> {
    if !on {
        return Err(Refusal { status: 503, message: "Server mode is off. Turn it on from the device's settings." });
    }
    if !on_mains {
        return Err(Refusal { status: 503, message: "The device is on battery, so it is not serving." });
    }
    Ok(())
}

/// Whether the host may ask for server mode to be turned on: only on mains power. The
/// answer to the question is the owner holding the top button on the device.
pub fn may_ask_to_turn_on(on: bool, on_mains: bool) -> Result<(), Refusal> {
    if on {
        return Err(Refusal { status: 409, message: "Server mode is already on." });
    }
    if !on_mains {
        return Err(Refusal { status: 409, message: "Server mode needs the device on mains power." });
    }
    Ok(())
}

/// Whether server mode stays on: a device that finds itself on battery turns it off, and the
/// screen and the status say why.
pub fn stays_on(on: bool, on_mains: bool) -> bool {
    on && on_mains
}

/// The reason to show when `stays_on` turned it off.
pub const TURNED_OFF_ON_BATTERY: &str = "Server mode turned off: the device is on battery.";

/// Whether the device may deep sleep: not while serving.
pub fn may_sleep(on: bool) -> bool {
    !on
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serves_only_when_on_and_on_mains() {
        assert_eq!(serving(true, true), Ok(()));
        assert_eq!(serving(false, true).unwrap_err().status, 503);
        assert!(serving(false, true).unwrap_err().message.contains("off"));
        assert!(serving(true, false).unwrap_err().message.contains("battery"));
        assert_eq!(serving(false, false).unwrap_err().status, 503);
    }

    #[test]
    fn turning_on_needs_mains_and_is_not_repeated() {
        assert_eq!(may_ask_to_turn_on(false, true), Ok(()));
        assert!(may_ask_to_turn_on(false, false).unwrap_err().message.contains("mains"));
        assert_eq!(may_ask_to_turn_on(true, true).unwrap_err().status, 409);
    }

    #[test]
    fn battery_turns_it_off_and_serving_blocks_sleep() {
        assert!(stays_on(true, true));
        assert!(!stays_on(true, false));
        assert!(!stays_on(false, true), "it never turns itself on");
        assert!(!may_sleep(true) && may_sleep(false));
    }
}
