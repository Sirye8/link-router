//! The background engine: one per Windows session. It holds the rules,
//! answers the link handler, the browser helper and the command line over a
//! named pipe, reloads the configuration when it changes, and shows the
//! tray icon and notices.

#![windows_subsystem = "windows"]

mod game;
mod history;
mod net;
mod service;
mod ui;
mod updates;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use linkrouter_core::ipc::{Envelope, Request, Response, VERSION, read_message, write_message};
use linkrouter_core::state::State;
use linkrouter_windows::paths;
use linkrouter_windows::pipe::{Listener, pipe_name};
use linkrouter_windows::setup::Log;
use linkrouter_windows::signals::{ENGINE_MUTEX, ENGINE_QUIT, Event, FolderWatch, SingleInstance, Woke, wait};

use service::Service;

fn main() {
    let log = Log::new(&paths::log_dir(), "engine");
    let restarted = std::env::args().any(|a| a == "--restarted");
    let settings = std::env::args().any(|a| a == "--settings");
    let _instance = match SingleInstance::acquire(ENGINE_MUTEX) {
        Ok(Some(i)) => i,
        Ok(None) => {
            // Running the program again opens Settings: the guaranteed way
            // back when the tray icon is hidden.
            ui::open_settings();
            return;
        }
        Err(e) => return log.write(&format!("Could not check for another engine: {e}")),
    };
    if settings {
        // Started from the Start menu: open Settings as well as starting.
        ui::open_settings();
    }
    if let Err(e) = run(log, restarted) {
        Log::new(&paths::log_dir(), "engine").write(&format!("Stopped after an error: {e}"));
    }
}

fn run(log: Log, restarted: bool) -> Result<(), String> {
    let config_path = paths::config_file();
    let config_dir = paths::config_dir();
    std::fs::create_dir_all(&config_dir).map_err(|e| format!("Cannot create {}: {e}", config_dir.display()))?;
    let mut state = State::load(&config_dir);
    if !restarted {
        // Started by the user or at sign-in: routing is on again.
        state.routing_off = false;
        state.gave_up = false;
        state.restarts.clear();
        let _ = state.save(&config_dir);
    }
    log.write(&format!(
        "Started (version {VERSION}{}). Configuration: {}",
        if restarted { ", restarted after it stopped" } else { "" },
        config_path.display()
    ));
    let service = Arc::new(Service::new(config_path.clone(), config_dir.clone(), state, log));
    service.reload();

    let quit = Event::create(ENGINE_QUIT)?;
    start_pipe_server(Arc::clone(&service))?;
    start_config_watch(Arc::clone(&service), config_dir, config_path)?;
    updates::start(Arc::clone(&service));
    game::start(Arc::clone(&service));
    ui::run(&service, &quit);
    service.log.write("Stopped on request.");
    Ok(())
}

fn start_pipe_server(service: Arc<Service>) -> Result<(), String> {
    let name = pipe_name()?;
    let mut listener = Listener::create(&name, true).map_err(|e| format!("Cannot create the engine pipe: {e}"))?;
    std::thread::Builder::new()
        .name("pipe".into())
        .spawn(move || {
            loop {
                let connection = match listener.accept() {
                    Ok(c) => c,
                    Err(e) => {
                        service.log.write(&format!("A connection failed: {e}"));
                        std::thread::sleep(Duration::from_millis(100));
                        listener = match Listener::create(&name, false) {
                            Ok(l) => l,
                            Err(e) => return service.log.write(&format!("The engine pipe stopped: {e}")),
                        };
                        continue;
                    }
                };
                let s = Arc::clone(&service);
                let _ = std::thread::Builder::new().name("client".into()).spawn(move || serve(&s, connection));
                listener = match Listener::create(&name, false) {
                    Ok(l) => l,
                    Err(e) => return service.log.write(&format!("The engine pipe stopped: {e}")),
                };
            }
        })
        .map(drop)
        .map_err(|e| e.to_string())
}

/// Answers one connection until the other side closes it.
fn serve(service: &Service, mut connection: std::fs::File) {
    let mut writer = match connection.try_clone() {
        Ok(w) => w,
        Err(_) => return,
    };
    while let Ok(envelope) = read_message::<_, Envelope<Request>>(&mut connection) {
        if envelope.version != VERSION {
            let _ = write_message(
                &mut writer,
                &Envelope::new(Response::Error {
                    message: format!("This program is version {}, the engine is {VERSION}. Restart Link Router.", envelope.version),
                }),
            );
            return;
        }
        service.handle(envelope.body, &mut |response| {
            let _ = write_message(&mut writer, &Envelope::new(response));
        });
    }
}

fn start_config_watch(service: Arc<Service>, dir: PathBuf, file: PathBuf) -> Result<(), String> {
    let watch = FolderWatch::new(&dir)?;
    let never = Event::create(&format!(r"Local\LinkRouter.Engine.Watch.{}", std::process::id()))?;
    std::thread::Builder::new()
        .name("config".into())
        .spawn(move || {
            let modified = |p: &PathBuf| std::fs::metadata(p).and_then(|m| m.modified()).ok();
            let mut seen: Option<SystemTime> = modified(&file);
            while let Ok(Woke::FolderChanged) = wait(&never, &watch) {
                // Editors often save in several steps; let them finish.
                std::thread::sleep(Duration::from_millis(250));
                watch.rearm();
                let now = modified(&file);
                if now != seen {
                    seen = now;
                    service.reload();
                }
            }
        })
        .map(drop)
        .map_err(|e| e.to_string())
}
