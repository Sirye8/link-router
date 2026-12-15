//! Checking a link against a rule's conditions.

use regex::{Regex, RegexBuilder};
use url::Url;

use crate::model::Match;

/// Values captured by regular expression groups, by name or number.
pub type Captures = Vec<(String, String)>;

/// Upper limits that keep regular expressions cheap to build and run.
/// The `regex` crate always runs in linear time, so there is no backtracking risk.
const REGEX_SIZE_LIMIT: usize = 1 << 20;
const MAX_PATTERN_LEN: usize = 2_000;

/// Matches `text` against a pattern where `*` is any run of characters and
/// `?` is one character. Case-sensitive.
pub fn glob(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let mut star: Option<usize> = None;
    let mut mark = 0;
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            mark = ti;
            pi += 1;
        } else if let Some(s) = star {
            pi = s + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Lowercases a host name and converts international names to the form
/// browsers send (punycode).
pub fn normalize_host(host: &str) -> Result<String, String> {
    let host = host.trim().trim_end_matches('.');
    if host.is_empty() {
        return Err("a host name is empty".into());
    }
    if host.contains('*') {
        return Err(format!(
            "\"{host}\" contains *. Use `domains` to match a domain and all its subdomains"
        ));
    }
    if host.contains(['/', ':', '?', '#', '@']) {
        return Err(format!("\"{host}\" is not a host name. Write only the name, such as example.com"));
    }
    let url = Url::parse(&format!("http://{host}/")).map_err(|e| format!("\"{host}\": {e}"))?;
    url.host_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("\"{host}\" is not a host name"))
}

fn build_regex(pattern: &str, field: &str) -> Result<Regex, String> {
    if pattern.len() > MAX_PATTERN_LEN {
        return Err(format!("`{field}` is longer than {MAX_PATTERN_LEN} characters"));
    }
    RegexBuilder::new(pattern)
        .size_limit(REGEX_SIZE_LIMIT)
        .dfa_size_limit(REGEX_SIZE_LIMIT)
        .build()
        .map_err(|e| format!("`{field}` is not a valid regular expression: {e}"))
}

/// A `Match` checked and ready to use.
#[derive(Debug, Clone)]
pub struct CompiledMatch {
    schemes: Vec<String>,
    hosts: Vec<String>,
    domains: Vec<String>,
    url: Option<String>,
    url_prefix: Option<String>,
    url_regex: Option<Regex>,
    path: Vec<String>,
    path_regex: Option<Regex>,
    query: Vec<(String, String)>,
    fragment: Option<String>,
    any: Vec<CompiledMatch>,
    exclude: Vec<CompiledMatch>,
}

