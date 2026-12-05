//! Rules for taking a new firmware image (docs/updates.md). The host streams the image into
//! the unused app slot with ESP-IDF's update functions, which check the image's own hash; these
//! rules say what it takes, what the project's website publishes, whether an image may be
//! started, and whether new firmware keeps its place. Pure: no flash, no network.

use crate::json::from_json;
use crate::slots::Value;

/// The first bytes of an app image that hold all that is read here: the image header, the first
/// segment's header and ESP-IDF's app description.
pub const HEAD_LEN: usize = 24 + 8 + 256;

const IMAGE_MAGIC: u8 = 0xE9;
const CHIP_ESP32S3: u16 = 9;
const DESCRIPTION_MAGIC: u32 = 0xABCD_5432;
const DESCRIPTION: usize = 32;

/// What an image says about itself. None of it is proof of where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub version: String,
}

/// A NUL-ended field as printable ASCII; anything else is left out.
fn field(b: &[u8]) -> String {
    b.iter().take_while(|&&c| c != 0).filter(|c| c.is_ascii_graphic() || **c == b' ').map(|&c| c as char).collect()
}

/// Reads the start of an image, or says why it is not firmware for this board.
pub fn inspect(head: &[u8]) -> Result<Image, &'static str> {
    if head.len() < HEAD_LEN || head[0] != IMAGE_MAGIC {
        return Err("This is not a firmware image. Use the app image (firmware.bin), not a whole-flash file.");
    }
    if u16::from_le_bytes([head[12], head[13]]) != CHIP_ESP32S3 {
        return Err("This firmware is for another chip.");
    }
    if head[23] != 1 {
        return Err("This image carries no hash, so it cannot be checked.");
    }
    let d = &head[DESCRIPTION..];
    if u32::from_le_bytes([d[0], d[1], d[2], d[3]]) != DESCRIPTION_MAGIC {
        return Err("This is not an app image: it has no app description.");
    }
    // The description's build date is left out: ESP-IDF sets it only when it rebuilds that
    // part, so it can be older than the image.
    Ok(Image { version: field(&d[16..48]) })
}

/// Whether an image of `size` bytes fits a slot of `slot` bytes.
pub fn check_size(size: usize, slot: usize) -> Result<(), &'static str> {
    if size < HEAD_LEN {
        return Err("This is too small to be firmware.");
    }
    if size > slot {
        return Err("This is too large for a firmware slot.");
    }
    Ok(())
}

/// Where an image came from, as far as the device can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trust {
    /// Nothing says who made it.
    Unsigned,
}

impl Trust {
    /// Whether the admin password with `X-Approve` may answer the question, in place of the
    /// top button. Never for an unsigned image: someone has to be at the device.
    pub fn password_may_approve(self) -> bool {
        match self {
            Trust::Unsigned => false,
        }
    }
}

/// The one place that decides whether a written image may be offered for starting. `release`
/// is a signed description of the image, once there is such a thing; until then every image is
/// unsigned.
pub fn admit(release: Option<&[u8]>) -> Result<Trust, &'static str> {
    match release {
        None => Ok(Trust::Unsigned),
        Some(_) => Err("This firmware cannot check signed releases yet."),
    }
}

/// Where the project publishes firmware: the files of its website's installer. Asked only
/// when the owner asks.
pub const SITE: &str = "https://mofosyne.github.io/opentabula/firmware/";
pub const MANIFEST: &str = "manifest.json";
/// Where the installer writes the app, which tells its file apart from the others.
const APP_OFFSET: i64 = 0x10000;

/// What the website offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Published {
    /// "DATE-COMMIT"
    pub version: String,
    /// The app image, a file beside the manifest.
    pub file: String,
}

/// Reads the installer's manifest. The file named must be a plain name, so that a manifest
/// cannot send the device elsewhere.
pub fn published(manifest: &str) -> Result<Published, &'static str> {
    const BAD: &str = "The website's list of firmware could not be read.";
    let top = from_json(manifest).ok_or(BAD)?;
    let plain = |s: &str, max: usize| {
        !s.is_empty()
            && s.len() <= max
            && !s.starts_with('.')
            && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-' || b == b'_')
    };
    let version = top.get("version").and_then(Value::as_str).filter(|v| plain(v, 48)).ok_or(BAD)?;
    let Some(Value::List(builds)) = top.get("builds") else { return Err(BAD) };
    let build = builds
        .iter()
        .find(|b| b.get("chipFamily").and_then(Value::as_str) == Some("ESP32-S3"))
        .ok_or("The website has no firmware for this chip.")?;
    let Some(Value::List(parts)) = build.get("parts") else { return Err(BAD) };
    let file = parts
        .iter()
        .find(|p| p.get("offset").and_then(Value::as_int) == Some(APP_OFFSET))
        .and_then(|p| p.get("path").and_then(Value::as_str))
        .filter(|f| plain(f, 48))
        .ok_or(BAD)?;
    Ok(Published { version: version.to_string(), file: file.to_string() })
}

/// Whether the running firmware is the published one: the same commit, as far as the two
/// versions say. A build with uncommitted changes ("-dirty") never is.
pub fn is_published(running: &str, published: &str) -> bool {
    let commit = published.rsplit('-').next().unwrap_or("");
    let hex = |s: &str| s.len() >= 7 && s.bytes().all(|b| b.is_ascii_hexdigit());
    // Git may shorten one hash more than the other.
    hex(commit) && hex(running) && (running.starts_with(commit) || commit.starts_with(running))
}

