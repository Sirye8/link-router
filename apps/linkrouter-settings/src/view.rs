//! Turning the configuration, the catalog and the engine's answers into what
//! the pages show, and the rule editor's fields into a rule.

use std::path::Path;

use linkrouter_core::ipc::{Request, Response, VERSION};
use linkrouter_core::model::{Catalog, Config, Match, Notices, Rule, Target, Verification};
use linkrouter_core::state::{describe_remaining, unix_now};
use linkrouter_core::{Decision, Outcome, config};
use linkrouter_windows::{browsers, discovery, dispatch, extension, input, paths, register};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::{Backend, CategoryItem, HistoryItem, IntegrationItem, MainWindow, RuleDraft, RuleItem, SchemeItem, StatusLine};

fn model<T: Clone + 'static>(items: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(items))
}

fn s(text: impl Into<SharedString>) -> SharedString {
    text.into()
}

/// Browser ids in the order the editor's list shows them.
pub fn browser_ids(cfg: &Config) -> Vec<String> {
    cfg.browsers.keys().cloned().collect()
}

pub fn fill_config(ui: &MainWindow, path: &Path, catalog: &Catalog) {
    let b = ui.global::<Backend>();
    b.set_catalog_version(s(catalog.version.clone()));
    b.set_config_path(s(path.display().to_string()));
    b.set_backups_path(s(config::backup_dir(path).display().to_string()));
    b.set_logs_path(s(paths::log_dir().display().to_string()));
    let cfg = match config::load_config(path) {
        Ok(c) => {
            b.set_config_problem("".into());
            c
        }
        Err(e) => {
            b.set_config_problem(s(format!("config.toml has a problem, so the last working version is in use: {e}")));
            return;
        }
    };

    // Apps
    let mut integrations = Vec::new();
    let (mut on, mut installed, mut cats_on) = (0, 0, 0);
    for i in &catalog.integrations {
        let handler = i.schemes.iter().find_map(|s| discovery::scheme_handler(s));
        let settings = cfg.apps.get(&i.id);
        let enabled = settings.is_some_and(|a| a.enabled);
        let categories: Vec<CategoryItem> = i
            .categories
            .iter()
            .map(|c| {
                let cat_on = settings.and_then(|a| a.categories.get(&c.id)).and_then(|cs| cs.enabled).unwrap_or(c.default_enabled);
                if enabled && cat_on {
                    cats_on += 1;
                }
                CategoryItem {
                    id: s(c.id.clone()),
                    name: s(c.name.clone()),
                    enabled: cat_on,
                    verified: s(match c.verification {
                        Verification::Verified | Verification::Documented => "verified",
                        Verification::Community => "community",
                        _ => "experimental",
                    }),
                    example: s(c.tests.iter().find(|t| t.expect != "browser").map(|t| t.url.clone()).unwrap_or_default()),
                    notes: s(c.notes.clone().unwrap_or_default()),
                }
            })
            .collect();
        if handler.is_some() {
            installed += 1;
        }
        if enabled {
            on += 1;
        }
        integrations.push(IntegrationItem {
            id: s(i.id.clone()),
            name: s(i.name.clone()),
            publisher: s(i.publisher.clone().unwrap_or_default()),
            installed: handler.is_some(),
            enabled,
            app: s(handler.map(|h| h.app).unwrap_or_default()),
            schemes: s(i.schemes.iter().map(|x| format!("{x}:")).collect::<Vec<_>>().join(" ")),
            categories: model(categories),
        });
    }
    b.set_integrations(model(integrations));
    b.set_apps_on(on);
    b.set_apps_installed(installed);
    b.set_categories_on(cats_on);

    // Rules
    let rules: Vec<RuleItem> = cfg
        .rules
        .iter()
        .enumerate()
        .map(|(i, r)| RuleItem {
            index: i as i32,
            name: s(r.name.clone()),
            condition: s(condition_text(&r.matcher)),
            destination: s(target_text(&r.open, &cfg)),
            enabled: r.enabled,
            group: s(r.group.clone().unwrap_or_default()),
            warning: s(""),
        })
        .collect();
    b.set_custom_rules(rules.len() as i32);
    b.set_rules(model(rules));
    let ids = browser_ids(&cfg);
    b.set_browser_names(model(ids.iter().map(|id| s(cfg.browsers[id].name.clone())).collect()));
    b.set_fallback_browser(ids.iter().position(|id| *id == cfg.fallback_browser).unwrap_or(0) as i32);

    // General
    let st = &cfg.settings;
    b.set_startup(register::startup_command().is_some());
    b.set_tray_icon(st.show_tray_icon);
    b.set_notices(match st.notices {
        Notices::Always => 0,
        Notices::FirstThree => 1,
        Notices::Never => 2,
    });
    b.set_bypass(if st.bypass_key == "off" { 1 } else { 0 });
    b.set_shortcut(s(st.open_copied_link_shortcut.clone()));
    b.set_game_mode(match format!("{:?}", st.game_mode).as_str() {
        "Hold" => 0,
        "Open" => 1,
        _ => 2,
    });
    b.set_game_programs(s(st.game_programs.join(", ")));
    b.set_tracking(st.tracking_cleanup);
    b.set_is_default(register::is_default());
    b.set_default_app(s(register::current_default().map(|p| friendly_prog_id(&p)).unwrap_or_else(|| "another app".into())));
    b.set_private_windows(st.brave_private_windows);
    b.set_history_mode(match st.history.as_str() {
        "sites" => 1,
        "off" => 2,
        _ => 0,
    });
    b.set_history_days(st.history_days as i32);
    b.set_resolve_short(st.resolve_short_links);
    b.set_catalog_updates(st.check_catalog_updates);
    b.set_app_updates(st.check_app_updates);
    let dir = std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default();
    let ext = extension::extension_beside(&dir)
        .or_else(|| extension::extension_beside(&paths::install_dir()))
        .or_else(|| extension::extension_beside(&dir.join("../..")).and_then(|p| p.canonicalize().ok()))
        .map(|p| p.display().to_string().trim_start_matches(r"\\?\").to_owned())
        .unwrap_or_else(|| "Not found. Run `linkrouter install`.".into());
    b.set_extension_path(s(ext));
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

pub fn empty_draft() -> RuleDraft {
    RuleDraft { index: -1, enabled: true, ..Default::default() }
}

/// The editor's simple fields for a rule, or the advanced view if the rule
/// uses something simple mode cannot show.
pub fn draft_from_rule(r: &Rule, browsers: &[String]) -> Option<RuleDraft> {
    let mut d = empty_draft();
    d.name = s(r.name.clone());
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
                d.match_value = s(m.hosts[0].clone());
                true
            }
            _ if m.domains.len() == 1 => {
                d.match_kind = 1;
                d.match_value = s(m.domains[0].clone());
                true
            }
            _ if m.url_prefix.is_some() => {
                d.match_kind = 2;
                d.match_value = s(m.url_prefix.clone().unwrap_or_default());
                true
            }
            _ if m.url.is_some() => {
                d.match_kind = 3;
                d.match_value = s(m.url.clone().unwrap_or_default());
                true
            }
            _ if m.url_regex.is_some() => {
                d.match_kind = 4;
                d.match_value = s(m.url_regex.clone().unwrap_or_default());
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
                d.open_value = s(uri.clone());
                true
            }
            (None, Some(b), None) if t.args.is_empty() => {
                d.open_kind = 1;
                d.browser = browsers.iter().position(|x| x == b).unwrap_or(0) as i32;
                d.profile = s(t.profile.clone().unwrap_or_default());
                d.container = s(t.container.clone().unwrap_or_default());
                true
            }
            (None, None, Some(p)) => {
                d.open_kind = 2;
                d.open_value = s(p.clone());
                d.args = s(t.args.join("\n"));
                true
            }
            _ => false,
        };
    let extras = r.id.is_some() || r.group.is_some() || r.fallback.is_some() || r.sensitive || r.notice.is_some();
    d.advanced = !(simple_match && simple_open) || extras;
    Some(d)
}

/// The rule the simple fields describe, as the body of a `[[rule]]`.
pub fn draft_toml(d: &RuleDraft, browsers: &[String]) -> Result<String, String> {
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
            let id = browsers.get(d.browser.max(0) as usize).ok_or("Choose a browser.")?;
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
        "game_programs" => toml_edit::Value::Array(text.split(',').map(str::trim).filter(|p| !p.is_empty()).collect()),
        _ => text.trim().into(),
    })
}

