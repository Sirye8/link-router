//! Loading the configuration into a router, and the engine's log file.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};

use linkrouter_core::model::Config;
use linkrouter_core::{Router, catalog, config};

use crate::signals::local_time;

/// The router built from the configuration file and the built-in catalog.
pub fn load_router(path: &Path) -> Result<Router, String> {
    load(path).map(|(_, r)| r)
}

/// The configuration and the router built from it.
pub fn load(path: &Path) -> Result<(Config, Router), String> {
    let config = config::load_config(path)?;
    let router = Router::new(&config, &catalog::builtin()).map_err(|p| p.to_string())?;
    Ok((config, router))
}

/// Largest log file before it is renamed to `.old.log`.
const LOG_LIMIT: u64 = 1024 * 1024;

/// A plain text log. Callers must pass redacted text only.
pub struct Log {
    path: PathBuf,
}

impl Log {
    pub fn new(dir: &Path, name: &str) -> Self {
        let _ = fs::create_dir_all(dir);
        Self { path: dir.join(format!("{name}.log")) }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn write(&self, line: &str) {
        if fs::metadata(&self.path).is_ok_and(|m| m.len() > LOG_LIMIT) {
            let _ = fs::rename(&self.path, self.path.with_extension("old.log"));
        }
        if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&self.path) {
            for (i, part) in line.lines().enumerate() {
                let _ = if i == 0 { writeln!(f, "{} {part}", local_time()) } else { writeln!(f, "                    {part}") };
            }
        }
    }
}
