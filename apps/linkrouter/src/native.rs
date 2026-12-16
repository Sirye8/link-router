//! Registration of the extension's helper (a Chromium native messaging host)
//! for Brave, Chrome and Edge, and the extension folder the user loads.

use std::path::{Path, PathBuf};

use linkrouter_windows::extension::{BROWSERS, EXTENSION_ID, HOST_KEYS, HOST_NAME, host_manifest, host_registered_everywhere, loaded_in_text};
use linkrouter_windows::paths;
use linkrouter_windows::registry::{Root, delete_tree, set_string};

fn manifest(host: &Path) -> String {
    serde_json::json!({
        "name": HOST_NAME,
        "description": "Link Router",
        "path": host,
        "type": "stdio",
        "allowed_origins": [format!("chrome-extension://{EXTENSION_ID}/")],
    })
    .to_string()
}

/// Registers the helper in `dir`. Returns a line for the user, or `None` if the helper is not there.
pub fn native_host_install(dir: &Path) -> Result<Option<String>, String> {
    let host = dir.join("linkrouter-native-host.exe");
    if !host.is_file() {
        return Ok(None);
    }
    let file = dir.join("native-host.json");
    std::fs::write(&file, manifest(&host)).map_err(|e| format!("Cannot write {}: {e}", file.display()))?;
    for key in HOST_KEYS {
        set_string(Root::CurrentUser, key, None, &file.display().to_string())?;
    }
    let ext = extension_dir(dir);
    Ok(Some(match ext {
        Some(ext) => format!(
            "  Browser extension (Brave, Chrome or Edge): open the browser's extensions page, turn on Developer mode,\n    choose \"Load unpacked\" and pick {}",
            ext.display()
        ),
        None => "  Extension helper registered (the extension folder was not found)".into(),
    }))
}

pub fn native_host_uninstall() -> Result<(), String> {
    HOST_KEYS.iter().try_for_each(|key| delete_tree(Root::CurrentUser, key))
}

/// The extension folder next to the programs, or the one in the source tree when developing.
pub fn extension_dir(dir: &Path) -> Option<PathBuf> {
    let beside = dir.join("extension");
    if beside.join("manifest.json").is_file() {
        return Some(beside);
    }
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extension");
    // canonicalize() gives a \\?\ path, which the browsers' folder picker does not accept.
    let clean = source.canonicalize().ok().map(|p| PathBuf::from(p.display().to_string().trim_start_matches(r"\\?\")));
    source.join("manifest.json").is_file().then(|| clean.unwrap_or(source))
}

pub fn native_host_doctor(report: &mut dyn FnMut(bool, &str, &str)) {
    match host_manifest() {
        Some(file) if file.is_file() && host_registered_everywhere() => report(true, "Extension helper", &file.display().to_string()),
        Some(file) if file.is_file() => report(false, "Extension helper", "not registered for every browser; run `linkrouter install`"),
        Some(file) => report(false, "Extension helper", &format!("{} is missing; run `linkrouter install`", file.display())),
        None => report(false, "Extension helper", "not registered; run `linkrouter install`"),
    }
    if !BROWSERS.iter().any(|b| b.used()) {
        return;
    }
    match loaded_in_text() {
        Some(text) => report(true, "Browser extension", &format!("loaded in {text}")),
        None => report(
            false,
            "Browser extension",
            &format!(
                "not loaded; on the browser's extensions page turn on Developer mode and load {}",
                extension_dir(&paths::install_dir()).map_or_else(|| "the extension folder".into(), |p| p.display().to_string())
            ),
        ),
    }
}
