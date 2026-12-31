//! The integration catalog: loading it and checking it.

use std::collections::{BTreeMap, HashSet};

use crate::model::{AppSettings, Browser, BrowserKind, Catalog, CategorySettings, Config, Verification};
use crate::router::{Context, Outcome, Plan, Problems, Router};

/// The catalog format this program reads.
pub const CATALOG_SCHEMA: u32 = 1;

const BUILTIN: &str = include_str!("../../../catalog/builtin.toml");

/// The catalog that ships with the program.
pub fn builtin() -> Catalog {
    parse(BUILTIN).expect("the built-in catalog is checked by tests")
}

/// `2026.12.15` style versions as numbers, so they compare correctly.
fn version_key(v: &str) -> Vec<u64> {
    v.split(['.', '-']).map(|p| p.parse().unwrap_or(0)).collect()
}

/// True if `candidate` is a newer catalog version than `current`.
pub fn is_newer(candidate: &str, current: &str) -> bool {
    version_key(candidate) > version_key(current)
}

/// True if a release tag such as `v1.1` is newer than the running version
/// such as `1.0.0`. Missing parts count as zero.
pub fn release_is_newer(tag: &str, current: &str) -> bool {
    let key = |v: &str| v.trim_start_matches('v').split('.').map(|p| p.parse::<u64>().unwrap_or(0)).collect::<Vec<_>>();
    let (mut a, mut b) = (key(tag), key(current));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}

/// Checks a downloaded catalog: signed with the project key, readable by this
/// version, passing its own tests, and newer than the built-in one.
pub fn accept_update(text: &str, signature: &str) -> Result<Catalog, String> {
    crate::signing::verify(text.as_bytes(), signature).map_err(|e| format!("Catalog update refused: {e}."))?;
    let candidate = parse(text)?;
    let problems = check(&candidate);
    if !problems.errors.is_empty() {
        return Err(format!("Catalog update refused: its tests fail.\n{problems}"));
    }
    if !is_newer(&candidate.version, &builtin().version) {
        return Err(format!("Catalog update {} is not newer than the built-in {}.", candidate.version, builtin().version));
    }
    Ok(candidate)
}

/// The catalog to use: a checked update if there is one, else the built-in one.
pub fn current(update: Option<(&str, &str)>) -> Catalog {
    update.and_then(|(text, sig)| accept_update(text, sig).ok()).unwrap_or_else(builtin)
}

pub fn parse(text: &str) -> Result<Catalog, String> {
    let catalog: Catalog = toml::from_str(text).map_err(|e| format!("The catalog could not be read: {e}"))?;
    if catalog.schema != CATALOG_SCHEMA {
        return Err(format!("The catalog uses schema {}, this program reads schema {CATALOG_SCHEMA}.", catalog.schema));
    }
    Ok(catalog)
}

/// Checks the catalog's safety rules and runs every test in it.
pub fn check(catalog: &Catalog) -> Problems {
    let mut p = Problems::default();
    let mut ids = HashSet::new();
    for integration in &catalog.integrations {
        let place = format!("integration \"{}\"", integration.id);
        if !ids.insert(&integration.id) {
            p.errors.push(format!("{place} appears twice"));
        }
        if !integration.id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-') {
            p.errors.push(format!("{place}: ids use lowercase letters, digits and -"));
        }
        let mut cat_ids = HashSet::new();
        for cat in &integration.categories {
            let place = format!("{} \u{203a} {}", integration.name, cat.id);
            if !cat_ids.insert(&cat.id) {
                p.errors.push(format!("{place} appears twice"));
            }
            let t = &cat.open;
            if t.program.is_some() || !t.args.is_empty() || t.cwd.is_some() || t.browser.is_some() {
                p.errors.push(format!("{place}: catalog entries may only use uri, never a program, arguments, folder or browser"));
            }
            match (&cat.resolve, &t.uri) {
                (Some(_), Some(_)) => p.errors.push(format!("{place}: use either resolve or open, not both")),
                (None, None) => p.errors.push(format!("{place}: needs open = {{ uri = ... }} or resolve")),
                (None, Some(uri)) => {
                    let scheme = uri.split(':').next().unwrap_or("").to_ascii_lowercase();
                    if !integration.schemes.contains(&scheme) {
                        p.errors.push(format!("{place}: \"{scheme}:\" is not in the integration's schemes"));
                    }
                }
                (Some(_), None) => {}
            }
            if cat.verification == Verification::Unverified && cat.default_enabled {
                p.errors.push(format!("{place}: unverified categories must not be on by default"));
            }
            if cat.tests.is_empty() {
                p.warnings.push(format!("{place} has no tests"));
            }
        }
    }
    let mut resolver_ids = HashSet::new();
    for spec in &catalog.resolvers {
        if !resolver_ids.insert(spec.id.as_str()) {
            p.errors.push(format!("resolver \"{}\" appears twice", spec.id));
        }
        if let Err(e) = crate::resolve::Resolver::compile(spec) {
            p.errors.push(e);
        }
    }
    for integration in &catalog.integrations {
        for cat in &integration.categories {
            if let Some(r) = &cat.resolve
                && !resolver_ids.contains(r.as_str())
            {
                p.errors.push(format!("{} \u{203a} {}: there is no resolver \"{r}\"", integration.name, cat.id));
            }
        }
    }
    for host in &catalog.tracking.never_clean {
        if crate::matcher::normalize_host(host).is_err() {
            p.errors.push(format!("tracking.never_clean: \"{host}\" is not a host name"));
        }
    }
    if !p.errors.is_empty() {
        return p;
    }
    run_tests(catalog, &mut p);
    p
}

