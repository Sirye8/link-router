//! The configuration and catalog formats, as read from TOML.
//!
//! These types only describe what is written in the files. `router` checks
//! them and turns them into the form used for routing.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::choices::Clicks;

/// Conditions a link must meet. Every field that is set must match (AND).
/// `any` adds alternatives (OR) and `exclude` adds exceptions (NOT).
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Match {
    /// URL schemes. Empty means `http` and `https`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub schemes: Vec<String>,
    /// Exact host names, such as `open.spotify.com`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub hosts: Vec<String>,
    /// Domains, matching the domain itself and every subdomain.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub domains: Vec<String>,
    /// One exact URL.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// The URL must start with this text.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url_prefix: Option<String>,
    /// A regular expression over the whole URL. Its groups can be used in templates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url_regex: Option<String>,
    /// Path patterns with `*` and `?`. Any one of them may match.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<String>,
    /// A regular expression over the path. Its groups can be used in templates.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path_regex: Option<String>,
    /// Query parameters: name to a value pattern. `*` means "present".
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub query: BTreeMap<String, String>,
    /// A pattern for the part after `#`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fragment: Option<String>,
    /// At least one of these must match as well.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub any: Vec<Match>,
    /// None of these may match.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub exclude: Vec<Match>,
}

/// Where a link goes. Exactly one of `uri`, `program`, `browser`, `ask` and
/// `ignore` must be set.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Target {
    /// An application address such as `spotify:track:{id}`, opened through Windows.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uri: Option<String>,
    /// Full path to an `.exe` file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub program: Option<String>,
    /// Arguments for `program`, one template per argument.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// Working folder for `program`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// The id of a browser from `[browsers]`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub browser: Option<String>,
    /// A Chromium profile folder name, such as `Profile 1`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// A Brave container name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub container: Option<String>,
    /// The address the browser opens. Defaults to `{url}`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Ask where to open the link.
    #[serde(skip_serializing_if = "is_false")]
    pub ask: bool,
    /// Do nothing with the link.
    #[serde(skip_serializing_if = "is_false")]
    pub ignore: bool,
    /// Only use this target when a process with this file name is running,
    /// such as `Spotify.exe`. Otherwise the fallback is used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub only_if_running: Option<String>,
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn yes() -> bool {
    true
}

/// A custom rule written by the user.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub name: String,
    #[serde(default = "yes")]
    pub enabled: bool,
    /// An organizing label. It has no effect on routing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    #[serde(rename = "match")]
    pub matcher: Match,
    pub open: Target,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<Target>,
    /// Hide the full link in history and logs.
    #[serde(default, skip_serializing_if = "is_false")]
    pub sensitive: bool,
    /// Overrides `settings.notices` for this rule.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notice: Option<Notices>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum BrowserKind {
    Chromium,
    Firefox,
    Other,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Browser {
    pub name: String,
    pub path: String,
    pub kind: BrowserKind,
    /// Arguments for `kind = "other"`, one template per argument. Defaults to `["{url}"]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
}

/// The user's changes to one catalog category.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct CategorySettings {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    /// Replaces the catalog's conditions. The category then counts as edited.
    #[serde(rename = "match", skip_serializing_if = "Option::is_none")]
    pub matcher: Option<Match>,
    /// Replaces the catalog's target. The category then counts as edited.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open: Option<Target>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback: Option<Target>,
}

/// The user's settings for one catalog integration.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct AppSettings {
    pub enabled: bool,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub categories: BTreeMap<String, CategorySettings>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    pub version: u32,
    /// The id of the browser used when no rule matches or a launch fails.
    pub fallback_browser: String,
    #[serde(default)]
    pub browsers: BTreeMap<String, Browser>,
    /// Order of the integrations on the Apps page, which is also their rule
    /// order. Integrations not listed follow in alphabetical order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub app_order: Vec<String>,
    #[serde(default)]
    pub apps: BTreeMap<String, AppSettings>,
    /// Custom rules, checked first, top to bottom.
    #[serde(default, rename = "rule", skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<Rule>,
    /// Links clicked in a browser, by site. Covers subdomains too.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub browser_sites: BTreeMap<String, Clicks>,
    /// Links clicked in a browser, by kind: `app.category`, or the id or name
    /// of a custom rule. Goes before `browser_sites`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub browser_links: BTreeMap<String, Clicks>,
    #[serde(default)]
    pub settings: Settings,
}

