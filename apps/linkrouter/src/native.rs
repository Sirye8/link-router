//! Registration of the Brave helper (Chromium native messaging host), and the
//! extension folder the user loads in Brave.

use std::path::{Path, PathBuf};

use linkrouter_windows::brave::{EXTENSION_ID, HOST_KEY, HOST_NAME, extension_profiles, host_manifest};
use linkrouter_windows::registry::{Root, delete_tree, set_string};
use linkrouter_windows::{browsers, paths};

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
    set_string(Root::CurrentUser, HOST_KEY, None, &file.display().to_string())?;
    let ext = extension_dir(dir);
    Ok(Some(match ext {
        Some(ext) => format!(
            "  Brave extension: open brave://extensions, turn on Developer mode, choose \"Load unpacked\" and pick\n    {}",
            ext.display()
        ),
        None => "  Brave helper registered (the extension folder was not found)".into(),
    }))
}

pub fn native_host_uninstall() -> Result<(), String> {
    delete_tree(Root::CurrentUser, HOST_KEY)
}

/// The extension folder next to the programs, or the one in the source tree when developing.
pub fn extension_dir(dir: &Path) -> Option<PathBuf> {
    let beside = dir.join("extension");
    if beside.join("manifest.json").is_file() {
        return Some(beside);
    }
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extension");
    // canonicalize() gives a \\?\ path, which Brave's folder picker does not accept.
    let clean = source.canonicalize().ok().map(|p| PathBuf::from(p.display().to_string().trim_start_matches(r"\\?\")));
    source.join("manifest.json").is_file().then(|| clean.unwrap_or(source))
}

pub fn native_host_doctor(report: &mut dyn FnMut(bool, &str, &str)) {
    match host_manifest() {
        Some(file) if file.is_file() => report(true, "Brave helper", &file.display().to_string()),
        Some(file) => report(false, "Brave helper", &format!("{} is missing; run `linkrouter install`", file.display())),
        None => report(false, "Brave helper", "not registered; run `linkrouter install`"),
    }
    if browsers::installed().iter().all(|b| b.id != "brave") {
        return;
    }
    match extension_profiles() {
        p if !p.is_empty() => report(true, "Brave extension", &format!("loaded in {}", p.join(", "))),
        _ => report(
            false,
            "Brave extension",
            &format!(
                "not loaded; in brave://extensions turn on Developer mode and load {}",
                extension_dir(&paths::install_dir()).map_or_else(|| "the extension folder".into(), |p| p.display().to_string())
            ),
        ),
    }
}
