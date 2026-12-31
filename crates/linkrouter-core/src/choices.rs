//! What happens to links clicked inside a browser: offer the app, open it, or
//! leave the link alone. The user can choose for a whole site or for one kind
//! of link, for good (in `config.toml`) or for a while (in `state.toml`).
//! Links from other programs are not affected.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::matcher::normalize_host;
use crate::model::Config;
use crate::router::Router;

/// What a click in a browser does when a rule would open the link elsewhere.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Clicks {
    /// Open the page as usual and offer the app in a small popup.
    #[default]
    Ask,
    /// Open the app instead of the page.
    App,
    /// Like `App`, but clicks made on the site itself stay there, so its
    /// web version can still be used.
    AppFromOtherSites,
    /// Open the page and don't ask.
    Browser,
}

impl Clicks {
    pub const ALL: [Clicks; 4] = [Clicks::Ask, Clicks::App, Clicks::AppFromOtherSites, Clicks::Browser];

    /// As written in the configuration.
    pub fn id(self) -> &'static str {
        match self {
            Clicks::Ask => "ask",
            Clicks::App => "app",
            Clicks::AppFromOtherSites => "app-from-other-sites",
            Clicks::Browser => "browser",
        }
    }

    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.id() == text)
    }

    /// Some clicks may open the app, so the extension has to hold them.
    fn holds(self) -> bool {
        matches!(self, Clicks::App | Clicks::AppFromOtherSites)
    }
}

/// What a choice is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Scope {
    /// Every link to this host and its subdomains.
    Site(String),
    /// Every link one rule matches, such as `spotify.album`. See `RuleMatch::key`.
    Links(String),
}

impl Scope {
    /// Checks and tidies a scope that came from outside.
    pub fn checked(self) -> Result<Self, String> {
        match self {
            Scope::Site(s) => {
                let s = s.trim();
                // A pasted link works as well as a site name.
                let host = url::Url::parse(s).ok().filter(|u| u.has_host()).and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_else(|| s.to_owned());
                normalize_host(host.trim_start_matches("*.")).map(Scope::Site).map_err(|_| format!("\"{s}\" is not a site name, such as open.spotify.com."))
            }
            Scope::Links(k) if k.trim().is_empty() => Err("The kind of link is missing.".into()),
            links => Ok(links),
        }
    }
}

/// A choice that ends by itself.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Timed {
    pub clicks: Clicks,
    /// Unix time.
    pub until: u64,
    pub scope: Scope,
}

/// The choice that applies to a link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Found {
    pub clicks: Clicks,
    /// What was chosen. `None` means the general setting.
    pub scope: Option<Scope>,
    pub until: Option<u64>,
}

/// All choices in force.
pub struct Choices<'a> {
    general: Clicks,
    sites: &'a BTreeMap<String, Clicks>,
    links: &'a BTreeMap<String, Clicks>,
    timed: Vec<&'a Timed>,
}

impl<'a> Choices<'a> {
    pub fn new(config: &'a Config, timed: &'a [Timed], now: u64) -> Self {
        Self {
            general: config.settings.browser_clicks,
            sites: &config.browser_sites,
            links: &config.browser_links,
            timed: timed.iter().filter(|t| t.until > now).collect(),
        }
    }

    /// A choice made for exactly this scope. One with a time limit goes first.
    pub fn exact(&self, scope: &Scope) -> Option<Found> {
        if let Some(t) = self.timed.iter().find(|t| t.scope == *scope) {
            return Some(Found { clicks: t.clicks, scope: Some(scope.clone()), until: Some(t.until) });
        }
        let clicks = match scope {
            Scope::Site(s) => self.sites.get(s),
            Scope::Links(k) => self.links.get(k),
        };
        clicks.map(|&clicks| Found { clicks, scope: Some(scope.clone()), until: None })
    }

    fn site(&self, host: &str) -> Found {
        let mut rest = Some(host);
        while let Some(h) = rest {
            if let Some(f) = self.exact(&Scope::Site(h.to_owned())) {
                return f;
            }
            rest = h.split_once('.').map(|(_, parent)| parent);
        }
        Found { clicks: self.general, scope: None, until: None }
    }

    /// The kind of link goes before the site, and the site before the general setting.
    pub fn find(&self, host: &str, key: &str) -> Found {
        self.exact(&Scope::Links(key.to_owned())).unwrap_or_else(|| self.site(host))
    }

    /// Sites chosen to open the app.
    fn held_sites(&self) -> impl Iterator<Item = &str> {
        let timed = self.timed.iter().filter_map(|t| match &t.scope {
            Scope::Site(s) => Some(s.as_str()),
            _ => None,
        });
        timed.chain(self.sites.keys().map(String::as_str)).filter(|s| self.site(s).clicks.holds())
    }

