//! `linkrouter-settings`: the Settings window. It edits `config.toml`, which
//! the engine reloads on its own, and asks the engine for status and history.
//! It never routes links itself.

#![windows_subsystem = "windows"]

mod appearance;
mod shots;
mod view;

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use linkrouter_core::ipc::{Request, Response, Source};
use linkrouter_core::state::{PauseChoice, unix_now};
use linkrouter_core::{Context, config, edit};
use linkrouter_windows::signals::{ENGINE_QUIT, Event, SETTINGS_MUTEX, SETTINGS_QUIT, SETTINGS_SHOW, SingleInstance};
use linkrouter_windows::{dispatch, input, launch, paths, register, setup};
use slint::{ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};

slint::include_modules!();

struct Ctx {
    ui: slint::Weak<MainWindow>,
    path: PathBuf,
    appearance: RefCell<appearance::Appearance>,
    search: RefCell<String>,
    toast_timer: Timer,
}

fn page_number(name: &str) -> Option<(i32, i32)> {
    Some(match name {
        "home" => (0, 0),
        "apps" => (1, 0),
        "catalog" => (1, 1),
        "rules" => (2, 0),
        "simulator" => (2, 1),
        "activity" => (3, 0),
        "settings" | "general" => (4, 0),
        "brave" | "browser" => (4, 1),
        "appearance" => (4, 2),
        "advanced" => (4, 3),
        "about" | "updates" => (4, 4),
        _ => return None,
    })
}

fn requested_page() -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    args.iter().position(|a| a == "--page").and_then(|i| args.get(i + 1).cloned())
}

fn page_file() -> PathBuf {
    paths::config_dir().join("settings-page.tmp")
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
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
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow(u32::MAX) };
        Event::signal(SETTINGS_SHOW);
        return;
    };
    let ui = MainWindow::new().expect("the window could not be created");
    let ctx = Rc::new(Ctx {
        ui: ui.as_weak(),
        path: paths::config_file(),
        appearance: RefCell::new(appearance::load()),
        search: RefCell::new(String::new()),
        toast_timer: Timer::default(),
    });
    let b = ui.global::<Backend>();
    b.set_version(linkrouter_core::ipc::VERSION.into());
    if let Some((p, tab)) = page.as_deref().and_then(page_number) {
        go(&ui, p, tab);
    }
    apply_appearance(&ctx);
    connect(&ctx);
    refresh_config(&ctx);
    refresh_status(&ctx);
    refresh_history(&ctx);
    refresh_other_apps(&ctx, false);

    // Status every two seconds; the configuration when the file changes.
    let status_timer = Timer::default();
    let c = Rc::clone(&ctx);
    let mut last_modified = modified(&ctx.path);
    let mut ticks = 0u32;
    status_timer.start(TimerMode::Repeated, Duration::from_secs(2), move || {
        refresh_status(&c);
        let m = modified(&c.path);
        if m != last_modified {
            last_modified = m;
            refresh_config(&c);
        }
        ticks += 1;
        if ticks.is_multiple_of(5) {
            refresh_history(&c);
            apply_appearance(&c);
        }
    });

    listen_for_show(ui.as_weak());
    ui.show().expect("the window could not be shown");
    style_title_bar(&ui, ctx.appearance.borrow().theme);
    slint::run_event_loop().expect("the window stopped unexpectedly");
}

fn go(ui: &MainWindow, page: i32, tab: i32) {
    let b = ui.global::<Backend>();
    b.set_page(page);
    match page {
        1 => b.set_apps_tab(tab),
        2 => b.set_rules_tab(tab),
        4 => b.set_settings_tab(tab),
        _ => {}
    }
}

