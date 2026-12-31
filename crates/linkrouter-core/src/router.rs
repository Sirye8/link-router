//! The one routing engine. It turns the configuration and catalog into an
//! ordered list of rules and decides what happens to each link.

use std::collections::{BTreeMap, HashSet};
use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use url::Url;

use crate::matcher::{Captures, CompiledMatch};
use crate::model::{Browser, BrowserKind, Catalog, Config, Match, Notices, Target, Verification};
use crate::redact::redact;
use crate::template::{Template, Vars};

/// Longest link accepted, in bytes.
pub const MAX_URL_LEN: usize = 32 * 1024;

/// URI schemes a rule may never hand to Windows. Web addresses would come
/// straight back to the router (or go to the default browser), and the rest
/// can run code or open local files.
const FORBIDDEN_URI_SCHEMES: &[&str] = &["http", "https", "file", "javascript", "vbscript", "data", "about", "ms-msdt", "search-ms"];

/// Which group of rules a rule belongs to. Lower tiers are checked first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tier {
    /// The user's own rules.
    Custom,
    /// Catalog rules the user changed.
    App,
    /// Catalog rules as shipped.
    Catalog,
}

impl fmt::Display for Tier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Tier::Custom => "custom rule",
            Tier::App => "app rule (edited)",
            Tier::Catalog => "catalog rule",
        })
    }
}

#[derive(Debug, Clone)]
enum TargetKind {
    Uri { template: Template },
    Program { path: PathBuf, args: Vec<Template>, cwd: Option<PathBuf> },
    Browser { id: String, profile: Option<String>, container: Option<String>, url: Template },
    Ask,
    Ignore,
}

#[derive(Debug, Clone)]
struct CompiledTarget {
    kind: TargetKind,
    label: String,
    only_if_running: Option<String>,
}

#[derive(Debug, Clone)]
struct CompiledRule {
    id: String,
    key: String,
    name: String,
    tier: Tier,
    /// 1-based position within its tier, as shown to the user.
    position: usize,
    app: Option<String>,
    category: Option<String>,
    verification: Option<Verification>,
    notice: Option<Notices>,
    matcher: CompiledMatch,
    open: Option<CompiledTarget>,
    fallback: Option<CompiledTarget>,
    resolve: Option<String>,
    sensitive: bool,
    specificity: u32,
}

/// What to start.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Plan {
    /// Open an application address through Windows, such as `spotify:track:...`.
    OpenUri { uri: String, scheme: String },
    /// Start a program with separate arguments.
    Run { program: PathBuf, args: Vec<String>, cwd: Option<PathBuf> },
}

/// A plan with what the launcher must check before using it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Step {
    pub plan: Plan,
    /// Shown to the user, as in "Sent to Spotify".
    pub label: String,
    /// Use the step only if this process is running.
    pub only_if_running: Option<String>,
    /// Brave container the step opens, which needs a recent Brave.
    pub container: Option<String>,
    /// The step starts a browser by its path.
    pub browser: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Outcome {
    /// Start this.
    Open(Step),
    /// Resolve a short link first, then route the result.
    Resolve { resolver: String },
    /// Open the fallback step, for the reason given.
    Fallback { reason: String },
    /// Ask the user where to open the link.
    Ask,
    /// Do nothing.
    Ignore,
}

/// One rule that matched a link.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RuleMatch {
    pub id: String,
    /// Names this kind of link in `browser_links`. Unlike `id`, it stays the
    /// same when custom rules are moved.
    pub key: String,
    pub name: String,
    pub tier: Tier,
    pub position: usize,
    pub app: Option<String>,
    pub category: Option<String>,
    pub verification: Option<Verification>,
    /// The rule's own notice preference, if it has one.
    pub notice: Option<Notices>,
}

/// How the link arrived.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Context {
    /// The bypass key was held, or the user chose "Open in browser instead".
    pub bypass: bool,
    /// Routing is paused.
    pub paused: bool,
    /// The link came from a private window. It must never be stored.
    pub private: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Decision {
    /// The winning rule marks the link as private, such as a Jam invitation.
    /// Show only `display`, never the link or the address it became.
    pub sensitive: bool,
    /// The link as parsed.
    pub url: String,
    /// The link with tokens and query values removed, safe to show and store.
    pub display: String,
    /// Every rule that matched, in the order they were checked.
    pub matches: Vec<RuleMatch>,
    /// Index into `matches` of the rule that decided, if any.
    pub winner: Option<usize>,
    pub outcome: Outcome,
    /// Used when the outcome is `Fallback`, or when the launch fails.
    pub fallback: Step,
    /// The link is handed to another application as a web address, so it
    /// could come back to the router. The loop guard must remember it.
    pub hands_out_web_url: bool,
    pub private: bool,
}