/// Without mains power, the charge needed to start an update.
pub const MIN_BATTERY_PERCENT: u8 = 50;

pub fn may_install(on_mains: bool, battery_percent: Option<u8>) -> Result<(), &'static str> {
    if on_mains || battery_percent.is_none_or(|p| p >= MIN_BATTERY_PERCENT) {
        Ok(())
    } else {
        Err("The battery is too low for an update. Connect USB power.")
    }
}

/// New firmware is on trial until it keeps its place: a reset before then goes back to the
/// previous one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trial {
    Wait,
    Keep,
    GoBack,
}

/// How long new firmware has to run before it is kept, so that a crash early on goes back.
pub const KEEP_AFTER_SECONDS: u64 = 60;
/// If it still has not passed by then, it goes back.
pub const GIVE_UP_AFTER_SECONDS: u64 = 600;

/// `panel_ok`: a frame has reached the panel. `web_ok`: the web server runs, so another update
/// can be sent. The internet is not part of the test: an outage must not undo an update.
pub fn trial(panel_ok: bool, web_ok: bool, uptime_seconds: u64) -> Trial {
    if panel_ok && web_ok && uptime_seconds >= KEEP_AFTER_SECONDS {
        Trial::Keep
    } else if uptime_seconds >= GIVE_UP_AFTER_SECONDS {
        Trial::GoBack
    } else {
        Trial::Wait
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn head() -> Vec<u8> {
        let mut h = vec![0u8; HEAD_LEN];
        h[0] = 0xE9;
        h[12] = 9;
        h[23] = 1;
        h[32..36].copy_from_slice(&0xABCD_5432u32.to_le_bytes());
        h[48..55].copy_from_slice(b"abc1234");
        h
    }

    #[test]
    fn reads_what_an_image_says() {
        assert_eq!(inspect(&head()).unwrap().version, "abc1234");
        // Control characters never reach the screen.
        let mut odd = head();
        odd[48..52].copy_from_slice(b"a\n\x1bb");
        assert_eq!(inspect(&odd).unwrap().version, "ab234");
    }

    #[test]
    fn refuses_what_is_not_firmware_for_this_board() {
        let broken = |at: usize, value: u8| {
            let mut h = head();
            h[at] = value;
            inspect(&h).unwrap_err()
        };
        assert!(broken(0, 0x7F).contains("not a firmware"));
        assert!(broken(12, 5).contains("another chip"));
        assert!(broken(23, 0).contains("no hash"));
        assert!(broken(32, 0).contains("no app description"));
        assert!(inspect(&head()[..HEAD_LEN - 1]).is_err());
        assert!(inspect(&[]).is_err());
        assert!(check_size(HEAD_LEN, 1000).is_ok() && check_size(1000, 1000).is_ok());
        assert!(check_size(1001, 1000).is_err() && check_size(10, 1000).is_err());
    }

    #[test]
    fn unsigned_images_need_someone_at_the_device() {
        assert_eq!(admit(None), Ok(Trust::Unsigned));
        assert!(!Trust::Unsigned.password_may_approve());
        assert!(admit(Some(b"release")).is_err());
    }

    const LIST: &str = r#"{"name":"OpenTabula","version":"2026-12-05-a87be2a","new_install_prompt_erase":true,
        "builds":[{"chipFamily":"ESP32-S3","parts":[{"path":"bootloader.bin","offset":0},
        {"path":"firmware.bin","offset":65536}]}]}"#;

    #[test]
    fn reads_what_the_website_offers() {
        let offer = published(LIST).unwrap();
        assert_eq!((offer.version.as_str(), offer.file.as_str()), ("2026-12-05-a87be2a", "firmware.bin"));
        for (from, to) in [
            ("firmware.bin", "https://elsewhere.example/f.bin"),
            ("firmware.bin", "../firmware.bin"),
            ("firmware.bin", ".."),
            ("2026-12-05-a87be2a", "a b"),
            ("65536", "4096"),
            ("ESP32-S3", "ESP32-C3"),
        ] {
            assert!(published(&LIST.replace(from, to)).is_err(), "{to}");
        }
        assert!(published("not json").is_err() && published("{}").is_err());
    }

    #[test]
    fn knows_whether_it_already_runs_what_is_published() {
        let there = "2026-12-05-a87be2a";
        assert!(is_published("a87be2a", there) && is_published("a87be2a9", there));
        assert!(!is_published("adff5b5", there));
        assert!(!is_published("a87be2a-dirty", there), "uncommitted changes");
        assert!(!is_published("", there) && !is_published("a87", there) && !is_published("a87be2a", ""));
    }

    #[test]
    fn power_and_trial() {
        assert!(may_install(true, Some(1)).is_ok() && may_install(false, Some(50)).is_ok());
        assert!(may_install(false, None).is_ok(), "no battery to run out");
        assert!(may_install(false, Some(49)).is_err());
        assert_eq!(trial(true, true, 59), Trial::Wait);
        assert_eq!(trial(true, true, 60), Trial::Keep);
        assert_eq!(trial(false, true, 60), Trial::Wait);
        assert_eq!(trial(true, false, 599), Trial::Wait);
        assert_eq!(trial(true, false, 600), Trial::GoBack);
        assert_eq!(trial(false, true, 600), Trial::GoBack);
    }
}
