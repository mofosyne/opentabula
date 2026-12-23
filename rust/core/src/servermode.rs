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

/// Whether the power lets the device serve: on mains as far as it can tell, or with sleep set to
/// never, the owner's word that it is always powered (some chargers cannot be told from none).
/// Only for serving: such a device still minds a low battery.
pub fn power_allows(on_mains: bool, never_sleeps: bool) -> bool {
    on_mains || never_sleeps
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
        return Err(Refusal {
            status: 409,
            message: "Server mode needs mains power. On a charger the device cannot recognise, set sleep to never.",
        });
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

/// How many readings without power in a row, over at least [`LOW_SECONDS`], mean the device is
/// on battery.
pub const LOW_READINGS: u32 = 3;
pub const LOW_SECONDS: u64 = 90;

/// Mains or battery, judged over readings. The host says whether each found power; the first
/// decides, and after that mains is given up only when readings without it persist, so a
/// computer that restarts does not end server mode. One reading with power restores it.
#[derive(Debug, Default)]
pub struct PowerWatch {
    mains: bool,
    low: Option<(u64, u32)>,
}

impl PowerWatch {
    /// Takes a reading made at `now` (seconds on a steady clock); returns whether the
    /// device counts as being on mains.
    pub fn observe(&mut self, high: bool, now: u64) -> bool {
        if high {
            *self = PowerWatch { mains: true, low: None };
        } else if self.mains {
            let (since, count) = self.low.map_or((now, 1), |(since, count)| (since, count.saturating_add(1)));
            self.low = Some((since, count));
            self.mains = count < LOW_READINGS || now.saturating_sub(since) < LOW_SECONDS;
        }
        self.mains
    }
}

/// How many bytes of flash writing requests may use at once, and how fast that comes back.
/// With the 1 MB data partition this keeps even a flood of requests to about 24 erases of
/// a block a day (assuming the store spreads wear evenly; not measured).
pub const WRITE_BURST: u64 = 1024 * 1024;
pub const WRITE_PER_HOUR: u64 = 1024 * 1024;
/// What the smallest write counts as: a flash block.
pub const WRITE_BLOCK: u64 = 4096;

/// A budget for the flash writes that requests cause, so someone on the network cannot
/// wear the store out. Shared by all sources; full after a restart.
#[derive(Debug)]
pub struct WriteBudget {
    left: u64,
    at: u64,
}

impl Default for WriteBudget {
    fn default() -> Self {
        WriteBudget { left: WRITE_BURST, at: 0 }
    }
}

impl WriteBudget {
    /// Takes a write of `bytes` at `now` (seconds on a steady clock), or says how many
    /// seconds to wait for it.
    pub fn take(&mut self, bytes: usize, now: u64) -> Result<(), u64> {
        let back = now.saturating_sub(self.at).saturating_mul(WRITE_PER_HOUR) / 3600;
        self.left = self.left.saturating_add(back).min(WRITE_BURST);
        self.at = self.at.max(now);
        let cost = (bytes as u64).clamp(WRITE_BLOCK, WRITE_BURST);
        if cost > self.left {
            return Err(((cost - self.left) * 3600).div_ceil(WRITE_PER_HOUR));
        }
        self.left -= cost;
        Ok(())
    }
}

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
    fn a_device_that_never_sleeps_may_serve() {
        assert!(power_allows(true, false) && power_allows(false, true) && !power_allows(false, false));
    }

    #[test]
    fn turning_on_needs_mains_and_is_not_repeated() {
        assert_eq!(may_ask_to_turn_on(false, true), Ok(()));
        assert!(may_ask_to_turn_on(false, false).unwrap_err().message.contains("mains"));
        assert_eq!(may_ask_to_turn_on(true, true).unwrap_err().status, 409);
    }

    #[test]
    fn a_dip_is_not_a_battery() {
        let mut watch = PowerWatch::default();
        assert!(!watch.observe(false, 0), "unknown until a good reading");
        assert!(watch.observe(true, 10));
        assert!(watch.observe(false, 20), "one low reading");
        assert!(watch.observe(false, 21) && watch.observe(false, 22), "many, but close together");
        assert!(watch.observe(true, 30) && watch.observe(false, 200), "a good one starts over");
        assert!(watch.observe(false, 230));
        assert!(!watch.observe(false, 290), "three over ninety seconds");
        assert!(!watch.observe(false, 300) && watch.observe(true, 330));
        let mut slow = PowerWatch::default();
        slow.observe(true, 0);
        assert!(slow.observe(false, 0) && slow.observe(false, 3600), "two are not enough however far apart");
    }

    #[test]
    fn requests_can_only_write_so_much() {
        let mut budget = WriteBudget::default();
        let small = (WRITE_BURST / WRITE_BLOCK) as usize;
        for i in 0..small {
            assert_eq!(budget.take(200, 0), Ok(()), "write {i} of a burst");
        }
        let wait = budget.take(200, 0).unwrap_err();
        assert!((1..=15).contains(&wait), "{wait}");
        assert_eq!(budget.take(200, wait), Ok(()), "and then one more");
        assert!(budget.take(200, wait).is_err());
        // A large data set waits longer; a long rest fills the budget, no further.
        assert!(budget.take(256 * 1024, wait + 60).unwrap_err() > 600);
        for _ in 0..4 {
            assert_eq!(budget.take(256 * 1024, 1_000_000), Ok(()));
        }
        assert!(budget.take(256 * 1024, 1_000_000).is_err());
        // Nothing is ever too large to write at all.
        assert_eq!(WriteBudget::default().take(10 * WRITE_BURST as usize, 0), Ok(()));
    }

    #[test]
    fn battery_turns_it_off_and_serving_blocks_sleep() {
        assert!(stays_on(true, true));
        assert!(!stays_on(true, false));
        assert!(!stays_on(false, true), "it never turns itself on");
        assert!(!may_sleep(true) && may_sleep(false));
    }
}
