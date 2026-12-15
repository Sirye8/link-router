//! Reading, checking and saving the configuration file.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::model::{BrowserKind, Config};

/// The configuration format this program reads and writes.
pub const CONFIG_VERSION: u32 = 1;

/// Backups kept next to the configuration file.
pub const BACKUPS_KEPT: usize = 10;

/// Largest configuration file accepted.
const MAX_CONFIG_BYTES: u64 = 4 * 1024 * 1024;

/// Parses configuration text. Older formats are migrated; newer ones are refused.
pub fn parse_config(text: &str) -> Result<Config, String> {
    let table: toml::Table = toml::from_str(text).map_err(|e| format!("The file is not valid TOML: {e}"))?;
    let version = match table.get("version") {
        Some(toml::Value::Integer(v)) => *v,
        Some(_) => return Err("`version` must be a whole number.".into()),
        None => return Err("The file has no `version` line. Add `version = 1` at the top.".into()),
    };
    if version > i64::from(CONFIG_VERSION) {
        return Err(format!(
            "The file is version {version}, made by a newer Link Router. This one reads version {CONFIG_VERSION}."
        ));
    }
    if version < 1 {
        return Err(format!("`version = {version}` is not a valid version."));
    }
    // Version 1 is the first format, so there is nothing to migrate yet. Each
    // future version adds one step here that turns version N into N + 1.
    toml::from_str(text).map_err(|e| format!("The file could not be read: {e}"))
}

pub fn load_config(path: &Path) -> Result<Config, String> {
    let meta = fs::metadata(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    if meta.len() > MAX_CONFIG_BYTES {
        return Err(format!("{} is larger than 4 MB.", path.display()));
    }
    let text = fs::read_to_string(path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
    parse_config(&text)
}

/// Writes the file so that it is either fully old or fully new, never half
/// written. The previous version is copied to `backups` first.
pub fn save_config_text(path: &Path, text: &str) -> Result<(), String> {
    parse_config(text)?;
    let dir = path.parent().ok_or("The configuration path has no folder.")?;
    fs::create_dir_all(dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    if path.exists() {
        backup(path)?;
    }
    let tmp = path.with_extension("toml.tmp");
    let write = || -> std::io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(text.as_bytes())?;
        f.sync_all()
    };
    write().map_err(|e| format!("Cannot write {}: {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Cannot replace {}: {e}", path.display())
    })
}

fn backup(path: &Path) -> Result<(), String> {
    let dir = backup_dir(path);
    fs::create_dir_all(&dir).map_err(|e| format!("Cannot create {}: {e}", dir.display()))?;
    let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis());
    let target = dir.join(format!("config-{stamp}.toml"));
    fs::copy(path, &target).map_err(|e| format!("Cannot back up to {}: {e}", target.display()))?;
    let mut old: Vec<PathBuf> = fs::read_dir(&dir)
        .map_err(|e| e.to_string())?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("config-")))
        .collect();
    old.sort();
    while old.len() > BACKUPS_KEPT {
        let _ = fs::remove_file(old.remove(0));
    }
    Ok(())
}

pub fn backup_dir(config_path: &Path) -> PathBuf {
    config_path.parent().unwrap_or(Path::new(".")).join("backups")
}

/// Changes values in the `[settings]` section, keeping the rest of the file,
/// comments included, exactly as it was. The result is checked before it is
/// returned.
pub fn edit_settings(text: &str, changes: &[(&str, toml_edit::Value)]) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = text.parse().map_err(|e| format!("The file is not valid TOML: {e}"))?;
    if !doc.contains_key("settings") {
        doc["settings"] = toml_edit::table();
    }
    let table = doc["settings"].as_table_mut().ok_or("`settings` must be a table")?;
    for (key, value) in changes {
        table[*key] = toml_edit::value(value.clone());
    }
    let out = doc.to_string();
    parse_config(&out)?;
    Ok(out)
}

/// A browser found on this PC, for the first configuration file.
#[derive(Debug, Clone)]
pub struct FoundBrowser {
    pub id: String,
    pub name: String,
    pub path: String,
    pub kind: BrowserKind,
}