    /// Sites whose clicks the extension must hold and ask about, as `host` or
    /// `*.domain`. `None` means every site. May name too many, never too few.
    pub fn hold(&self, router: &Router) -> Option<Vec<String>> {
        let mut out = Vec::new();
        for (key, sites) in router.rule_sites() {
            let kind = self.exact(&Scope::Links(key)).map(|f| f.clicks.holds());
            if kind == Some(false) {
                continue;
            }
            match sites {
                None if kind == Some(true) || self.general.holds() => return None,
                // The rule works on any site, so only sites chosen by name count.
                None => {
                    for s in self.held_sites() {
                        out.extend([s.to_owned(), format!("*.{s}")]);
                    }
                }
                Some(sites) => {
                    for s in sites {
                        let bare = s.strip_prefix("*.").unwrap_or(&s);
                        if s != bare {
                            for chosen in self.held_sites().filter(|c| c.ends_with(&s[1..])) {
                                out.extend([chosen.to_owned(), format!("*.{chosen}")]);
                            }
                        }
                        if kind == Some(true) || self.site(bare).clicks.holds() {
                            out.push(s);
                        }
                    }
                }
            }
        }
        out.sort();
        out.dedup();
        Some(out)
    }
}

/// True if both hosts belong to one site, such as `www.` and `open.` of the same domain.
pub fn same_site(a: &str, b: &str) -> bool {
    let tail = |h: &str| h.rsplitn(3, '.').take(2).map(str::to_ascii_lowercase).collect::<Vec<_>>();
    a.eq_ignore_ascii_case(b) || (a.contains('.') && b.contains('.') && tail(a) == tail(b))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::builtin;
    use crate::config::parse_config;

    fn config(extra: &str) -> Config {
        parse_config(&format!(
            "version = 1\nfallback_browser = \"edge\"\n[browsers.edge]\nname = \"Edge\"\npath = 'C:\\Edge\\msedge.exe'\nkind = \"chromium\"\n[apps.spotify]\nenabled = true\n{extra}"
        ))
        .unwrap()
    }

    #[test]
    fn asks_unless_told_otherwise_and_holds_nothing() {
        let c = config("");
        let choices = Choices::new(&c, &[], 0);
        assert_eq!(choices.find("open.spotify.com", "spotify.album").clicks, Clicks::Ask);
        assert_eq!(choices.hold(&Router::new(&c, &builtin()).unwrap()), Some(vec![]));
    }

    #[test]
    fn the_kind_of_link_goes_before_the_site() {
        let c = config("[browser_sites]\n\"spotify.com\" = \"app\"\n[browser_links]\n\"spotify.album\" = \"browser\"\n");
        let choices = Choices::new(&c, &[], 0);
        assert_eq!(choices.find("open.spotify.com", "spotify.album").clicks, Clicks::Browser);
        assert_eq!(choices.find("open.spotify.com", "spotify.track").clicks, Clicks::App);
        assert_eq!(choices.find("notspotify.com", "spotify.track").clicks, Clicks::Ask);
        assert_eq!(choices.hold(&Router::new(&c, &builtin()).unwrap()), Some(vec!["open.spotify.com".into()]));
    }

    #[test]
    fn timed_choices_win_until_they_end() {
        let c = config("[browser_sites]\n\"open.spotify.com\" = \"browser\"\n");
        let timed = [Timed { clicks: Clicks::App, until: 100, scope: Scope::Site("open.spotify.com".into()) }];
        assert_eq!(Choices::new(&c, &timed, 99).find("open.spotify.com", "x").clicks, Clicks::App);
        assert_eq!(Choices::new(&c, &timed, 100).find("open.spotify.com", "x").clicks, Clicks::Browser);
    }

    #[test]
    fn rules_for_any_site_hold_only_what_was_chosen() {
        let rule = "[[rule]]\nname = \"PDF\"\nmatch = { path = [\"*.pdf\"] }\nopen = { uri = \"pdf:{url}\" }\n";
        let hold = |extra: &str| {
            let c = config(&format!("{rule}{extra}"));
            Choices::new(&c, &[], 0).hold(&Router::new(&c, &builtin()).unwrap())
        };
        assert_eq!(hold(""), Some(vec![]));
        assert_eq!(hold("[browser_sites]\n\"a.com\" = \"app\"\n"), Some(vec!["*.a.com".into(), "a.com".into()]));
        assert_eq!(hold("[browser_links]\nPDF = \"app\"\n"), None);
        assert_eq!(hold("[settings]\nbrowser_clicks = \"app\"\n"), None);
    }

    #[test]
    fn choices_for_part_of_a_wildcard_are_held() {
        let c = config(
            "[[rule]]\nname = \"W\"\nmatch = { domains = [\"example.com\"] }\nopen = { uri = \"w:{path}\" }\n[browser_sites]\n\"docs.example.com\" = \"app\"\n",
        );
        let hold = Choices::new(&c, &[], 0).hold(&Router::new(&c, &builtin()).unwrap()).unwrap();
        assert_eq!(hold, ["*.docs.example.com", "docs.example.com"]);
    }

    #[test]
    fn scopes_from_outside_are_checked() {
        assert_eq!(Scope::Site(" https://Open.Spotify.com/album/1 ".into()).checked(), Ok(Scope::Site("open.spotify.com".into())));
        assert_eq!(Scope::Site("*.example.com".into()).checked(), Ok(Scope::Site("example.com".into())));
        assert!(Scope::Site("not a site".into()).checked().is_err());
        assert!(Scope::Links(" ".into()).checked().is_err());
    }

    #[test]
    fn one_site_across_subdomains() {
        assert!(same_site("open.spotify.com", "www.spotify.com") && same_site("a.com", "a.com"));
        assert!(!same_site("open.spotify.com", "reddit.com") && !same_site("localhost", "a.localhost"));
    }
}
