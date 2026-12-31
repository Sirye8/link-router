//! The engine's decisions and memory: the loaded rules, pause and Exit
//! state, the double-click and loop guard, short-link resolving, the last
//! link and notice tokens. Everything that can contain a full link stays in
//! memory only.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use linkrouter_core::choices::{Choices, Clicks, Scope, Timed};
use linkrouter_core::guard::{Guard, Verdict};
use linkrouter_core::ipc::{BrowserClicks, BrowserState, EngineStatus, Request, Response, Source, VERSION};
use linkrouter_core::model::{Catalog, Config, GameMode, Notices};
use linkrouter_core::resolve::Resolver;
use linkrouter_core::router::parse_link;
use linkrouter_core::state::{State, unix_now};
use linkrouter_core::{Context, Decision, Outcome, Router};
use linkrouter_windows::setup::{Log, load_with};

use crate::{history, net};

/// How long a resolved short link is remembered. Invitations expire.
const RESOLVE_CACHE: Duration = Duration::from_secs(5 * 60);
/// How long the "Open in browser instead" button works.
const NOTICE_LIFE: Duration = Duration::from_secs(60);

/// Things the window thread shows: notices and the tray state.
#[derive(Debug)]
pub enum UiEvent {
    /// A notice with an "Open in browser instead" button carrying `token`.
    Sent { app: String, token: String },
    /// A notice without buttons.
    Info { title: String, text: String },
    /// Pause, routing or problems changed; redraw the tray.
    Refresh,
}

/// Delivers an event to the window thread.
pub type UiSink = Box<dyn Fn(UiEvent) + Send>;

pub struct Loaded {
    pub config: Config,
    pub router: Router,
    pub catalog: Catalog,
    resolvers: HashMap<String, Resolver>,
}

/// The most links kept during one game; later ones are not kept.
const MAX_HELD: usize = 20;

/// How long a `WatchBrowserState` waits before answering anyway.
const WATCH_LIMIT: Duration = Duration::from_secs(25);
/// How many full links are kept in memory for "Open in browser" in history.
const HISTORY_LINKS: usize = 200;
/// After a link was deliberately opened in the browser, its site is not offered an app for this long.
const QUIET: Duration = Duration::from_secs(60);
/// How many recent links the status keeps.
const RECENT: usize = 8;

struct Pending {
    url: String,
    display: String,
    private: bool,
    source: Source,
    rule: Option<String>,
    app_name: Option<String>,
    category: Option<String>,
    destination: String,
    app: Option<String>,
    notice_key: Option<String>,
    notice: Option<Notices>,
}

/// A link kept while a game is in front, opened when it ends. Memory only.
pub struct Held {
    pub url: String,
    pub ctx: Context,
    pub source: Source,
}

struct Inner {
    recent: std::collections::VecDeque<String>,
    held: Vec<Held>,
    loaded: Option<Arc<Loaded>>,
    config_problem: Option<String>,
    state: State,
    guard: Guard,
    /// Web links handed to an application, and the rule that did it.
    handed_out: HashMap<String, String>,
    last_link: Option<String>,
    pending: HashMap<u64, Pending>,
    notice_tokens: HashMap<String, (String, Instant)>,
    notice_counts: HashMap<String, u32>,
    resolved: HashMap<String, (Result<String, String>, Instant)>,
    /// Hosts of links the user has just sent to the browser.
    quiet: HashMap<String, Instant>,
}

impl Inner {
    fn keep_quiet(&mut self, url: &str) {
        self.quiet.retain(|_, at| at.elapsed() < QUIET);
        if let Some(host) = parse_link(url).ok().and_then(|u| u.host_str().map(str::to_owned)) {
            self.quiet.insert(host, Instant::now());
        }
    }
}

pub struct Service {
    inner: Mutex<Inner>,
    next_id: AtomicU64,
    pub log: Log,
    config_path: PathBuf,
    config_dir: PathBuf,
    ui: Mutex<Option<UiSink>>,
    generation: Mutex<u64>,
    generation_changed: Condvar,
    history: Mutex<Option<history::History>>,
    /// Full links of the latest history entries, in memory only.
    history_links: Mutex<std::collections::VecDeque<(i64, String)>>,
}