fn listen_for_show(ui: slint::Weak<MainWindow>) {
    if let Ok(quit) = Event::create(SETTINGS_QUIT) {
        std::thread::spawn(move || {
            quit.wait_forever();
            let _ = slint::invoke_from_event_loop(|| {
                let _ = slint::quit_event_loop();
            });
        });
    }
    let Ok(event) = Event::create(SETTINGS_SHOW) else { return };
    std::thread::spawn(move || {
        loop {
            event.wait_forever();
            let page = std::fs::read_to_string(page_file()).unwrap_or_default();
            let _ = std::fs::remove_file(page_file());
            let ui = ui.clone();
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ui.upgrade() else { return };
                if let Some((p, tab)) = page_number(page.trim()) {
                    go(&ui, p, tab);
                }
                ui.window().set_minimized(false);
                let _ = ui.show();
                if let Some(hwnd) = hwnd(&ui) {
                    // SAFETY: a valid window handle of this process.
                    unsafe { windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd) };
                }
            });
        }
    });
}

fn hwnd(ui: &MainWindow) -> Option<windows_sys::Win32::Foundation::HWND> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match ui.window().window_handle().window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get() as _),
        _ => None,
    }
}

/// A dark title bar for the dark themes.
fn style_title_bar(ui: &MainWindow, theme: i32) {
    let Some(hwnd) = hwnd(ui) else { return };
    let dark: i32 = match theme {
        1 => 0,
        2 | 3 => 1,
        _ => i32::from(!appearance::system_light()),
    };
    // SAFETY: DWMWA_USE_IMMERSIVE_DARK_MODE (20) takes a BOOL.
    unsafe {
        windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute(hwnd, 20, (&dark as *const i32).cast(), 4);
    }
}

fn modified(path: &Path) -> Option<std::time::SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn apply_appearance(ctx: &Ctx) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    let a = ctx.appearance.borrow().clone();
    let r = appearance::resolve(&a);
    let theme = ui.global::<Theme>();
    theme.set_mode(r.mode);
    theme.set_accent(r.accent);
    theme.set_density(a.density);
    theme.set_animations(r.animations);
    theme.set_high_contrast(r.high_contrast);
    let b = ui.global::<Backend>();
    b.set_theme_choice(a.theme);
    b.set_accent_choice(a.accent);
    if a.accent == 7 {
        b.set_accent_hex(a.hex.clone().into());
    }
    b.set_density_choice(a.density);
    b.set_animation_choice(a.animations);
    b.set_accent_warning(r.warning.into());
}

fn toast(ctx: &Ctx, text: impl Into<SharedString>, bad: bool) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    let b = ui.global::<Backend>();
    b.set_toast(text.into());
    b.set_toast_tone(if bad { 3 } else { 1 });
    let weak = ctx.ui.clone();
    ctx.toast_timer.start(TimerMode::SingleShot, Duration::from_millis(if bad { 6000 } else { 3000 }), move || {
        if let Some(ui) = weak.upgrade() {
            ui.global::<Backend>().set_toast("".into());
        }
    });
}

fn report(ctx: &Ctx, r: Result<String, String>) {
    match r {
        Ok(t) => toast(ctx, t, false),
        Err(e) => toast(ctx, e, true),
    }
}

/// Applies an edit to config.toml. The engine notices the new file and reloads.
fn change(ctx: &Ctx, done: &str, f: impl FnOnce(&str) -> Result<String, String>) -> bool {
    let result = std::fs::read_to_string(&ctx.path)
        .map_err(|e| format!("Cannot read {}: {e}", ctx.path.display()))
        .and_then(|text| f(&text))
        .and_then(|new| config::save_config_text(&ctx.path, &new));
    let ok = result.is_ok();
    report(ctx, result.map(|()| done.to_owned()));
    refresh_config(ctx);
    ok
}

fn ask(request: Request) -> Result<String, String> {
    match dispatch::ask(request).map_err(|e| e.describe())? {
        Response::Done { message } => Ok(message),
        Response::Error { message } => Err(message),
        other => Err(format!("Unexpected answer from the engine: {other:?}")),
    }
}

fn engine_exe() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default().join("linkrouter-engine.exe")
}

fn open_path(target: &str) -> Result<(), String> {
    if target.starts_with("https://") {
        return launch::shell_open(target);
    }
    let p = Path::new(target);
    let mut cmd = std::process::Command::new("explorer.exe");
    if p.is_file() {
        cmd.arg(format!("/select,{}", p.display()));
    } else {
        let _ = std::fs::create_dir_all(p);
        cmd.arg(p);
    }
    cmd.spawn().map(drop).map_err(|e| e.to_string())
}