impl Decision {
    /// One sentence on why this happened.
    pub fn reason(&self) -> String {
        match (&self.outcome, self.winner.map(|i| &self.matches[i])) {
            (Outcome::Fallback { reason }, _) => reason.clone(),
            (_, Some(w)) => {
                let others = self.matches.len() - 1;
                let mut text = format!("\"{}\" is the first matching {} (position {}).", w.name, w.tier, w.position);
                if others > 0 {
                    text.push_str(&format!(" {others} other matching rule(s) come after it."));
                }
                text
            }
            (_, None) => "No rule matches this link.".into(),
        }
    }
}

/// Problems found in the configuration or catalog.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Problems {
    pub errors: Vec<String>,
    pub warnings: Vec<String>,
}

impl fmt::Display for Problems {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for e in &self.errors {
            writeln!(f, "error: {e}")?;
        }
        for w in &self.warnings {
            writeln!(f, "warning: {w}")?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct Router {
    rules: Vec<CompiledRule>,
    browsers: BTreeMap<String, Browser>,
    fallback_browser: String,
    warnings: Vec<String>,
    /// Rule ids turned off while the program runs, such as after a loop.
    disabled: HashSet<String>,
}

impl Router {
    /// Turns these rules off without changing the configuration.
    pub fn set_disabled(&mut self, ids: impl IntoIterator<Item = String>) {
        self.disabled = ids.into_iter().collect();
    }

    /// Checks the configuration against the catalog and builds the rule list.
    /// Any error stops the build, so a broken file never replaces a working one.
    pub fn new(config: &Config, catalog: &Catalog) -> Result<Self, Problems> {
        let mut p = Problems::default();
        let mut rules = Vec::new();

        if config.version != crate::config::CONFIG_VERSION {
            p.errors.push(format!("the file is version {}, this program reads version {}", config.version, crate::config::CONFIG_VERSION));
        }
        let s = &config.settings;
        if !matches!(s.bypass_key.as_str(), "alt" | "off") {
            p.errors.push(format!("settings.bypass_key must be \"alt\" or \"off\", not \"{}\"", s.bypass_key));
        }
        if !matches!(s.history.as_str(), "full" | "sites" | "off") {
            p.errors.push(format!("settings.history must be \"full\", \"sites\" or \"off\", not \"{}\"", s.history));
        }
        if !(1..=3650).contains(&s.history_days) {
            p.errors.push("settings.history_days must be between 1 and 3650".into());
        }
        for site in config.browser_sites.keys() {
            if crate::matcher::normalize_host(site).as_ref() != Ok(site) {
                p.errors.push(format!("browser_sites: \"{site}\" is not a site name, such as \"open.spotify.com\""));
            }
        }
        for host in &s.never_clean {
            if crate::matcher::normalize_host(host).is_err() {
                p.errors.push(format!("settings.never_clean: \"{host}\" is not a host name"));
            }
        }
        for (id, b) in &config.browsers {
            if let Err(e) = check_program_path(&b.path) {
                p.errors.push(format!("browser \"{id}\": {e}"));
            }
            for a in &b.args {
                if let Err(e) = Template::parse(a).and_then(|t| t.check(&[])) {
                    p.errors.push(format!("browser \"{id}\": {e}"));
                }
            }
        }
        if !config.browsers.contains_key(&config.fallback_browser) {
            p.errors.push(format!("fallback_browser is \"{}\", but there is no [browsers.{}]", config.fallback_browser, config.fallback_browser));
        }

        let mut ids = HashSet::new();
        for (i, rule) in config.rules.iter().enumerate() {
            let place = format!("custom rule {} (\"{}\")", i + 1, rule.name);
            let id = rule.id.clone().unwrap_or_else(|| format!("rule-{}", i + 1));
            if !ids.insert(id.clone()) {
                p.errors.push(format!("{place}: the id \"{id}\" is used twice"));
            }
            if !rule.enabled {
                continue;
            }
            let Some(matcher) = compile_match(&rule.matcher, &place, &mut p) else { continue };
            if matcher.is_catch_all() {
                p.warnings.push(format!("{place} matches every web link"));
            }
            let captures = matcher.capture_names();
            let open = compile_target(&rule.open, &captures, config, None, &place, &mut p);
            let fallback = rule.fallback.as_ref().and_then(|f| compile_target(f, &captures, config, None, &format!("{place} fallback"), &mut p));
            let Some(open) = open else { continue };
            rules.push(CompiledRule {
                key: rule.id.clone().unwrap_or_else(|| rule.name.clone()),
                id,
                name: rule.name.clone(),
                tier: Tier::Custom,
                position: i + 1,
                app: None,
                category: rule.group.clone(),
                verification: None,
                specificity: matcher.specificity(),
                matcher,
                open: Some(open),
                fallback,
                resolve: None,
                sensitive: rule.sensitive,
                notice: rule.notice,
            });
        }

        // Integrations in the user's order, then the rest alphabetically.
        let mut order: Vec<&str> = Vec::new();
        for id in &config.app_order {
            if catalog.integrations.iter().any(|i| &i.id == id) {
                if !order.contains(&id.as_str()) {
                    order.push(id);
                }
            } else {
                p.warnings.push(format!("app_order lists \"{id}\", which is not in the catalog"));
            }
        }
        let mut rest: Vec<&str> = catalog.integrations.iter().map(|i| i.id.as_str()).filter(|id| !order.contains(id)).collect();
        rest.sort_unstable();
        order.extend(rest);

        for id in config.apps.keys() {
            if !catalog.integrations.iter().any(|i| &i.id == id) {
                p.warnings.push(format!("[apps.{id}] is not in the catalog and is ignored"));
            }
        }

        for (app_pos, app_id) in order.iter().enumerate() {
            let integration = catalog.integrations.iter().find(|i| i.id == *app_id).expect("from catalog");
            let settings = config.apps.get(*app_id).cloned().unwrap_or_default();
            for name in settings.categories.keys() {
                if !integration.categories.iter().any(|c| &c.id == name) {
                    p.warnings.push(format!("[apps.{app_id}.categories.{name}] is not a category of {}", integration.name));
                }
            }
            if !settings.enabled {
                continue;
            }
            for cat in &integration.categories {
                let user = settings.categories.get(&cat.id).cloned().unwrap_or_default();
                if !user.enabled.unwrap_or(cat.default_enabled) {
                    continue;
                }
                let edited = user.matcher.is_some() || user.open.is_some() || user.fallback.is_some();
                let place = format!("{} \u{203a} {}", integration.name, cat.name);
                let Some(matcher) = compile_match(user.matcher.as_ref().unwrap_or(&cat.matcher), &place, &mut p) else { continue };
                let captures = matcher.capture_names();
                let open_src = user.open.as_ref().unwrap_or(&cat.open);
                let open = if cat.resolve.is_some() && user.open.is_none() {
                    None
                } else {
                    let label = Some(integration.name.as_str());
                    match compile_target(open_src, &captures, config, label, &place, &mut p) {
                        Some(t) => Some(t),
                        None => continue,
                    }
                };
                let fallback = user.fallback.as_ref().and_then(|f| compile_target(f, &captures, config, None, &format!("{place} fallback"), &mut p));
                rules.push(CompiledRule {
                    id: format!("{}.{}", integration.id, cat.id),
                    key: format!("{}.{}", integration.id, cat.id),
                    name: place,
                    tier: if edited { Tier::App } else { Tier::Catalog },
                    position: app_pos + 1,
                    app: Some(integration.name.clone()),
                    category: Some(cat.name.clone()),
                    verification: Some(cat.verification),
                    specificity: matcher.specificity(),
                    matcher,
                    open,
                    fallback,
                    resolve: if user.open.is_some() { None } else { cat.resolve.clone() },
                    sensitive: cat.sensitive,
                    notice: None,
                });
            }
        }

        // Tier first. Inside the custom and app tiers, the user's order.
        // Among untouched catalog rules, the more specific rule first.
        rules.sort_by(|a, b| {
            a.tier.cmp(&b.tier).then_with(|| {
                if a.tier == Tier::Catalog { b.specificity.cmp(&a.specificity).then(a.position.cmp(&b.position)) } else { a.position.cmp(&b.position) }
            })
        });
        // Shown positions count from 1 within each tier, in checking order.
        // Custom rules keep their place in the file, which errors refer to.
        let mut next = [0usize; 3];
        for rule in rules.iter_mut().filter(|r| r.tier != Tier::Custom) {
            let n = &mut next[rule.tier as usize];
            *n += 1;
            rule.position = *n;
        }

        for key in config.browser_links.keys() {
            let known = catalog.integrations.iter().any(|i| i.categories.iter().any(|c| format!("{}.{}", i.id, c.id) == *key))
                || config.rules.iter().any(|r| r.id.as_ref().unwrap_or(&r.name) == key);
            if !known {
                p.warnings.push(format!("browser_links: there is no kind of link or rule called \"{key}\""));
            }
        }

        if p.errors.is_empty() {
            Ok(Self {
                rules,
                browsers: config.browsers.clone(),
                fallback_browser: config.fallback_browser.clone(),
                warnings: p.warnings,
                disabled: HashSet::new(),
            })
        } else {
            Err(p)
        }
    }

    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// The active rules in the order they are checked.
    /// The active rules in checking order, without those turned off at run time.
    pub fn rules(&self) -> Vec<RuleMatch> {
        self.rules.iter().filter(|r| !self.disabled.contains(&r.id)).map(rule_match).collect()
    }

    /// Sites the browser extension should watch. `None` when some rule is
    /// not limited to particular sites, so every click would have to be held.
    pub fn candidate_sites(&self) -> Option<Vec<String>> {
        let mut sites = Vec::new();
        for r in &self.rules {
            sites.extend(r.matcher.sites()?);
        }
        sites.sort();
        sites.dedup();
        Some(sites)
    }

    /// Each active rule's key and the sites it is limited to.
    pub fn rule_sites(&self) -> Vec<(String, Option<Vec<String>>)> {
        self.rules.iter().filter(|r| !self.disabled.contains(&r.id)).map(|r| (r.key.clone(), r.matcher.sites())).collect()
    }

    /// True if a page on `page` belongs with links on `host`: the same site,
    /// or another site of the same catalog app, such as Steam's store and community.
    pub fn same_place(&self, app: Option<&str>, page: &str, host: &str) -> bool {
        let covers = |s: &String| s.strip_prefix("*.").map_or(s == page, |d| page == d || page.ends_with(&s[1..]));
        crate::choices::same_site(page, host)
            || app.is_some_and(|app| {
                self.rules.iter().filter(|r| r.app.as_deref() == Some(app)).filter_map(|r| r.matcher.sites()).any(|sites| sites.iter().any(covers))
            })
    }

    /// The step that opens `url` in the fallback browser.
    pub fn fallback_step(&self, url: &Url) -> Step {
        let browser = &self.browsers[&self.fallback_browser];
        browser_step(browser, url.as_str(), None, None)
    }

    /// Decides what happens to a link. Launches nothing.
    pub fn route(&self, input: &str, ctx: Context) -> Result<Decision, String> {
        let url = parse_link(input)?;
        let mut matches = Vec::new();
        let mut winner: Option<(usize, &CompiledRule, Captures)> = None;
        for rule in self.rules.iter().filter(|r| !self.disabled.contains(&r.id)) {
            let mut captures = Captures::new();
            if rule.matcher.matches(&url, &mut captures) {
                if winner.is_none() {
                    winner = Some((matches.len(), rule, captures));
                }
                matches.push(rule_match(rule));
            }
        }

        let sensitive = winner.as_ref().is_some_and(|(_, r, _)| r.sensitive);
        let display = redact(&url, sensitive);
        let mut decision = Decision {
            sensitive,
            url: url.to_string(),
            display,
            matches,
            winner: winner.as_ref().map(|(i, _, _)| *i),
            outcome: Outcome::Ignore,
            fallback: self.fallback_step(&url),
            hands_out_web_url: false,
            private: ctx.private,
        };

        if ctx.bypass {
            decision.outcome = Outcome::Fallback { reason: "Bypassed: opened in the browser as asked.".into() };
            return Ok(decision);
        }
        if ctx.paused {
            decision.outcome = Outcome::Fallback { reason: "Routing is paused.".into() };
            return Ok(decision);
        }
        let Some((_, rule, captures)) = winner else {
            decision.outcome = Outcome::Fallback { reason: "No rule matches this link.".into() };
            return Ok(decision);
        };

        let vars = Vars::from_url(&url, &captures);
        if let Some(f) = &rule.fallback {
            match self.target_step(f, &vars) {
                Ok(Some(step)) => decision.fallback = step,
                Ok(None) => {}
                Err(e) => {
                    decision.outcome = Outcome::Fallback { reason: format!("The rule's fallback could not be built: {e}") };
                    return Ok(decision);
                }
            }
        }
        if let Some(resolver) = &rule.resolve {
            decision.outcome = Outcome::Resolve { resolver: resolver.clone() };
            return Ok(decision);
        }
        let target = rule.open.as_ref().expect("rules without a resolver have a target");
        decision.outcome = match &target.kind {
            TargetKind::Ask => Outcome::Ask,
            TargetKind::Ignore => Outcome::Ignore,
            _ => match self.target_step(target, &vars) {
                Ok(Some(step)) => {
                    decision.hands_out_web_url = hands_out(&step, &url);
                    Outcome::Open(step)
                }
                Ok(None) => Outcome::Ignore,
                Err(e) => Outcome::Fallback { reason: format!("\"{}\" could not build its target: {e}", rule.name) },
            },
        };
        Ok(decision)
    }

    fn target_step(&self, target: &CompiledTarget, vars: &Vars) -> Result<Option<Step>, String> {
        let step = match &target.kind {
            TargetKind::Uri { template } => {
                let uri = template.expand(vars);
                check_expanded_uri(&uri, template)?;
                let scheme = uri.split(':').next().unwrap_or("").to_ascii_lowercase();
                Step {
                    plan: Plan::OpenUri { uri, scheme },
                    label: target.label.clone(),
                    only_if_running: target.only_if_running.clone(),
                    container: None,
                    browser: false,
                }
            }
            TargetKind::Program { path, args, cwd } => {
                let mut out = Vec::new();
                for a in args {
                    out.push(expand_argument(a, vars)?);
                }
                Step {
                    plan: Plan::Run { program: path.clone(), args: out, cwd: cwd.clone() },
                    label: target.label.clone(),
                    only_if_running: target.only_if_running.clone(),
                    container: None,
                    browser: false,
                }
            }
            TargetKind::Browser { id, profile, container, url } => {
                let link = url.expand(vars);
                let parsed = Url::parse(&link).map_err(|e| format!("the browser address \"{link}\" is not a valid URL: {e}"))?;
                if !matches!(parsed.scheme(), "http" | "https") {
                    return Err(format!("a browser may only be sent http or https links, not \"{}\"", parsed.scheme()));
                }
                let mut step = browser_step(&self.browsers[id], parsed.as_str(), profile.as_deref(), container.as_deref());
                step.only_if_running = target.only_if_running.clone();
                step
            }
            TargetKind::Ask | TargetKind::Ignore => return Ok(None),
        };
        Ok(Some(step))
    }
}

fn rule_match(r: &CompiledRule) -> RuleMatch {
    RuleMatch {
        id: r.id.clone(),
        key: r.key.clone(),
        name: r.name.clone(),
        tier: r.tier,
        position: r.position,
        app: r.app.clone(),
        category: r.category.clone(),
        verification: r.verification,
        notice: r.notice,
    }
}

/// The first http or https link in a piece of text, such as a chat message
/// on the clipboard. Trailing punctuation that is usually not part of the
/// link, like a full stop or an unmatched closing bracket, is left out.
pub fn first_link(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let start = [lower.find("https://"), lower.find("http://")].into_iter().flatten().min()?;
    let rest = &text[start..];
    let end = rest.find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '`')).unwrap_or(rest.len());
    let mut link = &rest[..end];
    while let Some(last) = link.chars().last() {
        let drop = match last {
            ')' => link.matches('(').count() < link.matches(')').count(),
            ']' => link.matches('[').count() < link.matches(']').count(),
            '.' | ',' | ';' | ':' | '!' | '?' | '\'' => true,
            _ => false,
        };
        if !drop {
            break;
        }
        link = &link[..link.len() - last.len_utf8()];
    }
    (link.len() > "https://".len()).then(|| link.to_owned())
}

