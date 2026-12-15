//! The parts of short-link resolution that need no network: which hosts may
//! be contacted, and how the address is read from a redirect or a page.
//! The engine does the requests; it calls `step` after each one.

use regex::{Regex, RegexBuilder};
use url::Url;

use crate::matcher::normalize_host;
use crate::model::ResolverSpec;

#[derive(Debug, Clone)]
pub struct Resolver {
    pub id: String,
    hosts: Vec<String>,
    pub max_hops: u8,
    pub timeout_ms: u32,
    pub max_bytes: u32,
    extracts: Vec<(Regex, String)>,
}

/// What to do after one response.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// Found the link the short link stands for.
    Found(String),
    /// Follow this redirect.
    Follow(Url),
    /// Give up, for this reason.
    Fail(String),
}

impl Resolver {
    pub fn compile(spec: &ResolverSpec) -> Result<Self, String> {
        let mut hosts = Vec::new();
        for h in &spec.hosts {
            hosts.push(normalize_host(h).map_err(|e| format!("resolver {}: {e}", spec.id))?);
        }
        if hosts.is_empty() {
            return Err(format!("resolver {} has no hosts", spec.id));
        }
        if !(1..=10).contains(&spec.max_hops) || !(500..=15_000).contains(&spec.timeout_ms) || !(1024..=1024 * 1024).contains(&spec.max_bytes) {
            return Err(format!("resolver {}: limits are out of range", spec.id));
        }
        let mut extracts = Vec::new();
        for e in &spec.extracts {
            let re = RegexBuilder::new(&e.regex).size_limit(1 << 20).build().map_err(|err| format!("resolver {}: {err}", spec.id))?;
            let names: Vec<&str> = re.capture_names().flatten().collect();
            let mut rest = e.url.as_str();
            while let Some(start) = rest.find('{') {
                let end = rest[start..].find('}').ok_or_else(|| format!("resolver {}: unclosed {{ in {}", spec.id, e.url))? + start;
                let name = &rest[start + 1..end];
                if !names.contains(&name) {
                    return Err(format!("resolver {}: {{{name}}} is not a group of its pattern", spec.id));
                }
                rest = &rest[end + 1..];
            }
            if !e.url.starts_with("https://") {
                return Err(format!("resolver {}: results must be https links", spec.id));
            }
            extracts.push((re, e.url.clone()));
        }
        Ok(Self { id: spec.id.clone(), hosts, max_hops: spec.max_hops, timeout_ms: spec.timeout_ms, max_bytes: spec.max_bytes, extracts })
    }

    /// True if a request to this link is allowed: HTTPS, the default port,
    /// no user name or password, and one of the resolver's hosts.
    pub fn allows(&self, url: &Url) -> bool {
        url.scheme() == "https"
            && url.port().is_none()
            && url.username().is_empty()
            && url.password().is_none()
            && url.host_str().is_some_and(|h| self.hosts.iter().any(|a| a == h))
    }

    /// Looks for the address in one response. `location` is the redirect
    /// target, if any; `body` is the page text, if it was read.
    pub fn step(&self, current: &Url, location: Option<&str>, body: Option<&str>) -> Next {
        if let Some(loc) = location {
            if let Some(found) = self.find(loc) {
                return Next::Found(found);
            }
            return match current.join(loc) {
                Ok(next) if self.allows(&next) => Next::Follow(next),
                Ok(next) if matches!(next.scheme(), "http" | "https") => {
                    Next::Fail(format!("the short link led to {}, which is not on the allowed list", next.host_str().unwrap_or("?")))
                }
                Ok(_) => Next::Fail("the short link led to an app address that is not recognised".into()),
                Err(_) => Next::Fail("the short link sent a broken redirect".into()),
            };
        }
        if let Some(found) = body.and_then(|b| self.find(&decode(b))) {
            return Next::Found(found);
        }
        Next::Fail("no address was found in the short link's page".into())
    }

    fn find(&self, text: &str) -> Option<String> {
        for (re, template) in &self.extracts {
            if let Some(caps) = re.captures(text) {
                let mut out = template.clone();
                for name in re.capture_names().flatten() {
                    let value = caps.name(name).map_or("", |m| m.as_str());
                    // Only plain codes may come from a page, nothing else.
                    if value.is_empty() || !value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                        return None;
                    }
                    out = out.replace(&format!("{{{name}}}"), value);
                }
                return Some(out);
            }
        }
        None
    }
}

/// Undoes the common ways a page escapes `/` and `:` in links.
fn decode(body: &str) -> String {
    body.replace("\\/", "/")
        .replace("\\u002F", "/")
        .replace("\\u002f", "/")
        .replace("&#x2F;", "/")
        .replace("&#x2f;", "/")
        .replace("&#47;", "/")
        .replace("&#58;", ":")
        .replace("%2F", "/")
        .replace("%2f", "/")
        .replace("%3A", ":")
        .replace("%3a", ":")
        .replace("&amp;", "&")
}