/// The first configuration file, with comments explaining each part.
pub fn default_config_text(browsers: &[FoundBrowser], fallback: &str) -> String {
    let mut out = String::new();
    out.push_str(
        "# Link Router configuration.\n\
         # The engine reloads this file when it changes. If a change has a mistake,\n\
         # the engine keeps using the last working version and says why.\n\
         # Run `linkrouter check` after editing, and see docs/configuration.md.\n\n",
    );
    out.push_str(&format!("version = {CONFIG_VERSION}\n\n"));
    out.push_str("# Browser for links no rule handles, and for links an application cannot open.\n");
    out.push_str(&format!("fallback_browser = \"{fallback}\"\n\n"));
    out.push_str("# Browsers found on this PC. Rules can send links to them by id.\n");
    for b in browsers {
        let kind = match b.kind {
            BrowserKind::Chromium => "chromium",
            BrowserKind::Firefox => "firefox",
            BrowserKind::Other => "other",
        };
        out.push_str(&format!(
            "[browsers.{}]\nname = {}\npath = {}\nkind = \"{kind}\"\n\n",
            b.id,
            toml_string(&b.name),
            toml_string(&b.path)
        ));
    }
    out.push_str(
        "# Integrations from the built-in catalog. Run `linkrouter catalog` to see\n\
         # their link categories. Turn a category off or change it like this:\n\
         #   [apps.spotify.categories.artist]\n\
         #   enabled = false\n\
         [apps.spotify]\n\
         enabled = true\n\n\
         # Steam and Discord mappings are not yet tested on this PC, so they start off.\n\
         [apps.steam]\n\
         enabled = false\n\n\
         [apps.discord]\n\
         enabled = false\n\n\
         # Your own rules. They are checked before every app rule, from top to\n\
         # bottom, and the first one that matches wins. Example:\n\
         #\n\
         # [[rule]]\n\
         # name = \"GitHub repositories in GitHub Desktop\"\n\
         # match = { hosts = [\"github.com\"], path_regex = '^/(?<owner>[\\w.-]+)/(?<repo>[\\w.-]+)/?$' }\n\
         # open = { uri = \"x-github-client://openRepo/https://github.com/{owner}/{repo}\" }\n",
    );
    out
}

/// Writes a TOML string, using a literal string when possible so Windows
/// paths stay readable.
fn toml_string(value: &str) -> String {
    if !value.contains('\'') && !value.chars().any(char::is_control) {
        format!("'{value}'")
    } else {
        toml::Value::String(value.to_owned()).to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn brave() -> FoundBrowser {
        FoundBrowser {
            id: "brave".into(),
            name: "Brave".into(),
            path: r"C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe".into(),
            kind: BrowserKind::Chromium,
        }
    }

    #[test]
    fn default_file_is_valid_and_routes() {
        let text = default_config_text(&[brave()], "brave");
        let config = parse_config(&text).unwrap();
        assert_eq!(config.fallback_browser, "brave");
        assert!(config.apps["spotify"].enabled);
        crate::router::Router::new(&config, &crate::catalog::builtin()).unwrap();
    }

    #[test]
    fn settings_edits_keep_comments() {
        let text = default_config_text(&[brave()], "brave");
        let out = edit_settings(&text, &[("show_tray_icon", false.into())]).unwrap();
        assert!(out.contains("# Link Router configuration."));
        assert!(!parse_config(&out).unwrap().settings.show_tray_icon);
        let again = edit_settings(&out, &[("show_tray_icon", true.into())]).unwrap();
        assert!(parse_config(&again).unwrap().settings.show_tray_icon);
        assert!(edit_settings(&text, &[("history", "everything".into())]).is_ok(), "value checks happen in the router");
        assert!(edit_settings(&text, &[("no_such_key", true.into())]).is_err());
    }

    #[test]
    fn versions() {
        assert!(parse_config("fallback_browser = 'x'").unwrap_err().contains("version"));
        assert!(parse_config("version = 2\nfallback_browser = 'x'").unwrap_err().contains("newer"));
        assert!(parse_config("version = 0\nfallback_browser = 'x'").is_err());
    }

    #[test]
    fn unknown_fields_are_errors() {
        let err = parse_config("version = 1\nfallback_browser = 'x'\nfalback = 1").unwrap_err();
        assert!(err.contains("falback"), "{err}");
    }

    #[test]
    fn saving_is_atomic_and_keeps_backups() {
        let dir = std::env::temp_dir().join(format!("linkrouter-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let path = dir.join("config.toml");
        let text = default_config_text(&[brave()], "brave");
        save_config_text(&path, &text).unwrap();
        for _ in 0..(BACKUPS_KEPT + 3) {
            save_config_text(&path, &text).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(fs::read_to_string(&path).unwrap(), text);
        assert_eq!(fs::read_dir(backup_dir(&path)).unwrap().count(), BACKUPS_KEPT);
        assert!(save_config_text(&path, "not = valid = toml").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), text, "a bad save must not touch the file");
        assert!(!path.with_extension("toml.tmp").exists());
        fs::remove_dir_all(&dir).unwrap();
    }
}
