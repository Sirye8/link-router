//! Installing, registering and checking Link Router.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use linkrouter_core::catalog;
use linkrouter_core::ipc::{Request, Response, VERSION};
use linkrouter_windows::install::{self, PROGRAMS};
use linkrouter_windows::launch::{file_version, process_running};
use linkrouter_windows::signals::{ENGINE_MUTEX, ENGINE_QUIT, Event, SETTINGS_MUTEX, SETTINGS_QUIT, SingleInstance};
use linkrouter_windows::{browsers, dispatch, launch, notify, paths, register, registry, setup};

static ICON_PNG: &[u8] = include_bytes!("../../../assets/icon.png");

fn here() -> Result<PathBuf, String> {
    std::env::current_exe().map_err(|e| e.to_string())?.parent().map(Path::to_path_buf).ok_or_else(|| "no folder".into())
}

/// Stops the engine without turning routing off, so it can be replaced.
fn stop(quit: &str, running: &str) {
    if Event::signal(quit) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while SingleInstance::is_held(running) && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn stop_engine_for_update() {
    stop(ENGINE_QUIT, ENGINE_MUTEX);
}

/// Closes an open Settings window so its program can be replaced or removed.
fn close_settings() {
    stop(SETTINGS_QUIT, SETTINGS_MUTEX);
}

pub fn install(startup: bool, quiet: bool) -> Result<(), String> {
    let from = here()?;
    let dir = paths::install_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    stop_engine_for_update();
    close_settings();
    let mut copied = Vec::new();
    for name in PROGRAMS {
        let src = from.join(name);
        let dst = dir.join(name);
        if !src.is_file() || src == dst {
            continue;
        }
        replace_file(&src, &dst).map_err(|e| format!("Cannot copy {name}: {e}"))?;
        copied.push(name);
    }
    for required in ["linkrouter.exe", "linkrouter-engine.exe", "linkrouter-handler.exe"] {
        if !dir.join(required).is_file() {
            return Err(format!("{required} is missing from {}. Build with `cargo build --release` first.", from.display()));
        }
    }
    if let Some(extension) = crate::native::extension_dir(&from).filter(|e| *e != dir.join("extension")) {
        copy_dir(&extension, &dir.join("extension"))?;
    }
    let icon = dir.join("icon.png");
    std::fs::write(&icon, ICON_PNG).map_err(|e| e.to_string())?;

    if !paths::config_file().exists() {
        crate::init(false)?;
    }
    register::register(&dir.join("linkrouter-handler.exe"))?;
    notify::register_app_id(Some(&icon))?;
    register::set_startup(startup.then(|| dir.join("linkrouter-engine.exe")).as_deref())?;
    install::create_shortcut(&dir.join("linkrouter-engine.exe"))?;
    install::add_uninstall_entry(&dir, VERSION)?;
    if let Some(host) = crate::native_host_install(&dir)? {
        println!("{host}");
    }
    linkrouter_windows::client::spawn_detached(&mut std::process::Command::new(dir.join("linkrouter-engine.exe")))
        .map_err(|e| format!("Could not start the engine: {e}"))?;

    println!("Installed Link Router {VERSION} in {}", dir.display());
    println!("  Copied: {}", if copied.is_empty() { "nothing new".to_owned() } else { copied.join(", ") });
    println!("  Start with Windows: {}", if startup { "on" } else { "off" });
    println!("  Start menu: Link Router (opens Settings)");
    if register::is_default() {
        println!("\nLink Router is already the default for web links.");
    } else if quiet {
        println!("\nTo route links from every app, choose Link Router for HTTP and HTTPS in Windows Settings (linkrouter default).");
    } else {
        println!("\nLast step: in the Windows Settings page that opens now, set Link Router as the default for HTTP and HTTPS.");
        launch::shell_open(&register::default_apps_page())?;
    }
    Ok(())
}

/// Copies over `dst`. A program that is running, such as this one during an
/// update, cannot be overwritten but can be renamed, so it is moved aside
/// first and removed on a later install.
fn replace_file(src: &Path, dst: &Path) -> std::io::Result<()> {
    let old = dst.with_extension("exe.old");
    let _ = std::fs::remove_file(&old);
    if std::fs::copy(src, dst).is_ok() {
        return Ok(());
    }
    std::fs::rename(dst, &old)?;
    std::fs::copy(src, dst).map(drop)
}

fn copy_dir(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(src).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let to = dst.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &to)?;
        } else {
            std::fs::copy(entry.path(), &to).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

pub fn uninstall(remove_settings: bool, quiet: bool) -> Result<(), String> {
    if register::is_default() && !quiet {
        println!("Link Router is the default for web links. Choose another browser in the Windows page that opens now, or links will stop opening.");
        let _ = launch::shell_open(&register::default_apps_page());
    }
    if SingleInstance::is_held(ENGINE_MUTEX) {
        let _ = dispatch::ask(Request::SetRouting { enabled: false });
        stop_engine_for_update();
    }
    close_settings();
    register::unregister()?;
    notify::unregister_app_id()?;
    crate::native_host_uninstall()?;
    install::remove_uninstall_entry()?;
    let _ = std::fs::remove_file(install::shortcut_path());

    let dir = paths::install_dir();
    let running_from_there = here().is_ok_and(|h| h == dir);
    if quiet {
        // The setup window removes the folder once it has closed itself.
    } else if running_from_there {
        // A program cannot delete itself; remove the folder once this one has exited.
        let script = format!("ping 127.0.0.1 -n 3 > nul & rmdir /s /q \"{}\"", dir.display());
        // raw_arg: cmd.exe does not understand the \" escaping `arg` would add.
        use std::os::windows::process::CommandExt;
        std::process::Command::new("cmd.exe")
            .raw_arg(format!("/d /c \"{script}\""))
            .current_dir(std::env::temp_dir())
            .creation_flags(0x0800_0000)
            .spawn()
            .map_err(|e| e.to_string())?;
    } else if dir.is_dir() {
        std::fs::remove_dir_all(&dir).map_err(|e| format!("Cannot remove {}: {e}", dir.display()))?;
    }
    if remove_settings {
        let _ = std::fs::remove_dir_all(paths::config_dir());
        let _ = std::fs::remove_dir_all(paths::log_dir().parent().unwrap_or(&paths::log_dir()));
        println!("Removed Link Router, its settings and its logs.");
    } else {
        println!("Removed Link Router. Your settings stay in {} (use --remove-settings to delete them).", paths::config_dir().display());
    }
    Ok(())
}

pub fn register_here() -> Result<(), String> {
    let handler = here()?.join("linkrouter-handler.exe");
    if !handler.is_file() {
        return Err(format!("{} is missing. Build it first.", handler.display()));
    }
    register::register(&handler)?;
    notify::register_app_id(None)?;
    println!("Registered {} as a web link handler.", handler.display());
    if let Some(line) = crate::native_host_install(&here()?)? {
        println!("{line}");
    }
    println!("Run `linkrouter default` to choose it in Windows Settings.");
    Ok(())
}

pub fn unregister() -> Result<(), String> {
    register::unregister()?;
    crate::native_host_uninstall()?;
    println!("Removed the web link handler registration, the extension helper and the startup entry.");
    Ok(())
}

pub fn open_default_page() -> Result<(), String> {
    if register::registered_handler().is_none() {
        return Err("Link Router is not registered yet. Run `linkrouter install` first.".into());
    }
    launch::shell_open(&register::default_apps_page())?;
    println!("In the page that opened, set Link Router as the default for HTTP and HTTPS.");
    Ok(())
}

struct Report {
    problems: usize,
}

impl Report {
    fn ok(&self, what: &str, detail: &str) {
        println!("  ok    {what}: {detail}");
    }
    fn warn(&self, what: &str, detail: &str) {
        println!("  note  {what}: {detail}");
    }
    fn fail(&mut self, what: &str, detail: &str) {
        self.problems += 1;
        println!("  FAIL  {what}: {detail}");
    }
}

/// Checks everything Link Router depends on and says what to do about each problem.
pub fn doctor() -> Result<(), String> {
    let mut r = Report { problems: 0 };
    println!("Link Router {VERSION}\n");

    println!("Configuration");
    let current = setup::catalog();
    let source = if current.version == catalog::builtin().version { "built in" } else { "updated" };
    let cat = catalog::check(&current);
    if cat.errors.is_empty() {
        r.ok("catalog", &format!("{} ({source}), {} integrations, all tests pass", current.version, current.integrations.len()));
    } else {
        r.fail("catalog", &cat.to_string());
    }
    let path = paths::config_file();
    let loaded = setup::load(&path);
    match &loaded {
        Ok((cfg, router)) => {
            r.ok("config.toml", &format!("{} active rules", router.rules().len()));
            for w in router.warnings() {
                r.warn("rule", w);
            }
            match cfg.browsers.get(&cfg.fallback_browser) {
                Some(b) if Path::new(&b.path).is_file() => r.ok("fallback browser", &b.name),
                Some(b) => r.fail("fallback browser", &format!("{} is missing; run `linkrouter init --force`", b.path)),
                None => r.fail("fallback browser", "not set"),
            }
        }
        Err(e) if !path.exists() => r.fail("config.toml", &format!("missing; run `linkrouter init` ({e})")),
        Err(e) => r.fail("config.toml", &format!("has problems; run `linkrouter check`\n{e}")),
    }

    println!("\nEngine");
    let started = Instant::now();
    match dispatch::ask(Request::Status) {
        Ok(Response::Status(st)) => {
            let ms = started.elapsed().as_millis();
            if st.version == VERSION {
                r.ok("engine", &format!("running, answered in {ms} ms"));
            } else {
                r.fail("engine", &format!("version {} is running, this is {VERSION}; run `linkrouter engine restart`", st.version));
            }
            if let Some(p) = &st.config_problem {
                r.fail("engine configuration", &format!("the last change was refused: {p}"));
            }
            for id in &st.rules_off_after_loop {
                r.warn("rule turned off after a loop", &format!("{id} (linkrouter rules --enable {id})"));
            }
            if st.paused_until.is_some_and(|t| t > linkrouter_core::state::unix_now()) {
                r.warn("routing", "paused (linkrouter resume)");
            }
        }
        Ok(_) => r.fail("engine", "gave an unexpected answer"),
        Err(e) => r.fail("engine", &format!("{} Run `linkrouter engine start`.", e.describe())),
    }

    println!("\nWindows");
    match register::registered_handler() {
        Some(handler) if Path::new(&handler).is_file() => {
            r.ok("link handler", &handler);
            let same = file_version(Path::new(&handler)).map(|v| format!("{}.{}.{}", v[0], v[1], v[2]));
            if same.as_deref().is_some_and(|v| v != VERSION) {
                r.fail("link handler version", &format!("{} is registered, this is {VERSION}; run `linkrouter install` again", same.unwrap_or_default()));
            }
        }
        Some(handler) => r.fail("link handler", &format!("{handler} is registered but missing; run `linkrouter install`")),
        None => r.fail("link handler", "not registered; run `linkrouter install`"),
    }
    if register::is_default() {
        r.ok("default for web links", "Link Router");
    } else {
        r.warn(
            "default for web links",
            &format!(
                "{} (only links clicked in a browser with the extension are routed; run `linkrouter default` to change)",
                register::current_default().unwrap_or_else(|| "unknown".into())
            ),
        );
    }
    match register::startup_command() {
        Some(cmd) => r.ok("start with Windows", &cmd),
        None => r.warn("start with Windows", "off"),
    }
    match registry::Key::open(registry::Root::CurrentUser, &format!(r"Software\Classes\AppUserModelId\{}", notify::APP_ID)) {
        Some(_) => r.ok("notifications", "registered"),
        None => r.warn("notifications", "not registered; run `linkrouter install`"),
    }

    println!("\nApps");
    if let Ok((cfg, _)) = &loaded {
        for i in &current.integrations {
            let on = cfg.apps.get(&i.id).is_some_and(|a| a.enabled);
            let installed = i.schemes.iter().all(|s| registry::scheme_registered(s));
            match (on, installed) {
                (true, true) => r.ok(&i.name, "on and installed"),
                (true, false) => r.fail(&i.name, "on, but not installed; its links open in the browser"),
                (false, true) => r.warn(&i.name, "installed but off (turn on with [apps.<id>] enabled = true)"),
                (false, false) => {}
            }
        }
        if process_running("Spotify.exe") {
            r.ok("Spotify", "running");
        }
    }

    println!("\nBrowsers");
    let found = browsers::installed();
    for b in found.iter().filter(|b| b.id == "chrome" || b.id == "edge") {
        r.ok(&b.name, "installed; the extension works here too");
    }
    match found.iter().find(|b| b.id == "brave") {
        Some(b) => match file_version(Path::new(&b.path)) {
            Some([_, major, minor, patch]) if (major, minor) >= (1, 95) => r.ok("Brave", &format!("{major}.{minor}.{patch}, containers supported")),
            Some([_, major, minor, patch]) => r.warn("Brave", &format!("{major}.{minor}.{patch}; container rules need 1.95 or newer")),
            None => r.warn("Brave", "version unknown"),
        },
        None if found.iter().any(|b| b.id == "chrome" || b.id == "edge") => {}
        None => r.warn("Browsers", "no Brave, Chrome or Edge; links clicked in other apps still work"),
    }
    if let Ok((cfg, _)) = &loaded {
        let mut checked = std::collections::HashSet::new();
        for rule in &cfg.rules {
            for target in std::iter::once(&rule.open).chain(rule.fallback.as_ref()) {
                let Some(container) = &target.container else { continue };
                if target.browser.as_deref().is_some_and(|b| b != "brave") || !checked.insert((target.profile.clone(), container.clone())) {
                    continue;
                }
                match browsers::brave_containers(target.profile.as_deref()) {
                    Ok((false, _)) => r.fail("container", &format!("\"{container}\" is used by rule {}, but containers are off in Brave", rule.name)),
                    Ok((true, names)) if names.iter().any(|n| n == container) => r.ok("container", container),
                    Ok((true, names)) => {
                        r.fail("container", &format!("rule {} uses \"{container}\", which Brave does not have (it has: {})", rule.name, names.join(", ")))
                    }
                    Err(e) => r.warn("container", &e),
                }
            }
        }
    }
    crate::native_host_doctor(&mut |ok, what, detail| if ok { println!("  ok    {what}: {detail}") } else { println!("  note  {what}: {detail}") });

    println!();
    if r.problems == 0 {
        println!("No problems found.");
        Ok(())
    } else {
        Err(format!("{} problem(s) found.", r.problems))
    }
}