/// Parses an incoming link. Anything that is not a clean, absolute URL is refused.
pub fn parse_link(input: &str) -> Result<Url, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("The link is empty.".into());
    }
    if input.len() > MAX_URL_LEN {
        return Err(format!("The link is longer than {} KB.", MAX_URL_LEN / 1024));
    }
    if input.chars().any(char::is_control) {
        return Err("The link contains control characters.".into());
    }
    let url = Url::parse(input).map_err(|e| format!("This is not a valid link: {e}."))?;
    if matches!(url.scheme(), "http" | "https") && url.host_str().is_none_or(str::is_empty) {
        return Err("The link has no host name.".into());
    }
    Ok(url)
}

fn compile_match(m: &Match, place: &str, p: &mut Problems) -> Option<CompiledMatch> {
    match CompiledMatch::compile(m) {
        Ok(c) => Some(c),
        Err(e) => {
            p.errors.push(format!("{place}: {e}"));
            None
        }
    }
}

fn compile_target(t: &Target, captures: &[String], config: &Config, app_label: Option<&str>, place: &str, p: &mut Problems) -> Option<CompiledTarget> {
    let set = [t.uri.is_some(), t.program.is_some(), t.browser.is_some(), t.ask, t.ignore];
    if set.iter().filter(|x| **x).count() != 1 {
        p.errors.push(format!("{place}: set exactly one of uri, program, browser, ask, ignore"));
        return None;
    }
    if t.program.is_none() && (!t.args.is_empty() || t.cwd.is_some()) {
        p.errors.push(format!("{place}: args and cwd only work with program"));
    }
    if t.browser.is_none() && (t.profile.is_some() || t.container.is_some() || t.url.is_some()) {
        p.errors.push(format!("{place}: profile, container and url only work with browser"));
    }
    let (kind, label) = if let Some(uri) = &t.uri {
        let template = template(uri, captures, place, p)?;
        let scheme = template.leading_text().split(':').next().unwrap_or("").to_ascii_lowercase();
        if !template.leading_text().contains(':') || scheme.is_empty() || !scheme.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)) {
            p.errors.push(format!("{place}: the uri must start with its scheme written out, such as \"spotify:\""));
            return None;
        }
        if FORBIDDEN_URI_SCHEMES.contains(&scheme.as_str()) {
            p.errors.push(format!("{place}: \"{scheme}:\" cannot be used as a uri target. Use browser for web links"));
            return None;
        }
        (TargetKind::Uri { template }, app_label.map_or(scheme, str::to_owned))
    } else if let Some(program) = &t.program {
        if let Err(e) = check_program_path(program) {
            p.errors.push(format!("{place}: {e}"));
            return None;
        }
        let mut args = Vec::new();
        for a in &t.args {
            args.push(template(a, captures, place, p)?);
        }
        let path = PathBuf::from(program);
        let label = path.file_stem().map_or_else(|| program.clone(), |s| s.to_string_lossy().into_owned());
        (TargetKind::Program { path, args, cwd: t.cwd.as_ref().map(PathBuf::from) }, label)
    } else if let Some(id) = &t.browser {
        let Some(browser) = config.browsers.get(id) else {
            p.errors.push(format!("{place}: there is no [browsers.{id}]"));
            return None;
        };
        if (t.profile.is_some() || t.container.is_some()) && browser.kind != BrowserKind::Chromium {
            p.errors.push(format!("{place}: profile and container only work with Chromium browsers"));
        }
        for value in [&t.profile, &t.container].into_iter().flatten() {
            if value.trim().is_empty() || value.contains(['"', '\\', '/']) || value.chars().any(char::is_control) {
                p.errors.push(format!("{place}: \"{value}\" is not a valid profile or container name"));
            }
        }
        let url = template(t.url.as_deref().unwrap_or("{url}"), captures, place, p)?;
        let label = match &t.container {
            Some(c) => format!("{} ({c})", browser.name),
            None => browser.name.clone(),
        };
        (TargetKind::Browser { id: id.clone(), profile: t.profile.clone(), container: t.container.clone(), url }, label)
    } else if t.ask {
        (TargetKind::Ask, "Ask".into())
    } else {
        (TargetKind::Ignore, "Nothing".into())
    };
    if let Some(name) = &t.only_if_running
        && (!name.to_ascii_lowercase().ends_with(".exe") || name.contains(['\\', '/']))
    {
        p.errors.push(format!("{place}: only_if_running must be a file name such as Spotify.exe"));
    }
    Some(CompiledTarget { kind, label, only_if_running: t.only_if_running.clone() })
}

