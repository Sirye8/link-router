//! Read-only registry access.

use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::{ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CLASSES_ROOT, KEY_READ, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegCloseKey, RegCreateKeyExW,
    RegDeleteKeyValueW, RegDeleteTreeW, RegEnumKeyExW, RegGetValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};

use crate::wide::{from_wide, wide};

use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};

/// The registry roots Link Router reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Root {
    ClassesRoot,
    CurrentUser,
    LocalMachine,
}

impl Root {
    fn handle(self) -> HKEY {
        match self {
            Self::ClassesRoot => HKEY_CLASSES_ROOT,
            Self::CurrentUser => HKEY_CURRENT_USER,
            Self::LocalMachine => HKEY_LOCAL_MACHINE,
        }
    }
}

/// An open registry key, closed when dropped.
pub struct Key(HKEY);

impl Key {
    pub fn open(root: Root, path: &str) -> Option<Self> {
        let path = wide(path).ok()?;
        let mut key: HKEY = null_mut();
        // SAFETY: `path` is null-terminated and `key` receives the handle.
        let status = unsafe { RegOpenKeyExW(root.handle(), path.as_ptr(), 0, KEY_READ, &mut key) };
        (status == 0).then_some(Self(key))
    }

    /// True if the key has a value with this name, of any type.
    pub fn has_value(&self, name: &str) -> bool {
        let Ok(name) = wide(name) else { return false };
        // SAFETY: only asks whether the value exists; no buffer is passed.
        let status = unsafe { RegQueryValueExW(self.0, name.as_ptr(), null(), null_mut(), null_mut(), null_mut()) };
        status == 0
    }

    /// A string value. `None` for the key's default value.
    pub fn string(&self, sub_key: Option<&str>, name: Option<&str>) -> Option<String> {
        let sub = sub_key.map(wide).transpose().ok()?;
        let name = name.map(wide).transpose().ok()?;
        let sub_ptr = sub.as_ref().map_or(null(), |s| s.as_ptr());
        let name_ptr = name.as_ref().map_or(null(), |s| s.as_ptr());
        let mut buf: Vec<u16> = vec![0; 260];
        loop {
            let mut bytes = (buf.len() * 2) as u32;
            // SAFETY: `buf` holds `bytes` bytes; Windows writes at most that many.
            let status = unsafe { RegGetValueW(self.0, sub_ptr, name_ptr, RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr().cast(), &mut bytes) };
            match status {
                0 => return Some(from_wide(&buf)),
                ERROR_MORE_DATA if buf.len() < 32 * 1024 => buf.resize((bytes as usize).div_ceil(2) + 1, 0),
                _ => return None,
            }
        }
    }

    /// A DWORD value.
    pub fn dword(&self, name: &str) -> Option<u32> {
        let name = wide(name).ok()?;
        let mut value: u32 = 0;
        let mut bytes = 4u32;
        // SAFETY: `value` holds 4 bytes, as `bytes` says.
        let status = unsafe { RegGetValueW(self.0, null(), name.as_ptr(), RRF_RT_REG_DWORD, null_mut(), (&mut value as *mut u32).cast(), &mut bytes) };
        (status == 0).then_some(value)
    }

    /// Names of the key's subkeys.
    pub fn subkeys(&self) -> Vec<String> {
        let mut names = Vec::new();
        for index in 0.. {
            let mut buf = [0u16; 256];
            let mut len = buf.len() as u32;
            // SAFETY: `buf` holds `len` characters.
            let status = unsafe { RegEnumKeyExW(self.0, index, buf.as_mut_ptr(), &mut len, null(), null_mut(), null_mut(), null_mut()) };
            match status {
                0 => names.push(from_wide(&buf[..len as usize])),
                ERROR_NO_MORE_ITEMS => break,
                _ => continue,
            }
        }
        names
    }
}

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: the handle came from RegOpenKeyExW and is closed once.
        unsafe { RegCloseKey(self.0) };
    }
}

