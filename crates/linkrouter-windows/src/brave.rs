//! The Brave helper's registration and the extension's presence in Brave.

use std::path::{Path, PathBuf};

use crate::registry::{Key, Root};

pub const HOST_NAME: &str = "com.linkrouter.host";
/// Fixed by the `key` in the extension's manifest.
pub const EXTENSION_ID: &str = "cldobngabhgdckkngbohlknaeihlblag";
/// Brave reads Chrome's key; it has none of its own.
pub const HOST_KEY: &str = r"Software\Google\Chrome\NativeMessagingHosts\com.linkrouter.host";

/// The registered helper manifest, if any.
pub fn host_manifest() -> Option<PathBuf> {
    Key::open(Root::CurrentUser, HOST_KEY).and_then(|k| k.string(None, None)).map(PathBuf::from)
}

fn user_data() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).map(|p| p.join(r"BraveSoftware\Brave-Browser\User Data"))
}

/// Brave profile folders that have the extension loaded.
pub fn extension_profiles() -> Vec<String> {
    let Some(base) = user_data() else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(&base) else { return Vec::new() };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        for file in ["Secure Preferences", "Preferences"] {
            let Ok(text) = std::fs::read_to_string(entry.path().join(file)) else { continue };
            let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
            if json["extensions"]["settings"].get(EXTENSION_ID).is_some() {
                found.push(entry.file_name().to_string_lossy().into_owned());
                break;
            }
        }
    }
    found
}

/// The extension folder next to the programs in `dir`, if it is there.
pub fn extension_beside(dir: &Path) -> Option<PathBuf> {
    let beside = dir.join("extension");
    beside.join("manifest.json").is_file().then_some(beside)
}
