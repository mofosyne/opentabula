//! The settings menu on the device: which page it shows, which row is marked, and what a press
//! does. Top moves up, bottom moves down, middle chooses, on every page. Drawn by
//! [`crate::pages::draw_settings`].

use crate::press::{Press, PressEvent};

/// The buttons, as they lie on the board.
pub const TOP: usize = 0;
pub const MIDDLE: usize = 1;
pub const BOTTOM: usize = 2;

/// Seconds without a press after which the reset page goes back to the menu.
pub const RESET_LAPSES: u64 = 60;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Page {
    #[default]
    Main,
    Details,
    /// Graphs of the board's own readings.
    Sensors,
    Reset,
    /// A new device's first screen.
    Welcome,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    Phone,
    Fetch,
    Update,
    Details,
    Sensors,
    Reset,
    Close,
    /// The sensors page, of the last 30 days.
    Month,
    /// Leaves a page for the menu, changing nothing.
    Back,
    /// Start again from the OEM setup.
    Oem,
    Defaults,
    /// Leaves the welcome without setting up.
    Look,
}

impl Page {
    /// `oem`: there is an OEM setup to go back to.
    pub fn items(self, oem: bool) -> &'static [Item] {
        match self {
            // Fetch first: the middle button pressed twice fetches and goes home.
            Page::Main => {
                &[Item::Fetch, Item::Phone, Item::Update, Item::Details, Item::Sensors, Item::Reset, Item::Close]
            }
            Page::Welcome => &[Item::Phone, Item::Look],
            Page::Details => &[Item::Back],
            // The last two days, and the last month. Neither has a row: the middle button goes back.
            Page::Sensors => &[Item::Back, Item::Month],
            // Back first: it is the one marked when the page opens.
            Page::Reset if oem => &[Item::Back, Item::Oem, Item::Defaults],
            Page::Reset => &[Item::Back, Item::Defaults],
        }
    }
}

/// What the device must do after a press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Nothing,
    /// The mark or the page changed.
    Redraw,
    OpenAccessPoint,
    Fetch,
    Update,
    Close,
    /// Erase everything saved. Only ever from a hold on the reset page.
    ResetToDefaults,
    /// The same, then start from the OEM setup. Only ever from a hold too.
    ResetToOem,
    /// Show sample screens, and do not show the welcome again.
    LookAround,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Menu {
    pub page: Page,
    /// The marked row of the page.
    pub at: usize,
    /// Whether there is an OEM setup.
    pub oem: bool,
}

impl Menu {
    /// As it opens: on "Fetch now", or on the phone setup while there is no network to fetch from.
    pub fn opening(has_network: bool) -> Menu {
        let mut menu = Menu::default();
        if !has_network {
            menu.go(Page::Main, Item::Phone);
        }
        menu
    }

    pub fn items(&self) -> &'static [Item] {
        self.page.items(self.oem)
    }

    pub fn marked(&self) -> Item {
        let items = self.items();
        items[self.at.min(items.len() - 1)]
    }

    fn go(&mut self, page: Page, item: Item) -> Action {
        let at = page.items(self.oem).iter().position(|&i| i == item).unwrap_or(0);
        *self = Menu { page, at, ..*self };
        Action::Redraw
    }

    /// Back to the menu, with the row that led here marked.
    pub fn back(&mut self) -> Action {
        match self.page {
            Page::Main | Page::Welcome => Action::Nothing,
            Page::Details => self.go(Page::Main, Item::Details),
            Page::Sensors => self.go(Page::Main, Item::Sensors),
            Page::Reset => self.go(Page::Main, Item::Reset),
        }
    }

    pub fn press(&mut self, button: usize, event: PressEvent) -> Action {
        let count = self.items().len();
        match (button, event) {
            (TOP | BOTTOM, PressEvent::Short) if count > 1 => {
                // Past either end it goes round, so "Close" is one press from the start.
                let step = if button == TOP { count - 1 } else { 1 };
                self.at = (self.at + step) % count;
                Action::Redraw
            }
            (MIDDLE, PressEvent::Short) => match self.marked() {
                Item::Phone => Action::OpenAccessPoint,
                Item::Fetch => Action::Fetch,
                Item::Update => Action::Update,
                Item::Details => self.go(Page::Details, Item::Back),
                Item::Sensors => self.go(Page::Sensors, Item::Back),
                Item::Reset => self.go(Page::Reset, Item::Back),
                Item::Close => Action::Close,
                Item::Look => Action::LookAround,
                Item::Back | Item::Month => self.back(),
                Item::Oem | Item::Defaults => Action::Nothing, // it takes a hold
            },
            (MIDDLE, PressEvent::Hold) => match (self.page, self.marked()) {
                (_, Item::Oem) => Action::ResetToOem,
                (_, Item::Defaults) => Action::ResetToDefaults,
                (Page::Reset, _) => self.back(),
                // As on the main screen.
                _ => Action::OpenAccessPoint,
            },
            _ => Action::Nothing,
        }
    }
}

/// Short presses made while the panel refreshes, in order, so that several quick ones move the
/// mark in one go. Holds are not taken: a hold must answer what the screen already shows.
pub struct QuickPresses {
    presses: [Press; 3],
    made: Vec<usize>,
}

impl QuickPresses {
    /// A button already `down` was pressed for something before this.
    pub fn new(down: [bool; 3]) -> QuickPresses {
        QuickPresses {
            presses: down.map(|d| if d { Press::already_down() } else { Press::default() }),
            made: Vec::new(),
        }
    }

