//! Templates such as `spotify:track:{id}`. A variable is replaced with its
//! value as plain text, never interpreted. `{{` and `}}` write a brace.

use std::collections::HashMap;

use url::Url;

use crate::matcher::Captures;

/// Variables every template may use, in addition to `seg1`, `seg2`, ... and
/// the groups of the rule's regular expressions.
pub const BUILT_IN: &[&str] = &["url", "encoded_url", "scheme", "host", "domain", "path", "query", "fragment"];

#[derive(Debug, Clone, PartialEq)]
enum Part {
    Text(String),
    Var(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Template {
    source: String,
    parts: Vec<Part>,
}

impl Template {
    pub fn parse(source: &str) -> Result<Self, String> {
        let mut parts = Vec::new();
        let mut text = String::new();
        let mut chars = source.chars().peekable();
        while let Some(c) = chars.next() {
            match c {
                '{' if chars.peek() == Some(&'{') => {
                    chars.next();
                    text.push('{');
                }
                '}' if chars.peek() == Some(&'}') => {
                    chars.next();
                    text.push('}');
                }
                '{' => {
                    let mut name = String::new();
                    loop {
                        match chars.next() {
                            Some('}') => break,
                            Some(c) if c.is_ascii_alphanumeric() || c == '_' => name.push(c),
                            Some(c) => return Err(format!("\"{source}\": '{c}' is not allowed in a variable name")),
                            None => return Err(format!("\"{source}\": a {{ is not closed")),
                        }
                    }
                    if name.is_empty() {
                        return Err(format!("\"{source}\": empty variable {{}}"));
                    }
                    if !text.is_empty() {
                        parts.push(Part::Text(std::mem::take(&mut text)));
                    }
                    parts.push(Part::Var(name));
                }
                '}' => return Err(format!("\"{source}\": a }} has no matching {{. Write }}}} for a brace")),
                c => text.push(c),
            }
        }
        if !text.is_empty() {
            parts.push(Part::Text(text));
        }
        Ok(Self { source: source.to_owned(), parts })
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn variables(&self) -> impl Iterator<Item = &str> {
        self.parts.iter().filter_map(|p| match p {
            Part::Var(v) => Some(v.as_str()),
            Part::Text(_) => None,
        })
    }

    /// The fixed text the template starts with, before any variable.
    pub fn leading_text(&self) -> &str {
        match self.parts.first() {
            Some(Part::Text(t)) => t,
            _ => "",
        }
    }

    pub fn starts_with_variable(&self) -> bool {
        matches!(self.parts.first(), Some(Part::Var(_)))
    }

    /// Checks that every variable will have a value.
    pub fn check(&self, captures: &[String]) -> Result<(), String> {
        for name in self.variables() {
            let known = BUILT_IN.contains(&name)
                || captures.iter().any(|c| c == name)
                || name.strip_prefix("seg").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()));
            if !known {
                let hint = if name.chars().all(|c| c.is_ascii_digit()) {
                    "Numbered groups need a matching group in path_regex or url_regex."
                } else {
                    "Use one of the built-in variables, segN, or a named group from the rule's regex."
                };
                return Err(format!("\"{}\" uses {{{name}}}, which has no value. {hint}", self.source));
            }
        }
        Ok(())
    }

    pub fn expand(&self, vars: &Vars) -> String {
        let mut out = String::new();
        for part in &self.parts {
            match part {
                Part::Text(t) => out.push_str(t),
                Part::Var(v) => out.push_str(vars.get(v)),
            }
        }
        out
    }
}

/// Values for template variables, taken from a link and the rule's captures.
#[derive(Debug, Clone, Default)]
pub struct Vars(HashMap<String, String>);

impl Vars {
    pub fn from_url(url: &Url, captures: &Captures) -> Self {
        let mut map = HashMap::new();
        let host = url.host_str().unwrap_or("").to_owned();
        map.insert("url".into(), url.as_str().to_owned());
        map.insert("encoded_url".into(), percent_encode(url.as_str()));
        map.insert("scheme".into(), url.scheme().to_owned());
        map.insert("domain".into(), host.strip_prefix("www.").unwrap_or(&host).to_owned());
        map.insert("host".into(), host);
        map.insert("path".into(), url.path().to_owned());
        map.insert("query".into(), url.query().unwrap_or("").to_owned());
        map.insert("fragment".into(), url.fragment().unwrap_or("").to_owned());
        if let Some(segments) = url.path_segments() {
            for (i, s) in segments.enumerate() {
                map.insert(format!("seg{}", i + 1), s.to_owned());
            }
        }
        for (name, value) in captures {
            map.insert(name.clone(), value.clone());
        }
        Self(map)
    }

    /// Unknown names and missing path segments give an empty string.
    pub fn get(&self, name: &str) -> &str {
        self.0.get(name).map_or("", String::as_str)
    }
}

/// Percent-encodes everything except unreserved characters (RFC 3986).
pub fn percent_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 3);
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(url: &str, caps: &[(&str, &str)]) -> Vars {
        let caps: Captures = caps.iter().map(|(a, b)| ((*a).into(), (*b).into())).collect();
        Vars::from_url(&Url::parse(url).unwrap(), &caps)
    }

    #[test]
    fn expands_variables_and_braces() {
        let t = Template::parse("spotify:{1}:{id} {{x}}").unwrap();
        let v = vars("https://open.spotify.com/track/abc", &[("1", "track"), ("id", "abc")]);
        assert_eq!(t.expand(&v), "spotify:track:abc {x}");
        assert_eq!(t.leading_text(), "spotify:");
    }

    #[test]
    fn built_in_variables() {
        let v = vars("https://www.Example.com/a/b?x=1#top", &[]);
        let t = Template::parse("{scheme}|{host}|{domain}|{path}|{query}|{fragment}|{seg2}|{seg9}").unwrap();
        assert_eq!(t.expand(&v), "https|www.example.com|example.com|/a/b|x=1|top|b|");
        assert_eq!(v.get("encoded_url"), "https%3A%2F%2Fwww.example.com%2Fa%2Fb%3Fx%3D1%23top");
    }

    #[test]
    fn values_are_inserted_as_plain_text() {
        let v = vars("https://example.com/a", &[("id", "{url}")]);
        assert_eq!(Template::parse("x:{id}").unwrap().expand(&v), "x:{url}");
    }

    #[test]
    fn checks_variables() {
        assert!(Template::parse("x:{id}").unwrap().check(&["id".into()]).is_ok());
        assert!(Template::parse("x:{seg3}").unwrap().check(&[]).is_ok());
        assert!(Template::parse("x:{nope}").unwrap().check(&[]).is_err());
        assert!(Template::parse("x:{1}").unwrap().check(&[]).is_err());
        assert!(Template::parse("x:{a b}").is_err());
        assert!(Template::parse("x:{a").is_err());
        assert!(Template::parse("x:}").is_err());
    }
}
