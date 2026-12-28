//! Short presses made while the main loop is busy refreshing the panel, about a second for each
//! move in the settings menu. `main` set the pins up as inputs; this only reads them.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use esp_idf_svc::sys;
use log::info;
use opentabula_core::menu::QuickPresses;

use crate::board::BUTTONS;

/// Runs `work`, and returns the buttons pressed and let go meanwhile, in order.
pub fn during(work: impl FnOnce()) -> Vec<usize> {
    let done = AtomicBool::new(false);
    let watch = || {
        let down = || BUTTONS.map(|pin| unsafe { sys::gpio_get_level(pin.into()) } == 0);
        let start = Instant::now();
        let mut presses = QuickPresses::new(down());
        while !done.load(Ordering::Relaxed) {
            presses.sample(down(), start.elapsed().as_millis() as u32);
            std::thread::sleep(Duration::from_millis(20));
        }
        presses.made()
    };
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().name("buttons".into()).stack_size(6 * 1024);
        let watcher = thread.spawn_scoped(scope, watch);
        work();
        done.store(true, Ordering::Relaxed);
        match watcher {
            Ok(watcher) => watcher.join().unwrap_or_default(),
            Err(e) => {
                info!("buttons: not watched during a refresh: {e}"); // presses must wait for it
                Vec::new()
            }
        }
    })
}