pub fn fill_status(ui: &MainWindow) {
    let b = ui.global::<Backend>();
    let now = unix_now();
    let status = dispatch::ask(Request::Status);
    let mut health = Vec::new();
    match &status {
        Ok(Response::Status(st)) => {
            let paused = st.paused_until.filter(|&t| t > now);
            b.set_engine_running(true);
            b.set_routing_on(st.routing_enabled);
            b.set_paused(paused.is_some());
            b.set_links_waiting(st.links_waiting as i32);
            if let Some(t) = paused {
                b.set_status_title(s("Paused"));
                b.set_status_text(s(format!("Links open in the browser for {}.", describe_remaining(t, now))));
            } else if !st.routing_enabled {
                b.set_status_title(s("Routing is off"));
                b.set_status_text(s("Links open in the fallback browser."));
            } else {
                b.set_status_title(s("Routing is on"));
                b.set_status_text(s(format!("{} rules are checked for every link.", st.active_rules)));
            }
            if let Some(p) = &st.config_problem {
                b.set_config_problem(s(format!("The last change to config.toml was not used: {p}")));
            }
            let mut engine = format!("Running, version {}", st.version);
            if st.version != VERSION {
                engine = format!("Version {} is running; this window is {VERSION}. Restart Link Router.", st.version);
            }
            health.push(StatusLine { label: s("Engine"), value: s(engine), tone: if st.version == VERSION { 1 } else { 2 } });
            for id in &st.rules_off_after_loop {
                health.push(StatusLine {
                    label: s("Rule turned off"),
                    value: s(format!("{id}: its links came straight back. Turn it on with linkrouter rules --enable {id}.")),
                    tone: 2,
                });
            }
        }
        _ => {
            let why = match status {
                Err(e) => e.describe(),
                _ => "No answer.".into(),
            };
            b.set_engine_running(false);
            b.set_routing_on(false);
            b.set_paused(false);
            b.set_status_title(s("Link Router is not running"));
            b.set_status_text(s(why.clone()));
            health.push(StatusLine { label: s("Engine"), value: s(why), tone: 3 });
        }
    }
    let default = register::is_default();
    health.push(StatusLine {
        label: s("Default for web links"),
        value: s(if default {
            "Link Router".to_owned()
        } else {
            format!(
                "{}. Only clicks in browsers with the extension are routed.",
                register::current_default().map(|p| friendly_prog_id(&p)).unwrap_or_else(|| "Another app".into())
            )
        }),
        tone: if default { 1 } else { 2 },
    });

    // The browser extension
    let mut lines = Vec::new();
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
    lines.push(if names.is_empty() {
        StatusLine { label: s("Browsers"), value: s("No Brave, Chrome or Edge. Links clicked in other apps still work."), tone: 0 }
    } else {
        StatusLine { label: s("Browsers"), value: s(names.join(", ")), tone: 1 }
    });
    lines.push(match extension::host_manifest() {
        Some(p) if p.is_file() && extension::host_registered_everywhere() => {
            StatusLine { label: s("Helper"), value: s("Registered for Brave, Chrome and Edge"), tone: 1 }
        }
        Some(p) if p.is_file() => StatusLine { label: s("Helper"), value: s("Not registered for every browser. Run linkrouter install."), tone: 2 },
        Some(_) => StatusLine { label: s("Helper"), value: s("Registered, but its files are missing. Run linkrouter install."), tone: 3 },
        None => StatusLine { label: s("Helper"), value: s("Not registered. Run linkrouter install."), tone: 3 },
    });
    let ext_line = match extension::loaded_in_text() {
        Some(text) => StatusLine { label: s("Extension"), value: s(format!("Loaded in {text}")), tone: 1 },
        None => StatusLine { label: s("Extension"), value: s("Not loaded in a browser yet. See below."), tone: 2 },
    };
    health.push(StatusLine { label: s("Browser extension"), value: ext_line.value.clone(), tone: ext_line.tone });
    let catalog = linkrouter_windows::setup::catalog();
    let updated = linkrouter_windows::setup::catalog_update_path().is_file();
    health.push(StatusLine {
        label: s("Catalog"),
        value: s(format!("{}, {}", catalog.version, if updated { "updated, signed" } else { "built in" })),
        tone: 1,
    });
    lines.push(ext_line);
    b.set_health(model(health));
    b.set_brave(model(lines));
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

pub fn fill_history(ui: &MainWindow, search: &str) {
    let b = ui.global::<Backend>();
    let offset = input::local_offset_secs();
    let local = |t: u64| t as i64 + offset;
    let today = local(unix_now()).div_euclid(86_400);
    match dispatch::ask(Request::History { search: search.to_owned(), limit: 300 }) {
        Ok(Response::History { entries }) => {
            if search.is_empty() {
                b.set_links_today(entries.iter().filter(|e| local(e.at).div_euclid(86_400) == today).count() as i32);
                // The saved history outlives an engine restart, unlike the engine's own short list.
                b.set_recent(model(entries.iter().take(5).map(|e| s(format!("{} \u{2192} {}", e.link, e.detail))).collect()));
            }
            let items: Vec<HistoryItem> = entries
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
                    HistoryItem {
                        id: e.id as i32,
                        time: s(format!("{:02}:{:02}", secs / 3600, secs / 60 % 60)),
                        day: s(label),
                        link: s(e.link.clone()),
                        source: s(match e.source.as_str() {
                            "windows" => "Windows",
                            "brave" | "extension" => "Extension",
                            "clipboard" => "Clipboard",
                            _ => "Command",
                        }),
                        rule: s(e.rule.clone().unwrap_or_default()),
                        destination: s(e.destination.clone()),
                        ok: e.ok,
                        detail: s(e.detail.clone()),
                        can_open: e.can_open,
                    }
                })
                .collect();
            b.set_history_note(s(if items.is_empty() {
                String::new()
            } else {
                format!("{} {}. Links keep no query values or tokens.", items.len(), if items.len() == 1 { "link" } else { "links" })
            }));
            b.set_history(model(items));
        }
        Ok(Response::Error { message }) => b.set_history_note(s(message)),
        Ok(_) => {}
        Err(e) => b.set_history_note(s(format!("History is shown while Link Router is running. {}", e.describe()))),
    }
}

pub fn fill_other_apps(ui: &MainWindow, rescan: bool) {
    let b = ui.global::<Backend>();
    let found = match (rescan, discovery::load_cache()) {
        (false, Some(d)) => d,
        _ => {
            let d = discovery::discover(&linkrouter_windows::setup::catalog());
            let _ = discovery::save_cache(&d);
            d
        }
    };
    let items: Vec<SchemeItem> = found
        .schemes
        .iter()
        .filter(|x| !x.system && x.integration.is_none())
        .map(|x| SchemeItem { scheme: s(x.scheme.clone()), app: s(x.app.clone()) })
        .collect();
    b.set_other_apps(model(items));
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