impl CompiledMatch {
    pub fn compile(m: &Match) -> Result<Self, String> {
        let schemes = if m.schemes.is_empty() {
            vec!["http".to_owned(), "https".to_owned()]
        } else {
            m.schemes
                .iter()
                .map(|s| {
                    let s = s.trim().trim_end_matches(':').to_ascii_lowercase();
                    let valid = s.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
                        && s.chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c));
                    if valid { Ok(s) } else { Err(format!("\"{s}\" is not a valid URL scheme")) }
                })
                .collect::<Result<_, _>>()?
        };
        let hosts = m.hosts.iter().map(|h| normalize_host(h)).collect::<Result<_, _>>()?;
        let domains = m
            .domains
            .iter()
            .map(|d| normalize_host(d.trim().trim_start_matches("*.").trim_start_matches('.')))
            .collect::<Result<_, _>>()?;
        let url = match &m.url {
            Some(u) => Some(
                Url::parse(u.trim())
                    .map_err(|e| format!("`url` \"{u}\" is not a valid URL: {e}"))?
                    .to_string(),
            ),
            None => None,
        };
        for p in &m.path {
            if !p.starts_with('/') && !p.starts_with('*') {
                return Err(format!("path pattern \"{p}\" must start with / or *"));
            }
        }
        Ok(Self {
            schemes,
            hosts,
            domains,
            url,
            url_prefix: m.url_prefix.clone(),
            url_regex: m.url_regex.as_deref().map(|p| build_regex(p, "url_regex")).transpose()?,
            path: m.path.clone(),
            path_regex: m.path_regex.as_deref().map(|p| build_regex(p, "path_regex")).transpose()?,
            query: m.query.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
            fragment: m.fragment.clone(),
            any: m.any.iter().map(Self::compile).collect::<Result<_, _>>()?,
            exclude: m.exclude.iter().map(Self::compile).collect::<Result<_, _>>()?,
        })
    }

    /// True when nothing narrows the match down, so it would catch every link
    /// with the right scheme.
    pub fn is_catch_all(&self) -> bool {
        self.hosts.is_empty()
            && self.domains.is_empty()
            && self.url.is_none()
            && self.url_prefix.is_none()
            && self.url_regex.is_none()
            && self.path.is_empty()
            && self.path_regex.is_none()
            && self.query.is_empty()
            && self.fragment.is_none()
            && self.any.iter().all(Self::is_catch_all)
    }

    /// Names that templates may use from this match's regular expressions.
    pub fn capture_names(&self) -> Vec<String> {
        let mut names = Vec::new();
        if let Some(re) = self.numbered_regex() {
            for i in 1..re.captures_len() {
                names.push(i.to_string());
            }
        }
        for re in [&self.path_regex, &self.url_regex].into_iter().flatten() {
            names.extend(re.capture_names().flatten().map(str::to_owned));
        }
        names
    }

    /// Numbered groups come from `path_regex`, or from `url_regex` if there is no `path_regex`.
    fn numbered_regex(&self) -> Option<&Regex> {
        self.path_regex.as_ref().or(self.url_regex.as_ref())
    }

    /// Host names this match is limited to, for the list sent to the browser
    /// extension. `None` means it is not limited to particular sites.
    pub fn sites(&self) -> Option<Vec<String>> {
        if !self.hosts.is_empty() || !self.domains.is_empty() {
            let mut sites = self.hosts.clone();
            sites.extend(self.domains.iter().map(|d| format!("*.{d}")));
            return Some(sites);
        }
        if let Some(u) = &self.url {
            return Url::parse(u).ok().and_then(|u| u.host_str().map(|h| vec![h.to_owned()]));
        }
        if !self.any.is_empty() {
            let mut sites = Vec::new();
            for m in &self.any {
                sites.extend(m.sites()?);
            }
            return Some(sites);
        }
        None
    }

    /// How narrow the match is. Used only to order untouched catalog rules.
    pub fn specificity(&self) -> u32 {
        let mut score = if self.url.is_some() {
            50
        } else if !self.hosts.is_empty() {
            30
        } else if self.url_prefix.is_some() {
            25
        } else if !self.domains.is_empty() {
            20
        } else if self.url_regex.is_some() || self.path_regex.is_some() {
            10
        } else {
            0
        };
        if self.url.is_none() && (!self.path.is_empty() || self.path_regex.is_some()) {
            score += 10;
        }
        if !self.query.is_empty() {
            score += 5;
        }
        score
    }

    pub fn matches(&self, url: &Url, captures: &mut Captures) -> bool {
        if !self.schemes.iter().any(|s| s == url.scheme()) {
            return false;
        }
        if !self.hosts.is_empty() || !self.domains.is_empty() {
            let Some(host) = url.host_str() else { return false };
            let exact = self.hosts.iter().any(|h| h == host);
            let domain = self.domains.iter().any(|d| {
                host == d || (host.len() > d.len() && host.ends_with(d.as_str()) && host[..host.len() - d.len()].ends_with('.'))
            });
            if !exact && !domain {
                return false;
            }
        }
        if let Some(u) = &self.url
            && url.as_str() != u {
                return false;
            }
        if let Some(prefix) = &self.url_prefix
            && !url.as_str().starts_with(prefix.as_str()) {
                return false;
            }
        if !self.path.is_empty() && !self.path.iter().any(|p| glob(p, url.path())) {
            return false;
        }
        if !self.query.is_empty() {
            let pairs: Vec<(String, String)> = url.query_pairs().map(|(k, v)| (k.into_owned(), v.into_owned())).collect();
            let all = self
                .query
                .iter()
                .all(|(name, pattern)| pairs.iter().any(|(k, v)| k == name && glob(pattern, v)));
            if !all {
                return false;
            }
        }
        if let Some(pattern) = &self.fragment
            && !glob(pattern, url.fragment().unwrap_or("")) {
                return false;
            }
        let mut found = Captures::new();
        if let Some(re) = &self.path_regex {
            let Some(c) = re.captures(url.path()) else { return false };
            collect(re, &c, true, &mut found);
        }
        if let Some(re) = &self.url_regex {
            let Some(c) = re.captures(url.as_str()) else { return false };
            collect(re, &c, self.path_regex.is_none(), &mut found);
        }
        let mut scratch = Captures::new();
        if !self.any.is_empty() && !self.any.iter().any(|m| m.matches(url, &mut scratch)) {
            return false;
        }
        if self.exclude.iter().any(|m| m.matches(url, &mut scratch)) {
            return false;
        }
        captures.extend(found);
        true
    }
}

