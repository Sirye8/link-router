//! Finding installed applications and the link schemes they handle, so the
//! catalog can say which integrations are present, and so unknown apps can
//! be offered for a guided custom rule. The result is cached in its own
//! file, which can be deleted at any time.

use std::path::PathBuf;
use std::ptr::null;

use linkrouter_core::model::Catalog;
use serde::{Deserialize, Serialize};
use windows_sys::Win32::UI::Shell::{
    ASSOCF_INIT_IGNOREUNKNOWN, ASSOCF_IS_PROTOCOL, ASSOCF_NOTRUNCATE, ASSOCSTR, ASSOCSTR_COMMAND, ASSOCSTR_EXECUTABLE, ASSOCSTR_FRIENDLYAPPNAME,
    AssocQueryStringW,
};

use crate::registry::{Key, Root};
use crate::wide::{from_wide, wide};

/// The app Windows starts for a scheme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Handler {
    pub app: String,
    pub executable: String,
    pub command: String,
}

fn assoc(scheme: &str, what: ASSOCSTR) -> Option<String> {
    let scheme_w = wide(scheme).ok()?;
    let mut buf = vec![0u16; 2048];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` holds `len` characters.
    let hr = unsafe {
        AssocQueryStringW(ASSOCF_IS_PROTOCOL | ASSOCF_INIT_IGNOREUNKNOWN | ASSOCF_NOTRUNCATE, what, scheme_w.as_ptr(), null(), buf.as_mut_ptr(), &mut len)
    };
    (hr >= 0).then(|| from_wide(&buf)).filter(|s| !s.is_empty())
}

/// The handler for `scheme:` links, including Microsoft Store apps, which
/// register schemes differently from desktop programs.
pub fn scheme_handler(scheme: &str) -> Option<Handler> {
    if scheme.is_empty() || !scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) {
        return None;
    }
    let command = assoc(scheme, ASSOCSTR_COMMAND).unwrap_or_default();
    let executable = assoc(scheme, ASSOCSTR_EXECUTABLE).unwrap_or_default();
    if command.is_empty() && executable.is_empty() {
        return None;
    }
    let app = assoc(scheme, ASSOCSTR_FRIENDLYAPPNAME).unwrap_or_else(|| executable.clone());
    Some(Handler { app, executable, command })
}

/// One scheme found on this PC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SchemeEntry {
    pub scheme: String,
    pub app: String,
    pub executable: String,
    /// Part of Windows itself, such as `ms-settings`.
    pub system: bool,
    /// The catalog integration that uses this scheme, if any.
    pub integration: Option<String>,
}

/// An installed program, from Windows' list of installed apps.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledApp {
    pub name: String,
    pub publisher: String,
    pub version: String,
}

/// A catalog integration and whether its app is on this PC.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Detected {
    pub id: String,
    pub name: String,
    pub installed: bool,
    pub app: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct Discovery {
    pub scanned_at: u64,
    pub integrations: Vec<Detected>,
    pub schemes: Vec<SchemeEntry>,
    pub apps: Vec<InstalledApp>,
}

/// Every scheme registered with "URL Protocol", plus those of packaged apps.
pub fn registered_schemes() -> Vec<String> {
    let mut out = Vec::new();
    if let Some(root) = Key::open(Root::ClassesRoot, "") {
        for name in root.subkeys() {
            if name.starts_with('.') || name.contains('\\') || !name.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) {
                continue;
            }
            if Key::open(Root::ClassesRoot, &name).is_some_and(|k| k.has_value("URL Protocol")) {
                out.push(name.to_ascii_lowercase());
            }
        }
    }
    let packaged = r"Software\Classes\Extensions\ContractId\Windows.Protocol\PackageId";
    if let Some(packages) = Key::open(Root::CurrentUser, packaged) {
        for pkg in packages.subkeys() {
            let classes = format!(r"{packaged}\{pkg}\ActivatableClassId");
            let Some(ids) = Key::open(Root::CurrentUser, &classes) else { continue };
            for id in ids.subkeys() {
                if let Some(name) = ids.string(Some(&format!(r"{id}\CustomProperties")), Some("Name")) {
                    out.push(name.to_ascii_lowercase());
                }
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

pub fn installed_apps() -> Vec<InstalledApp> {
    let mut apps = Vec::new();
    let places = [
        (Root::LocalMachine, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (Root::LocalMachine, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
        (Root::CurrentUser, r"Software\Microsoft\Windows\CurrentVersion\Uninstall"),
    ];
    for (root, path) in places {
        let Some(list) = Key::open(root, path) else { continue };
        for sub in list.subkeys() {
            let Some(name) = list.string(Some(&sub), Some("DisplayName")).filter(|n| !n.trim().is_empty()) else { continue };
            if list.string(Some(&sub), Some("SystemComponent")).is_some() {
                continue;
            }
            apps.push(InstalledApp {
                name,
                publisher: list.string(Some(&sub), Some("Publisher")).unwrap_or_default(),
                version: list.string(Some(&sub), Some("DisplayVersion")).unwrap_or_default(),
            });
        }
    }
    apps.sort_by_key(|a| a.name.to_lowercase());
    apps.dedup_by(|a, b| a.name == b.name);
    apps
}

fn is_system(scheme: &str, exe: &str) -> bool {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into()).to_ascii_lowercase();
    let exe = exe.to_ascii_lowercase();
    [
        "ms-",
        "microsoft",
        "windows",
        "search",
        "res",
        "file",
        "ftp",
        "http",
        "mailto",
        "callto",
        "tel",
        "shell",
        "mk",
        "its",
        "javascript",
        "vbscript",
        "about",
        "ldap",
        "news",
        "nntp",
        "snews",
        "telnet",
        "rlogin",
        "tn3270",
        "hcp",
        "mms",
        "msnim",
        "outlook",
        "onenote",
        "read",
        "zune",
        "xbox",
    ]
    .iter()
    .any(|p| scheme.starts_with(p))
        || exe.starts_with(&windir)
        || exe.contains("systemapps")
}

/// Scans this PC. Takes a fraction of a second; cache the result.
pub fn discover(catalog: &Catalog) -> Discovery {
    let mut schemes = Vec::new();
    for scheme in registered_schemes() {
        // Discord registers one `discord-<number>` scheme per game for its
        // Rich Presence; they are not links anyone clicks.
        if scheme.strip_prefix("discord-").is_some_and(|n| n.bytes().all(|b| b.is_ascii_digit())) {
            continue;
        }
        let Some(mut h) = scheme_handler(&scheme) else { continue };
        if h.app.is_empty() || h.app.contains('\\') {
            h.app = std::path::Path::new(&h.executable).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        }
        if h.app.is_empty() {
            continue;
        }
        let integration = catalog.integrations.iter().find(|i| i.schemes.contains(&scheme)).map(|i| i.id.clone());
        let system = is_system(&scheme, &h.executable);
        schemes.push(SchemeEntry { scheme, app: h.app, executable: h.executable, system, integration });
    }
    let integrations = catalog
        .integrations
        .iter()
        .map(|i| {
            let handler = i.schemes.iter().find_map(|s| scheme_handler(s));
            Detected { id: i.id.clone(), name: i.name.clone(), installed: handler.is_some(), app: handler.map(|h| h.app) }
        })
        .collect();
    Discovery { scanned_at: linkrouter_core::state::unix_now(), integrations, schemes, apps: installed_apps() }
}

/// `%LOCALAPPDATA%\LinkRouter\apps.json`.
pub fn cache_path() -> PathBuf {
    crate::paths::log_dir().parent().map(PathBuf::from).unwrap_or_default().join("apps.json")
}

pub fn load_cache() -> Option<Discovery> {
    serde_json::from_str(&std::fs::read_to_string(cache_path()).ok()?).ok()
}

pub fn save_cache(d: &Discovery) -> Result<(), String> {
    let path = cache_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, serde_json::to_vec_pretty(d).map_err(|e| e.to_string())?).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_schemes_have_a_handler_and_made_up_ones_do_not() {
        assert!(scheme_handler("https").is_some());
        assert!(scheme_handler("linkrouter-test-not-a-real-scheme").is_none());
        assert!(scheme_handler("bad scheme").is_none());
    }

    #[test]
    fn discovery_finds_schemes_and_apps() {
        let d = discover(&linkrouter_core::catalog::builtin());
        // Windows Server, as used by CI, ships without these apps; a desktop PC always has them.
        if std::env::var_os("CI").is_none() {
            assert!(d.schemes.iter().any(|s| s.scheme == "mailto" || s.scheme == "ms-settings"));
            assert!(!d.apps.is_empty());
        }
        assert_eq!(d.integrations.len(), linkrouter_core::catalog::builtin().integrations.len());
    }
}
