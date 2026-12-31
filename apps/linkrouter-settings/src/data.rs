//! Turning the configuration, the catalog and the engine's answers into what
//! the pages show, and the rule editor's fields into a rule.

use std::path::Path;

use linkrouter_core::choices::{Clicks, Scope, Timed};
use linkrouter_core::ipc::{Request, Response, VERSION};
use linkrouter_core::model::{Catalog, Config, Match, Notices, Rule, Target, Verification};
use linkrouter_core::state::{describe_remaining, unix_now};
use linkrouter_core::{Decision, Outcome, config};
use linkrouter_windows::{browsers, discovery, dispatch, extension, input, paths, register};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Tone {
    #[default]
    Plain,
    Good,
    Warn,
    Bad,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub label: String,
    pub value: String,
    pub tone: Tone,
}

fn line(label: &str, value: impl Into<String>, tone: Tone) -> Line {
    Line { label: label.into(), value: value.into(), tone }
}

#[derive(Clone, Debug, Default)]
pub struct Category {
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub verified: &'static str,
    pub example: String,
    pub notes: String,
    /// The choice for clicks in a browser, if this kind has its own.
    pub clicks: Option<Clicks>,
}

#[derive(Clone, Debug, Default)]
pub struct Integration {
    pub id: String,
    pub name: String,
    pub publisher: String,
    pub installed: bool,
    pub enabled: bool,
    pub app: String,
    pub schemes: String,
    pub categories: Vec<Category>,
}

#[derive(Clone, Debug, Default)]
pub struct RuleRow {
    pub name: String,
    pub condition: String,
    pub destination: String,
    pub enabled: bool,
    pub group: String,
}

#[derive(Clone, Debug, Default)]
pub struct Scheme {
    pub scheme: String,
    pub app: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub id: i64,
    pub time: String,
    pub day: String,
    pub link: String,
    pub source: &'static str,
    pub rule: String,
    pub ok: bool,
    pub detail: String,
    pub can_open: bool,
}

/// The rule editor's fields. Simple mode covers the common cases; anything
/// else is edited as text in advanced mode.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    /// None: a new rule.
    pub index: Option<usize>,
    pub name: String,
    /// 0 this site, 1 site and subdomains, 2 links starting with, 3 this exact link, 4 pattern
    pub match_kind: usize,
    pub match_value: String,
    /// 0 an app (address), 1 a browser, 2 a program
    pub open_kind: usize,
    pub open_value: String,
    pub browser: usize,
    pub profile: String,
    pub container: String,
    pub args: String,
    pub enabled: bool,
    pub advanced: bool,
    pub toml: String,
    pub error: String,
}

/// What config.toml and the catalog say.
#[derive(Clone, Debug, Default)]
pub struct Settings {
    pub catalog_version: String,
    pub config_path: String,
    pub backups_path: String,
    pub logs_path: String,
    pub problem: String,
    pub integrations: Vec<Integration>,
    pub apps_on: usize,
    pub apps_installed: usize,
    pub categories_on: usize,
    pub rules: Vec<RuleRow>,
    pub browser_names: Vec<String>,
    pub fallback: usize,
    pub startup: bool,
    pub tray_icon: bool,
    /// 0 always, 1 the first three times, 2 never
    pub notices: usize,
    pub alt_bypass: bool,
    pub shortcut: String,
    /// 0 hold, 1 open, 2 off
    pub game_mode: usize,
    pub game_programs: String,
    pub tracking: bool,
    pub private_windows: bool,
    pub browser_clicks: Clicks,
    pub ask_again_minutes: u32,
    /// Choices for good: what they are about, how it is shown, and the choice.
    pub choices: Vec<(Scope, String, Clicks)>,
    /// 0 full, 1 sites, 2 off
    pub history_mode: usize,
    pub history_days: u32,
    pub resolve_short: bool,
    pub catalog_updates: bool,
    pub app_updates: bool,
    pub extension_path: String,
}

