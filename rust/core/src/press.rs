//! Turns regular samples of a button into short presses and holds. Sampling,
//! rather than edge interrupts, ignores the repeated edges of a bouncing or
//! slowly rising pin.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PressEvent {
    Short,
    Hold,
}

/// A change must repeat this often.
const STABLE_SAMPLES: u32 = 3;
/// Between this and `HOLD_MS` nothing happens. A hold was 3 s until 2026-12-15, when the
/// owner's 1.7 s hold on an approval came to nothing: the screens never said how long, and
/// 1.5 s is a common long press. Screens say "2 s", to leave room.
const MAX_SHORT_MS: u32 = 800;
const HOLD_MS: u32 = 1500;

#[derive(Clone, Copy, Debug, Default)]
pub struct Press {
    down: bool,
    held: bool,
    changed: u32,
    pressed_at: u32,
    /// How long the last press lasted, in ms, for the log.
    length: u32,
}

impl Press {
    /// A button already down, whose press has been dealt with (the one that woke the
    /// device): nothing comes of it until it is released and pressed again.
    pub fn already_down() -> Press {
        Press { down: true, held: true, ..Default::default() }
    }

    pub fn is_down(&self) -> bool {
        self.down
    }

    /// How long the last finished press lasted, in ms.
    pub fn last_ms(&self) -> u32 {
        self.length
    }

    /// A question has just come up on the screen. A button that is down now was pressed
    /// before it could be read, so that press answers nothing: it takes a new one.
    pub fn new_question(&mut self, down: bool) {
        if down {
            *self = Press::already_down();
        }
    }

    /// `Short` on the release of a short press; `Hold` once, while still held.
    /// `now_ms` may wrap around.
    pub fn sample(&mut self, down: bool, now_ms: u32) -> Option<PressEvent> {
        if down != self.down {
            self.changed += 1;
            if self.changed < STABLE_SAMPLES {
                return None;
            }
            self.changed = 0;
            self.down = down;
            if down {
                self.pressed_at = now_ms;
                self.held = false;
                return None;
            }
            let length = now_ms.wrapping_sub(self.pressed_at);
            self.length = length;
            if self.held {
                return None;
            }
            // A hold the samples missed (the loop was busy) still counts when it ends.
            if length >= HOLD_MS {
                return Some(PressEvent::Hold);
            }
            return (length <= MAX_SHORT_MS).then_some(PressEvent::Short);
        }
        self.changed = 0;
        if self.down && !self.held && now_ms.wrapping_sub(self.pressed_at) >= HOLD_MS {
            self.held = true;
            return Some(PressEvent::Hold);
        }
        None
    }
}
