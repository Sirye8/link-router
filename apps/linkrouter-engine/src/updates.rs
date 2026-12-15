//! Daily checks for catalog and app updates, each with its own setting.
//!
//! A catalog update is a signed file in the repository. It is used only if
//! its signature matches the project key, it passes its own tests and it is
//! newer than the catalog in use. App updates are only announced; installing
//! one is the user's choice (`linkrouter update`).

use std::io::Read;
use std::sync::Arc;
use std::time::Duration;

use linkrouter_core::catalog;
use linkrouter_core::ipc::VERSION;
use linkrouter_core::state::unix_now;
use linkrouter_windows::setup;

use crate::service::Service;

const CATALOG_URL: &str = "https://raw.githubusercontent.com/Sirye8/link-router/main/catalog/builtin.toml";
const RELEASE_API: &str = "https://api.github.com/repos/Sirye8/link-router/releases/latest";
const DAY: u64 = 24 * 60 * 60;
const MAX_BYTES: u64 = 1024 * 1024;

pub fn start(service: Arc<Service>) {
    std::thread::spawn(move || {
        // Give the PC a moment after sign-in before using the network.
        std::thread::sleep(Duration::from_secs(90));
        loop {
            let last = service.update_state(|s| s.last_update_check);
            if unix_now().saturating_sub(last) >= DAY {
                check(&service);
                service.update_state(|s| s.last_update_check = unix_now());
            }
            std::thread::sleep(Duration::from_secs(60 * 60));
        }
    });
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(3)
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent("LinkRouter")
        .build()
        .into()
}

fn get(agent: &ureq::Agent, url: &str) -> Result<String, String> {
    let resp = agent.get(url).call().map_err(|e| e.to_string())?;
    let mut text = String::new();
    resp.into_body().into_reader().take(MAX_BYTES).read_to_string(&mut text).map_err(|e| e.to_string())?;
    Ok(text)
}

fn check(service: &Service) {
    let Some(loaded) = service.loaded() else { return };
    let settings = &loaded.config.settings;
    let agent = agent();
    if settings.check_catalog_updates {
        match check_catalog(&agent, &loaded.catalog.version) {
            Ok(Some(version)) => {
                service.note(&format!("Installed catalog update {version}."));
                service.reload();
            }
            Ok(None) => {}
            Err(e) => service.note(&format!("Catalog update check: {e}")),
        }
    }
    if settings.check_app_updates {
        match newest_release(&agent) {
            Ok(Some(tag)) => {
                let announced = service.update_state(|s| {
                    let new = s.update_announced.as_deref() != Some(tag.as_str());
                    s.update_announced = Some(tag.clone());
                    new
                });
                service.note(&format!("Link Router {tag} is available."));
                if announced {
                    service.ui_info(
                        &format!("Link Router {} is available", tag.trim_start_matches('v')),
                        "Run `linkrouter update` to install it, or see what is new on the releases page.",
                    );
                }
            }
            Ok(None) => {}
            Err(e) => service.note(&format!("App update check: {e}")),
        }
    }
}

/// Downloads, checks and saves a newer catalog. Returns its version.
fn check_catalog(agent: &ureq::Agent, current: &str) -> Result<Option<String>, String> {
    let text = get(agent, CATALOG_URL)?;
    let Some(version) = text.lines().find_map(|l| l.strip_prefix("version = ").map(|v| v.trim().trim_matches('"').to_owned())) else {
        return Err("the downloaded catalog has no version".into());
    };
    if !catalog::is_newer(&version, current) {
        return Ok(None);
    }
    let sig = get(agent, &format!("{CATALOG_URL}.sig"))?;
    let accepted = catalog::accept_update(&text, &sig)?;
    let path = setup::catalog_update_path();
    let write = |p: &std::path::Path, data: &str| std::fs::write(p, data).map_err(|e| format!("cannot save {}: {e}", p.display()));
    write(&path.with_extension("toml.sig"), &sig)?;
    write(&path, &text)?;
    Ok(Some(accepted.version))
}

/// `MAJOR.MINOR` or `MAJOR.MINOR.PATCH` as numbers.
fn version_key(v: &str) -> Vec<u64> {
    v.trim_start_matches('v').split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

pub fn is_newer_app(tag: &str, current: &str) -> bool {
    let (mut a, mut b) = (version_key(tag), version_key(current));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

/// The tag of the latest release, if it is newer than this version.
fn newest_release(agent: &ureq::Agent) -> Result<Option<String>, String> {
    let text = get(agent, RELEASE_API)?;
    let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let tag = json.get("tag_name").and_then(|t| t.as_str()).ok_or("the release has no tag")?;
    Ok(is_newer_app(tag, VERSION).then(|| tag.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_tags_compare_with_the_running_version() {
        assert!(is_newer_app("v1.1", "1.0.0"));
        assert!(is_newer_app("v1.0", "0.1.0"));
        assert!(!is_newer_app("v1.0", "1.0.0"));
        assert!(!is_newer_app("v0.9", "1.0.0"));
    }
}