/// What the engine and Windows say. Built off the window's thread.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    pub engine_running: bool,
    pub routing_on: bool,
    pub paused: bool,
    pub title: String,
    pub text: String,
    pub problem: String,
    pub links_waiting: usize,
    /// Choices for clicks in a browser that end by themselves.
    pub timed: Vec<Timed>,
    pub health: Vec<Line>,
    pub browser: Vec<Line>,
    pub is_default: bool,
    pub default_app: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct History {
    pub entries: Vec<Entry>,
    pub note: String,
    pub links_today: usize,
    pub recent: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct Simulation {
    pub summary: String,
    pub destination: String,
    pub matches: Vec<(String, String, bool)>,
}

/// Browser ids in the order the editor's list shows them.
pub fn browser_ids(cfg: &Config) -> Vec<String> {
    cfg.browsers.keys().cloned().collect()
}

pub fn load_settings(path: &Path, catalog: &Catalog) -> Settings {
    let mut b = Settings {
        catalog_version: catalog.version.clone(),
        config_path: path.display().to_string(),
        backups_path: config::backup_dir(path).display().to_string(),
        logs_path: paths::log_dir().display().to_string(),
        ..Default::default()
    };
    let cfg = match config::load_config(path) {
        Ok(c) => c,
        Err(e) => {
            b.problem = format!("config.toml has a problem, so the last working version is in use: {e}");
            return b;
        }
    };

    // Apps
    for i in &catalog.integrations {
        let handler = i.schemes.iter().find_map(|s| discovery::scheme_handler(s));
        let settings = cfg.apps.get(&i.id);
        let enabled = settings.is_some_and(|a| a.enabled);
        let categories: Vec<Category> = i
            .categories
            .iter()
            .map(|c| {
                let cat_on = settings.and_then(|a| a.categories.get(&c.id)).and_then(|cs| cs.enabled).unwrap_or(c.default_enabled);
                if enabled && cat_on {
                    b.categories_on += 1;
                }
                Category {
                    id: c.id.clone(),
                    name: c.name.clone(),
                    enabled: cat_on,
                    verified: match c.verification {
                        Verification::Verified | Verification::Documented => "Verified",
                        Verification::Community => "Community",
                        _ => "Experimental",
                    },
                    example: c.tests.iter().find(|t| t.expect != "browser").map(|t| t.url.clone()).unwrap_or_default(),
                    notes: c.notes.clone().unwrap_or_default(),
                    clicks: cfg.browser_links.get(&format!("{}.{}", i.id, c.id)).copied(),
                }
            })
            .collect();
        b.apps_installed += usize::from(handler.is_some());
        b.apps_on += usize::from(enabled);
        b.integrations.push(Integration {
            id: i.id.clone(),
            name: i.name.clone(),
            publisher: i.publisher.clone().unwrap_or_default(),
            installed: handler.is_some(),
            enabled,
            app: handler.map(|h| h.app).unwrap_or_default(),
            schemes: i.schemes.iter().map(|x| format!("{x}:")).collect::<Vec<_>>().join(" "),
            categories,
        });
    }

    // Rules
    b.rules = cfg
        .rules
        .iter()
        .map(|r| RuleRow {
            name: r.name.clone(),
            condition: condition_text(&r.matcher),
            destination: target_text(&r.open, &cfg),
            enabled: r.enabled,
            group: r.group.clone().unwrap_or_default(),
        })
        .collect();
    let ids = browser_ids(&cfg);
    b.browser_names = ids.iter().map(|id| cfg.browsers[id].name.clone()).collect();
    b.fallback = ids.iter().position(|id| *id == cfg.fallback_browser).unwrap_or(0);

    // General
    let st = &cfg.settings;
    b.startup = register::startup_command().is_some();
    b.tray_icon = st.show_tray_icon;
    b.notices = match st.notices {
        Notices::Always => 0,
        Notices::FirstThree => 1,
        Notices::Never => 2,
    };
    b.alt_bypass = st.bypass_key != "off";
    b.shortcut = st.open_copied_link_shortcut.clone();
    b.game_mode = match format!("{:?}", st.game_mode).as_str() {
        "Hold" => 0,
        "Open" => 1,
        _ => 2,
    };
    b.game_programs = st.game_programs.join(", ");
    b.tracking = st.tracking_cleanup;
    b.private_windows = st.brave_private_windows;
    b.browser_clicks = st.browser_clicks;
    b.ask_again_minutes = st.ask_again_minutes;
    let sites = cfg.browser_sites.iter().map(|(s, c)| (Scope::Site(s.clone()), s.clone(), *c));
    let links = cfg.browser_links.iter().map(|(k, c)| (Scope::Links(k.clone()), links_name(k, &b.integrations), *c));
    b.choices = sites.chain(links).collect();
    b.history_mode = match st.history.as_str() {
        "sites" => 1,
        "off" => 2,
        _ => 0,
    };
    b.history_days = st.history_days as u32;
    b.resolve_short = st.resolve_short_links;
    b.catalog_updates = st.check_catalog_updates;
    b.app_updates = st.check_app_updates;
    let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
    b.extension_path = extension::extension_beside(&dir)
        .or_else(|| extension::extension_beside(&paths::install_dir()))
        .or_else(|| extension::extension_beside(&dir.join("../..")).and_then(|p| p.canonicalize().ok()))
        .map(|p| p.display().to_string().trim_start_matches(r"\\?\").to_owned())
        .unwrap_or_else(|| "Not found. Run `linkrouter install`.".into());
    b
}

/// "Spotify \u{203a} Albums" for `spotify.album`; a custom rule is its own name.
pub fn links_name(key: &str, integrations: &[Integration]) -> String {
    let found = key.split_once('.').and_then(|(app, cat)| {
        let i = integrations.iter().find(|i| i.id == app)?;
        Some(format!("{} \u{203a} {}", i.name, i.categories.iter().find(|c| c.id == cat)?.name))
    });
    found.unwrap_or_else(|| key.to_owned())
}

fn friendly_prog_id(id: &str) -> String {
    match id {
        "BraveHTML" => "Brave".into(),
        "ChromeHTML" => "Chrome".into(),
        "MSEdgeHTM" => "Microsoft Edge".into(),
        x if x.starts_with("FirefoxURL") => "Firefox".into(),
        x => x.to_owned(),
    }
}

fn condition_text(m: &Match) -> String {
    let mut parts = Vec::new();
    if !m.hosts.is_empty() {
        parts.push(format!("Links on {}", m.hosts.join(", ")));
    }
    if !m.domains.is_empty() {
        parts.push(format!("Links on {} and subdomains", m.domains.join(", ")));
    }
    if let Some(u) = &m.url {
        parts.push(format!("The link {u}"));
    }
    if let Some(p) = &m.url_prefix {
        parts.push(format!("Links starting with {p}"));
    }
    if let Some(r) = &m.url_regex {
        parts.push(format!("Links matching {r}"));
    }
    if !m.path.is_empty() || m.path_regex.is_some() {
        parts.push("certain paths".into());
    }
    if !m.query.is_empty() || m.fragment.is_some() || !m.any.is_empty() || !m.exclude.is_empty() {
        parts.push("more conditions".into());
    }
    if parts.is_empty() { "Every link".into() } else { parts.join(", ") }
}

fn target_text(t: &Target, cfg: &Config) -> String {
    if let Some(uri) = &t.uri {
        return format!("App: {uri}");
    }
    if let Some(b) = &t.browser {
        let name = cfg.browsers.get(b).map_or(b.as_str(), |x| x.name.as_str());
        let mut text = name.to_owned();
        if let Some(c) = &t.container {
            text.push_str(&format!(", container {c}"));
        }
        if let Some(p) = &t.profile {
            text.push_str(&format!(", profile {p}"));
        }
        return text;
    }
    if let Some(p) = &t.program {
        return Path::new(p).file_name().map_or(p.clone(), |n| n.to_string_lossy().into_owned());
    }
    "Nothing".into()
}

pub fn destination_text(d: &Decision) -> String {
    match &d.outcome {
        Outcome::Open(step) => step.label.clone(),
        Outcome::Resolve { .. } => "The app the short link points to (it is looked up first)".into(),
        Outcome::Fallback { .. } => d.fallback.label.clone(),
        Outcome::Ask => "Ask each time".into(),
        Outcome::Ignore => "Nothing".into(),
    }
}

pub fn empty_draft() -> Draft {
    Draft { enabled: true, ..Default::default() }
}

/// The editor's simple fields for a rule, or the advanced view if the rule
/// uses something simple mode cannot show.
pub fn draft_from_rule(r: &Rule, browsers: &[String]) -> Option<Draft> {
    let mut d = empty_draft();
    d.name = r.name.clone();
    d.enabled = r.enabled;
    let m = &r.matcher;
    let only = |n: usize| {
        usize::from(!m.hosts.is_empty())
            + usize::from(!m.domains.is_empty())
            + usize::from(m.url.is_some())
            + usize::from(m.url_prefix.is_some())
            + usize::from(m.url_regex.is_some())
            == n
            && m.schemes.is_empty()
            && m.path.is_empty()
            && m.path_regex.is_none()
            && m.query.is_empty()
            && m.fragment.is_none()
            && m.any.is_empty()
            && m.exclude.is_empty()
    };
    let simple_match = only(1)
        && match () {
            _ if m.hosts.len() == 1 => {
                d.match_kind = 0;
                d.match_value = m.hosts[0].clone();
                true
            }
            _ if m.domains.len() == 1 => {
                d.match_kind = 1;
                d.match_value = m.domains[0].clone();
                true
            }
            _ if m.url_prefix.is_some() => {
                d.match_kind = 2;
                d.match_value = m.url_prefix.clone().unwrap_or_default();
                true
            }
            _ if m.url.is_some() => {
                d.match_kind = 3;
                d.match_value = m.url.clone().unwrap_or_default();
                true
            }
            _ if m.url_regex.is_some() => {
                d.match_kind = 4;
                d.match_value = m.url_regex.clone().unwrap_or_default();
                true
            }
            _ => false,
        };
    let t = &r.open;
    let simple_open = t.cwd.is_none()
        && t.url.is_none()
        && match (&t.uri, &t.browser, &t.program) {
            (Some(uri), None, None) if t.args.is_empty() => {
                d.open_kind = 0;
                d.open_value = uri.clone();
                true
            }
            (None, Some(b), None) if t.args.is_empty() => {
                d.open_kind = 1;
                d.browser = browsers.iter().position(|x| x == b).unwrap_or(0);
                d.profile = t.profile.clone().unwrap_or_default();
                d.container = t.container.clone().unwrap_or_default();
                true
            }
            (None, None, Some(p)) => {
                d.open_kind = 2;
                d.open_value = p.clone();
                d.args = t.args.join("\n");
                true
            }
            _ => false,
        };
    let extras = r.id.is_some() || r.group.is_some() || r.fallback.is_some() || r.sensitive || r.notice.is_some();
    d.advanced = !(simple_match && simple_open) || extras;
    Some(d)
}

/// The rule the simple fields describe, as the body of a `[[rule]]`.
pub fn draft_toml(d: &Draft, browsers: &[String]) -> Result<String, String> {
    use toml_edit::{Array, DocumentMut, InlineTable, value};
    let name = d.name.trim();
    if name.is_empty() {
        return Err("Give the rule a name.".into());
    }
    let mv = d.match_value.trim();
    if mv.is_empty() {
        return Err("Say which links the rule is for.".into());
    }
    let mut doc = DocumentMut::new();
    doc["name"] = value(name);
    if !d.enabled {
        doc["enabled"] = value(false);
    }
    let mut m = InlineTable::new();
    let host = |v: &str| v.trim_start_matches("https://").trim_start_matches("http://").trim_end_matches('/').to_ascii_lowercase();
    match d.match_kind {
        0 => {
            m.insert("hosts", Array::from_iter([host(mv)]).into());
        }
        1 => {
            m.insert("domains", Array::from_iter([host(mv).trim_start_matches("*.").to_owned()]).into());
        }
        2 => {
            m.insert("url_prefix", mv.into());
        }
        3 => {
            m.insert("url", mv.into());
        }
        _ => {
            m.insert("url_regex", mv.into());
        }
    }
    doc["match"] = value(m);
    let mut o = InlineTable::new();
    match d.open_kind {
        0 => {
            let v = d.open_value.trim();
            if v.is_empty() {
                return Err("Type the app's address, such as slack://open.".into());
            }
            o.insert("uri", v.into());
        }
        1 => {
            let id = browsers.get(d.browser).ok_or("Choose a browser.")?;
            o.insert("browser", id.as_str().into());
            if !d.profile.trim().is_empty() {
                o.insert("profile", d.profile.trim().into());
            }
            if !d.container.trim().is_empty() {
                o.insert("container", d.container.trim().into());
            }
        }
        _ => {
            let v = d.open_value.trim().trim_matches('"');
            if v.is_empty() {
                return Err("Choose the program to open.".into());
            }
            o.insert("program", v.into());
            let args: Vec<&str> = d.args.lines().map(str::trim).filter(|a| !a.is_empty()).collect();
            o.insert("args", Array::from_iter(if args.is_empty() { vec!["{url}"] } else { args }).into());
        }
    }
    doc["open"] = value(o);
    Ok(doc.to_string())
}

/// The value to store for a setting typed in a text box or chosen in a list.
pub fn setting_value(key: &str, text: &str) -> Result<toml_edit::Value, String> {
    Ok(match key {
        "history_days" => {
            let n: i64 = text.trim().parse().map_err(|_| "Type a number of days.".to_string())?;
            if !(1..=3650).contains(&n) {
                return Err("Choose between 1 and 3650 days.".into());
            }
            n.into()
        }
        "ask_again_minutes" => text.parse::<i64>().map_err(|e| e.to_string())?.into(),
        "game_programs" => toml_edit::Value::Array(text.split(',').map(str::trim).filter(|p| !p.is_empty()).collect()),
        _ => text.trim().into(),
    })
}

pub fn load_status() -> Status {
    let mut b = engine_status();
    browser_status(&mut b);
    b
}

/// The engine and the default app, with the slower browser checks kept from `last`.
pub fn quick_status(last: &Status) -> Status {
    let mut b = engine_status();
    b.health.extend(last.health.iter().filter(|l| SLOW.contains(&l.label.as_str())).cloned());
    b.browser = last.browser.clone();
    b
}

/// Health lines that `browser_status` adds.
const SLOW: [&str; 2] = ["Browser extension", "Catalog"];

fn engine_status() -> Status {
    let mut b = Status::default();
    let now = unix_now();
    match dispatch::ask(Request::Status) {
        Ok(Response::Status(st)) => {
            let paused = st.paused_until.filter(|&t| t > now);
            b.engine_running = true;
            b.routing_on = st.routing_enabled;
            b.paused = paused.is_some();
            b.links_waiting = st.links_waiting;
            b.timed = st.browser_choices.clone();
            (b.title, b.text) = if let Some(t) = paused {
                ("Paused".into(), format!("Links open in the browser for {}.", describe_remaining(t, now)))
            } else if !st.routing_enabled {
                ("Routing is off".into(), "Links open in the fallback browser.".into())
            } else {
                ("Routing is on".into(), format!("{} rules are checked for every link.", st.active_rules))
            };
            if let Some(p) = &st.config_problem {
                b.problem = format!("The last change to config.toml was not used: {p}");
            }
            if st.version == VERSION {
                b.health.push(line("Engine", format!("Running, version {}", st.version), Tone::Good));
            } else {
                b.health.push(line("Engine", format!("Version {} is running; this window is {VERSION}. Restart Link Router.", st.version), Tone::Warn));
            }
            for id in &st.rules_off_after_loop {
                b.health.push(line(
                    "Rule turned off",
                    format!("{id}: its links came straight back. Turn it on with linkrouter rules --enable {id}."),
                    Tone::Warn,
                ));
            }
        }
        other => {
            let why = match other {
                Err(e) => e.describe(),
                _ => "No answer.".into(),
            };
            b.title = "Link Router is not running".into();
            b.text = why.clone();
            b.health.push(line("Engine", why, Tone::Bad));
        }
    }
    b.is_default = register::is_default();
    b.default_app = register::current_default().map(|p| friendly_prog_id(&p)).unwrap_or_else(|| "another app".into());
    b.health.push(if b.is_default {
        line("Default for web links", "Link Router", Tone::Good)
    } else {
        line("Default for web links", format!("{}. Only clicks in browsers with the extension are routed.", b.default_app), Tone::Warn)
    });
    b
}

/// Browsers, the helper, the extension and the catalog. These read files and
/// the registry, so they are checked less often.
fn browser_status(b: &mut Status) {
    let found = browsers::installed();
    let names: Vec<String> = extension::BROWSERS
        .iter()
        .filter_map(|e| {
            found.iter().find(|x| x.id == e.id).map(|x| match linkrouter_windows::launch::file_version(Path::new(&x.path)) {
                Some(v) => format!("{} {}.{}.{}", e.name, v[1], v[2], v[3]),
                None => e.name.to_owned(),
            })
        })
        .collect();
    b.browser.push(if names.is_empty() {
        line("Browsers", "No Brave, Chrome or Edge. Links clicked in other apps still work.", Tone::Plain)
    } else {
        line("Browsers", names.join(", "), Tone::Good)
    });
    b.browser.push(match extension::host_manifest() {
        Some(p) if p.is_file() && extension::host_registered_everywhere() => line("Helper", "Registered for Brave, Chrome and Edge", Tone::Good),
        Some(p) if p.is_file() => line("Helper", "Not registered for every browser. Run linkrouter install.", Tone::Warn),
        Some(_) => line("Helper", "Registered, but its files are missing. Run linkrouter install.", Tone::Bad),
        None => line("Helper", "Not registered. Run linkrouter install.", Tone::Bad),
    });
    let ext = match extension::loaded_in_text() {
        Some(text) => line("Extension", format!("Loaded in {text}"), Tone::Good),
        None => line("Extension", "Not loaded in a browser yet. See below.", Tone::Warn),
    };
    b.health.push(line("Browser extension", ext.value.clone(), ext.tone));
    let catalog = linkrouter_windows::setup::catalog();
    let updated = linkrouter_windows::setup::catalog_update_path().is_file();
    b.health.push(line("Catalog", format!("{}, {}", catalog.version, if updated { "updated, signed" } else { "built in" }), Tone::Good));
    b.browser.push(ext);
}

fn civil(days: i64) -> (i64, u32, u32) {
    // Days since 1970-01-01 to a calendar date.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

pub fn load_history(search: &str) -> History {
    let mut b = History::default();
    let offset = input::local_offset_secs();
    let local = |t: u64| t as i64 + offset;
    let today = local(unix_now()).div_euclid(86_400);
    match dispatch::ask(Request::History { search: search.to_owned(), limit: 300 }) {
        Ok(Response::History { entries }) => {
            if search.is_empty() {
                b.links_today = entries.iter().filter(|e| local(e.at).div_euclid(86_400) == today).count();
                // The saved history outlives an engine restart, unlike the engine's own short list.
                b.recent = entries.iter().take(5).map(|e| format!("{} \u{2192} {}", e.link, e.detail)).collect();
            }
            b.entries = entries
                .iter()
                .map(|e| {
                    let t = local(e.at);
                    let day = t.div_euclid(86_400);
                    let secs = t.rem_euclid(86_400);
                    let label = match today - day {
                        0 => "Today".to_owned(),
                        1 => "Yesterday".to_owned(),
                        _ => {
                            let (y, m, d) = civil(day);
                            format!("{d} {} {y}", MONTHS[(m - 1) as usize])
                        }
                    };
                    Entry {
                        id: e.id,
                        time: format!("{:02}:{:02}", secs / 3600, secs / 60 % 60),
                        day: label,
                        link: e.link.clone(),
                        source: match e.source.as_str() {
                            "windows" => "Windows",
                            "brave" | "extension" | "extension_menu" => "Extension",
                            "clipboard" => "Clipboard",
                            _ => "Command",
                        },
                        rule: e.rule.clone().unwrap_or_default(),
                        ok: e.ok,
                        detail: e.detail.clone(),
                        can_open: e.can_open,
                    }
                })
                .collect();
            let n = b.entries.len();
            if n > 0 {
                b.note = format!("{n} {}. Links keep no query values or tokens.", if n == 1 { "link" } else { "links" });
            }
        }
        Ok(Response::Error { message }) => b.note = message,
        Ok(_) => {}
        Err(e) => b.note = format!("History is shown while Link Router is running. {}", e.describe()),
    }
    b
}

pub fn other_apps(rescan: bool) -> Vec<Scheme> {
    let found = match (rescan, discovery::load_cache()) {
        (false, Some(d)) => d,
        _ => {
            let d = discovery::discover(&linkrouter_windows::setup::catalog());
            let _ = discovery::save_cache(&d);
            d
        }
    };
    found.schemes.iter().filter(|x| !x.system && x.integration.is_none()).map(|x| Scheme { scheme: x.scheme.clone(), app: x.app.clone() }).collect()
}

/// A report for troubleshooting, without links or tokens. Returns where it was saved.
pub fn write_diagnostics() -> Result<String, String> {
    let mut out = format!("Link Router {VERSION} diagnostic report\n\n");
    let exe = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("linkrouter.exe");
    match std::process::Command::new(&exe).arg("doctor").output() {
        Ok(o) => out.push_str(&String::from_utf8_lossy(&o.stdout)),
        Err(e) => out.push_str(&format!("linkrouter doctor could not run: {e}\n")),
    }
    let log = paths::log_dir().join("engine.log");
    if let Ok(text) = std::fs::read_to_string(&log) {
        out.push_str("\nEngine log, last 60 lines (links are already shortened):\n");
        let lines: Vec<&str> = text.lines().collect();
        for l in &lines[lines.len().saturating_sub(60)..] {
            out.push_str(l);
            out.push('\n');
        }
    }
    let dir = std::env::var_os("USERPROFILE").map(std::path::PathBuf::from).unwrap_or_default().join("Desktop");
    let file = dir.join(format!("LinkRouter-diagnostics-{}.txt", unix_now()));
    std::fs::write(&file, out).map_err(|e| e.to_string())?;
    let _ = std::process::Command::new("explorer.exe").arg(format!("/select,{}", file.display())).spawn();
    Ok(format!("Saved {}", file.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_from_days() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(20_437), (2025, 12, 15));
        assert_eq!(civil(11_016), (2000, 2, 29));
    }

    #[test]
    fn simple_drafts_become_rules() {
        let browsers = vec!["brave".to_owned(), "edge".to_owned()];
        let mut d = empty_draft();
        d.name = "Work".into();
        d.match_kind = 1;
        d.match_value = "https://*.example.com/".into();
        d.open_kind = 1;
        d.browser = 0;
        d.container = "Work".into();
        let t = draft_toml(&d, &browsers).unwrap();
        assert!(t.contains(r#"domains = ["example.com"]"#), "{t}");
        assert!(t.contains(r#"container = "Work""#), "{t}");
        d.name = " ".into();
        assert!(draft_toml(&d, &browsers).is_err());
    }
}
