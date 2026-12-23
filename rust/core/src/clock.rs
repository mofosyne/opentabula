//! Scenes that show the time of day: how often they are redrawn, and when the panel may take a
//! partial refresh instead of a full one. Times are local, in seconds since 1970-01-01.
//!
//! On battery the intervals follow Waveshare's advice for a 7.5" panel (docs/boards/seeed-ee04/panel.md, "Partial
//! refresh"): at least 180 s between refreshes, and a full refresh after several partial ones.
//! On mains power the owner chose every minute (2026-12-13), with partial refreshes; whether that
//! wears the panel is not known. The battery levels are a first guess, not yet measured.

use crate::canvas::{HEIGHT, WIDTH};

/// Between clock redraws on mains power.
pub const EVERY_MAINS: i64 = 60;
/// The shortest on battery.
pub const EVERY_SHORTEST: i64 = 180;
/// On battery below [`HALF`] percent.
pub const EVERY_SAVING: i64 = 15 * 60;
/// On battery below [`LOW`] percent, or when the level is not known.
pub const EVERY_LOW: i64 = 3600;
const HALF: i32 = 50;
const LOW: i32 = 25;
/// A full refresh at least this often, and after this many partial ones.
pub const FULL_EVERY: i64 = 3600;
pub const MAX_PARTIALS: u32 = 30;
/// A wake lands this long after the minute it is for.
const AFTER: i64 = 5;

/// Seconds between redraws of a scene that shows the time: every minute on mains power, every
/// 3 minutes on a battery at least half full, and less often as it runs down.
pub fn every(on_battery: bool, percent: Option<i32>) -> i64 {
    if !on_battery {
        return EVERY_MAINS;
    }
    match percent {
        Some(p) if p >= HALF => EVERY_SHORTEST,
        Some(p) if p >= LOW => EVERY_SAVING,
        _ => EVERY_LOW,
    }
}

/// Seconds from `local` until the next redraw, at a whole multiple of `every` after midnight
/// (so an hourly clock shows 14:00, not 14:07).
pub fn next_tick(local: i64, every: i64) -> i64 {
    let every = every.max(60);
    let into = local.rem_euclid(every);
    every - into + AFTER
}

/// What the status line says when the clock is slowed to save the battery.
pub fn slowed_note(every: i64) -> Option<String> {
    (every > EVERY_SHORTEST).then(|| match every {
        3600 => "Time shown hourly to save the battery".to_string(),
        s => format!("Time shown every {} min to save the battery", s / 60),
    })
}

/// Whether the next refresh may be partial: a full one was done less than [`FULL_EVERY`] ago,
/// and fewer than [`MAX_PARTIALS`] partial ones since.
pub fn may_partial(since_full: Option<i64>, partials: u32) -> bool {
    since_full.is_some_and(|s| (0..FULL_EVERY).contains(&s)) && partials < MAX_PARTIALS
}

/// A part of the screen, in pixels; `x` and `w` are multiples of 8, as the panel needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Window {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Window {
    /// The smallest window that holds both.
    pub fn union(self, other: Window) -> Window {
        let (x, y) = (self.x.min(other.x), self.y.min(other.y));
        let right = (self.x + self.w).max(other.x + other.w);
        let bottom = (self.y + self.h).max(other.y + other.h);
        Window { x, y, w: right - x, h: bottom - y }
    }
}

/// The smallest window that holds every changed pixel between two whole frames (1 bit a pixel,
/// rows of 100 bytes), or `None` if they are the same or not frames.
pub fn changed_window(old: &[u8], new: &[u8]) -> Option<Window> {
    let stride = (WIDTH / 8) as usize;
    if old.len() != new.len() || old.len() != stride * HEIGHT as usize {
        return None;
    }
    let (mut left, mut right, mut top, mut bottom) = (usize::MAX, 0, usize::MAX, 0);
    for (row, (a, b)) in old.chunks(stride).zip(new.chunks(stride)).enumerate() {
        let Some(first) = a.iter().zip(b).position(|(x, y)| x != y) else { continue };
        let last = stride - 1 - a.iter().rev().zip(b.iter().rev()).position(|(x, y)| x != y).unwrap_or(0);
        left = left.min(first);
        right = right.max(last);
        top = top.min(row);
        bottom = row;
    }
    (top != usize::MAX).then(|| Window {
        x: left as i32 * 8,
        y: top as i32,
        w: (right - left + 1) as i32 * 8,
        h: (bottom - top + 1) as i32,
    })
}

