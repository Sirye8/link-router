//! What the link handler reads from Windows: its own command line, the Alt
//! key, the clipboard, full-screen state and the time zone.

use std::ptr::null_mut;

use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
use windows_sys::Win32::System::Environment::GetCommandLineW;
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU};
use windows_sys::Win32::UI::Shell::{QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN, SHQueryUserNotificationState};

const CF_UNICODETEXT: u32 = 13;

/// True while Alt is held. Read this first: a quick release is missed.
pub fn alt_down() -> bool {
    // SAFETY: reads key state.
    (unsafe { GetAsyncKeyState(VK_MENU as i32) } as u16 & 0x8000) != 0
}

/// This process's full command line, as Windows passed it.
pub fn raw_command_line() -> String {
    // SAFETY: GetCommandLineW returns a null-terminated string owned by Windows.
    unsafe {
        let p = GetCommandLineW();
        let len = (0..).take_while(|&i| *p.add(i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
    }
}

/// Everything after `--single-argument `, as one value. Windows replaces
/// `%1` with the link without quoting it, the same way browsers register;
/// taking the rest of the line keeps a link with spaces or quotes in one
/// piece, so it can never become extra options.
pub fn single_argument(command_line: &str) -> Option<String> {
    let at = command_line.find(" --single-argument ")?;
    let rest = command_line[at + " --single-argument ".len()..].trim();
    let rest = rest.strip_prefix('"').and_then(|r| r.strip_suffix('"')).unwrap_or(rest);
    (!rest.is_empty()).then(|| rest.to_owned())
}

/// The clipboard's text, read once. Never watched, never stored.
pub fn clipboard_text() -> Result<String, String> {
    // SAFETY: the clipboard is opened, read and closed in this block.
    unsafe {
        let mut tries = 0;
        while OpenClipboard(null_mut()) == 0 {
            tries += 1;
            if tries > 10 {
                return Err("another program is using the clipboard".into());
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        let handle = GetClipboardData(CF_UNICODETEXT);
        let text = if handle.is_null() {
            Err("the clipboard has no text".to_owned())
        } else {
            let p = GlobalLock(handle).cast::<u16>();
            if p.is_null() {
                Err("the clipboard could not be read".to_owned())
            } else {
                let len = (0..64 * 1024).take_while(|&i| *p.add(i) != 0).count();
                let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
                GlobalUnlock(handle);
                Ok(s)
            }
        };
        CloseClipboard();
        text
    }
}

/// Puts text on the clipboard.
pub fn set_clipboard_text(text: &str) -> Result<(), String> {
    use windows_sys::Win32::System::DataExchange::{EmptyClipboard, SetClipboardData};
    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc};
    let wide: Vec<u16> = text.encode_utf16().chain(Some(0)).collect();
    // SAFETY: the memory is sized for `wide`; after SetClipboardData succeeds the clipboard owns it.
    unsafe {
        if OpenClipboard(null_mut()) == 0 {
            return Err("clipboard is in use".into());
        }
        EmptyClipboard();
        let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
        if mem.is_null() {
            CloseClipboard();
            return Err("out of memory".into());
        }
        let p = GlobalLock(mem) as *mut u16;
        std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
        GlobalUnlock(mem);
        let ok = !SetClipboardData(CF_UNICODETEXT, mem).is_null();
        if !ok {
            GlobalFree(mem);
        }
        CloseClipboard();
        if ok { Ok(()) } else { Err("could not set the clipboard".into()) }
    }
}

/// True when a full-screen game, presentation or "busy" app is in front.
pub fn full_screen_in_front() -> bool {
    let mut state = 0;
    // SAFETY: writes one value.
    let hr = unsafe { SHQueryUserNotificationState(&mut state) };
    hr >= 0 && matches!(state, QUNS_BUSY | QUNS_RUNNING_D3D_FULL_SCREEN | QUNS_PRESENTATION_MODE)
}

/// The file name of the program whose window is in front, such as `game.exe`.
pub fn foreground_program() -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    // SAFETY: plain queries; the process handle is closed before returning.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            return None;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(window, &mut pid);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return None;
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 {
            return None;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        std::path::Path::new(&path).file_name().map(|n| n.to_string_lossy().into_owned())
    }
}

/// True while a full-screen game or presentation, or one of `programs`, is in front.
pub fn in_game(programs: &[String]) -> bool {
    full_screen_in_front() || (!programs.is_empty() && foreground_program().is_some_and(|p| programs.iter().any(|g| g.eq_ignore_ascii_case(&p))))
}

/// Local time minus UTC, in seconds.
pub fn local_offset_secs() -> i64 {
    // SAFETY: fills a TIME_ZONE_INFORMATION.
    let mut tz: TIME_ZONE_INFORMATION = unsafe { std::mem::zeroed() };
    let kind = unsafe { GetTimeZoneInformation(&mut tz) };
    let extra = match kind {
        1 => tz.StandardBias,
        2 => tz.DaylightBias,
        _ => 0,
    };
    -i64::from(tz.Bias + extra) * 60
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_the_link_as_one_piece() {
        let exe = r#""C:\x\linkrouter-handler.exe""#;
        assert_eq!(single_argument(&format!("{exe} --single-argument https://a.com/x y --evil")).as_deref(), Some("https://a.com/x y --evil"));
        assert_eq!(single_argument(&format!("{exe} --single-argument \"https://a.com/\"")).as_deref(), Some("https://a.com/"));
        assert_eq!(single_argument(&format!("{exe} https://a.com/")), None);
        assert_eq!(single_argument(&format!("{exe} --single-argument ")), None);
    }

    #[test]
    fn time_zone_offset_is_sane() {
        assert!(local_offset_secs().abs() <= 14 * 3600);
    }
}