fn template(source: &str, captures: &[String], place: &str, p: &mut Problems) -> Option<Template> {
    match Template::parse(source).and_then(|t| t.check(captures).map(|()| t)) {
        Ok(t) => Some(t),
        Err(e) => {
            p.errors.push(format!("{place}: {e}"));
            None
        }
    }
}

/// Programs must be given by full path and be `.exe` files. Scripts are
/// refused because Windows passes their arguments through `cmd.exe`, which
/// cannot be made safe for text that comes from a link.
pub fn check_program_path(path: &str) -> Result<(), String> {
    let p = std::path::Path::new(path);
    let absolute = p.is_absolute()
        || path.starts_with("\\\\")
        || (path.len() > 2 && path.as_bytes()[1] == b':' && (path.as_bytes()[2] == b'\\' || path.as_bytes()[2] == b'/'));
    if !absolute {
        return Err(format!("\"{path}\" must be a full path, such as C:\\Program Files\\App\\app.exe"));
    }
    let ext = p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    if ext != "exe" {
        return Err(format!("\"{path}\" is not an .exe file. Scripts and shortcuts cannot be used as targets"));
    }
    Ok(())
}

/// A variable at the start of an argument must not turn it into an option.
fn expand_argument(t: &Template, vars: &Vars) -> Result<String, String> {
    let value = t.expand(vars);
    if t.starts_with_variable() && (value.starts_with('-') || value.starts_with('/')) {
        return Err(format!(
            "the argument \"{}\" would start with \"{}\", which a program could read as an option. Put fixed text before the variable",
            t.source(),
            value.chars().next().unwrap_or('-')
        ));
    }
    if value.contains('\0') {
        return Err("an argument contains a null character".into());
    }
    Ok(value)
}