/// Sets a string value, creating the key if needed. `None` is the default value.
pub fn set_string(root: Root, path: &str, name: Option<&str>, value: &str) -> Result<(), String> {
    let path_w = wide(path)?;
    let name_w = name.map(wide).transpose()?;
    let value_w = wide(value)?;
    let mut key: HKEY = null_mut();
    // SAFETY: strings are null-terminated; the key is closed below.
    unsafe {
        let status = RegCreateKeyExW(root.handle(), path_w.as_ptr(), 0, null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, null(), &mut key, null_mut());
        if status != 0 {
            return Err(format!("cannot create {path}: {}", std::io::Error::from_raw_os_error(status as i32)));
        }
        let status = RegSetValueExW(key, name_w.as_ref().map_or(null(), |n| n.as_ptr()), 0, REG_SZ, value_w.as_ptr().cast(), (value_w.len() * 2) as u32);
        RegCloseKey(key);
        if status != 0 {
            return Err(format!("cannot write {path}: {}", std::io::Error::from_raw_os_error(status as i32)));
        }
    }
    Ok(())
}

/// Sets a number value, creating the key if needed.
pub fn set_dword(root: Root, path: &str, name: &str, value: u32) -> Result<(), String> {
    let path_w = wide(path)?;
    let name_w = wide(name)?;
    let mut key: HKEY = null_mut();
    // SAFETY: strings are null-terminated; the key is closed below.
    unsafe {
        let status = RegCreateKeyExW(root.handle(), path_w.as_ptr(), 0, null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, null(), &mut key, null_mut());
        if status != 0 {
            return Err(format!("cannot create {path}: {}", std::io::Error::from_raw_os_error(status as i32)));
        }
        let status = RegSetValueExW(key, name_w.as_ptr(), 0, REG_DWORD, (&value as *const u32).cast(), 4);
        RegCloseKey(key);
        if status != 0 {
            return Err(format!("cannot write {path}: {}", std::io::Error::from_raw_os_error(status as i32)));
        }
    }
    Ok(())
}

/// Deletes a key and everything under it. A missing key is not an error.
pub fn delete_tree(root: Root, path: &str) -> Result<(), String> {
    let path_w = wide(path)?;
    // SAFETY: null-terminated path.
    let status = unsafe { RegDeleteTreeW(root.handle(), path_w.as_ptr()) };
    match status {
        0 | 2 => Ok(()),
        s => Err(format!("cannot delete {path}: {}", std::io::Error::from_raw_os_error(s as i32))),
    }
}

/// Deletes one value. A missing value is not an error.
pub fn delete_value(root: Root, path: &str, name: &str) -> Result<(), String> {
    let path_w = wide(path)?;
    let name_w = wide(name)?;
    // SAFETY: null-terminated strings.
    let status = unsafe { RegDeleteKeyValueW(root.handle(), path_w.as_ptr(), name_w.as_ptr()) };
    match status {
        0 | 2 => Ok(()),
        s => Err(format!("cannot delete {path}\\{name}: {}", std::io::Error::from_raw_os_error(s as i32))),
    }
}

/// True when some application has registered `scheme:` links with Windows.
pub fn scheme_registered(scheme: &str) -> bool {
    if scheme.is_empty() || !scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) {
        return false;
    }
    // Microsoft Store apps (such as Spotify from the Store) register schemes
    // through their package, not under HKCR; the shell finds both.
    Key::open(Root::ClassesRoot, scheme).is_some_and(|k| k.has_value("URL Protocol")) || crate::discovery::scheme_handler(scheme).is_some()
}

/// The command Windows runs for `scheme:` links, if it is a plain command.
pub fn scheme_command(scheme: &str) -> Option<String> {
    if !scheme_registered(scheme) {
        return None;
    }
    Key::open(Root::ClassesRoot, scheme)?.string(Some(r"shell\open\command"), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn web_links_are_registered_and_made_up_schemes_are_not() {
        assert!(scheme_registered("https"));
        assert!(!scheme_registered("linkrouter-test-not-a-real-scheme"));
        assert!(!scheme_registered("bad scheme"));
        assert!(!scheme_registered(""));
    }
}
