//! Tracking cleanup: removing known tracking parameters such as `utm_source`
//! from a link. Rules always match the original link first; this only
//! changes what is opened afterwards.

use url::Url;

use crate::model::TrackingSpec;

/// The link without known tracking parameters, or `None` if nothing changed
/// or the link must not be cleaned. Everything else in the query keeps its
/// order and its exact encoding.
pub fn clean(url: &Url, spec: &TrackingSpec, extra_never_clean: &[String]) -> Option<Url> {
    let host = url.host_str()?;
    let protected = spec.never_clean.iter().chain(extra_never_clean).any(|h| host == h || host.ends_with(&format!(".{h}")));
    if protected || !matches!(url.scheme(), "http" | "https") || looks_signed(url) {
        return None;
    }
    let query = url.query()?;
    let kept: Vec<&str> = query
        .split('&')
        .filter(|pair| {
            let name = pair.split('=').next().unwrap_or("");
            let name = percent_decode(name).to_ascii_lowercase();
            !spec.params.iter().any(|p| match p.strip_suffix('*') {
                Some(prefix) => name.starts_with(&prefix.to_ascii_lowercase()),
                None => name == p.to_ascii_lowercase(),
            })
        })
        .collect();
    if kept.len() == query.split('&').count() {
        return None;
    }
    let mut out = url.clone();
    let joined = kept.join("&");
    out.set_query(if kept.is_empty() { None } else { Some(&joined) });
    Some(out)
}

/// Signed download links break if any parameter changes.
fn looks_signed(url: &Url) -> bool {
    url.query_pairs().any(|(k, _)| {
        let k = k.to_ascii_lowercase();
        k.starts_with("x-amz-") || k.starts_with("x-goog-") || matches!(k.as_str(), "signature" | "sig" | "token" | "expires" | "se" | "sp" | "sv" | "sr")
    })
}

fn percent_decode(s: &str) -> String {
    url::form_urlencoded::parse(format!("{s}=").as_bytes()).next().map(|(k, _)| k.into_owned()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> TrackingSpec {
        crate::catalog::builtin().tracking
    }

    fn cleaned(s: &str) -> Option<String> {
        clean(&Url::parse(s).unwrap(), &spec(), &[]).map(|u| u.to_string())
    }

    #[test]
    fn removes_only_known_parameters_and_keeps_the_rest_exactly() {
        assert_eq!(cleaned("https://a.com/p?b=2&utm_source=x&a=%2F1&fbclid=y#top").as_deref(), Some("https://a.com/p?b=2&a=%2F1#top"));
        assert_eq!(cleaned("https://a.com/p?UTM_Medium=x").as_deref(), Some("https://a.com/p"));
        assert_eq!(cleaned("https://a.com/p?q=1"), None);
        assert_eq!(cleaned("https://a.com/p"), None);
    }

    #[test]
    fn never_cleans_sign_in_payment_or_signed_links() {
        assert_eq!(cleaned("https://accounts.google.com/x?utm_source=a"), None);
        assert_eq!(cleaned("https://www.paypal.com/x?utm_source=a"), None);
        assert_eq!(cleaned("https://bucket.s3.amazonaws.com/f?X-Amz-Signature=1&utm_source=a"), None);
        let extra = vec!["intranet.example".to_owned()];
        assert_eq!(clean(&Url::parse("https://intranet.example/?utm_source=a").unwrap(), &spec(), &extra), None);
    }
}