impl Service {
    pub fn new(config_path: PathBuf, config_dir: PathBuf, state: State, log: Log) -> Self {
        Self {
            inner: Mutex::new(Inner {
                held: Vec::new(),
                recent: Default::default(),
                loaded: None,
                config_problem: None,
                state,
                guard: Guard::default(),
                handed_out: HashMap::new(),
                last_link: None,
                pending: HashMap::new(),
                notice_tokens: HashMap::new(),
                notice_counts: HashMap::new(),
                resolved: HashMap::new(),
                quiet: HashMap::new(),
            }),
            next_id: AtomicU64::new(1),
            log,
            config_path,
            config_dir,
            ui: Mutex::new(None),
            generation: Mutex::new(1),
            history: Mutex::new(None),
            history_links: Mutex::new(Default::default()),
            generation_changed: Condvar::new(),
        }
    }

    pub fn set_ui(&self, sink: UiSink) {
        *self.ui.lock().unwrap_or_else(|e| e.into_inner()) = Some(sink);
    }

    fn ui(&self, event: UiEvent) {
        if let Some(sink) = self.ui.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            sink(event);
        }
    }

    /// A notice without buttons.
    /// Takes the links kept during a game, oldest first.
    pub fn take_held(&self) -> Vec<Held> {
        std::mem::take(&mut self.lock().held)
    }

    pub fn refresh_ui(&self) {
        self.changed();
    }

    /// Something the extension or the tray shows may have changed.
    fn changed(&self) {
        {
            let mut g = self.generation.lock().unwrap_or_else(|e| e.into_inner());
            *g += 1;
        }
        self.generation_changed.notify_all();
        self.ui(UiEvent::Refresh);
    }

    pub fn browser_state(&self) -> BrowserState {
        let generation = *self.generation.lock().unwrap_or_else(|e| e.into_inner());
        let inner = self.lock();
        let now = unix_now();
        let loaded = inner.loaded.clone();
        let paused_until = inner.state.pause_until.filter(|&t| t > now);
        BrowserState {
            generation,
            routing_on: loaded.is_some() && !inner.state.routing_off && paused_until.is_none(),
            paused_until,
            bypass_key: loaded.as_ref().map_or_else(|| "alt".into(), |l| l.config.settings.bypass_key.clone()),
            sites: loaded.as_ref().map_or(Some(Vec::new()), |l| l.router.candidate_sites()),
            hold: loaded.as_ref().map_or(Some(Vec::new()), |l| Choices::new(&l.config, &inner.state.browser_choices, now).hold(&l.router)),
            browser_clicks: loaded.as_ref().map_or(Clicks::default(), |l| l.config.settings.browser_clicks),
            ask_again_minutes: loaded.as_ref().map_or(30, |l| l.config.settings.ask_again_minutes),
            private_windows: loaded.as_ref().is_some_and(|l| l.config.settings.brave_private_windows),
        }
    }

    fn watch_browser_state(&self, seen: u64) -> BrowserState {
        // A pause or a timed choice may end while waiting. Nothing else announces that.
        let started = unix_now();
        let end = self.lock().state.next_end(started);
        let limit = end.map_or(WATCH_LIMIT, |t| WATCH_LIMIT.min(Duration::from_secs(t - started)));
        let g = self.generation.lock().unwrap_or_else(|e| e.into_inner());
        // Release the lock before browser_state() takes it again.
        drop(self.generation_changed.wait_timeout_while(g, limit, |g| *g == seen));
        if end.is_some_and(|t| t <= unix_now()) {
            self.lock().state.browser_choices.retain(|c| c.until > unix_now());
            self.changed();
        }
        self.browser_state()
    }

    /// Blocks until a link is kept for after a game. Costs nothing while idle.
    pub fn wait_for_held(&self) {
        let mut g = self.generation.lock().unwrap_or_else(|e| e.into_inner());
        while !self.has_held() {
            g = self.generation_changed.wait(g).unwrap_or_else(|e| e.into_inner());
        }
    }

    pub fn has_held(&self) -> bool {
        !self.lock().held.is_empty()
    }

    /// Writes a line to the engine log. Pass redacted text only.
    pub fn note(&self, text: &str) {
        self.log.write(text);
    }

    /// Changes the saved state and writes it to disk.
    pub fn update_state<R>(&self, f: impl FnOnce(&mut State) -> R) -> R {
        let mut inner = self.lock();
        let out = f(&mut inner.state);
        self.save_state(&inner);
        out
    }

    pub fn ui_info(&self, title: &str, text: &str) {
        self.ui(UiEvent::Info { title: title.into(), text: text.into() });
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn loaded(&self) -> Option<Arc<Loaded>> {
        self.lock().loaded.clone()
    }

    /// Loads the configuration. A broken file keeps the last working one.
    pub fn reload(&self) {
        let catalog = linkrouter_windows::setup::catalog();
        match load_with(&self.config_path, &catalog) {
            Ok((config, mut router)) => {
                let resolvers = catalog.resolvers.iter().filter_map(|spec| Resolver::compile(spec).ok().map(|r| (r.id.clone(), r))).collect();
                let mut inner = self.lock();
                router.set_disabled(inner.state.rules_off_after_loop.iter().cloned());
                let mut text = format!("Loaded the configuration: {} active rule(s), catalog {}.", router.rules().len(), catalog.version);
                for w in router.warnings() {
                    text.push_str(&format!("\nWarning: {w}"));
                }
                self.log.write(&text);
                inner.loaded = Some(Arc::new(Loaded { config, router, catalog, resolvers }));
                inner.config_problem = None;
            }
            Err(e) => {
                let mut inner = self.lock();
                let kept = inner.loaded.is_some();
                self.log.write(&if kept {
                    format!("The new configuration has problems, so the last working one stays in use:\n{e}")
                } else {
                    format!("The configuration could not be loaded, so links open in the browser:\n{e}")
                });
                inner.config_problem = Some(e);
            }
        }
        self.changed();
    }

    pub fn status(&self) -> EngineStatus {
        let inner = self.lock();
        let now = unix_now();
        EngineStatus {
            version: VERSION.into(),
            pid: std::process::id(),
            routing_enabled: !inner.state.routing_off,
            paused_until: inner.state.pause_until.filter(|&t| t > now),
            active_rules: inner.loaded.as_ref().map_or(0, |l| l.router.rules().len()),
            config_problem: inner.config_problem.clone(),
            rules_off_after_loop: inner.state.rules_off_after_loop.clone(),
            has_last_link: inner.last_link.is_some(),
            links_waiting: inner.held.len(),
            browser_choices: inner.state.browser_choices.iter().filter(|c| c.until > now).cloned().collect(),
            recent: inner.recent.iter().cloned().collect(),
        }
    }

    fn save_state(&self, inner: &Inner) {
        if let Err(e) = inner.state.save(&self.config_dir) {
            self.log.write(&format!("Could not save state.toml: {e}"));
        }
    }

    /// Answers one request. `reply` may be called more than once, for
    /// example `Working` and then the decision.
    pub fn handle(&self, request: Request, reply: &mut dyn FnMut(Response)) {
        match request {
            Request::Route { url, ctx, source, page } => {
                let answer = self.route(&url, ctx, source, page.as_deref(), reply);
                reply(answer);
            }
            Request::Report { id, ok, used_fallback, text } => self.report(id, ok, used_fallback, &text),
            Request::Status => reply(Response::Status(Box::new(self.status()))),
            Request::Pause { until } => {
                let mut inner = self.lock();
                inner.state.pause_until = until;
                self.save_state(&inner);
                drop(inner);
                self.log.write(match until {
                    Some(_) => "Paused.",
                    None => "Resumed.",
                });
                self.changed();
                reply(Response::Done { message: if until.is_some() { "Paused.".into() } else { "Routing resumed.".into() } });
            }
            Request::SetRouting { enabled } => {
                let mut inner = self.lock();
                inner.state.routing_off = !enabled;
                if enabled {
                    inner.state.gave_up = false;
                    inner.state.restarts.clear();
                }
                self.save_state(&inner);
                drop(inner);
                self.changed();
                reply(Response::Done { message: if enabled { "Routing is on.".into() } else { "Routing is off.".into() } });
            }
            Request::EnableRule { id } => {
                let mut inner = self.lock();
                let before = inner.state.rules_off_after_loop.len();
                inner.state.rules_off_after_loop.retain(|r| r != &id);
                let changed = inner.state.rules_off_after_loop.len() != before;
                self.save_state(&inner);
                drop(inner);
                if changed {
                    self.reload();
                }
                reply(if changed {
                    Response::Done { message: format!("Rule {id} is on again.") }
                } else {
                    Response::Error { message: format!("Rule {id} was not turned off.") }
                });
            }
            Request::BrowserState => reply(Response::BrowserState(self.browser_state())),
            Request::WatchBrowserState { generation } => reply(Response::BrowserState(self.watch_browser_state(generation))),
            Request::Explain { url } => reply(match self.loaded() {
                Some(l) => match l.router.route(&url, Context { private: true, ..Context::default() }) {
                    Ok(d) => {
                        let clicks = self.browser_clicks(&l, &d);
                        Response::Explained { decision: Box::new(d), clicks }
                    }
                    Err(e) => Response::Error { message: e },
                },
                None => Response::Error { message: "The configuration is not loaded.".into() },
            }),
            Request::SetChoice { scope, clicks, until } => reply(match self.set_choice(scope, clicks, until) {
                Ok(message) => Response::Done { message },
                Err(message) => Response::Error { message },
            }),
            Request::SetBrowserClicks { clicks, ask_again_minutes } => reply(match self.set_browser_clicks(clicks, ask_again_minutes) {
                Ok(()) => Response::Done { message: "Saved.".into() },
                Err(message) => Response::Error { message },
            }),
            r @ (Request::History { .. } | Request::ClearHistory | Request::OpenFromHistory { .. }) => reply(self.history_request(r)),
            Request::LastLink => {
                let link = self.lock().last_link.clone();
                reply(match link {
                    Some(url) => self.browser_launch(&url, "Opened the last link in the browser."),
                    None => Response::Error { message: "There is no recent link to open.".into() },
                });
            }
            Request::Undo { token } => {
                let found = self.lock().notice_tokens.remove(&token);
                reply(match found {
                    Some((url, at)) if at.elapsed() < NOTICE_LIFE => self.browser_launch(&url, "Opened in the browser instead."),
                    _ => Response::Error { message: "This notice has expired.".into() },
                });
            }
        }
    }

    /// What a click in a browser does with this link, if a rule matched it.
    fn browser_clicks(&self, loaded: &Loaded, d: &Decision) -> Option<BrowserClicks> {
        let rule = &d.matches[d.winner?];
        let site = parse_link(&d.url).ok()?.host_str()?.to_owned();
        let inner = self.lock();
        let choices = Choices::new(&loaded.config, &inner.state.browser_choices, unix_now());
        Some(BrowserClicks {
            now: choices.find(&site, &rule.key),
            for_site: choices.exact(&Scope::Site(site.clone())),
            for_links: choices.exact(&Scope::Links(rule.key.clone())),
            quiet: inner.quiet.get(&site).is_some_and(|at| at.elapsed() < QUIET),
            key: rule.key.clone(),
            site,
        })
    }

    /// True if a link clicked in a browser should stay there.
    fn stays_in_browser(&self, loaded: &Loaded, d: &Decision, page: Option<&str>) -> bool {
        let Some(c) = self.browser_clicks(loaded, d) else { return false };
        match c.now.clicks {
            Clicks::App => false,
            Clicks::AppFromOtherSites => {
                let app = d.winner.and_then(|i| d.matches[i].app.as_deref());
                page.is_some_and(|p| loaded.router.same_place(app, p, &c.site))
            }
            Clicks::Ask | Clicks::Browser => true,
        }
    }

    fn set_browser_clicks(&self, clicks: Option<Clicks>, ask_again_minutes: Option<u32>) -> Result<(), String> {
        let text = std::fs::read_to_string(&self.config_path).map_err(|e| format!("Cannot read {}: {e}", self.config_path.display()))?;
        linkrouter_core::config::save_config_text(&self.config_path, &linkrouter_core::edit::set_browser_clicks(&text, clicks, ask_again_minutes)?)?;
        self.reload();
        Ok(())
    }

    fn set_choice(&self, scope: Scope, clicks: Option<Clicks>, until: Option<u64>) -> Result<String, String> {
        let scope = scope.checked()?;
        let loaded = self.loaded().ok_or("The configuration is not loaded.")?;
        let now = unix_now();
        if clicks.is_some()
            && let Scope::Links(k) = &scope
            && !loaded.router.rules().iter().any(|r| r.key == *k)
        {
            return Err(format!("There is no kind of link called \"{k}\"."));
        }
        if until.is_some_and(|t| t <= now) {
            return Err("That time has already passed.".into());
        }
        // A choice for good replaces a timed one; a timed one leaves the other in place for afterwards.
        if until.is_none() {
            let text = std::fs::read_to_string(&self.config_path).map_err(|e| format!("Cannot read {}: {e}", self.config_path.display()))?;
            let new = linkrouter_core::edit::set_browser_choice(&text, &scope, clicks)?;
            if new != text {
                linkrouter_core::config::save_config_text(&self.config_path, &new)?;
            }
        }
        self.update_state(|s| {
            s.browser_choices.retain(|c| c.scope != scope && c.until > now);
            if let (Some(clicks), Some(until)) = (clicks, until) {
                s.browser_choices.push(Timed { clicks, until, scope });
            }
        });
        if until.is_none() {
            self.reload();
        } else {
            self.changed();
        }
        Ok("Saved.".into())
    }

    fn record_history(&self, p: &Pending, ok: bool, text: &str) {
        let Some(loaded) = self.loaded() else { return };
        let mode = loaded.config.settings.history.as_str();
        if mode == "off" {
            return;
        }
        let site;
        let link = if mode == "sites" {
            site = parse_link(&p.display).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
            site.as_str()
        } else {
            p.display.as_str()
        };
        let source = format!("{:?}", p.source).to_lowercase();
        let record = history::Record {
            at: unix_now(),
            link,
            source: &source,
            rule: p.rule.as_deref(),
            app: p.app_name.as_deref(),
            category: p.category.as_deref(),
            destination: &p.destination,
            ok,
            detail: text,
        };
        let mut store = self.history.lock().unwrap_or_else(|e| e.into_inner());
        if store.is_none() {
            match history::History::open(&history::path()) {
                Ok(h) => {
                    let _ = h.purge(unix_now(), loaded.config.settings.history_days);
                    *store = Some(h);
                }
                Err(e) => {
                    self.log.write(&format!("History is not available: {e}"));
                    return;
                }
            }
        }
        if let Some(h) = store.as_ref() {
            match h.add(&record) {
                Ok(id) => {
                    let mut links = self.history_links.lock().unwrap_or_else(|e| e.into_inner());
                    links.push_front((id, p.url.clone()));
                    links.truncate(HISTORY_LINKS);
                }
                Err(e) => self.log.write(&format!("Could not add to history: {e}")),
            }
        }
    }

    fn history_request(&self, request: Request) -> Response {
        let days = self.loaded().map_or(30, |l| l.config.settings.history_days);
        let mut store = self.history.lock().unwrap_or_else(|e| e.into_inner());
        if store.is_none() {
            match history::History::open(&history::path()) {
                Ok(h) => {
                    let _ = h.purge(unix_now(), days);
                    *store = Some(h);
                }
                Err(e) => return Response::Error { message: format!("History is not available: {e}") },
            }
        }
        let Some(h) = store.as_ref() else { return Response::Error { message: "History is not available.".into() } };
        match request {
            Request::History { search, limit } => match h.list(&search, limit.min(5000)) {
                Ok(mut entries) => {
                    let links = self.history_links.lock().unwrap_or_else(|e| e.into_inner());
                    for e in &mut entries {
                        e.can_open = links.iter().any(|(id, _)| *id == e.id);
                    }
                    Response::History { entries }
                }
                Err(e) => Response::Error { message: e },
            },
            Request::ClearHistory => {
                self.history_links.lock().unwrap_or_else(|e| e.into_inner()).clear();
                match h.clear() {
                    Ok(()) => Response::Done { message: "History cleared.".into() },
                    Err(e) => Response::Error { message: e },
                }
            }
            Request::OpenFromHistory { id } => {
                drop(store);
                let url = self.history_links.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(i, _)| *i == id).map(|(_, u)| u.clone());
                match url {
                    Some(u) => self.browser_launch(&u, "Opened in the browser."),
                    None => Response::Error { message: "The full link is no longer kept; only the shortened one is in history.".into() },
                }
            }
            _ => Response::Error { message: "Not a history request.".into() },
        }
    }

    fn browser_launch(&self, url: &str, text: &str) -> Response {
        let Some(loaded) = self.loaded() else {
            return Response::Error { message: "The configuration is not loaded.".into() };
        };
        self.lock().keep_quiet(url);
        match parse_link(url) {
            Ok(parsed) => Response::Launch { step: loaded.router.fallback_step(&parsed), text: text.into() },
            Err(e) => Response::Error { message: e },
        }
    }

    fn route(&self, url: &str, mut ctx: Context, source: Source, page: Option<&str>, reply: &mut dyn FnMut(Response)) -> Response {
        let Some(loaded) = self.loaded() else {
            let problem = self.lock().config_problem.clone().unwrap_or_default();
            return Response::Error { message: format!("The configuration has problems: {problem}") };
        };
        let settings = &loaded.config.settings;
        if settings.bypass_key == "off" {
            ctx.bypass = false;
        }
        // "Open copied link", the extension's menu and the command line are direct requests and work while paused.
        if matches!(source, Source::Windows | Source::Extension) && self.lock().state.paused(unix_now()) {
            ctx.paused = true;
        }
        // Remove tracking parameters first, so the guard, the rules and the
        // app all see the same, clean link.
        let cleaned = settings
            .tracking_cleanup
            .then(|| parse_link(url).ok())
            .flatten()
            .and_then(|u| linkrouter_core::tracking::clean(&u, &loaded.catalog.tracking, &settings.never_clean))
            .map(String::from);
        let url = cleaned.as_deref().unwrap_or(url);
        if ctx.bypass {
            self.lock().keep_quiet(url);
        }
        if source == Source::Extension && !ctx.bypass && !ctx.paused {
            match loaded.router.route(url, ctx) {
                // Nothing opens, so there is nothing to remember, hold for a game or write down.
                Ok(mut d) if self.stays_in_browser(&loaded, &d, page) => {
                    d.outcome = Outcome::Fallback { reason: "Links like this stay in the browser when clicked there.".into() };
                    return Response::Route { id: 0, decision: Box::new(d) };
                }
                Ok(_) => {}
                Err(e) => return Response::Error { message: e },
            }
        }
        let clicked = matches!(source, Source::Extension | Source::ExtensionMenu);
        let now = Instant::now();
        let verdict = if clicked { self.lock().guard.check_click(url, now) } else { self.lock().guard.check(url, now) };
        let mut decision = match loaded.router.route(url, ctx) {
            Ok(d) => d,
            Err(e) => return Response::Error { message: e },
        };
        match verdict {
            Verdict::Duplicate => return Response::Skip { reason: "Ignored: the same link arrived twice (a double click).".into() },
            Verdict::Loop => {
                let rule = self.lock().handed_out.remove(url);
                self.loop_detected(&mut decision, rule);
            }
            Verdict::Route => {}
        }
        if matches!(source, Source::Windows | Source::Extension)
            && !ctx.paused
            && settings.game_mode == GameMode::Hold
            && linkrouter_windows::input::in_game(&settings.game_programs)
        {
            let mut inner = self.lock();
            if inner.held.len() < MAX_HELD {
                inner.held.push(Held { url: url.to_owned(), ctx, source });
            }
            let n = inner.held.len();
            drop(inner);
            self.changed();
            return Response::Skip { reason: format!("Kept until the game or presentation ends ({n} waiting).") };
        }

        if let Outcome::Resolve { resolver } = decision.outcome.clone() {
            decision = self.resolve(&loaded, decision, &resolver, ctx, reply);
        }

        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let winner = decision.winner.map(|i| decision.matches[i].clone());
        let mut inner = self.lock();
        if !decision.private {
            inner.last_link = Some(url.to_owned());
        }
        if decision.hands_out_web_url {
            inner.guard.handed_out(url, Instant::now());
            if let Some(w) = &winner {
                inner.handed_out.insert(url.to_owned(), w.id.clone());
            }
        }
        let app = match &decision.outcome {
            Outcome::Open(step) if !step.browser => Some(step.label.clone()),
            _ => None,
        };
        inner.pending.insert(
            id,
            Pending {
                url: url.to_owned(),
                display: decision.display.clone(),
                private: decision.private,
                source,
                rule: winner.as_ref().map(|w| w.name.clone()),
                app_name: winner.as_ref().and_then(|w| w.app.clone()),
                category: winner.as_ref().and_then(|w| w.category.clone()),
                destination: match &decision.outcome {
                    Outcome::Open(step) => step.label.clone(),
                    _ => decision.fallback.label.clone(),
                },
                app,
                notice_key: winner.as_ref().map(|w| w.id.clone()),
                notice: winner.and_then(|w| w.notice),
            },
        );
        Response::Route { id, decision: Box::new(decision) }
    }

    fn loop_detected(&self, decision: &mut Decision, rule: Option<String>) {
        let reason = "This link came straight back from the app it was sent to, so it opened in the browser.".to_owned();
        if let Some(id) = rule {
            let mut inner = self.lock();
            if !inner.state.rules_off_after_loop.contains(&id) {
                inner.state.rules_off_after_loop.push(id.clone());
                self.save_state(&inner);
            }
            drop(inner);
            self.log.write(&format!("Loop: rule {id} sent a link that came back. The rule is off until turned on again."));
            self.ui(UiEvent::Info {
                title: "A rule was turned off".into(),
                text: format!("Links from rule \"{id}\" came straight back, so it is off. Turn it on with: linkrouter rules --enable {id}"),
            });
            self.reload();
        }
        decision.outcome = Outcome::Fallback { reason };
    }

    fn resolve(&self, loaded: &Loaded, mut decision: Decision, resolver_id: &str, ctx: Context, reply: &mut dyn FnMut(Response)) -> Decision {
        if !loaded.config.settings.resolve_short_links {
            decision.outcome = Outcome::Fallback { reason: "Resolving short links is turned off in settings.".into() };
            return decision;
        }
        let Some(resolver) = loaded.resolvers.get(resolver_id) else {
            decision.outcome = Outcome::Fallback { reason: format!("There is no \"{resolver_id}\" resolver.") };
            return decision;
        };
        let cached = {
            let mut inner = self.lock();
            inner.resolved.retain(|_, (_, at)| at.elapsed() < RESOLVE_CACHE);
            inner.resolved.get(&decision.url).map(|(r, _)| r.clone())
        };
        let result = match cached {
            Some(r) => r,
            None => {
                reply(Response::Working { message: "Opening link\u{2026}".into() });
                let start = Instant::now();
                let r = parse_link(&decision.url).and_then(|u| net::resolve(resolver, &u));
                self.log.write(&format!(
                    "Resolved a short link on {} in {} ms: {}",
                    parse_link(&decision.url).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default(),
                    start.elapsed().as_millis(),
                    if r.is_ok() { "found" } else { "not found" }
                ));
                self.lock().resolved.insert(decision.url.clone(), (r.clone(), Instant::now()));
                r
            }
        };
        match result {
            Ok(target) => match loaded.router.route(&target, ctx) {
                Ok(mut resolved) if matches!(resolved.outcome, Outcome::Open(_)) => {
                    // Keep the short link's privacy: show it as hidden.
                    resolved.display = decision.display.clone();
                    resolved.sensitive = true;
                    resolved.url = decision.url.clone();
                    // A failed launch opens the original short link, unchanged.
                    resolved.fallback = decision.fallback.clone();
                    resolved
                }
                _ => {
                    decision.outcome = Outcome::Fallback { reason: "The short link leads to a page no rule handles.".into() };
                    decision
                }
            },
            Err(reason) => {
                decision.outcome = Outcome::Fallback { reason: format!("The short link could not be followed: {reason}.") };
                decision
            }
        }
    }

    fn report(&self, id: u64, ok: bool, used_fallback: bool, text: &str) {
        let Some(p) = self.lock().pending.remove(&id) else { return };
        if !p.private {
            let line = format!("{} \u{2192} {}", p.display, text);
            self.log.write(&line);
            let mut inner = self.lock();
            inner.recent.push_front(line);
            inner.recent.truncate(RECENT);
            drop(inner);
            self.record_history(&p, ok, text);
        }
        let Some(app) = p.app.filter(|_| ok && !used_fallback && !p.private) else { return };
        let Some(loaded) = self.loaded() else { return };
        let mode = p.notice.unwrap_or(loaded.config.settings.notices);
        let show = match mode {
            Notices::Always => true,
            Notices::Never => false,
            Notices::FirstThree => {
                let mut inner = self.lock();
                let n = inner.notice_counts.entry(p.notice_key.unwrap_or_default()).or_insert(0);
                *n += 1;
                *n <= 3
            }
        };
        if show {
            let token = random_token();
            let mut inner = self.lock();
            inner.notice_tokens.retain(|_, (_, at)| at.elapsed() < NOTICE_LIFE);
            inner.notice_tokens.insert(token.clone(), (p.url, Instant::now()));
            drop(inner);
            self.ui(UiEvent::Sent { app, token });
        }
    }
}

/// A random notice id. Only this goes into the Windows notification, never the link.
fn random_token() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::new();
    for _ in 0..2 {
        let mut h = RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}
