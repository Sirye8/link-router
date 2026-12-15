//! Short-link resolution over the network. Every request goes over HTTPS to
//! a host on the resolver's list, and every address those hosts resolve to
//! must be on the public internet. Redirects are followed one at a time and
//! checked again. Pages are read up to a size limit and never run.

use std::io::Read;
use std::time::{Duration, Instant};

use linkrouter_core::resolve::{Next, Resolver, is_public_ip};
use ureq::Agent;
use ureq::config::Config;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver as DnsResolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use url::Url;

/// Looks up names normally, then drops every private, loopback or other
/// special address. Applied at connection time, so a name that changes to a
/// local address between requests (DNS rebinding) is still refused.
#[derive(Debug, Default)]
struct PublicOnly(DefaultResolver);

impl DnsResolver for PublicOnly {
    fn resolve(&self, uri: &ureq::http::Uri, config: &Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let all = self.0.resolve(uri, config, timeout)?;
        let mut public = self.empty();
        for addr in all.iter().filter(|a| is_public_ip(a.ip())) {
            public.push(*addr);
        }
        if public.is_empty() {
            return Err(ureq::Error::HostNotFound);
        }
        Ok(public)
    }
}

/// Follows a short link to the link it stands for.
pub fn resolve(resolver: &Resolver, start: &Url) -> Result<String, String> {
    let deadline = Instant::now() + Duration::from_millis(u64::from(resolver.timeout_ms));
    let mut current = start.clone();
    for _ in 0..resolver.max_hops {
        if !resolver.allows(&current) {
            return Err(format!("{} is not an allowed short-link host", current.host_str().unwrap_or("?")));
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("the short link took too long to answer".into());
        }
        let config = Agent::config_builder()
            .https_only(true)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(left))
            .user_agent("Mozilla/5.0 (Windows NT 10.0; Win64; x64) LinkRouter")
            .build();
        let agent = Agent::with_parts(config, DefaultConnector::new(), PublicOnly::default());
        let mut response = agent.get(current.as_str()).call().map_err(|e| describe(&e))?;
        let status = response.status().as_u16();
        let location = (300..400)
            .contains(&status)
            .then(|| response.headers().get("location").and_then(|v| v.to_str().ok()).map(str::to_owned))
            .flatten();
        let body = if location.is_none() && status == 200 {
            let kind = response.headers().get("content-type").and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
            if !kind.starts_with("text/") && !kind.contains("html") {
                return Err("the short link returned a file instead of a page".into());
            }
            let mut buf = Vec::new();
            response
                .body_mut()
                .as_reader()
                .take(u64::from(resolver.max_bytes))
                .read_to_end(&mut buf)
                .map_err(|e| format!("the short link's page could not be read: {e}"))?;
            Some(String::from_utf8_lossy(&buf).into_owned())
        } else if location.is_none() {
            return Err(format!("the short link service answered {status}"));
        } else {
            None
        };
        match resolver.step(&current, location.as_deref(), body.as_deref()) {
            Next::Found(url) => return Ok(url),
            Next::Follow(next) => current = next,
            Next::Fail(reason) => return Err(reason),
        }
    }
    Err("the short link redirected too many times".into())
}

fn describe(e: &ureq::Error) -> String {
    match e {
        ureq::Error::HostNotFound => "the short link's server could not be found, or it pointed to a private address".into(),
        ureq::Error::Timeout(_) => "the short link took too long to answer".into(),
        ureq::Error::Io(io) => format!("no connection: {io}"),
        other => format!("the short link failed: {other}"),
    }
}
