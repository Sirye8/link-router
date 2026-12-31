//! The engine's only window: hidden, it owns the optional tray icon, the
//! "Open copied link" shortcut and the timers that remove notices. Its
//! message loop also waits for the quit signal, so the engine uses no CPU
//! while nothing happens.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::ptr::{null, null_mut};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};

use linkrouter_core::Outcome;
use linkrouter_core::config::{edit_settings, save_config_text};
use linkrouter_core::ipc::{Request, Response, Source};
use linkrouter_core::router::first_link;
use linkrouter_core::state::{PauseChoice, State, describe_remaining, unix_now};
use linkrouter_windows::notify::{self, Button};
use linkrouter_windows::signals::Event;
use linkrouter_windows::{input, launch, paths, register};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN, RegisterHotKey, UnregisterHotKey};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NIN_SELECT, NOTIFYICON_VERSION_4, NOTIFYICONDATAW,
    Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DispatchMessageW, GetCursorPos, HICON, IMAGE_ICON, KillTimer, LR_DEFAULTSIZE,
    LoadImageW, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, PostMessageW, QS_ALLINPUT,
    RegisterClassExW, RegisterWindowMessageW, SetForegroundWindow, SetTimer, TPM_RETURNCMD, TPM_RIGHTBUTTON, TrackPopupMenu, TranslateMessage, WM_APP,
    WM_CONTEXTMENU, WM_HOTKEY, WM_NULL, WM_QUIT, WM_TIMER, WNDCLASSEXW,
};

use crate::service::{Service, UiEvent};

/// Keyboard selection of the tray icon (NIN_SELECT | NINF_KEY).
const NIN_KEYSELECT: u32 = 0x401;
const WM_TRAY: u32 = WM_APP + 1;
const WM_EVENT: u32 = WM_APP + 2;
const TRAY_ID: u32 = 1;
const HOTKEY_ID: i32 = 1;
const PAUSE_TIMER: usize = 1;
const FIRST_NOTICE_TIMER: usize = 100;
const NOTICE_SECONDS: u32 = 10;

// Menu commands.
const CMD_SETTINGS: usize = 1;
const CMD_PAUSE_15: usize = 10;
const CMD_PAUSE_60: usize = 11;
const CMD_PAUSE_TOMORROW: usize = 12;
const CMD_PAUSE_FOREVER: usize = 13;
const CMD_RESUME: usize = 14;
const CMD_OPEN_COPIED: usize = 20;
const CMD_LAST_LINK: usize = 21;
const CMD_ACTIVITY: usize = 22;
const CMD_RULES: usize = 23;
const CMD_APPS: usize = 24;
const CMD_BRAVE: usize = 25;
const CMD_UPDATES: usize = 26;
const CMD_HIDE_ICON: usize = 30;
const CMD_EXIT: usize = 40;

