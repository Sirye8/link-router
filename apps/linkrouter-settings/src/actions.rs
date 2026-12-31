//! What the pages ask for. Each runs after the frame that asked, with the
//! whole panel to itself.

use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

use linkrouter_core::choices::{Clicks, Scope};
use linkrouter_core::ipc::{Request, Response, Source};
use linkrouter_core::state::{PauseChoice, unix_now};
use linkrouter_core::{Context, config, edit};
use linkrouter_ui::ui::hash;
use linkrouter_ui::win;
use linkrouter_windows::signals::{ENGINE_QUIT, Event};
use linkrouter_windows::{dispatch, input, launch, paths, register, setup};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::appearance::{self, Appearance};
use crate::data::{self, Draft, Simulation};
use crate::panel::{Page, Panel};

pub enum Act {
    Go(Page, usize),
    Pause(&'static str),
    Resume,
    OpenCopied,
    OpenLast,
    StartEngine,
    SetApp(String, bool),
    SetCategory(String, String, bool),
    Rescan,
    NewRuleForScheme(String),
    SetRule(usize, bool),
    MoveRule(usize, usize),
    DuplicateRule(usize),
    DeleteRule(usize),
    EditRule(usize),
    NewRule,
    DraftToAdvanced,
    SaveDraft,
    Simulate,
    SimOpen,
    Search,
    ClearHistory,
    OpenHistory(i64),
    RuleFromHistory(i64),
    SetStartup(bool),
    SetSetting(&'static str, String),
    SetFlag(&'static str, bool),
    /// For good, or with a pause length such as "1h". No clicks takes the choice back.
    Choose(Scope, Option<Clicks>, Option<&'static str>),
    SetFallback(usize),
    OpenDefaultApps,
    SetRouting(bool),
    ExitRouter,
    Copy(String),
    OpenPath(String),
    TestBrowser,
    Look(Box<Appearance>),
    ExportDiagnostics,
    ClearCache,
    ResetConfig,
    Uninstall,
}

fn ask(request: Request) -> Result<String, String> {
    match dispatch::ask(request).map_err(|e| e.describe())? {
        Response::Done { message } => Ok(message),
        Response::Error { message } => Err(message),
        other => Err(format!("Unexpected answer from the engine: {other:?}")),
    }
}

fn engine_exe() -> std::path::PathBuf {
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

pub fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

pub fn refresh_settings(p: &mut Panel) {
    p.settings = data::load_settings(&paths::config_file(), &setup::catalog());
}

pub fn refresh_status(p: &mut Panel) {
    p.status = data::load_status();
}

pub fn refresh_history(p: &mut Panel) {
    p.history = data::load_history(&p.search);
}

/// Applies an edit to config.toml. The engine notices the new file and reloads.
fn change(p: &mut Panel, done: &str, f: impl FnOnce(&str) -> Result<String, String>) -> bool {
    let path = paths::config_file();
    let result = std::fs::read_to_string(&path)
        .map_err(|e| format!("Cannot read {}: {e}", path.display()))
        .and_then(|text| f(&text))
        .and_then(|new| config::save_config_text(&path, &new));
    let ok = result.is_ok();
    p.report(result.map(|()| done.to_owned()));
    refresh_settings(p);
    ok
}

fn open_editor(p: &mut Panel, d: Draft) {
    p.go(Page::Rules, 0);
    p.draft = Some(d);
    p.mem.start(hash("editor"), 0.0);
}

fn browsers() -> Vec<String> {
    config::load_config(&paths::config_file()).map(|c| data::browser_ids(&c)).unwrap_or_default()
}

fn simulate(p: &mut Panel) {
    let url = p.sim_url.trim().to_owned();
    if url.is_empty() {
        p.sim = Simulation::default();
        return;
    }
    p.sim = match setup::load_router(&paths::config_file()).and_then(|r| r.route(&url, Context { private: true, ..Context::default() })) {
        Ok(d) => Simulation {
            summary: d.reason(),
            destination: data::destination_text(&d),
            matches: d.matches.iter().enumerate().map(|(i, m)| (m.name.clone(), m.tier.to_string(), d.winner == Some(i))).collect(),
        },
        Err(e) => Simulation { summary: e, ..Default::default() },
    };
}

pub fn run_all(p: &mut Panel, h: HWND) {
    for act in std::mem::take(&mut p.acts) {
        run(p, act, h);
    }
}

fn run(p: &mut Panel, act: Act, h: HWND) {
    match act {
        Act::Go(page, tab) => p.go(page, tab),
        Act::Pause(choice) => {
            let until = PauseChoice::parse(choice).map(|c| c.until(unix_now(), input::local_offset_secs()));
            let r = ask(Request::Pause { until });
            p.report(r);
            refresh_status(p);
        }
        Act::Resume => {
            let r = ask(Request::Pause { until: None });
            p.report(r);
            refresh_status(p);
        }
        Act::OpenCopied => {
            let r = input::clipboard_text()
                .map_err(|e| format!("The {e}."))
                .and_then(|t| linkrouter_core::router::first_link(&t).ok_or_else(|| "The clipboard has no web link.".to_owned()))
                .and_then(|l| dispatch::open_link(&l, Context::default(), Source::Clipboard).map(|o| o.text));
            p.report(r);
        }
        Act::OpenLast => {
            let r = dispatch::ask_and_launch(Request::LastLink);
            p.report(r);
        }
        Act::StartEngine => {
            let r = linkrouter_windows::client::spawn_engine(&[]).map(|()| "Starting Link Router\u{2026}".to_owned());
            p.report(r);
        }
        Act::SetApp(id, on) => {
            change(p, if on { "Turned on." } else { "Turned off." }, |t| edit::set_app_enabled(t, &id, None, on));
        }
        Act::SetCategory(id, cat, on) => {
            change(p, if on { "Turned on." } else { "Turned off." }, |t| edit::set_app_enabled(t, &id, Some(&cat), on));
        }
        Act::Rescan => {
            p.other = data::other_apps(true);
            refresh_settings(p);
            p.say("Scanned for apps.", false);
        }
        Act::NewRuleForScheme(scheme) => {
            open_editor(p, Draft { open_kind: 0, open_value: format!("{scheme}://"), ..data::empty_draft() });
        }
        Act::SetRule(i, on) => {
            change(p, if on { "Rule turned on." } else { "Rule turned off." }, |t| edit::set_rule_enabled(t, i, on));
        }
        Act::MoveRule(from, to) => {
            if from != to {
                change(p, "Order saved.", |t| edit::move_rule(t, from, to));
            }
        }
        Act::DuplicateRule(i) => {
            change(p, "Rule copied.", |t| edit::duplicate_rule(t, i));
        }
        Act::DeleteRule(i) => {
            change(p, "Rule deleted. The previous file is in Backups.", |t| edit::delete_rule(t, i));
        }
        Act::EditRule(i) => {
            let text = std::fs::read_to_string(paths::config_file()).unwrap_or_default();
            let Ok(cfg) = config::parse_config(&text) else { return };
            let Some(rule) = cfg.rules.get(i) else { return };
            let mut d = data::draft_from_rule(rule, &data::browser_ids(&cfg)).unwrap_or_else(data::empty_draft);
            d.index = Some(i);
            if d.advanced {
                d.toml = edit::rule_text(&text, i).unwrap_or_default();
            }
            open_editor(p, d);
        }
        Act::NewRule => open_editor(p, data::empty_draft()),
        Act::DraftToAdvanced => {
            if let Some(d) = &mut p.draft {
                d.toml = data::draft_toml(d, &browsers()).unwrap_or_default();
                d.advanced = true;
            }
        }
        Act::SaveDraft => {
            let Some(d) = p.draft.clone() else { return };
            let body = if d.advanced { Ok(d.toml.clone()) } else { data::draft_toml(&d, &browsers()) };
            let path = paths::config_file();
            let result = body.and_then(|body| {
                let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
                let new = edit::put_rule(&text, d.index, &body)?;
                config::save_config_text(&path, &new)
            });
            match result {
                Ok(()) => {
                    p.draft = None;
                    p.say(if d.index.is_some() { "Rule saved." } else { "Rule added at the top." }, false);
                    refresh_settings(p);
                }
                Err(e) => {
                    if let Some(d) = &mut p.draft {
                        d.error = e;
                    }
                }
            }
        }
        Act::Simulate => simulate(p),
        Act::SimOpen => {
            let r = dispatch::open_link(p.sim_url.trim(), Context::default(), Source::CommandLine).map(|o| o.text);
            p.report(r);
        }
        Act::Search => refresh_history(p),
        Act::ClearHistory => {
            let r = ask(Request::ClearHistory);
            p.report(r);
            refresh_history(p);
        }
        Act::OpenHistory(id) => {
            let r = dispatch::ask_and_launch(Request::OpenFromHistory { id });
            p.report(r);
        }
        Act::RuleFromHistory(id) => {
            let Some(e) = p.history.entries.iter().find(|e| e.id == id) else { return };
            let host = url::Url::parse(&e.link).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_else(|| e.link.clone());
            open_editor(p, Draft { name: format!("Links on {host}"), match_kind: 0, match_value: host, ..data::empty_draft() });
        }
        Act::SetStartup(on) => {
            let r = register::set_startup(on.then(engine_exe).as_deref())
                .map(|()| if on { "Starts with Windows." } else { "No longer starts with Windows." }.to_owned());
            p.report(r);
            refresh_settings(p);
        }
        Act::SetSetting(key, value) => match data::setting_value(key, &value) {
            Ok(v) => {
                change(p, "Saved.", |t| config::edit_settings(t, &[(key, v)]));
            }
            Err(e) => p.say(e, true),
        },
        Act::SetFlag(key, on) => {
            change(p, "Saved.", |t| config::edit_settings(t, &[(key, toml_edit::Value::from(on))]));
        }
        Act::Choose(scope, clicks, length) => {
            let r = scope.checked().and_then(|scope| {
                let until = length.and_then(PauseChoice::parse).map(|c| c.until(unix_now(), input::local_offset_secs()));
                match ask(Request::SetChoice { scope: scope.clone(), clicks, until }) {
                    // Without the engine, only a choice for good can be saved.
                    Err(_) if until.is_none() && !p.status.engine_running => {
                        let path = paths::config_file();
                        let text = std::fs::read_to_string(&path).map_err(|e| format!("Cannot read {}: {e}", path.display()))?;
                        edit::set_browser_choice(&text, &scope, clicks).and_then(|new| config::save_config_text(&path, &new))
                    }
                    other => other.map(drop),
                }
            });
            p.report(r.map(|()| if clicks.is_some() { "Saved." } else { "Removed." }.to_owned()));
            refresh_settings(p);
            refresh_status(p);
        }
        Act::SetFallback(i) => {
            if let Some(id) = browsers().get(i).cloned() {
                change(p, "Fallback browser saved.", |t| edit::set_top(t, "fallback_browser", id.as_str().into()));
            }
        }
        Act::OpenDefaultApps => {
            let r = launch::shell_open(&register::default_apps_page()).map(|()| "Choose Link Router for HTTP and HTTPS.".to_owned());
            p.report(r);
        }
        Act::SetRouting(on) => {
            let r = ask(Request::SetRouting { enabled: on });
            p.report(r);
            refresh_status(p);
        }
        Act::ExitRouter => {
            let _ = ask(Request::SetRouting { enabled: false });
            Event::signal(ENGINE_QUIT);
            p.say("Link Router has stopped. Links open in the browser until you start it again.", false);
        }
        Act::Copy(text) => {
            let r = input::set_clipboard_text(&text).map(|()| "Copied.".to_owned());
            p.report(r);
        }
        Act::OpenPath(path) => {
            if let Err(e) = open_path(&path) {
                p.say(e, true);
            }
        }
        Act::TestBrowser => {
            refresh_status(p);
            let r = match dispatch::ask(Request::BrowserState) {
                Ok(Response::BrowserState(s)) => Ok(format!(
                    "The engine answers. The extension is sent {} and routing is {}.",
                    s.sites.map_or("every site".into(), |l| format!("{} site(s)", l.len())),
                    if s.routing_on { "on" } else { "off" }
                )),
                Ok(other) => Err(format!("Unexpected answer: {other:?}")),
                Err(e) => Err(e.describe()),
            };
            p.report(r);
        }
        Act::Look(a) => {
            p.look = *a;
            appearance::save(&p.look);
            p.retheme(h);
        }
        Act::ExportDiagnostics => {
            let r = data::write_diagnostics();
            p.report(r);
        }
        Act::ClearCache => {
            let _ = std::fs::remove_file(linkrouter_windows::discovery::cache_path());
            p.other = data::other_apps(true);
            p.say("Caches cleared.", false);
        }
        Act::Uninstall => match std::env::current_exe().map(|exe| std::process::Command::new(exe).arg("--uninstall").spawn()) {
            // SAFETY: closes our own window; the remove window takes over.
            Ok(Ok(_)) => unsafe {
                let _ = PostMessageW(Some(h), WM_CLOSE, Default::default(), Default::default());
            },
            _ => p.say("The remove window could not be opened.", true),
        },
        Act::ResetConfig => {
            let found = linkrouter_windows::browsers::installed();
            let r = match linkrouter_windows::browsers::preferred(&found) {
                Some(fallback) => config::save_config_text(&paths::config_file(), &config::default_config_text(&found, &fallback.id))
                    .map(|()| "A fresh configuration was written. The old one is in Backups.".to_owned()),
                None => Err("No browser was found, so the configuration was not reset.".into()),
            };
            p.report(r);
            refresh_settings(p);
        }
    }
}

// ---- keeping the window current ----

thread_local!(static TICKS: std::cell::Cell<(u32, Option<SystemTime>)> = const { std::cell::Cell::new((0, None)) });

/// Every two seconds: the configuration when its file changed, and the
/// history every ten.
/// Returns whether anything shown changed.
pub fn tick(p: &mut Panel) -> bool {
    let (n, last) = TICKS.get();
    let now = modified(&paths::config_file());
    let mut changed = false;
    if now != last {
        refresh_settings(p);
        changed = true;
    }
    if n % 5 == 4 {
        let old = std::mem::take(&mut p.history);
        refresh_history(p);
        changed |= p.history != old;
    }
    TICKS.set((n + 1, now));
    changed
}

/// The engine's status, fetched off this thread so a slow answer never stalls the window.
static STATUS: Mutex<Option<data::Status>> = Mutex::new(None);

pub fn watch_status(h: HWND) {
    let target = h.0 as isize;
    std::thread::spawn(move || {
        let mut last = data::Status::default();
        for n in 0u32.. {
            // The browser checks read files, so they run every 30 seconds.
            let s = if n % 15 == 0 { data::load_status() } else { data::quick_status(&last) };
            last = s.clone();
            if let Ok(mut slot) = STATUS.lock() {
                *slot = Some(s);
            }
            // SAFETY: posting to a window handle is safe even after it closed.
            if unsafe { PostMessageW(Some(HWND(target as _)), crate::STATUS, Default::default(), Default::default()) }.is_err() {
                return;
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
}

/// Returns whether the status changed.
pub fn take_status(p: &mut Panel) -> bool {
    match STATUS.lock().ok().and_then(|mut s| s.take()) {
        Some(s) if s != p.status => {
            p.status = s;
            true
        }
        _ => false,
    }
}

/// A second start asked for this window, maybe on another page.
pub fn show(p: &mut Panel, h: HWND) {
    let page = std::fs::read_to_string(crate::page_file()).unwrap_or_default();
    let _ = std::fs::remove_file(crate::page_file());
    if let Some((page, tab)) = Page::named(&page) {
        p.go(page, tab);
    }
    // SAFETY: a window of this thread.
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = ShowWindow(h, SW_SHOW);
        let _ = SetForegroundWindow(h);
    }
    win::redraw(h);
}
