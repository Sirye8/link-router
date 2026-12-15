//! Versions of a link that are safe to show and store.

use url::Url;

/// Path parts that always mean the rest of the link is private.
const SENSITIVE_PATHS: &[&str] = &["/socialsession/"];

/// Removes query values, the fragment and any user name or password. When
/// `sensitive` is set, or the link is a known private kind such as a Jam
/// invitation, only the scheme and host are kept.
pub fn redact(url: &Url, sensitive: bool) -> String {
    let host = url.host_str().unwrap_or("");
    let port = url.port().map(|p| format!(":{p}")).unwrap_or_default();
    if sensitive || SENSITIVE_PATHS.iter().any(|p| url.path().contains(p)) {
        return format!("{}://{host}{port}/\u{2026} (private link hidden)", url.scheme());
    }
    let mut out = if url.cannot_be_a_base() {
        format!("{}:{}", url.scheme(), url.path())
    } else {
        format!("{}://{host}{port}{}", url.scheme(), url.path())
    };
    let names: Vec<String> = url.query_pairs().map(|(k, _)| format!("{k}=\u{2026}")).collect();
    if !names.is_empty() {
        out.push('?');
        out.push_str(&names.join("&"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(url: &str, sensitive: bool) -> String {
        redact(&Url::parse(url).unwrap(), sensitive)
    }

    #[test]
    fn removes_query_values_fragment_and_credentials() {
        assert_eq!(r("https://user:pw@example.com/a?token=abc&x=1#frag", false), "https://example.com/a?token=\u{2026}&x=\u{2026}");
    }

    #[test]
    fn hides_private_links() {
        assert_eq!(r("https://example.com/secret/123", true), "https://example.com/\u{2026} (private link hidden)");
        assert_eq!(r("https://open.spotify.com/socialsession/AbC123?si=x", false), "https://open.spotify.com/\u{2026} (private link hidden)");
    }
}
