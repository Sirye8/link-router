//! `linkrouter-handler`: the program Windows starts when a web link is
//! clicked in another application. It reads the bypass key first, asks the
//! engine what to do, and launches the answer itself, because the process
//! that received the click is the one allowed to bring a window to the front.
//!
//! It also receives Link Router's own `linkrouter:` addresses, such as the
//! "Open in browser instead" button of a notice.

#![windows_subsystem = "windows"]

use linkrouter_core::Context;
use linkrouter_core::ipc::{Request, Source};
use linkrouter_windows::register::{ACTION_SCHEME, default_apps_page};
use linkrouter_windows::setup::Log;
use linkrouter_windows::{dispatch, input, launch, paths};

fn main() {
    // First, before anything slow: a quick release of Alt is otherwise missed.
    let alt = input::alt_down();
    let line = input::raw_command_line();
    let Some(link) = input::single_argument(&line).or_else(|| std::env::args().nth(1)) else {
        return;
    };
    let log = || Log::new(&paths::log_dir(), "handler");

    if let Some(action) = link.strip_prefix(ACTION_SCHEME).and_then(|r| r.strip_prefix(':')) {
        if let Err(e) = run_action(action) {
            log().write(&format!("Action failed: {e}"));
        }
        return;
    }

    let ctx = Context { bypass: alt, ..Context::default() };
    match dispatch::open_link(&link, ctx, Source::Windows) {
        Ok(outcome) if outcome.engine_unavailable => log().write(&format!("Without the engine: {}", outcome.text)),
        Ok(_) => {}
        Err(e) => log().write(&format!("A link could not be opened: {e}")),
    }
}

/// Buttons on Link Router's notices.
fn run_action(action: &str) -> Result<(), String> {
    let action = action.trim_matches('/');
    if let Some(token) = action.strip_prefix("undo/") {
        if !token.chars().all(|c| c.is_ascii_hexdigit()) || token.len() > 64 {
            return Err("not a notice id".into());
        }
        return dispatch::ask_and_launch(Request::Undo { token: token.to_owned() }).map(drop);
    }
    match action {
        "settings" => {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("linkrouter-engine.exe");
            linkrouter_windows::client::spawn_detached(&mut std::process::Command::new(exe)).map(drop).map_err(|e| e.to_string())
        }
        "default-apps" => launch::shell_open(&default_apps_page()),
        "last-link" => dispatch::ask_and_launch(Request::LastLink).map(drop),
        other => Err(format!("unknown action \"{other}\"")),
    }
}
