//! Named objects that let separate Link Router processes find each other:
//! one engine at a time, a "please stop" signal, and folder change alerts.

use std::path::Path;
use std::ptr::null;

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FindCloseChangeNotification, FindFirstChangeNotificationW, FindNextChangeNotification,
    SYNCHRONIZE,
};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, OpenMutexW, SetEvent, WaitForMultipleObjects,
};

use crate::wide::wide;

/// Held by the running engine. `Local\` makes it per Windows session.
pub const ENGINE_MUTEX: &str = r"Local\LinkRouter.Engine.Running";
/// Set to ask the engine to exit.
pub const ENGINE_QUIT: &str = r"Local\LinkRouter.Engine.Quit";
/// Held while the Settings window is open.
pub const SETTINGS_MUTEX: &str = r"Local\LinkRouter.Settings.Running";
/// Set to bring the open Settings window to the front.
pub const SETTINGS_SHOW: &str = r"Local\LinkRouter.Settings.Show";
/// Set to close the Settings window, before an update replaces its program.
pub const SETTINGS_QUIT: &str = r"Local\LinkRouter.Settings.Quit";

struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: each Handle owns one open handle.
        unsafe { CloseHandle(self.0) };
    }
}

/// Proof that this is the only running engine. Released when dropped.
pub struct SingleInstance(#[allow(dead_code)] Handle);

impl SingleInstance {
    /// `Ok(None)` if another engine already holds the name.
    pub fn acquire(name: &str) -> Result<Option<Self>, String> {
        let name = wide(name)?;
        // SAFETY: creates or opens a named mutex; the handle is owned below.
        let h = unsafe { CreateMutexW(null(), 0, name.as_ptr()) };
        if h.is_null() {
            return Err(last_error());
        }
        // SAFETY: reads this thread's last error right after the call.
        let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        let handle = Handle(h);
        Ok((!existed).then_some(Self(handle)))
    }

    pub fn is_held(name: &str) -> bool {
        let Ok(name) = wide(name) else { return false };
        // SAFETY: opens the mutex only to see whether it exists.
        let h = unsafe { OpenMutexW(SYNCHRONIZE, 0, name.as_ptr()) };
        if h.is_null() {
            return false;
        }
        drop(Handle(h));
        true
    }
}

/// A named event one process waits on and another sets.
pub struct Event(Handle);

// SAFETY: kernel event handles may be used from any thread.
unsafe impl Send for Event {}
unsafe impl Sync for Event {}

impl Event {
    pub fn create(name: &str) -> Result<Self, String> {
        let name = wide(name)?;
        // SAFETY: manual-reset event, initially not set.
        let h = unsafe { CreateEventW(null(), 1, 0, name.as_ptr()) };
        if h.is_null() { Err(last_error()) } else { Ok(Self(Handle(h))) }
    }

    /// The raw handle, for waiting on it together with window messages.
    pub fn raw(&self) -> HANDLE {
        self.0.0
    }

    /// Blocks until the event is set.
    pub fn wait_forever(&self) {
        // SAFETY: valid handle.
        unsafe { windows_sys::Win32::System::Threading::WaitForSingleObject(self.0.0, INFINITE) };
    }

    /// Sets the named event. `false` if nobody has created it.
    pub fn signal(name: &str) -> bool {
        let Ok(name) = wide(name) else { return false };
        // SAFETY: opens with only the right to set it.
        let h = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) };
        if h.is_null() {
            return false;
        }
        let handle = Handle(h);
        // SAFETY: valid handle with EVENT_MODIFY_STATE.
        unsafe { SetEvent(handle.0) != 0 }
    }
}

/// Alerts when files in a folder are written, created or renamed.
pub struct FolderWatch(HANDLE);

// SAFETY: change-notification handles may be used from any thread.
unsafe impl Send for FolderWatch {}

impl FolderWatch {
    pub fn new(dir: &Path) -> Result<Self, String> {
        let dir = wide(dir)?;
        // SAFETY: `dir` is null-terminated; the handle is checked.
        let h = unsafe { FindFirstChangeNotificationW(dir.as_ptr(), 0, FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_FILE_NAME) };
        if h == INVALID_HANDLE_VALUE { Err(last_error()) } else { Ok(Self(h)) }
    }

    /// Re-arms the alert after it fired.
    pub fn rearm(&self) -> bool {
        // SAFETY: valid change-notification handle.
        unsafe { FindNextChangeNotification(self.0) != 0 }
    }
}

impl Drop for FolderWatch {
    fn drop(&mut self) {
        // SAFETY: closes the handle from FindFirstChangeNotificationW.
        unsafe { FindCloseChangeNotification(self.0) };
    }
}

/// Which of the waited-on objects fired.
#[derive(Debug, PartialEq, Eq)]
pub enum Woke {
    Quit,
    FolderChanged,
}

/// Sleeps without using CPU until the engine is asked to quit or the folder changes.
pub fn wait(quit: &Event, folder: &FolderWatch) -> Result<Woke, String> {
    let handles = [quit.0.0, folder.0];
    // SAFETY: both handles stay open for the duration of the wait.
    let r = unsafe { WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, INFINITE) };
    match r.wrapping_sub(WAIT_OBJECT_0) {
        0 => Ok(Woke::Quit),
        1 => Ok(Woke::FolderChanged),
        _ => Err(last_error()),
    }
}

/// Local time as `2026-12-15 14:03:07`.
pub fn local_time() -> String {
    // SAFETY: fills a SYSTEMTIME.
    let t = unsafe {
        let mut t = std::mem::zeroed();
        GetLocalTime(&mut t);
        t
    };
    format!("{:04}-{:02}-{:02} {:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

fn last_error() -> String {
    // SAFETY: reads this thread's last error.
    let code = unsafe { GetLastError() };
    std::io::Error::from_raw_os_error(code as i32).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_holder_at_a_time() {
        let name = format!(r"Local\LinkRouter.Test.{}", std::process::id());
        let first = SingleInstance::acquire(&name).unwrap();
        assert!(first.is_some());
        assert!(SingleInstance::is_held(&name));
        assert!(SingleInstance::acquire(&name).unwrap().is_none());
        drop(first);
        assert!(!SingleInstance::is_held(&name));
    }

    #[test]
    fn quit_signal_wakes_the_waiter() {
        let name = format!(r"Local\LinkRouter.TestQuit.{}", std::process::id());
        assert!(!Event::signal(&name));
        let quit = Event::create(&name).unwrap();
        let dir = std::env::temp_dir();
        let watch = FolderWatch::new(&dir).unwrap();
        assert!(Event::signal(&name));
        assert_eq!(wait(&quit, &watch).unwrap(), Woke::Quit);
    }

    #[test]
    fn local_time_looks_right() {
        let t = local_time();
        assert_eq!(t.len(), 19);
        assert!(t.starts_with("20"));
    }
}
