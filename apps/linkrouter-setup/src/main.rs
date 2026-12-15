//! `LinkRouter-<version>-setup.exe`: installs Link Router with a double click.
//! It carries the release zip, unpacks it to a temporary folder and runs
//! `linkrouter.exe install` from there, so it installs exactly what
//! `linkrouter update` would.

#![windows_subsystem = "windows"]

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use windows_sys::Win32::UI::WindowsAndMessaging::{IDYES, MB_ICONERROR, MB_ICONINFORMATION, MB_YESNO, MessageBoxW};

const PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.zip"));
const NO_WINDOW: u32 = 0x0800_0000;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn message(text: &str, flags: u32) -> i32 {
    let (title, text) = (wide("Link Router setup"), wide(text));
    // SAFETY: both strings are null-terminated and live through the call.
    unsafe { MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), flags) }
}

fn find_installer(dir: &Path) -> Option<PathBuf> {
    let direct = dir.join("linkrouter.exe");
    if direct.is_file() {
        return Some(direct);
    }
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path().join("linkrouter.exe")).find(|p| p.is_file())
}

/// Runs `linkrouter.exe install`. Its output goes to a file, not a pipe: the
/// engine it starts would inherit the pipe and keep it open, so reading the
/// pipe to its end would never finish.
fn run_install(exe: &Path, log: &Path) -> Result<(), String> {
    let out = std::fs::File::create(log).map_err(|e| e.to_string())?;
    let err = out.try_clone().map_err(|e| e.to_string())?;
    let status = Command::new(exe).arg("install").stdout(out).stderr(err).creation_flags(NO_WINDOW).status().map_err(|e| e.to_string())?;
    if status.success() {
        return Ok(());
    }
    let text = std::fs::read_to_string(log).unwrap_or_default();
    Err(if text.trim().is_empty() { format!("linkrouter.exe install failed ({status}).") } else { text.trim().to_owned() })
}

fn install(silent: bool) -> Result<(), String> {
    if PAYLOAD.is_empty() {
        return Err("This copy of setup was built without Link Router inside. Use tools\\package.ps1.".into());
    }
    let dir = std::env::temp_dir().join(format!("LinkRouter-setup-{}", std::process::id()));
    let files = dir.join("files");
    std::fs::create_dir_all(&files).map_err(|e| e.to_string())?;
    let zip = dir.join("LinkRouter.zip");
    std::fs::write(&zip, PAYLOAD).map_err(|e| e.to_string())?;
    let tar = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from).join(r"System32\tar.exe");
    let unpacked = Command::new(tar).arg("-xf").arg(&zip).arg("-C").arg(&files).creation_flags(NO_WINDOW).status();
    let result = match unpacked {
        Ok(s) if s.success() => match find_installer(&files) {
            Some(exe) => run_install(&exe, &dir.join("install.log")),
            None => Err("The setup file is damaged: linkrouter.exe is missing.".into()),
        },
        _ => Err("The setup file could not be unpacked.".into()),
    };
    let _ = std::fs::remove_dir_all(&dir);
    if result.is_ok() && !silent {
        let answer = message(
            "Link Router is installed and running.\n\nOne step is left: choose Link Router as the app for HTTP and HTTPS links in Windows Settings. Open that page now?",
            MB_YESNO | MB_ICONINFORMATION,
        );
        if answer == IDYES {
            let _ = Command::new("explorer.exe").arg("ms-settings:defaultapps?registeredAppUser=Link%20Router").spawn();
        }
    }
    result
}

fn main() {
    let silent = std::env::args().any(|a| a == "--silent");
    if let Err(e) = install(silent) {
        if !silent {
            message(&format!("Link Router could not be installed.\n\n{e}"), MB_ICONERROR);
        }
        std::process::exit(1);
    }
}
