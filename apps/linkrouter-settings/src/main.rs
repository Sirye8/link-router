//! `linkrouter-settings`: the Settings window. It edits `config.toml`, which
//! the engine reloads on its own, and asks the engine for status and history.
//! It never routes links itself.
//!
//! The window draws itself with Direct2D, like Hookshot: every frame
//! describes the whole window, and nothing is drawn while nothing changes.

#![windows_subsystem = "windows"]

mod actions;
mod appearance;
mod data;
mod pages;
mod panel;
mod prefs;
mod shots;
mod uninstall;

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use linkrouter_ui::theme::Corners;
use linkrouter_ui::win;
use linkrouter_windows::paths;
use linkrouter_windows::signals::{Event, SETTINGS_MUTEX, SETTINGS_QUIT, SETTINGS_SHOW, SingleInstance};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::UI::HiDpi::{DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use panel::{Page, Panel};

pub static ICON_PNG: &[u8] = include_bytes!("../../../assets/icon.png");

/// Timer that keeps the configuration and history current.
pub const TICK: usize = 2;
/// The status thread has news.
pub const STATUS: u32 = WM_APP + 1;
/// A second start wants this window in front.
pub const SHOW: u32 = WM_APP + 2;

fn requested_page() -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter().position(|a| a == "--page").and_then(|i| args.get(i + 1).cloned())
}

pub fn page_file() -> PathBuf {
    paths::config_dir().join("settings-page.tmp")
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // SAFETY: called before any window exists.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    if args.iter().any(|a| a == "--uninstall") {
        return uninstall::run(&args);
    }
    if let Some(i) = args.iter().position(|a| a == "--screenshots") {
        let dir = args.get(i + 1).map_or_else(|| PathBuf::from("screenshots"), PathBuf::from);
        if let Err(e) = shots::run(&dir, args.iter().any(|a| a == "--live")) {
            eprintln!("{e}");
        }
        return;
    }
    let page = requested_page();
    // One window: a second start brings the first to the front on the asked page.
    let Ok(Some(_instance)) = SingleInstance::acquire(SETTINGS_MUTEX) else {
        let _ = std::fs::write(page_file(), page.unwrap_or_default());
        // SAFETY: lets the running window take the foreground.
        unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
        }
        Event::signal(SETTINGS_SHOW);
        return;
    };

    let mut p = Panel::new(appearance::load());
    if let Some((page, tab)) = page.as_deref().and_then(Page::named) {
        p.go(page, tab);
    }
    actions::refresh_settings(&mut p);
    actions::refresh_history(&mut p);
    p.other = data::other_apps(false);
    let p = Rc::new(RefCell::new(p));
    let Ok(h) = open(p.clone()) else { return };
    actions::watch_status(h);
    listen(h);
    // SAFETY: a timer on our own window.
    unsafe {
        SetTimer(Some(h), TICK, 2000, None);
    }
    pump();
}

/// The window, centred on the screen the mouse is on.
pub fn open(p: Rc<RefCell<Panel>>) -> windows::core::Result<HWND> {
    // SAFETY: plain queries.
    let (info, k) = win::monitor_info(unsafe { MonitorFromPoint(win::cursor(), MONITOR_DEFAULTTONEAREST) });
    let a = info.rcWork;
    let (w, h) = (((1080.0 * k) as i32).min(a.right - a.left), ((760.0 * k) as i32).min(a.bottom - a.top));
    let (x, y) = ((a.left + a.right - w) / 2, (a.top + a.bottom - h) / 2);
    let rect = RECT { left: x, top: y, right: x + w, bottom: y + h };
    let theme = p.borrow().theme;
    let hwnd = win::create(p, w!("Link Router"), WINDOW_EX_STYLE(0), WS_OVERLAPPEDWINDOW, rect)?;
    win::dress(hwnd, &theme, Corners::Round, false);
    // SAFETY: our own new window.
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
    win::redraw(hwnd);
    Ok(hwnd)
}

/// Runs the window until it closes.
pub fn pump() {
    let (mut m, mut t) = (MSG::default(), MSG::default());
    // SAFETY: the usual message loop.
    unsafe {
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
            // Timers wait while there is painting to do, and an animation always has some.
            while m.message == WM_PAINT && PeekMessageW(&mut t, None, WM_TIMER, WM_TIMER, PM_REMOVE).as_bool() {
                DispatchMessageW(&t);
            }
        }
    }
}

/// Another start, or an install or uninstall, can ask this window to show or to close.
fn listen(h: HWND) {
    let target = h.0 as isize;
    let post = move |m: u32| {
        // SAFETY: posting to a window handle is safe even after it closed.
        unsafe { PostMessageW(Some(HWND(target as _)), m, WPARAM(0), LPARAM(0)) }.is_ok()
    };
    if let Ok(quit) = Event::create(SETTINGS_QUIT) {
        std::thread::spawn(move || {
            quit.wait_forever();
            post(WM_CLOSE);
        });
    }
    if let Ok(show) = Event::create(SETTINGS_SHOW) {
        std::thread::spawn(move || {
            loop {
                show.wait_forever();
                if !post(SHOW) {
                    return;
                }
            }
        });
    }
}