    pub fn sample(&mut self, down: [bool; 3], now_ms: u32) {
        for (i, press) in self.presses.iter_mut().enumerate() {
            if press.sample(down[i], now_ms) == Some(PressEvent::Short) {
                self.made.push(i);
            }
        }
    }

    pub fn made(self) -> Vec<usize> {
        self.made
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use PressEvent::{Hold, Short};

    #[test]
    fn moves_and_chooses() {
        let mut m = Menu::default();
        assert_eq!(m.marked(), Item::Fetch);
        assert_eq!(m.press(MIDDLE, Short), Action::Fetch);
        assert_eq!(m.press(BOTTOM, Short), Action::Redraw);
        assert_eq!(m.press(MIDDLE, Short), Action::OpenAccessPoint);
        assert_eq!(Menu::opening(false).marked(), Item::Phone);
        m.press(BOTTOM, Short);
        assert_eq!(m.press(MIDDLE, Short), Action::Update);
        m.press(BOTTOM, Short);
        assert_eq!(m.press(MIDDLE, Short), Action::Redraw);
        assert_eq!((m.page, m.marked()), (Page::Details, Item::Back));
        assert_eq!(m.press(BOTTOM, Short), Action::Nothing); // one row only
        assert_eq!(m.press(MIDDLE, Short), Action::Redraw);
        assert_eq!((m.page, m.marked()), (Page::Main, Item::Details)); // where it was
        let mut m = Menu::default();
        m.press(TOP, Short); // round to the end
        assert_eq!(m.press(MIDDLE, Short), Action::Close);
        m.press(BOTTOM, Short);
        assert_eq!(m.marked(), Item::Fetch);
        assert_eq!(m.press(MIDDLE, Hold), Action::OpenAccessPoint);
    }

    #[test]
    fn the_sensors_page_has_two_spans() {
        let mut m = Menu { page: Page::Main, at: 4, oem: false };
        m.press(MIDDLE, Short);
        assert_eq!((m.page, m.marked()), (Page::Sensors, Item::Back));
        assert_eq!(m.press(BOTTOM, Short), Action::Redraw);
        assert_eq!(m.marked(), Item::Month);
        assert_eq!(m.press(MIDDLE, Short), Action::Redraw);
        assert_eq!((m.page, m.marked()), (Page::Main, Item::Sensors));
    }

    #[test]
    fn the_welcome_sets_up_or_looks_around() {
        let mut m = Menu { page: Page::Welcome, ..Menu::default() };
        assert_eq!(m.press(MIDDLE, Short), Action::OpenAccessPoint);
        assert_eq!(m.back(), Action::Nothing);
        m.press(BOTTOM, Short);
        assert_eq!(m.press(MIDDLE, Short), Action::LookAround);
        assert_eq!(m.press(MIDDLE, Hold), Action::OpenAccessPoint);
        m.press(BOTTOM, Short);
        assert_eq!(m.marked(), Item::Phone);
    }

    /// Of every way through the menu in five presses, only a hold of the middle button on the
    /// reset row of the reset page resets.
    #[test]
    fn only_a_hold_on_the_reset_row_resets() {
        let presses: Vec<_> = (0..3).flat_map(|b| [(b, Short), (b, Hold)]).collect();
        let mut found = [0; 2];
        let mut menus = vec![Menu::default(), Menu { oem: true, ..Menu::default() }];
        for _ in 0..5 {
            let mut next = Vec::new();
            for before in &menus {
                for &(button, event) in &presses {
                    let mut m = *before;
                    let item = match m.press(button, event) {
                        Action::ResetToDefaults => Item::Defaults,
                        Action::ResetToOem => Item::Oem,
                        _ => {
                            if !next.contains(&m) {
                                next.push(m);
                            }
                            continue;
                        }
                    };
                    assert_eq!((before.page, before.marked()), (Page::Reset, item));
                    assert_eq!((button, event), (MIDDLE, Hold));
                    assert!(before.oem || item == Item::Defaults);
                    found[usize::from(item == Item::Oem)] += 1;
                }
            }
            menus = next;
        }
        assert!(found.iter().all(|&n| n > 0));
        // The page opens on "Cancel", and a hold there only goes back.
        let mut m = Menu { page: Page::Main, at: 5, oem: false };
        m.press(MIDDLE, Short);
        assert_eq!((m.page, m.marked()), (Page::Reset, Item::Back));
        assert_eq!(m.press(MIDDLE, Hold), Action::Redraw);
        assert_eq!(m.page, Page::Main);
    }

    #[test]
    fn quick_presses_are_kept_in_order() {
        let mut q = QuickPresses::new([false, true, false]); // middle: still down from before
        let mut now = 0;
        let mut run = |down: [bool; 3], ms: u32| {
            for _ in 0..ms / 10 {
                now += 10;
                q.sample(down, now);
            }
        };
        run([false, true, false], 100);
        run([false; 3], 100);
        run([false, false, true], 100);
        run([false; 3], 100);
        run([true, false, false], 100);
        run([false; 3], 100);
        run([false, true, false], 2000); // a hold does not count
        run([false; 3], 100);
        run([false, false, true], 100); // not let go yet: left for the main loop
        assert_eq!(q.made(), [BOTTOM, TOP]);
    }
}
