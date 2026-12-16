//! `linkrouter update`: downloads the newest release, checks that it was
//! signed with the project key, and runs its installer. Nothing is installed
//! if the signature does not match.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use linkrouter_core::ipc::VERSION;
use linkrouter_core::{catalog, signing};
use linkrouter_windows::register;

const RELEASE_API: &str = "https://api.github.com/repos/Sirye8/link-router/releases/latest";
const RELEASES_PAGE: &str = "https://github.com/Sirye8/link-router/releases/latest";
const ZIP_SUFFIX: &str = "-windows-x64.zip";
const MAX_ZIP: u64 = 64 * 1024 * 1024;

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder().https_only(true).max_redirects(5).timeout_global(Some(Duration::from_secs(120))).user_agent("LinkRouter").build().into()
}

fn download(agent: &ureq::Agent, url: &str, max: u64) -> Result<Vec<u8>, String> {
    let resp = agent.get(url).call().map_err(|e| match e {
        ureq::Error::StatusCode(404) => "Nothing was found there. Releases may not be published yet.".to_owned(),
        e => format!("Download failed: {e}"),
    })?;
    let mut data = Vec::new();
    resp.into_body().into_reader().take(max + 1).read_to_end(&mut data).map_err(|e| format!("Download failed: {e}"))?;
    if data.len() as u64 > max {
        return Err("The download is larger than expected, so it was not used.".into());
    }
    Ok(data)
}

/// The first `linkrouter.exe` in `dir` or one folder down.
fn find_installer(dir: &Path) -> Option<PathBuf> {
    let direct = dir.join("linkrouter.exe");
    if direct.is_file() {
        return Some(direct);
    }
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path().join("linkrouter.exe")).find(|p| p.is_file())
}

pub fn update(check_only: bool) -> Result<(), String> {
    let agent = agent();
    let text = String::from_utf8(download(&agent, RELEASE_API, 1024 * 1024)?).map_err(|e| e.to_string())?;
    let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("Unexpected answer from GitHub: {e}"))?;
    let tag = json["tag_name"].as_str().ok_or("No release was found.")?;
    if !catalog::release_is_newer(tag, VERSION) {
        println!("Link Router {VERSION} is up to date.");
        return Ok(());
    }
    let version = tag.trim_start_matches('v');
    println!("Link Router {version} is available. This is {VERSION}.");
    if check_only {
        println!("Run `linkrouter update` to install it. What is new: {RELEASES_PAGE}");
        return Ok(());
    }

    let assets = json["assets"].as_array().cloned().unwrap_or_default();
    let url = |suffix: &str| {
        assets.iter().find(|a| a["name"].as_str().is_some_and(|n| n.ends_with(suffix))).and_then(|a| a["browser_download_url"].as_str()).map(str::to_owned)
    };
    let zip_url = url(ZIP_SUFFIX).ok_or("This release has no Windows download.")?;
    let sig_url = url(&format!("{ZIP_SUFFIX}.sig")).ok_or("This release has no signature, so it was not installed.")?;

    println!("Downloading\u{2026}");
    let zip = download(&agent, &zip_url, MAX_ZIP)?;
    let sig = String::from_utf8(download(&agent, &sig_url, 4096)?).map_err(|e| e.to_string())?;
    signing::verify(&zip, &sig).map_err(|e| format!("The download does not match its signature ({e}). Nothing was installed."))?;
    println!("Signature checked.");

    let dir = std::env::temp_dir().join(format!("LinkRouter-update-{version}"));
    let _ = std::fs::remove_dir_all(&dir);
    let files = dir.join("files");
    std::fs::create_dir_all(&files).map_err(|e| e.to_string())?;
    let zip_path = dir.join("release.zip");
    std::fs::write(&zip_path, &zip).map_err(|e| e.to_string())?;
    // Windows' own tar reads zip files.
    let tar = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from).join(r"System32\tar.exe");
    let status = Command::new(&tar).arg("-xf").arg(&zip_path).arg("-C").arg(&files).status().map_err(|e| format!("Cannot unpack the download: {e}"))?;
    if !status.success() {
        return Err("Cannot unpack the download.".into());
    }
    let installer = find_installer(&files).ok_or("The download has no linkrouter.exe.")?;

    let mut install = Command::new(&installer);
    // Quiet: an update leaves the choice of default app as it was.
    install.args(["install", "--quiet"]);
    if register::startup_command().is_none() {
        install.arg("--no-startup");
    }
    let status = install.status().map_err(|e| format!("Cannot start the installer: {e}"))?;
    let _ = std::fs::remove_dir_all(&dir);
    if status.success() {
        println!("Updated to {version}.");
        Ok(())
    } else {
        Err(format!("The installer stopped with an error. Link Router {VERSION} may still be in use; run `linkrouter doctor`."))
    }
}