struct App {
    hwnd: HWND,
    service: Arc<Service>,
    events: Receiver<UiEvent>,
    taskbar_created: u32,
    icon_shown: bool,
    icon_paused: bool,
    hotkey: Option<String>,
    notice_timers: HashMap<usize, String>,
    next_timer: usize,
    quit: bool,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|a| a.borrow_mut().as_mut().map(f))
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Runs the window until the engine is asked to quit.
pub fn run(service: &Arc<Service>, quit: &Event) {
    // SAFETY: the window class and window are created once on this thread,
    // and every pointer passed lives for the duration of each call.
    unsafe {
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let instance = GetModuleHandleW(null());
        let class = wide("LinkRouterEngine");
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassExW(&wc);
        // A hidden top-level window, not a message-only one, because only
        // top-level windows hear that Explorer restarted.
        let hwnd = CreateWindowExW(0, class.as_ptr(), wide("Link Router").as_ptr(), 0, 0, 0, 0, 0, null_mut(), null_mut(), instance, null());
        if hwnd.is_null() {
            service.log.write("Could not create the engine window; the tray icon and shortcut are unavailable.");
            quit.wait_forever();
            return;
        }
        let (tx, rx) = channel();
        let hwnd_value = hwnd as isize;
        service.set_ui(Box::new(move |event| {
            if tx.send(event).is_ok() {
                // Posting to a window that lives until the engine exits.
                PostMessageW(hwnd_value as HWND, WM_EVENT, 0, 0);
            }
        }));
        APP.with(|a| {
            *a.borrow_mut() = Some(App {
                hwnd,
                service: Arc::clone(service),
                events: rx,
                taskbar_created: RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
                icon_shown: false,
                icon_paused: false,
                hotkey: None,
                notice_timers: HashMap::new(),
                next_timer: FIRST_NOTICE_TIMER,
                quit: false,
            })
        });
        let exe_dir = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from));
        let _ = notify::register_app_id(exe_dir.map(|d| d.join("icon.png")).as_deref());
        with_app(refresh);
        with_app(check_default_browser);

        let handles = [quit.raw()];
        loop {
            let r = MsgWaitForMultipleObjects(1, handles.as_ptr(), 0, u32::MAX, QS_ALLINPUT);
            if r == 0 {
                break;
            }
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    break;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            if msg.message == WM_QUIT || with_app(|a| a.quit).unwrap_or(false) {
                break;
            }
        }
        with_app(|a| {
            remove_icon(a);
            UnregisterHotKey(a.hwnd, HOTKEY_ID);
        });
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let handled = with_app(|app| match msg {
        WM_EVENT => {
            while let Ok(event) = app.events.try_recv() {
                handle_event(app, event);
            }
            true
        }
        WM_TRAY => {
            match (lparam & 0xffff) as u32 {
                WM_CONTEXTMENU | NIN_KEYSELECT => show_menu(app),
                NIN_SELECT => open_settings_page(None),
                _ => {}
            }
            true
        }
        WM_HOTKEY if wparam as i32 == HOTKEY_ID => {
            open_copied_link(&app.service);
            true
        }
        WM_TIMER if wparam == PAUSE_TIMER => {
            refresh(app);
            true
        }
        WM_TIMER => {
            // SAFETY: stops the one-shot timer.
            unsafe { KillTimer(app.hwnd, wparam) };
            if let Some(tag) = app.notice_timers.remove(&wparam) {
                notify::remove(&tag);
            }
            true
        }
        m if m == app.taskbar_created && m != 0 => {
            // Explorer restarted: the icon must be added again.
            app.icon_shown = false;
            refresh(app);
            true
        }
        _ => false,
    })
    .unwrap_or(false);
    if handled {
        0
    } else {
        // SAFETY: default handling for everything else.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

fn handle_event(app: &mut App, event: UiEvent) {
    match event {
        UiEvent::Refresh => refresh(app),
        UiEvent::Sent { app: target, token } => {
            let action = format!("undo/{token}");
            let shown = notify::show(
                &token,
                &format!("Sent to {target}"),
                "Wrong place? Open the link in your browser.",
                &[Button { label: "Open in browser instead", action: &action }],
            );
            if shown.is_ok() {
                remove_later(app, token);
            }
        }
        UiEvent::Info { title, text } => {
            let tag = format!("info{}", app.next_timer);
            if notify::show(&tag, &title, &text, &[]).is_ok() {
                remove_later(app, tag);
            }
        }
    }
}

fn remove_later(app: &mut App, tag: String) {
    let id = app.next_timer;
    app.next_timer += 1;
    // SAFETY: one-shot timer on our window.
    unsafe { SetTimer(app.hwnd, id, NOTICE_SECONDS * 1000, None) };
    app.notice_timers.insert(id, tag);
}

/// Shows or hides the icon, updates its tooltip, and re-registers the shortcut.
fn refresh(app: &mut App) {
    let status = app.service.status();
    let loaded = app.service.loaded();
    let settings = loaded.as_ref().map(|l| l.config.settings.clone()).unwrap_or_default();
    let now = unix_now();
    let paused = status.paused_until.filter(|&t| t > now);

    let mut tip = String::from("Link Router");
    if let Some(until) = paused {
        tip.push_str(&format!(" \u{2014} paused, {}", describe_remaining(until, now)));
    } else if status.links_waiting > 0 {
        tip.push_str(&format!(" \u{2014} {} link(s) waiting for the game to end", status.links_waiting));
    } else if status.config_problem.is_some() {
        tip.push_str(" \u{2014} the configuration has a problem");
    } else if !status.rules_off_after_loop.is_empty() {
        tip.push_str(" \u{2014} a rule was turned off");
    } else {
        tip.push_str(&format!(" \u{2014} {} rules active", status.active_rules));
    }

    if settings.show_tray_icon {
        set_icon(app, paused.is_some(), &tip);
    } else {
        remove_icon(app);
    }
    // While paused, update the remaining time once a minute. No timer otherwise.
    // SAFETY: timers on our own window.
    unsafe {
        if paused.is_some() {
            SetTimer(app.hwnd, PAUSE_TIMER, 60_000, None);
        } else {
            KillTimer(app.hwnd, PAUSE_TIMER);
        }
    }
    let shortcut = settings.open_copied_link_shortcut.trim().to_owned();
    if app.hotkey.as_deref() != Some(shortcut.as_str()) {
        // SAFETY: unregistering a hotkey that may not exist is harmless.
        unsafe { UnregisterHotKey(app.hwnd, HOTKEY_ID) };
        app.hotkey = Some(shortcut.clone());
        if !shortcut.is_empty() {
            match parse_shortcut(&shortcut) {
                // SAFETY: registers on our window.
                Some((mods, vk)) if unsafe { RegisterHotKey(app.hwnd, HOTKEY_ID, mods | MOD_NOREPEAT, vk) } != 0 => {}
                Some(_) => app.service.log.write(&format!("The shortcut {shortcut} is already used by another program. Choose another in settings.")),
                None => app.service.log.write(&format!("\"{shortcut}\" is not a shortcut Link Router understands, such as Ctrl+Alt+L.")),
            }
        }
    }
}

fn load_icon(paused: bool) -> HICON {
    // Resource 2 is the tray glyph, 3 the paused one (see build.rs).
    let id = if paused { 3 } else { 2 };
    // SAFETY: loads an icon resource from this program.
    unsafe { LoadImageW(GetModuleHandleW(null()), id as *const u16, IMAGE_ICON, 0, 0, LR_DEFAULTSIZE) as HICON }
}

fn set_icon(app: &mut App, paused: bool, tip: &str) {
    // SAFETY: NOTIFYICONDATAW is plain data; Shell_NotifyIconW copies it.
    unsafe {
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = app.hwnd;
        data.uID = TRAY_ID;
        data.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE | NIF_SHOWTIP;
        data.uCallbackMessage = WM_TRAY;
        data.hIcon = load_icon(paused);
        for (dst, src) in data.szTip.iter_mut().zip(tip.encode_utf16().take(127)) {
            *dst = src;
        }
        if app.icon_shown {
            Shell_NotifyIconW(NIM_MODIFY, &data);
        } else if Shell_NotifyIconW(NIM_ADD, &data) != 0 {
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            Shell_NotifyIconW(NIM_SETVERSION, &data);
            app.icon_shown = true;
        }
        app.icon_paused = paused;
    }
}

fn remove_icon(app: &mut App) {
    if !app.icon_shown {
        return;
    }
    // SAFETY: removes our own icon.
    unsafe {
        let mut data: NOTIFYICONDATAW = std::mem::zeroed();
        data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd = app.hwnd;
        data.uID = TRAY_ID;
        Shell_NotifyIconW(NIM_DELETE, &data);
    }
    app.icon_shown = false;
}

fn show_menu(app: &mut App) {
    let status = app.service.status();
    let paused = status.paused_until.is_some_and(|t| t > unix_now());
    let settings_app = settings_exe().is_some();
    // SAFETY: the menus are created, shown and destroyed here.
    unsafe {
        let menu = CreatePopupMenu();
        let pause = CreatePopupMenu();
        let add = |m, flags, id: usize, text: &str| AppendMenuW(m, flags, id, wide(text).as_ptr());
        add(pause, MF_STRING, CMD_PAUSE_15, "15 minutes");
        add(pause, MF_STRING, CMD_PAUSE_60, "1 hour");
        add(pause, MF_STRING, CMD_PAUSE_TOMORROW, "Until tomorrow (4:00)");
        add(pause, MF_STRING, CMD_PAUSE_FOREVER, "Until I resume");

        add(menu, MF_STRING, CMD_SETTINGS, "Open settings");
        add(menu, MF_SEPARATOR, 0, "");
        if paused {
            let left = describe_remaining(status.paused_until.unwrap_or(0), unix_now());
            add(menu, MF_STRING, CMD_RESUME, &format!("Resume now (paused, {left})"));
        } else {
            add(menu, MF_STRING | MF_POPUP, pause as usize, "Pause routing");
        }
        let shortcut = app.hotkey.clone().filter(|s| !s.is_empty()).map(|s| format!("\t{s}")).unwrap_or_default();
        add(menu, MF_STRING, CMD_OPEN_COPIED, &format!("Open copied link{shortcut}"));
        add(menu, MF_STRING | if status.has_last_link { 0 } else { MF_GRAYED }, CMD_LAST_LINK, "Open last link in browser");
        add(menu, MF_SEPARATOR, 0, "");
        let grey = if settings_app { 0 } else { MF_GRAYED };
        add(menu, MF_STRING | grey, CMD_ACTIVITY, "Recent activity");
        add(menu, MF_STRING | grey, CMD_APPS, "Manage applications");
        add(menu, MF_STRING | grey, CMD_RULES, "Manage rules");
        add(menu, MF_STRING | grey, CMD_BRAVE, "Check browser extension");
        add(menu, MF_STRING | grey, CMD_UPDATES, "Check integration updates");
        add(menu, MF_SEPARATOR, 0, "");
        add(menu, MF_STRING, CMD_HIDE_ICON, "Hide tray icon");
        add(menu, MF_STRING, CMD_EXIT, "Exit");

        let mut pt = POINT { x: 0, y: 0 };
        GetCursorPos(&mut pt);
        // Required so the menu closes when the user clicks elsewhere.
        SetForegroundWindow(app.hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, app.hwnd, null()) as usize;
        PostMessageW(app.hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        run_command(app, cmd);
    }
}

fn run_command(app: &mut App, cmd: usize) {
    let s = Arc::clone(&app.service);
    let offset = input::local_offset_secs();
    let pause = |choice: PauseChoice| {
        s.handle(Request::Pause { until: Some(choice.until(unix_now(), offset)) }, &mut |_| {});
    };
    match cmd {
        CMD_SETTINGS => open_settings_page(None),
        CMD_ACTIVITY => open_settings_page(Some("activity")),
        CMD_APPS => open_settings_page(Some("apps")),
        CMD_RULES => open_settings_page(Some("rules")),
        CMD_BRAVE => open_settings_page(Some("brave")),
        CMD_UPDATES => open_settings_page(Some("updates")),
        CMD_PAUSE_15 => pause(PauseChoice::Minutes(15)),
        CMD_PAUSE_60 => pause(PauseChoice::Minutes(60)),
        CMD_PAUSE_TOMORROW => pause(PauseChoice::UntilTomorrow),
        CMD_PAUSE_FOREVER => pause(PauseChoice::UntilResumed),
        CMD_RESUME => s.handle(Request::Pause { until: None }, &mut |_| {}),
        CMD_OPEN_COPIED => open_copied_link(&s),
        CMD_LAST_LINK => s.handle(Request::LastLink, &mut |r| {
            if let Response::Launch { step, .. } = r {
                let _ = launch::run_step(&step);
            }
        }),
        CMD_HIDE_ICON => hide_icon(app),
        CMD_EXIT => {
            s.handle(Request::SetRouting { enabled: false }, &mut |_| {});
            s.log.write("Exit chosen: links open in the browser until Link Router is started again.");
            app.quit = true;
        }
        _ => {}
    }
}

fn hide_icon(app: &mut App) {
    let path = paths::config_file();
    let result = std::fs::read_to_string(&path)
        .map_err(|e| e.to_string())
        .and_then(|text| edit_settings(&text, &[("show_tray_icon", false.into())]))
        .and_then(|text| save_config_text(&path, &text));
    match result {
        Ok(()) => {
            remove_icon(app);
            let dir = paths::config_dir();
            let mut state = State::load(&dir);
            if !state.tray_hide_explained {
                state.tray_hide_explained = true;
                let _ = state.save(&dir);
                app.service
                    .ui_info("The tray icon is hidden", "Link Router keeps working. To reach Settings, open Link Router from the Start menu or run it again.");
            }
        }
        Err(e) => app.service.log.write(&format!("Could not hide the tray icon: {e}")),
    }
}

/// Routes the first link on the clipboard. The engine launches it itself:
/// the shortcut or menu click gives this process the right to bring the
/// app to the front.
pub fn open_copied_link(service: &Arc<Service>) {
    let service = Arc::clone(service);
    std::thread::spawn(move || {
        let text = match input::clipboard_text() {
            Ok(t) => t,
            Err(e) => return service.ui_info("Nothing to open", &format!("The {e}.")),
        };
        let Some(url) = first_link(&text) else {
            return service.ui_info("Nothing to open", "The clipboard has no web link.");
        };
        open_here(&service, &url, Source::Clipboard);
    });
}

/// Routes a link inside the engine and launches it from here.
pub fn open_here(service: &Service, url: &str, source: Source) {
    open_here_with(service, url, Default::default(), source);
}

/// Routes and launches a link from inside the engine.
pub fn open_here_with(service: &Service, url: &str, ctx: linkrouter_core::Context, source: Source) {
    let mut route = None;
    service.handle(Request::Route { url: url.to_owned(), ctx, source, page: None }, &mut |r| {
        if let Response::Route { id, decision } = r {
            route = Some((id, decision));
        } else if let Response::Error { message } = r {
            service.ui_info("Could not open the link", &message);
        }
    });
    let Some((id, decision)) = route else { return };
    let result = launch::execute(&decision);
    let (ok, used_fallback, text) = match &result {
        Ok(r) => (true, r.used_fallback, r.text.clone()),
        Err(e) => (false, true, e.clone()),
    };
    if !ok || (used_fallback && !matches!(decision.outcome, Outcome::Fallback { .. })) {
        service.ui_info("Opened in the browser", &text);
    }
    service.handle(Request::Report { id, ok, used_fallback, text }, &mut |_| {});
}

fn check_default_browser(app: &mut App) {
    if register::registered_handler().is_none() {
        return;
    }
    let now = register::current_default();
    let dir = paths::config_dir();
    let mut state = State::load(&dir);
    let was_ours = state.last_seen_default.as_deref() == Some(register::PROG_ID);
    if was_ours && now.as_deref() != Some(register::PROG_ID) {
        let tag = "default-changed".to_owned();
        let _ = notify::show(
            &tag,
            "Link Router is no longer the default",
            "Another app took over web links. Choose Link Router again to keep routing them.",
            &[Button { label: "Choose default app", action: "default-apps" }],
        );
    }
    if state.last_seen_default != now {
        state.last_seen_default = now;
        let _ = state.save(&dir);
    }
    let _ = app;
}

fn settings_exe() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.with_file_name("linkrouter-settings.exe");
    exe.is_file().then_some(exe)
}

/// Opens the settings app, at a page if given. Without it, the
/// configuration file opens in Notepad.
pub fn open_settings_page(page: Option<&str>) {
    let mut cmd = match settings_exe() {
        Some(exe) => {
            let mut c = std::process::Command::new(exe);
            if let Some(p) = page {
                c.args(["--page", p]);
            }
            c
        }
        None => {
            let mut c = std::process::Command::new("notepad.exe");
            c.arg(paths::config_file());
            c
        }
    };
    let _ = cmd.spawn();
}

pub fn open_settings() {
    open_settings_page(None);
}

/// "Ctrl+Alt+L" into modifier flags and a virtual-key code.
fn parse_shortcut(text: &str) -> Option<(u32, u32)> {
    let mut mods = 0;
    let mut key = None;
    for part in text.split('+').map(|p| p.trim().to_ascii_lowercase()) {
        match part.as_str() {
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "alt" => mods |= MOD_ALT,
            "shift" => mods |= MOD_SHIFT,
            "win" | "windows" => mods |= MOD_WIN,
            p if p.len() == 1 && p.chars().all(|c| c.is_ascii_alphanumeric()) => key = Some(p.to_ascii_uppercase().as_bytes()[0] as u32),
            p if p.starts_with('f') && p[1..].parse::<u32>().is_ok_and(|n| (1..=24).contains(&n)) => key = Some(0x6F + p[1..].parse::<u32>().ok()?),
            _ => return None,
        }
    }
    // A shortcut needs at least one modifier, so typing never triggers it.
    (mods != 0).then_some(())?;
    Some((mods, key?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortcuts() {
        assert_eq!(parse_shortcut("Ctrl+Alt+L"), Some((MOD_CONTROL | MOD_ALT, 'L' as u32)));
        assert_eq!(parse_shortcut("win + shift + f5"), Some((MOD_WIN | MOD_SHIFT, 0x74)));
        assert_eq!(parse_shortcut("L"), None);
        assert_eq!(parse_shortcut("Ctrl+Hyper+L"), None);
        assert_eq!(parse_shortcut("Ctrl+Alt"), None);
    }
}