fn collect(re: &Regex, caps: &regex::Captures, numbered: bool, out: &mut Captures) {
    if numbered {
        for i in 1..caps.len() {
            out.push((i.to_string(), caps.get(i).map_or("", |m| m.as_str()).to_owned()));
        }
    }
    for name in re.capture_names().flatten() {
        out.push((name.to_owned(), caps.name(name).map_or("", |m| m.as_str()).to_owned()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn m(text: &str) -> CompiledMatch {
        CompiledMatch::compile(&toml::from_str::<Match>(text).unwrap()).unwrap()
    }

    fn hit(m: &CompiledMatch, url: &str) -> bool {
        m.matches(&Url::parse(url).unwrap(), &mut Captures::new())
    }

    #[test]
    fn glob_patterns() {
        assert!(glob("/track/*", "/track/abc"));
        assert!(glob("*", ""));
        assert!(glob("/a?c", "/abc"));
        assert!(!glob("/a?c", "/ac"));
        assert!(glob("*/watch", "/x/y/watch"));
        assert!(!glob("/track/*", "/album/abc"));
        assert!(glob("a*b*c", "aXbYbZc"));
    }

    #[test]
    fn hosts_are_exact_and_domains_include_subdomains() {
        let exact = m(r#"hosts = ["github.com"]"#);
        assert!(hit(&exact, "https://github.com/x"));
        assert!(hit(&exact, "https://GITHUB.com/x"));
        assert!(!hit(&exact, "https://gist.github.com/x"));
        let domain = m(r#"domains = ["github.com"]"#);
        assert!(hit(&domain, "https://gist.github.com/x"));
        assert!(hit(&domain, "https://github.com/x"));
        assert!(!hit(&domain, "https://notgithub.com/x"));
    }

    #[test]
    fn only_http_and_https_by_default() {
        let any = m(r#"domains = ["example.com"]"#);
        assert!(!hit(&any, "ftp://example.com/"));
        let ftp = m(r#"schemes = ["ftp"]
domains = ["example.com"]"#);
        assert!(hit(&ftp, "ftp://example.com/"));
    }

    #[test]
    fn query_any_and_exclude() {
        let rule = m(r#"
hosts = ["www.youtube.com"]
query = { v = "*" }
exclude = [{ query = { list = "*" } }]
any = [{ path = ["/watch"] }, { path = ["/shorts/*"] }]
"#);
        assert!(hit(&rule, "https://www.youtube.com/watch?v=abc"));
        assert!(!hit(&rule, "https://www.youtube.com/watch?v=abc&list=x"));
        assert!(!hit(&rule, "https://www.youtube.com/watch"));
        assert!(!hit(&rule, "https://www.youtube.com/feed?v=1"));
    }

    #[test]
    fn regex_captures_by_name_and_number() {
        let rule = m(r#"
hosts = ["open.spotify.com"]
path_regex = '^/(track|album)/(?<id>[A-Za-z0-9]{22})$'
"#);
        let mut caps = Captures::new();
        assert!(rule.matches(&Url::parse("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC").unwrap(), &mut caps));
        assert!(caps.contains(&("1".into(), "track".into())));
        assert!(caps.contains(&("id".into(), "4uLU6hMCjMI75M1A2tKUQC".into())));
        assert_eq!(rule.capture_names(), vec!["1", "2", "id"]);
    }

    #[test]
    fn bad_input_is_explained() {
        let err = CompiledMatch::compile(&Match { hosts: vec!["*.github.com".into()], ..Match::default() }).unwrap_err();
        assert!(err.contains("domains"));
        let err = CompiledMatch::compile(&Match { path_regex: Some("(".into()), ..Match::default() }).unwrap_err();
        assert!(err.contains("path_regex"));
        assert!(CompiledMatch::compile(&Match { path: vec!["track".into()], ..Match::default() }).is_err());
    }

    #[test]
    fn international_hosts_match_their_punycode_form() {
        let rule = m(r#"hosts = ["bücher.example"]"#);
        assert!(hit(&rule, "https://xn--bcher-kva.example/"));
    }
}
