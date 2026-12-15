//! Where Link Router keeps its files.

use std::path::PathBuf;

/// `%APPDATA%\LinkRouter\config.toml`, or `LINKROUTER_CONFIG` if set.
pub fn config_file() -> PathBuf {
    if let Some(p) = std::env::var_os("LINKROUTER_CONFIG") {
        return PathBuf::from(p);
    }
    roaming().join("LinkRouter").join("config.toml")
}

/// `%LOCALAPPDATA%\LinkRouter\logs`.
pub fn log_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map_or_else(|| roaming().join("LinkRouter"), PathBuf::from).join("LinkRouter").join("logs")
}

fn roaming() -> PathBuf {
    std::env::var_os("APPDATA").map_or_else(|| PathBuf::from("."), PathBuf::from)
}
