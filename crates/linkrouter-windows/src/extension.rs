//! The browser extension: the browsers it runs in, the helper's registration,
//! where the extension is loaded, and which browser started the helper.

use std::path::{Path, PathBuf};

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};

use crate::registry::{Key, Root};
use crate::wide::from_wide;

pub const HOST_NAME: &str = "com.linkrouter.host";
/// Fixed by the `key` in the extension's manifest, so it is the same in every browser.
pub const EXTENSION_ID: &str = "cldobngabhgdckkngbohlknaeihlblag";

/// A Chromium browser the extension runs in.
pub struct Browser {
    pub id: &'static str,
    pub name: &'static str,
    /// The program's file name.
    pub exe: &'static str,
    /// Under `%LOCALAPPDATA%`.
    user_data: &'static str,
    /// Its extensions page, where Developer mode and Load unpacked are.
    pub extensions_page: &'static str,
}

pub const BROWSERS: [Browser; 3] = [
    Browser { id: "brave", name: "Brave", exe: "brave.exe", user_data: r"BraveSoftware\Brave-Browser\User Data", extensions_page: "brave://extensions" },
    Browser { id: "chrome", name: "Chrome", exe: "chrome.exe", user_data: r"Google\Chrome\User Data", extensions_page: "chrome://extensions" },
    Browser { id: "edge", name: "Edge", exe: "msedge.exe", user_data: r"Microsoft\Edge\User Data", extensions_page: "edge://extensions" },
];

/// Where the helper is registered. Chrome and Brave read Chrome's key; Edge
/// reads its own first.
pub const HOST_KEYS: [&str; 2] =
    [r"Software\Google\Chrome\NativeMessagingHosts\com.linkrouter.host", r"Software\Microsoft\Edge\NativeMessagingHosts\com.linkrouter.host"];

/// The registered helper manifest, if any.
pub fn host_manifest() -> Option<PathBuf> {
    Key::open(Root::CurrentUser, HOST_KEYS[0]).and_then(|k| k.string(None, None)).map(PathBuf::from)
}

/// True if the helper is registered for every supported browser.
pub fn host_registered_everywhere() -> bool {
    HOST_KEYS.iter().all(|k| Key::open(Root::CurrentUser, k).and_then(|k| k.string(None, None)).is_some())
}

impl Browser {
    fn user_data(&self) -> Option<PathBuf> {
        std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join(self.user_data))
    }

    /// True if this browser keeps a profile folder for this Windows account.
    pub fn used(&self) -> bool {
        self.user_data().is_some_and(|p| p.join("Local State").is_file())
    }

    /// Names of the profiles that have the extension, such as "Personal" or "Default".
    pub fn profiles_with_extension(&self) -> Vec<String> {
        let Some(base) = self.user_data() else { return Vec::new() };
        let names = profile_names(&base);
        let Ok(entries) = std::fs::read_dir(&base) else { return Vec::new() };
        let mut found = Vec::new();
        for entry in entries.flatten() {
            let folder = entry.file_name().to_string_lossy().into_owned();
            let has = ["Secure Preferences", "Preferences"].iter().any(|file| {
                std::fs::read_to_string(entry.path().join(file))
                    .ok()
                    .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                    .is_some_and(|j| j["extensions"]["settings"].get(EXTENSION_ID).is_some())
            });
            if has {
                found.push(names.get(&folder).cloned().unwrap_or(folder));
            }
        }
        found.sort();
        found
    }
}

/// Profile folder to the name the user gave it, from the browser's Local State.
fn profile_names(base: &Path) -> std::collections::HashMap<String, String> {
    let json: serde_json::Value = std::fs::read_to_string(base.join("Local State")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    json["profile"]["info_cache"]
        .as_object()
        .map(|cache| cache.iter().filter_map(|(folder, info)| info["name"].as_str().map(|n| (folder.clone(), n.to_owned()))).collect())
        .unwrap_or_default()
}

/// Every browser that has the extension, with the profiles it is loaded in.
pub fn loaded_in() -> Vec<(&'static Browser, Vec<String>)> {
    BROWSERS.iter().map(|b| (b, b.profiles_with_extension())).filter(|(_, p)| !p.is_empty()).collect()
}

/// "Brave (Default), Chrome (Personal, Work)", or `None` if it is loaded nowhere.
pub fn loaded_in_text() -> Option<String> {
    let list = loaded_in();
    (!list.is_empty()).then(|| list.iter().map(|(b, p)| format!("{} ({})", b.name, p.join(", "))).collect::<Vec<_>>().join(", "))
}

/// The extension folder next to the programs in `dir`, if it is there.
pub fn extension_beside(dir: &Path) -> Option<PathBuf> {
    let beside = dir.join("extension");
    beside.join("manifest.json").is_file().then_some(beside)
}

/// The browser that started this process, with its full path. Browsers start
/// the helper through cmd.exe, so this looks a few parents up.
pub fn calling_browser() -> Option<(&'static Browser, PathBuf)> {
    let parents = process_parents();
    let mut pid = std::process::id();
    for _ in 0..4 {
        let &(parent, _) = parents.get(&pid)?;
        let (_, name) = parents.get(&parent)?;
        if let Some(b) = BROWSERS.iter().find(|b| b.exe.eq_ignore_ascii_case(name)) {
            return Some((b, process_path(parent).unwrap_or_else(|| PathBuf::from(name))));
        }
        pid = parent;
    }
    None
}

/// Every process id with its parent's id and its file name.
fn process_parents() -> std::collections::HashMap<u32, (u32, String)> {
    let mut map = std::collections::HashMap::new();
    // SAFETY: the snapshot handle is checked and closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE || snapshot.is_null() {
        return map;
    }
    let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
    // SAFETY: `entry.dwSize` is set as the API requires.
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while more {
        map.insert(entry.th32ProcessID, (entry.th32ParentProcessID, from_wide(&entry.szExeFile)));
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    // SAFETY: closes the snapshot opened above.
    unsafe { CloseHandle(snapshot) };
    map
}

fn process_path(pid: u32) -> Option<PathBuf> {
    // SAFETY: the handle is checked and closed below.
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if handle.is_null() {
        return None;
    }
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: `buf` holds `len` characters.
    let ok = unsafe { QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len) } != 0;
    // SAFETY: closes the handle opened above.
    unsafe { CloseHandle(handle) };
    ok.then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_test_was_not_started_by_a_browser() {
        assert!(calling_browser().is_none());
    }

    #[test]
    fn every_browser_has_its_own_program() {
        let mut exes: Vec<_> = BROWSERS.iter().map(|b| b.exe).collect();
        exes.dedup();
        assert_eq!(exes.len(), BROWSERS.len());
    }
}
