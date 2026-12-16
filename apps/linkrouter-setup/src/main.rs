//! `LinkRouter-<version>-setup.exe`: installs or updates Link Router with a
//! double click, in a window like Hookshot's. It carries the release zip,
//! unpacks it to a temporary folder and runs `linkrouter.exe install` from
//! there, so it installs exactly what `linkrouter update` would.
//! `--silent` installs without a window.

#![windows_subsystem = "windows"]

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

use linkrouter_ui::ui::glyph;
use linkrouter_ui::wizard::{self, Job, Plan, Progress, Row};
use linkrouter_windows::signals::{ENGINE_MUTEX, SingleInstance};
use linkrouter_windows::{install, launch, paths, register};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};

const PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.zip"));
const ICON_PNG: &[u8] = include_bytes!("../../../assets/icon.png");
const NO_WINDOW: u32 = 0x0800_0000;
const LINK: char = '\u{E71B}';

/// "1.3.0" reads as "1.3".
fn short(v: &str) -> String {
    v.strip_suffix(".0").unwrap_or(v).to_owned()
}

fn find_installer(dir: &Path) -> Option<PathBuf> {
    let direct = dir.join("linkrouter.exe");
    if direct.is_file() {
        return Some(direct);
    }
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path().join("linkrouter.exe")).find(|p| p.is_file())
}

/// Runs `linkrouter.exe install --quiet`. Its output goes to a file, not a
/// pipe: the engine it starts would inherit the pipe and keep it open, so
/// reading the pipe to its end would never finish.
fn run_install(exe: &Path, log: &Path) -> Result<(), String> {
    let out = std::fs::File::create(log).map_err(|e| e.to_string())?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let mut cmd = Command::new(exe);
    cmd.args(["install", "--quiet"]);
    // An update keeps "Start with Windows" off if it was turned off.
    if paths::install_dir().join("linkrouter.exe").is_file() && register::startup_command().is_none() {
        cmd.arg("--no-startup");
    }
    let status = cmd.stdout(out).stderr(err).creation_flags(NO_WINDOW).status().map_err(|e| e.to_string())?;
    if status.success() {
        return Ok(());
    }
    let text = std::fs::read_to_string(log).unwrap_or_default();
    Err(if text.trim().is_empty() { format!("linkrouter.exe install failed ({status}).") } else { text.trim().to_owned() })
}

fn steps(p: &Progress, dir: &Path) -> Result<(), String> {
    p.step(0);
    if PAYLOAD.is_empty() {
        return Err("This copy of setup was built without Link Router inside. Use tools\\package.ps1.".into());
    }
    let files = dir.join("files");
    std::fs::create_dir_all(&files).map_err(|e| e.to_string())?;
    let zip = dir.join("LinkRouter.zip");
    std::fs::write(&zip, PAYLOAD).map_err(|e| e.to_string())?;
    let tar = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from).join(r"System32\tar.exe");
    let unpacked = Command::new(tar).arg("-xf").arg(&zip).arg("-C").arg(&files).creation_flags(NO_WINDOW).status();
    if !unpacked.is_ok_and(|s| s.success()) {
        return Err("The setup file could not be unpacked.".into());
    }
    let exe = find_installer(&files).ok_or("The setup file is damaged: linkrouter.exe is missing.")?;
    p.step(1);
    run_install(&exe, &dir.join("install.log"))?;
    p.step(2);
    // The engine starts on its own; give it a moment to say so.
    let deadline = Instant::now() + Duration::from_secs(5);
    while !SingleInstance::is_held(ENGINE_MUTEX) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(100));
    }
    Ok(())
}

fn work(p: &Progress, _wipe: bool) -> Result<(), String> {
    let dir = std::env::temp_dir().join(format!("LinkRouter-setup-{}", std::process::id()));
    let result = steps(p, &dir);
    let _ = std::fs::remove_dir_all(&dir);
    result
}

fn choose_default() {
    let _ = launch::shell_open(&register::default_apps_page());
}

fn main() {
    // SAFETY: called before any window exists.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    if std::env::args().any(|a| a == "--silent") {
        if work(&Progress::default(), false).is_err() {
            std::process::exit(1);
        }
        return;
    }
    let update = paths::install_dir().join("linkrouter.exe").is_file();
    let ask = if update {
        vec![
            Row::new(glyph::CHECK, "Your settings, rules and history stay as they are"),
            Row::new(glyph::PLAY, "Link Router stops for a moment and starts again after"),
        ]
    } else {
        vec![
            Row::new(LINK, "Opens Spotify, Steam, Discord and other links in their own apps"),
            Row::new(glyph::CHECK, "Installed just for you, with no administrator rights needed"),
            Row::new(glyph::GLOBE, "Your default browser stays as it is until you choose otherwise"),
        ]
    };
    let mut done = vec![Row::new(glyph::GEAR, "Open Settings any time from the Start menu or the tray icon")];
    if update {
        done.insert(0, Row::new(glyph::CHECK, "Your settings, rules and history are as they were"));
    }
    // Asked for, never done for the person: Windows lets only them change the default.
    let extra = (!register::is_default()).then(|| {
        (
            Row::new(
                glyph::GLOBE,
                "To route links from every app, choose Link Router for web links in Windows Settings. The browser extension works without it.",
            ),
            "Windows Settings",
            choose_default as fn(),
        )
    });
    let plan = Plan {
        job: if update { Job::Update } else { Job::Install },
        name: "Link Router",
        version: short(env!("CARGO_PKG_VERSION")),
        from: install::installed_version().map(|v| short(&v)),
        icon: ICON_PNG,
        accent: 0x5B5BF0,
        ask,
        done,
        kept: None,
        steps: vec!["Getting ready", "Copying files and registering with Windows", "Starting Link Router"],
        wipe: None,
        extra,
        open: "Open Link Router".into(),
        work: Arc::new(work),
    };
    let out = wizard::run(plan);
    if out.open {
        let _ = Command::new(paths::install_dir().join("linkrouter-settings.exe")).spawn();
    }
}