/// Whether any pixel in `window` is grey: its bit in the frame and in the tone plane differ
/// (docs/grey.md). `planes` is the frame then its tone plane; with one plane, never.
pub fn grey_in(planes: &[u8], window: Window) -> bool {
    let stride = (WIDTH / 8) as usize;
    let size = stride * HEIGHT as usize;
    if planes.len() != 2 * size {
        return false;
    }
    let (frame, tone) = planes.split_at(size);
    let first = (window.x.max(0) / 8) as usize;
    let last = (((window.x + window.w).min(WIDTH) + 7) / 8) as usize;
    (window.y.max(0)..(window.y + window.h).min(HEIGHT)).any(|row| {
        let at = row as usize * stride;
        frame[at + first..at + last] != tone[at + first..at + last]
    })
}

/// Whether a change is small enough for a partial refresh: at most half the screen. A larger
/// one gets a full refresh, which leaves no ghost of the old picture.
pub fn worth_partial(window: Window) -> bool {
    window.w * window.h * 2 <= WIDTH * HEIGHT
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grey_in_a_window() {
        let size = (WIDTH / 8 * HEIGHT) as usize;
        let mut planes = vec![0xFF; 2 * size];
        let window = Window { x: 16, y: 10, w: 16, h: 2 };
        assert!(!grey_in(&planes, window));
        planes[size + 11 * 100 + 3] = 0x7F; // one light pixel inside: row 11, x 24
        assert!(grey_in(&planes, window));
        assert!(!grey_in(&planes, Window { x: 40, y: 10, w: 16, h: 2 }), "beside it");
        assert!(!grey_in(&planes, Window { x: 16, y: 12, w: 16, h: 2 }), "below it");
        assert!(!grey_in(&planes[..size], window), "one plane has no grey");
        let other = Window { x: 40, y: 0, w: 8, h: 4 };
        assert_eq!(window.union(other), Window { x: 16, y: 0, w: 32, h: 12 });
    }

    #[test]
    fn slower_as_the_battery_runs_down() {
        assert_eq!(every(false, None), 60);
        assert_eq!(every(true, Some(80)), 180);
        assert_eq!(every(true, Some(40)), 900);
        assert_eq!(every(true, Some(10)), 3600);
        assert_eq!(every(true, None), 3600);
        assert_eq!(slowed_note(60), None);
        assert_eq!(slowed_note(180), None);
        assert_eq!(slowed_note(900).unwrap(), "Time shown every 15 min to save the battery");
        assert_eq!(slowed_note(3600).unwrap(), "Time shown hourly to save the battery");
    }

    #[test]
    fn ticks_land_on_whole_minutes() {
        let noon = 20_000 * 86_400 + 12 * 3600;
        assert_eq!(next_tick(noon, 180), 185);
        assert_eq!(next_tick(noon + 100, 180), 85);
        assert_eq!(next_tick(noon + 7 * 60, 3600), 53 * 60 + 5);
        assert_eq!(next_tick(noon + 30, 60), 35);
    }

    #[test]
    fn partial_only_soon_after_a_full_refresh() {
        assert!(!may_partial(None, 0));
        assert!(may_partial(Some(60), 0));
        assert!(!may_partial(Some(3600), 0));
        assert!(!may_partial(Some(60), MAX_PARTIALS));
    }

    #[test]
    fn the_window_holds_the_changes() {
        let old = vec![0xFFu8; 48_000];
        let mut new = old.clone();
        assert_eq!(changed_window(&old, &new), None);
        new[10 * 100 + 3] = 0; // row 10, pixels 24..32
        new[40 * 100 + 7] = 0x7F; // row 40, pixels 56..64
        assert_eq!(changed_window(&old, &new), Some(Window { x: 24, y: 10, w: 40, h: 31 }));
        assert!(worth_partial(Window { x: 24, y: 10, w: 40, h: 31 }));
        assert!(!worth_partial(Window { x: 0, y: 0, w: 800, h: 300 }));
        assert_eq!(changed_window(&old, &new[..100]), None);
    }
}
