//! The background engine. In phase 1 it keeps a checked router loaded and
//! reloads it when the configuration changes, keeping the last working one
//! if a change has a mistake. Phase 2 adds the named pipe that the link
//! handler and the browser extension's helper talk to.

#![windows_subsystem = "windows"]

use std::path::Path;
use std::time::{Duration, SystemTime};

use linkrouter_core::Router;
use linkrouter_windows::paths;
use linkrouter_windows::setup::{Log, load_router};
use linkrouter_windows::signals::{ENGINE_MUTEX, ENGINE_QUIT, Event, FolderWatch, SingleInstance, Woke, wait};

fn main() {
    let log = Log::new(&paths::log_dir(), "engine");
    let _instance = match SingleInstance::acquire(ENGINE_MUTEX) {
        Ok(Some(i)) => i,
        Ok(None) => return,
        Err(e) => return log.write(&format!("Could not check for another engine: {e}")),
    };
    if let Err(e) = run(&log) {
        log.write(&format!("Stopped after an error: {e}"));
    }
}

fn run(log: &Log) -> Result<(), String> {
    let quit = Event::create(ENGINE_QUIT)?;
    let config = paths::config_file();
    let dir = config.parent().ok_or("The configuration path has no folder.")?.to_path_buf();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    log.write(&format!("Started (version {}). Configuration: {}", env!("CARGO_PKG_VERSION"), config.display()));

    let mut current: Option<Router> = None;
    let mut seen = modified(&config);
    reload(&config, &mut current, log);
    let watch = FolderWatch::new(&dir)?;
    loop {
        match wait(&quit, &watch)? {
            Woke::Quit => {
                log.write("Stopped on request.");
                return Ok(());
            }
            Woke::FolderChanged => {
                // Editors often save in several steps; let them finish.
                std::thread::sleep(Duration::from_millis(250));
                watch.rearm();
                let now = modified(&config);
                if now != seen {
                    seen = now;
                    reload(&config, &mut current, log);
                }
            }
        }
    }
}

fn reload(path: &Path, current: &mut Option<Router>, log: &Log) {
    match load_router(path) {
        Ok(router) => {
            let mut text = format!("Loaded the configuration: {} active rule(s).", router.rules().len());
            for w in router.warnings() {
                text.push_str(&format!("\nWarning: {w}"));
            }
            log.write(&text);
            *current = Some(router);
        }
        Err(e) if current.is_some() => log.write(&format!("The new configuration has problems, so the last working one stays in use:\n{e}")),
        Err(e) => log.write(&format!("The configuration could not be loaded, so every link would open in the browser:\n{e}")),
    }
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}