fn connect(ctx: &Rc<Ctx>) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    let b = ui.global::<Backend>();

    macro_rules! with {
        ($c:ident, $body:expr) => {{
            let $c = Rc::clone(ctx);
            $body
        }};
    }

    // Home
    b.on_pause(with!(c, move |choice| {
        let until = PauseChoice::parse(&choice).map(|p| p.until(unix_now(), input::local_offset_secs()));
        report(&c, ask(Request::Pause { until }));
        refresh_status(&c);
    }));
    b.on_resume(with!(c, move || {
        report(&c, ask(Request::Pause { until: None }));
        refresh_status(&c);
    }));
    b.on_open_copied(with!(c, move || {
        let r = input::clipboard_text()
            .map_err(|e| format!("The {e}."))
            .and_then(|t| linkrouter_core::router::first_link(&t).ok_or_else(|| "The clipboard has no web link.".to_owned()))
            .and_then(|l| dispatch::open_link(&l, Context::default(), Source::Clipboard).map(|o| o.text));
        report(&c, r);
    }));
    b.on_open_last(with!(c, move || report(&c, dispatch::ask_and_launch(Request::LastLink))));
    b.on_start_engine(with!(c, move || {
        let r = linkrouter_windows::client::spawn_engine(&[]).map(|()| "Starting Link Router\u{2026}".to_owned());
        report(&c, r);
    }));

    // Apps
    b.on_set_app(with!(c, move |id, on| {
        change(&c, if on { "Turned on." } else { "Turned off." }, |t| edit::set_app_enabled(t, &id, None, on));
    }));
    b.on_set_category(with!(c, move |id, cat, on| {
        change(&c, if on { "Turned on." } else { "Turned off." }, |t| edit::set_app_enabled(t, &id, Some(&cat), on));
    }));
    b.on_rescan_apps(with!(c, move || {
        refresh_other_apps(&c, true);
        refresh_config(&c);
        toast(&c, "Scanned for apps.", false);
    }));
    b.on_new_rule_for_scheme(with!(c, move |scheme| {
        let mut d = view::empty_draft();
        d.open_kind = 0;
        d.open_value = format!("{scheme}://").into();
        open_editor(&c, d);
    }));

    // Rules
    b.on_set_rule(with!(c, move |i, on| {
        change(&c, if on { "Rule turned on." } else { "Rule turned off." }, |t| edit::set_rule_enabled(t, i as usize, on));
    }));
    b.on_move_rule(with!(c, move |from, to| {
        if from >= 0 && to >= 0 && from != to {
            change(&c, "Order saved.", |t| edit::move_rule(t, from as usize, to as usize));
        }
    }));
    b.on_duplicate_rule(with!(c, move |i| {
        change(&c, "Rule copied.", |t| edit::duplicate_rule(t, i as usize));
    }));
    b.on_delete_rule(with!(c, move |i| {
        change(&c, "Rule deleted. The previous file is in Backups.", |t| edit::delete_rule(t, i as usize));
    }));
    b.on_edit_rule(with!(c, move |i| {
        let text = std::fs::read_to_string(&c.path).unwrap_or_default();
        let Ok(cfg) = config::parse_config(&text) else { return };
        let Some(rule) = cfg.rules.get(i as usize) else { return };
        let browsers = view::browser_ids(&cfg);
        let mut d = view::draft_from_rule(rule, &browsers).unwrap_or_else(view::empty_draft);
        d.index = i;
        if d.advanced {
            d.toml = edit::rule_text(&text, i as usize).unwrap_or_default().into();
        }
        open_editor(&c, d);
    }));
    b.on_new_rule(with!(c, move || open_editor(&c, view::empty_draft())));
    b.on_draft_to_advanced(with!(c, move |d| {
        let Some(ui) = c.ui.upgrade() else { return };
        let cfg = config::load_config(&c.path).ok();
        let browsers = cfg.as_ref().map(view::browser_ids).unwrap_or_default();
        let mut d2 = d.clone();
        d2.toml = view::draft_toml(&d, &browsers).unwrap_or_default().into();
        d2.advanced = true;
        ui.global::<Backend>().set_draft(d2);
    }));
    b.on_save_draft(with!(c, move |d| {
        let Some(ui) = c.ui.upgrade() else { return };
        let cfg = config::load_config(&c.path).ok();
        let browsers = cfg.as_ref().map(view::browser_ids).unwrap_or_default();
        let body = if d.advanced { Ok(d.toml.to_string()) } else { view::draft_toml(&d, &browsers) };
        let index = (d.index >= 0).then_some(d.index as usize);
        let result = body.and_then(|body| {
            let text = std::fs::read_to_string(&c.path).map_err(|e| e.to_string())?;
            let new = edit::put_rule(&text, index, &body)?;
            config::save_config_text(&c.path, &new)
        });
        match result {
            Ok(()) => {
                ui.global::<Backend>().set_editing(false);
                toast(&c, if index.is_some() { "Rule saved." } else { "Rule added at the top." }, false);
                refresh_config(&c);
            }
            Err(e) => {
                let mut d2 = d.clone();
                d2.error = e.into();
                ui.global::<Backend>().set_draft(d2);
            }
        }
    }));
    b.on_simulate(with!(c, move |url| simulate(&c, &url)));
    b.on_sim_open(with!(c, move |url| {
        report(&c, dispatch::open_link(&url, Context::default(), Source::CommandLine).map(|o| o.text));
    }));

    // Activity
    b.on_search_history(with!(c, move |s| {
        *c.search.borrow_mut() = s.to_string();
        refresh_history(&c);
    }));
    b.on_clear_history(with!(c, move || {
        report(&c, ask(Request::ClearHistory));
        refresh_history(&c);
    }));
    b.on_open_history(with!(c, move |id| report(&c, dispatch::ask_and_launch(Request::OpenFromHistory { id: i64::from(id) }))));
    b.on_rule_from_history(with!(c, move |id| {
        let Some(ui) = c.ui.upgrade() else { return };
        let item = ui.global::<Backend>().get_history().iter().find(|h| h.id == id);
        let Some(item) = item else { return };
        let host = url::Url::parse(&item.link).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_else(|| item.link.to_string());
        let mut d = view::empty_draft();
        d.name = format!("Links on {host}").into();
        d.match_kind = 0;
        d.match_value = host.into();
        open_editor(&c, d);
    }));

    // Settings
    b.on_set_startup(with!(c, move |on| {
        let r = register::set_startup(on.then(engine_exe).as_deref())
            .map(|()| if on { "Starts with Windows." } else { "No longer starts with Windows." }.to_owned());
        report(&c, r);
        refresh_config(&c);
    }));
    b.on_set_setting(with!(c, move |key, value| {
        let v = view::setting_value(&key, &value);
        match v {
            Ok(v) => {
                change(&c, "Saved.", |t| config::edit_settings(t, &[(&key, v)]));
            }
            Err(e) => toast(&c, e, true),
        }
    }));
    b.on_set_flag(with!(c, move |key, on| {
        change(&c, "Saved.", |t| config::edit_settings(t, &[(&key, toml_edit::Value::from(on))]));
    }));
    b.on_set_fallback(with!(c, move |i| {
        let Ok(cfg) = config::load_config(&c.path) else { return };
        if let Some(id) = view::browser_ids(&cfg).get(i as usize) {
            change(&c, "Fallback browser saved.", |t| edit::set_top(t, "fallback_browser", id.as_str().into()));
        }
    }));
    b.on_open_default_apps(with!(c, move || report(
        &c,
        launch::shell_open(&register::default_apps_page()).map(|()| "Choose Link Router for HTTP and HTTPS.".to_owned())
    )));
    b.on_set_routing(with!(c, move |on| {
        report(&c, ask(Request::SetRouting { enabled: on }));
        refresh_status(&c);
    }));
    b.on_exit_router(with!(c, move || {
        let _ = ask(Request::SetRouting { enabled: false });
        Event::signal(ENGINE_QUIT);
        toast(&c, "Link Router has stopped. Links open in the browser until you start it again.", false);
    }));
    b.on_copy_text(with!(c, move |t| report(&c, input::set_clipboard_text(&t).map(|()| "Copied.".to_owned()))));
    b.on_open_path(with!(c, move |p| {
        if let Err(e) = open_path(&p) {
            toast(&c, e, true);
        }
    }));
    b.on_test_brave(with!(c, move || {
        refresh_status(&c);
        let r = match dispatch::ask(Request::BrowserState) {
            Ok(Response::BrowserState(s)) => Ok(format!(
                "The engine answers. The extension is sent {} and routing is {}.",
                s.sites.map_or("every site".into(), |l| format!("{} site(s)", l.len())),
                if s.routing_on { "on" } else { "off" }
            )),
            Ok(other) => Err(format!("Unexpected answer: {other:?}")),
            Err(e) => Err(e.describe()),
        };
        report(&c, r);
    }));
    b.on_appearance_changed(with!(c, move || {
        let Some(ui) = c.ui.upgrade() else { return };
        let b = ui.global::<Backend>();
        let a = appearance::Appearance {
            theme: b.get_theme_choice(),
            accent: b.get_accent_choice(),
            hex: b.get_accent_hex().to_string(),
            density: b.get_density_choice(),
            animations: b.get_animation_choice(),
        };
        appearance::save(&a);
        *c.appearance.borrow_mut() = a.clone();
        apply_appearance(&c);
        style_title_bar(&ui, a.theme);
    }));
    b.on_export_diagnostics(with!(c, move || report(&c, view::write_diagnostics())));
    b.on_clear_cache(with!(c, move || {
        let _ = std::fs::remove_file(linkrouter_windows::discovery::cache_path());
        refresh_other_apps(&c, true);
        toast(&c, "Caches cleared.", false);
    }));
    b.on_reset_config(with!(c, move || {
        let found = linkrouter_windows::browsers::installed();
        let r = match linkrouter_windows::browsers::preferred(&found) {
            Some(fallback) => config::save_config_text(&c.path, &config::default_config_text(&found, &fallback.id))
                .map(|()| "A fresh configuration was written. The old one is in Backups.".to_owned()),
            None => Err("No browser was found, so the configuration was not reset.".into()),
        };
        report(&c, r);
        refresh_config(&c);
    }));
}