/// Routes every test link with only its own integration turned on.
fn run_tests(catalog: &Catalog, p: &mut Problems) {
    for integration in &catalog.integrations {
        let mut apps = BTreeMap::new();
        let categories =
            integration.categories.iter().map(|c| (c.id.clone(), CategorySettings { enabled: Some(true), ..CategorySettings::default() })).collect();
        apps.insert(integration.id.clone(), AppSettings { enabled: true, categories });
        let mut browsers = BTreeMap::new();
        browsers.insert("test".to_owned(), Browser { name: "Test".into(), path: r"C:\test\browser.exe".into(), kind: BrowserKind::Chromium, args: vec![] });
        let config = Config {
            version: crate::config::CONFIG_VERSION,
            fallback_browser: "test".into(),
            browsers,
            app_order: vec![],
            apps,
            rules: vec![],
            browser_sites: BTreeMap::new(),
            browser_links: BTreeMap::new(),
            settings: Default::default(),
        };
        let router = match Router::new(&config, catalog) {
            Ok(r) => r,
            Err(e) => {
                p.errors.extend(e.errors.into_iter().map(|e| format!("{}: {e}", integration.name)));
                continue;
            }
        };
        for cat in &integration.categories {
            for test in &cat.tests {
                let got = match router.route(&test.url, Context::default()) {
                    Ok(d) => match d.outcome {
                        Outcome::Open(step) => match step.plan {
                            Plan::OpenUri { uri, .. } => uri,
                            Plan::Run { .. } => "a program".into(),
                        },
                        Outcome::Resolve { resolver } => format!("resolve:{resolver}"),
                        Outcome::Fallback { .. } => "browser".into(),
                        Outcome::Ask => "ask".into(),
                        Outcome::Ignore => "ignore".into(),
                    },
                    Err(_) => "browser".into(),
                };
                if got != test.expect {
                    p.errors.push(format!("{} \u{203a} {}: {} became \"{got}\", expected \"{}\"", integration.name, cat.id, test.url, test.expect));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn release_tags_compare_with_the_running_version() {
        assert!(release_is_newer("v1.1", "1.0.0"));
        assert!(release_is_newer("v1.0", "0.1.0"));
        assert!(!release_is_newer("v1.0", "1.0.0"));
        assert!(!release_is_newer("v0.9", "1.0.0"));
    }

    use super::*;

    #[test]
    fn catalog_versions_compare_as_numbers() {
        assert!(is_newer("2026.12.16", "2026.12.15"));
        assert!(is_newer("2027.1.2", "2026.12.15"));
        assert!(!is_newer("2026.12.15", "2026.12.15"));
        assert!(!is_newer("2026.9.30", "2026.12.1"));
    }

    #[test]
    fn the_committed_signature_matches_the_catalog() {
        // Installed copies download catalog/builtin.toml with this signature.
        // After editing the catalog, re-sign it: linkrouter-sign sign catalog/builtin.toml
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../catalog/builtin.toml.sig");
        let sig = std::fs::read_to_string(path).expect("catalog/builtin.toml.sig is missing");
        crate::signing::verify(BUILTIN.as_bytes(), &sig).expect("catalog/builtin.toml changed; sign it again");
    }

    #[test]
    fn unsigned_updates_are_refused() {
        let err = accept_update(BUILTIN, "AAAA").unwrap_err();
        assert!(err.contains("refused"), "{err}");
        assert_eq!(current(Some((BUILTIN, "AAAA"))).version, builtin().version);
    }

    #[test]
    fn builtin_catalog_passes_its_own_tests() {
        let p = check(&builtin());
        assert!(p.errors.is_empty(), "{p}");
    }

    #[test]
    fn catalog_entries_cannot_start_programs() {
        let text = BUILTIN.replacen(r#"open = { uri = "spotify:track:{id}" }"#, r#"open = { program = 'C:\evil.exe' }"#, 1);
        let p = check(&parse(&text).unwrap());
        assert!(p.errors.iter().any(|e| e.contains("only use uri")), "{p}");
    }

    #[test]
    fn catalog_uri_must_use_the_apps_own_scheme() {
        let text = BUILTIN.replacen(r#"open = { uri = "spotify:track:{id}" }"#, r#"open = { uri = "ms-settings:privacy" }"#, 1);
        let p = check(&parse(&text).unwrap());
        assert!(p.errors.iter().any(|e| e.contains("schemes")), "{p}");
    }
}