/// Everyday behaviour. Every field has a default, so the section is optional.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct Settings {
    /// The notification-area icon. Routing works the same without it.
    pub show_tray_icon: bool,
    /// "Sent to Spotify" notices with "Open in browser instead".
    pub notices: Notices,
    /// Key held while clicking to open a link in the browser: "alt" or "off".
    pub bypass_key: String,
    /// What a click in a browser does when an app could open the link.
    pub browser_clicks: Clicks,
    /// Minutes the popup leaves a site alone after showing there three times in ten minutes. 0 means it always shows.
    pub ask_again_minutes: u32,
    /// Shortcut that routes the link on the clipboard, such as "Ctrl+Alt+L". Empty turns it off.
    pub open_copied_link_shortcut: String,
    /// What happens to links while a full-screen game or presentation is in front.
    pub game_mode: GameMode,
    /// Route links clicked in Brave's private windows too. Off by default.
    pub brave_private_windows: bool,
    /// Extra programs treated as full-screen games, by file name.
    pub game_programs: Vec<String>,
    /// Remove tracking parameters such as utm_source from routed links.
    pub tracking_cleanup: bool,
    /// Hosts whose links are never cleaned, in addition to the built-in list.
    pub never_clean: Vec<String>,
    /// Activity history: "full", "sites" (site names only) or "off".
    pub history: String,
    pub history_days: u32,
    /// Internet use, one switch each.
    pub resolve_short_links: bool,
    pub check_catalog_updates: bool,
    pub check_app_updates: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            show_tray_icon: true,
            notices: Notices::FirstThree,
            bypass_key: "alt".into(),
            browser_clicks: Clicks::Ask,
            ask_again_minutes: 30,
            open_copied_link_shortcut: "Ctrl+Alt+L".into(),
            game_mode: GameMode::Hold,
            game_programs: Vec::new(),
            brave_private_windows: false,
            tracking_cleanup: false,
            never_clean: Vec::new(),
            history: "full".into(),
            history_days: 30,
            resolve_short_links: true,
            check_catalog_updates: true,
            check_app_updates: true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Notices {
    Always,
    /// The first three times for each link category.
    FirstThree,
    Never,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum GameMode {
    /// Keep links until the game or presentation ends.
    Hold,
    /// Open links at once anyway.
    Open,
    Off,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Verification {
    /// Documented by the application's maker.
    Documented,
    /// Tested on a real PC.
    Verified,
    /// Reported to work by others, not tested here.
    Community,
    /// Not known to work.
    Unverified,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogTest {
    pub url: String,
    /// The address the link should become, or `browser` if it should not match.
    pub expect: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Category {
    pub id: String,
    pub name: String,
    pub verification: Verification,
    #[serde(default)]
    pub default_enabled: bool,
    #[serde(rename = "match")]
    pub matcher: Match,
    /// Catalog targets may only use `uri`.
    #[serde(default)]
    pub open: Target,
    /// A short-link resolver to run first, such as `spotify`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolve: Option<String>,
    #[serde(default)]
    pub sensitive: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(default, rename = "test", skip_serializing_if = "Vec::is_empty")]
    pub tests: Vec<CatalogTest>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Integration {
    pub id: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub publisher: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub website: Option<String>,
    /// URI schemes the application registers, such as `spotify`.
    #[serde(default)]
    pub schemes: Vec<String>,
    /// Sources for the mappings.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<String>,
    #[serde(rename = "category")]
    pub categories: Vec<Category>,
}

#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Catalog {
    pub schema: u32,
    pub version: String,
    #[serde(rename = "integration")]
    pub integrations: Vec<Integration>,
    #[serde(default, rename = "resolver")]
    pub resolvers: Vec<ResolverSpec>,
    #[serde(default)]
    pub tracking: TrackingSpec,
}

/// How to follow a short link to the address it stands for.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ResolverSpec {
    pub id: String,
    /// Every request, including each redirect, must go to one of these hosts over HTTPS.
    pub hosts: Vec<String>,
    #[serde(default = "default_hops")]
    pub max_hops: u8,
    #[serde(default = "default_timeout")]
    pub timeout_ms: u32,
    #[serde(default = "default_max_bytes")]
    pub max_bytes: u32,
    /// Tried in order on each redirect target, then on the page text.
    #[serde(rename = "extract")]
    pub extracts: Vec<Extract>,
}

fn default_hops() -> u8 {
    5
}
fn default_timeout() -> u32 {
    5000
}
fn default_max_bytes() -> u32 {
    256 * 1024
}

/// A pattern with named groups, and the link built from them.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Extract {
    pub regex: String,
    pub url: String,
}

/// Tracking parameters that "tracking cleanup" removes.
#[derive(Debug, Clone, Default, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields, default)]
pub struct TrackingSpec {
    /// Parameter names. A trailing `*` matches any ending, as in `utm_*`.
    pub params: Vec<String>,
    /// Hosts (and their subdomains) whose links are never cleaned, such as sign-in and payment sites.
    pub never_clean: Vec<String>,
}