fn open_editor(ctx: &Ctx, d: RuleDraft) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    let b = ui.global::<Backend>();
    b.set_editing(false);
    b.set_draft(d);
    b.set_page(2);
    b.set_rules_tab(0);
    b.set_editing(true);
}

fn simulate(ctx: &Ctx, url: &str) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    let b = ui.global::<Backend>();
    let result = setup::load_router(&ctx.path).and_then(|r| r.route(url, Context { private: true, ..Context::default() }));
    match result {
        Ok(d) => {
            b.set_sim_summary(d.reason().into());
            b.set_sim_destination(view::destination_text(&d).into());
            let items: Vec<MatchItem> = d
                .matches
                .iter()
                .enumerate()
                .map(|(i, m)| MatchItem { name: m.name.clone().into(), tier: m.tier.to_string().into(), winner: d.winner == Some(i) })
                .collect();
            b.set_sim_matches(ModelRc::new(VecModel::from(items)));
        }
        Err(e) => {
            b.set_sim_summary(e.into());
            b.set_sim_destination("".into());
            b.set_sim_matches(ModelRc::default());
        }
    }
}

fn refresh_config(ctx: &Ctx) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    view::fill_config(&ui, &ctx.path, &setup::catalog());
}

fn refresh_status(ctx: &Ctx) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    view::fill_status(&ui);
}

fn refresh_history(ctx: &Ctx) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    view::fill_history(&ui, &ctx.search.borrow());
}

fn refresh_other_apps(ctx: &Ctx, rescan: bool) {
    let Some(ui) = ctx.ui.upgrade() else { return };
    view::fill_other_apps(&ui, rescan);
}