fn check_expanded_uri(uri: &str, template: &Template) -> Result<(), String> {
    if uri.chars().any(|c| c.is_whitespace() || c.is_control() || c == '"') {
        return Err(format!("\"{}\" produced an address with spaces, quotes or control characters", template.source()));
    }
    if uri.len() > MAX_URL_LEN {
        return Err("the address is too long".into());
    }
    Ok(())
}

pub fn browser_step(browser: &Browser, url: &str, profile: Option<&str>, container: Option<&str>) -> Step {
    let mut args = Vec::new();
    match browser.kind {
        BrowserKind::Chromium => {
            if let Some(p) = profile {
                args.push(format!("--profile-directory={p}"));
            }
            if let Some(c) = container {
                args.push(format!("--container={c}"));
            }
            // The same switch Chromium browsers register with Windows: the
            // rest of the command line is one link, never an option.
            args.push("--single-argument".into());
            args.push(url.to_owned());
        }
        BrowserKind::Firefox => {
            args.extend(["-osint".to_owned(), "-url".to_owned(), url.to_owned()]);
        }
        BrowserKind::Other => {
            let parsed = Url::parse(url).expect("checked by the caller");
            let vars = Vars::from_url(&parsed, &Captures::new());
            if browser.args.is_empty() {
                args.push(url.to_owned());
            } else {
                args.extend(browser.args.iter().filter_map(|a| Template::parse(a).ok()).map(|t| t.expand(&vars)));
            }
        }
    }
    let label = match container {
        Some(c) => format!("{} ({c})", browser.name),
        None => browser.name.clone(),
    };
    Step {
        plan: Plan::Run { program: PathBuf::from(&browser.path), args, cwd: None },
        label,
        only_if_running: None,
        container: container.map(str::to_owned),
        browser: true,
    }
}

/// True when the step passes the original web link to another application,
/// which could send it back to the router.
fn hands_out(step: &Step, url: &Url) -> bool {
    let raw = url.as_str();
    let encoded = crate::template::percent_encode(raw);
    let contains = |s: &str| s.contains(raw) || s.contains(&encoded);
    match &step.plan {
        Plan::OpenUri { uri, .. } => contains(uri),
        Plan::Run { args, .. } => !step.browser && args.iter().any(|a| contains(a)),
    }
}
