//! Browsers installed on this PC, as Windows lists them.

use linkrouter_core::config::FoundBrowser;
use linkrouter_core::model::BrowserKind;

use crate::registry::{Key, Root};

/// Browsers registered under `StartMenuInternet`, for the current user and for
/// everyone. Internet Explorer is left out because it now opens Edge.
pub fn installed() -> Vec<FoundBrowser> {
    let mut found: Vec<FoundBrowser> = Vec::new();
    for root in [Root::CurrentUser, Root::LocalMachine] {
        let Some(list) = Key::open(root, r"SOFTWARE\Clients\StartMenuInternet") else { continue };
        for name in list.subkeys() {
            if name.eq_ignore_ascii_case("IEXPLORE.EXE") {
                continue;
            }
            let Some(command) = list.string(Some(&format!(r"{name}\shell\open\command")), None) else { continue };
            let Some(path) = program_from_command(&command) else { continue };
            if !std::path::Path::new(&path).is_file() || found.iter().any(|b| b.path.eq_ignore_ascii_case(&path)) {
                continue;
            }
            let display = list.string(Some(&name), None).filter(|s| !s.is_empty()).unwrap_or_else(|| name.clone());
            let stem = std::path::Path::new(&path).file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
            let (id, kind) = classify(&stem);
            let mut id = id;
            let mut n = 2;
            while found.iter().any(|b| b.id == id) {
                id = format!("{}{n}", classify(&stem).0);
                n += 1;
            }
            found.push(FoundBrowser { id, name: display, path, kind });
        }
    }
    found
}

fn classify(stem: &str) -> (String, BrowserKind) {
    match stem {
        "brave" => ("brave".into(), BrowserKind::Chromium),
        "chrome" => ("chrome".into(), BrowserKind::Chromium),
        "msedge" => ("edge".into(), BrowserKind::Chromium),
        "vivaldi" | "opera" | "chromium" | "thorium" | "arc" => (stem.into(), BrowserKind::Chromium),
        "firefox" | "librewolf" | "waterfox" | "floorp" | "zen" => (stem.into(), BrowserKind::Firefox),
        other => {
            let id: String = other.chars().filter(char::is_ascii_alphanumeric).collect();
            (if id.is_empty() { "browser".into() } else { id }, BrowserKind::Other)
        }
    }
}

/// The program at the start of a registry command line.
pub fn program_from_command(command: &str) -> Option<String> {
    let command = command.trim();
    let path = if let Some(rest) = command.strip_prefix('"') {
        rest.split('"').next()?.to_owned()
    } else {
        let lower = command.to_ascii_lowercase();
        let end = lower.find(".exe")? + 4;
        command[..end].to_owned()
    };
    path.to_ascii_lowercase().ends_with(".exe").then_some(path)
}

/// The browser to use when nothing else is set: Brave if present, then the
/// first Chromium browser, then anything.
pub fn preferred(browsers: &[FoundBrowser]) -> Option<&FoundBrowser> {
    browsers
        .iter()
        .find(|b| b.id == "brave")
        .or_else(|| browsers.iter().find(|b| b.kind == BrowserKind::Chromium))
        .or_else(|| browsers.first())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_program_paths_from_commands() {
        assert_eq!(program_from_command(r#""C:\Program Files\B\brave.exe" --single-argument %1"#).as_deref(), Some(r"C:\Program Files\B\brave.exe"));
        assert_eq!(program_from_command(r"C:\Program Files\Internet Explorer\iexplore.exe").as_deref(), Some(r"C:\Program Files\Internet Explorer\iexplore.exe"));
        assert_eq!(program_from_command("rundll32 something"), None);
    }

    #[test]
    fn finds_at_least_one_browser() {
        let all = installed();
        assert!(!all.is_empty());
        assert!(preferred(&all).is_some());
    }
}

/// Brave's containers for one profile: whether the feature is on, and their names.
/// `profile` is the folder name, such as `Default` or `Profile 1`.
pub fn brave_containers(profile: Option<&str>) -> Result<(bool, Vec<String>), String> {
    let base = std::env::var_os("LOCALAPPDATA").map(std::path::PathBuf::from).ok_or("LOCALAPPDATA is not set")?;
    let file = base.join(r"BraveSoftware\Brave-Browser\User Data").join(profile.unwrap_or("Default")).join("Preferences");
    let text = std::fs::read_to_string(&file).map_err(|e| format!("cannot read Brave's settings for profile {}: {e}", profile.unwrap_or("Default")))?;
    let json: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    let containers = &json["brave"]["containers"];
    let enabled = containers["enabled"].as_bool().unwrap_or(false);
    let names = containers["list"].as_array().map(|l| l.iter().filter_map(|c| c["name"].as_str().map(str::to_owned)).collect()).unwrap_or_default();
    Ok((enabled, names))
}
