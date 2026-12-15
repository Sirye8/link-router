//! Opens the links kept during a game once it is no longer in front.

use std::sync::Arc;
use std::time::Duration;

use linkrouter_windows::input::in_game;

use crate::service::Service;

pub fn start(service: Arc<Service>) {
    std::thread::spawn(move || {
        loop {
            // Sleeps without waking until a link is kept, then checks every few seconds.
            service.wait_for_held();
            std::thread::sleep(Duration::from_secs(3));
            let programs = service.loaded().map(|l| l.config.settings.game_programs.clone()).unwrap_or_default();
            if in_game(&programs) {
                continue;
            }
            let held = service.take_held();
            service.note(&format!("The game ended; opening {} kept link(s).", held.len()));
            for link in held {
                crate::ui::open_here_with(&service, &link.url, link.ctx, link.source);
                std::thread::sleep(Duration::from_millis(400));
            }
            service.refresh_ui();
        }
    });
}