/// True for addresses on the public internet. Used on every address a
/// resolver host name points to, so a short link can never reach this PC or
/// the local network, including through DNS rebinding.
pub fn is_public_ip(ip: std::net::IpAddr) -> bool {
    use std::net::IpAddr;
    match ip {
        IpAddr::V4(v4) => {
            let o = v4.octets();
            !(v4.is_private()
                || v4.is_loopback()
                || v4.is_link_local()
                || v4.is_broadcast()
                || v4.is_documentation()
                || v4.is_unspecified()
                || v4.is_multicast()
                || o[0] == 0
                || (o[0] == 100 && (64..128).contains(&o[1]))
                || (o[0] == 192 && o[1] == 0 && o[2] == 0)
                || (o[0] == 198 && (18..20).contains(&o[1]))
                || o[0] >= 240)
        }
        IpAddr::V6(v6) => {
            if let Some(v4) = v6.to_ipv4_mapped() {
                return is_public_ip(IpAddr::V4(v4));
            }
            let s = v6.segments();
            !(v6.is_loopback()
                || v6.is_unspecified()
                || v6.is_multicast()
                || (s[0] & 0xfe00) == 0xfc00
                || (s[0] & 0xffc0) == 0xfe80
                || (s[0] == 0x2001 && s[1] == 0xdb8)
                || (s[0] == 0x64 && s[1] == 0xff9b))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::catalog::builtin;

    fn spotify() -> Resolver {
        Resolver::compile(builtin().resolvers.iter().find(|r| r.id == "spotify").unwrap()).unwrap()
    }

    fn url(s: &str) -> Url {
        Url::parse(s).unwrap()
    }

    #[test]
    fn only_allowed_hosts_over_https() {
        let r = spotify();
        assert!(r.allows(&url("https://spotify.link/abc")));
        assert!(r.allows(&url("https://spotify.app.link/abc?x=1")));
        assert!(!r.allows(&url("http://spotify.link/abc")));
        assert!(!r.allows(&url("https://spotify.link:8443/abc")));
        assert!(!r.allows(&url("https://user@spotify.link/abc")));
        assert!(!r.allows(&url("https://evil.spotify.link.example.com/")));
        assert!(!r.allows(&url("https://127.0.0.1/")));
    }

    #[test]
    fn follows_allowed_redirects_and_refuses_others() {
        let r = spotify();
        let start = url("https://spotify.link/abc");
        assert_eq!(r.step(&start, Some("https://spotify.app.link/abc?_p=1"), None), Next::Follow(url("https://spotify.app.link/abc?_p=1")));
        assert!(matches!(r.step(&start, Some("https://evil.example/x"), None), Next::Fail(m) if m.contains("evil.example")));
        assert!(matches!(r.step(&start, Some("http://spotify.app.link/x"), None), Next::Fail(_)));
    }

    #[test]
    fn finds_jam_tokens_in_redirects_and_pages() {
        let r = spotify();
        let start = url("https://spotify.app.link/abc");
        let jam = "https://open.spotify.com/socialsession/AbCdEfGhIjKlMnOpQrStUv";
        assert_eq!(r.step(&start, Some("https://open.spotify.com/socialsession/AbCdEfGhIjKlMnOpQrStUv?si=1"), None), Next::Found(jam.into()));
        let page = r#"<script>var u = "spotify:\/\/socialsession\/AbCdEfGhIjKlMnOpQrStUv";</script>"#;
        assert_eq!(r.step(&start, None, Some(page)), Next::Found(jam.into()));
        let page = r#"<meta property="og:url" content="https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC">"#;
        assert_eq!(r.step(&start, None, Some(page)), Next::Found("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC".into()));
        assert!(matches!(r.step(&start, None, Some("<html>nothing</html>")), Next::Fail(_)));
    }

    #[test]
    fn jam_is_preferred_over_content_on_the_same_page() {
        let r = spotify();
        let page = "open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC ... open.spotify.com/socialsession/AbCdEfGhIjKlMnOpQrStUv";
        assert_eq!(
            r.step(&url("https://spotify.link/a"), None, Some(page)),
            Next::Found("https://open.spotify.com/socialsession/AbCdEfGhIjKlMnOpQrStUv".into())
        );
    }

    #[test]
    fn private_and_special_addresses_are_not_public() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "192.168.1.1",
            "172.16.0.1",
            "169.254.1.1",
            "100.64.0.1",
            "0.0.0.0",
            "::1",
            "fe80::1",
            "fd00::1",
            "::ffff:127.0.0.1",
            "224.0.0.1",
        ] {
            assert!(!is_public_ip(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["35.186.224.25", "151.101.1.1", "2600:1901::1"] {
            assert!(is_public_ip(ip.parse().unwrap()), "{ip}");
        }
    }
}
