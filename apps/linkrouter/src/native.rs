//! Registration of the Brave helper (native messaging host).
//! Filled in with the Brave extension.

use std::path::Path;

pub fn native_host_install(_dir: &Path) -> Result<Option<String>, String> {
    Ok(None)
}

pub fn native_host_uninstall() -> Result<(), String> {
    Ok(())
}

pub fn native_host_doctor(report: &mut dyn FnMut(bool, &str, &str)) {
    report(false, "Brave extension", "not part of this build yet");
}
