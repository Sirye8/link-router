//! Where Link Router keeps its files.

use std::path::PathBuf;

/// `%APPDATA%\LinkRouter\config.toml`, or `LINKROUTER_CONFIG` if set.
pub fn config_file() -> PathBuf {
    if let Some(p) = std::env::var_os("LINKROUTER_CONFIG") {
        return PathBuf::from(p);
    }
    roaming().join("LinkRouter").join("config.toml")
}

/// The folder holding the configuration, its backups and `state.toml`.
pub fn config_dir() -> PathBuf {
    let file = config_file();
    file.parent().map_or_else(|| roaming().join("LinkRouter"), PathBuf::from)
}

/// Where `linkrouter install` puts the programs: `%LOCALAPPDATA%\Programs\LinkRouter`.
pub fn install_dir() -> PathBuf {
    local().join("Programs").join("LinkRouter")
}

fn local() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map_or_else(roaming, PathBuf::from)
}

/// `%LOCALAPPDATA%\LinkRouter\logs`.
pub fn log_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map_or_else(|| roaming().join("LinkRouter"), PathBuf::from).join("LinkRouter").join("logs")
}

fn roaming() -> PathBuf {
    std::env::var_os("APPDATA").map_or_else(|| PathBuf::from("."), PathBuf::from)
}
