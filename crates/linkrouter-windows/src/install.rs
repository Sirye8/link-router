//! Installing for the current user: the programs in
//! `%LOCALAPPDATA%\Programs\LinkRouter`, a Start menu shortcut, an entry in
//! Windows' list of installed apps, and the registrations. No administrator
//! rights are needed, and uninstalling removes exactly these things.

use std::path::{Path, PathBuf};

use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
use windows::core::{HSTRING, Interface};

use crate::registry::{Key, Root, delete_tree, set_dword, set_string};

/// Every program that is installed together. They must all be the same version.
pub const PROGRAMS: [&str; 5] = ["linkrouter.exe", "linkrouter-engine.exe", "linkrouter-handler.exe", "linkrouter-settings.exe", "linkrouter-native-host.exe"];
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\LinkRouter";

/// `%APPDATA%\Microsoft\Windows\Start Menu\Programs\Link Router.lnk`.
pub fn shortcut_path() -> PathBuf {
    std::env::var_os("APPDATA").map_or_else(|| PathBuf::from("."), PathBuf::from).join(r"Microsoft\Windows\Start Menu\Programs\Link Router.lnk")
}

/// A shortcut that opens Settings, starting the engine first if needed.
pub fn create_shortcut(engine: &Path) -> Result<(), String> {
    // SAFETY: COM is set up on this thread before use; the objects are released when dropped.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|e| e.message().to_string())?;
        link.SetPath(&HSTRING::from(engine.as_os_str())).map_err(|e| e.message().to_string())?;
        link.SetArguments(&HSTRING::from("--settings")).map_err(|e| e.message().to_string())?;
        link.SetDescription(&HSTRING::from("Choose which app opens each kind of web link")).map_err(|e| e.message().to_string())?;
        link.SetIconLocation(&HSTRING::from(engine.as_os_str()), 0).map_err(|e| e.message().to_string())?;
        if let Some(dir) = engine.parent() {
            link.SetWorkingDirectory(&HSTRING::from(dir.as_os_str())).map_err(|e| e.message().to_string())?;
        }
        let file: IPersistFile = link.cast().map_err(|e| e.message().to_string())?;
        file.Save(&HSTRING::from(shortcut_path().as_os_str()), true).map_err(|e| e.message().to_string())
    }
}

/// The entry in Settings > Apps > Installed apps.
pub fn add_uninstall_entry(dir: &Path, version: &str) -> Result<(), String> {
    let cli = dir.join("linkrouter.exe");
    let values = [
        ("DisplayName", "Link Router".to_owned()),
        ("DisplayVersion", version.to_owned()),
        ("Publisher", "Youssef M.".to_owned()),
        ("DisplayIcon", format!("{},0", dir.join("linkrouter-engine.exe").display())),
        ("InstallLocation", dir.display().to_string()),
        // The remove window; the command line stays for silent uninstalls.
        ("UninstallString", format!("\"{}\" --uninstall", dir.join("linkrouter-settings.exe").display())),
        ("QuietUninstallString", format!("\"{}\" uninstall", cli.display())),
        ("URLInfoAbout", "https://github.com/Sirye8/link-router".to_owned()),
    ];
    for (name, value) in values {
        set_string(Root::CurrentUser, UNINSTALL_KEY, Some(name), &value)?;
    }
    let size = std::fs::read_dir(dir).map(|d| d.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum::<u64>()).unwrap_or(0);
    for (name, value) in [("EstimatedSize", (size / 1024) as u32), ("NoModify", 1), ("NoRepair", 1)] {
        set_dword(Root::CurrentUser, UNINSTALL_KEY, name, value)?;
    }
    Ok(())
}

/// The version Windows' list of installed apps has, if Link Router is installed.
pub fn installed_version() -> Option<String> {
    Key::open(Root::CurrentUser, UNINSTALL_KEY)?.string(None, Some("DisplayVersion"))
}

pub fn remove_uninstall_entry() -> Result<(), String> {
    delete_tree(Root::CurrentUser, UNINSTALL_KEY)
}
