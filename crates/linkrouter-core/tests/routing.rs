//! Routing decisions end to end: configuration text in, decision out.

use linkrouter_core::catalog::builtin;
use linkrouter_core::config::parse_config;
use linkrouter_core::{Context, Outcome, Plan, Router, Tier};

const HEADER: &str = r#"
version = 1
fallback_browser = "brave"

[browsers.brave]
name = "Brave"
path = 'C:\Program Files\BraveSoftware\Brave-Browser\Application\brave.exe'
kind = "chromium"

[browsers.firefox]
name = "Firefox"
path = 'C:\Program Files\Mozilla Firefox\firefox.exe'
kind = "firefox"

[apps.spotify]
enabled = true
"#;

fn router(extra: &str) -> Router {
    let config = parse_config(&format!("{HEADER}\n{extra}")).unwrap();
    match Router::new(&config, &builtin()) {
        Ok(r) => r,
        Err(p) => panic!("{p}"),
    }
}

fn problems(extra: &str) -> String {
    let config = parse_config(&format!("{HEADER}\n{extra}")).unwrap();
    Router::new(&config, &builtin()).err().map(|p| p.to_string()).unwrap_or_default()
}

fn uri(r: &Router, url: &str) -> String {
    match r.route(url, Context::default()).unwrap().outcome {
        Outcome::Open(step) => match step.plan {
            Plan::OpenUri { uri, .. } => uri,
            Plan::Run { program, args, .. } => format!("{} {}", program.display(), args.join(" ")),
        },
        other => format!("{other:?}"),
    }
}

const TRACK: &str = "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC?si=x";

#[test]
fn spotify_links_become_app_addresses() {
    let r = router("");
    assert_eq!(uri(&r, TRACK), "spotify:track:4uLU6hMCjMI75M1A2tKUQC");
    assert_eq!(uri(&r, "https://open.spotify.com/socialsession/AbCdEfGhIjKlMnOpQrStUv?si=1"), "spotify:socialsession:AbCdEfGhIjKlMnOpQrStUv");
    let d = r.route("https://spotify.link/AbCdEf12345", Context::default()).unwrap();
    assert_eq!(d.outcome, Outcome::Resolve { resolver: "spotify".into() });
}

#[test]
fn jam_tokens_never_appear_in_the_display_text() {
    let d = router("").route("https://open.spotify.com/socialsession/AbCdEfGhIjKlMnOpQrStUv", Context::default()).unwrap();
    assert!(!d.display.contains("AbCdEf"), "{}", d.display);
    let d = router("").route("https://spotify.link/AbCdEf12345", Context::default()).unwrap();
    assert!(!d.display.contains("AbCdEf12345"), "{}", d.display);
}

#[test]
fn unmatched_links_go_to_the_fallback_browser_by_path() {
    let d = router("").route("https://example.com/page", Context::default()).unwrap();
    assert!(matches!(d.outcome, Outcome::Fallback { .. }));
    let Plan::Run { program, args, .. } = &d.fallback.plan else { panic!() };
    // Compared as text: Windows paths use backslashes, which other systems do not split on.
    assert!(program.to_string_lossy().ends_with("brave.exe"), "{program:?}");
    assert_eq!(args, &["--single-argument", "https://example.com/page"]);
}

#[test]
fn custom_rules_beat_app_rules_and_order_decides_within_custom() {
    let r = router(
        r#"
[[rule]]
name = "Spotify in Firefox"
match = { hosts = ["open.spotify.com"] }
open = { browser = "firefox" }

[[rule]]
name = "Never reached for Spotify"
match = { domains = ["spotify.com"] }
open = { ignore = true }
"#,
    );
    let d = r.route(TRACK, Context::default()).unwrap();
    let w = &d.matches[d.winner.unwrap()];
    assert_eq!((w.tier, w.position, w.name.as_str()), (Tier::Custom, 1, "Spotify in Firefox"));
    assert_eq!(d.matches.len(), 3, "both custom rules and the catalog rule match");
    assert!(d.reason().contains("first matching custom rule (position 1)"), "{}", d.reason());
    assert_eq!(uri(&r, TRACK), format!("C:\\Program Files\\Mozilla Firefox\\firefox.exe -osint -url {TRACK}"));
}

#[test]
fn editing_a_category_moves_it_to_the_app_tier() {
    let r = router(
        r#"
[apps.spotify.categories.track]
open = { uri = "spotify:album:{id}" }
"#,
    );
    let d = r.route(TRACK, Context::default()).unwrap();
    assert_eq!(d.matches[d.winner.unwrap()].tier, Tier::App);
    assert_eq!(uri(&r, TRACK), "spotify:album:4uLU6hMCjMI75M1A2tKUQC");
}

#[test]
fn turning_off_an_app_or_category_stops_its_rules_only() {
    let off = router("[apps.spotify.categories.track]\nenabled = false");
    assert!(matches!(off.route(TRACK, Context::default()).unwrap().outcome, Outcome::Fallback { .. }));
    assert_eq!(uri(&off, "https://open.spotify.com/album/1DFixLWuPkv3KT3TnV35m3"), "spotify:album:1DFixLWuPkv3KT3TnV35m3");

    let config = parse_config(&HEADER.replace("enabled = true", "enabled = false")).unwrap();
    let app_off = Router::new(&config, &builtin()).unwrap();
    assert!(app_off.rules().is_empty());
}

#[test]
fn steam_and_discord_stay_off_until_turned_on() {
    let r = router("");
    assert!(matches!(r.route("https://discord.gg/abc123", Context::default()).unwrap().outcome, Outcome::Fallback { .. }));
    let on = router("[apps.discord]\nenabled = true");
    assert_eq!(uri(&on, "https://discord.gg/abc123"), "discord://-/invite/abc123");
}

#[test]
fn bypass_and_pause_open_the_browser_but_still_show_matches() {
    let r = router("");
    for ctx in [Context { bypass: true, ..Context::default() }, Context { paused: true, ..Context::default() }] {
        let d = r.route(TRACK, ctx).unwrap();
        assert!(matches!(d.outcome, Outcome::Fallback { .. }));
        assert_eq!(d.matches.len(), 1);
    }
}

#[test]
fn program_targets_keep_arguments_separate_and_safe() {
    let r = router(
        r#"
[[rule]]
name = "Player"
match = { hosts = ["www.youtube.com"], path = ["/watch"] }
open = { program = 'C:\Apps\mpv\mpv.exe', args = ["--force-window", "{url}"] }

[[rule]]
name = "Path as first argument"
match = { hosts = ["example.org"] }
open = { program = 'C:\Apps\tool.exe', args = ["{path}"] }
"#,
    );
    let d = r.route("https://www.youtube.com/watch?v=a b\"c", Context::default()).unwrap();
    let Outcome::Open(step) = d.outcome else { panic!() };
    let Plan::Run { args, .. } = step.plan else { panic!() };
    assert_eq!(args.len(), 2);
    assert_eq!(args[1], "https://www.youtube.com/watch?v=a%20b%22c");
    assert!(d.hands_out_web_url, "a web link given to a program could come back");

    let d = r.route("https://example.org/--evil", Context::default()).unwrap();
    assert!(matches!(&d.outcome, Outcome::Fallback { reason } if reason.contains("option")), "{:?}", d.outcome);
}

#[test]
fn unsafe_targets_are_refused() {
    assert!(
        problems(
            r#"
[[rule]]
name = "Script"
match = { hosts = ["a.com"] }
open = { program = 'C:\x\run.bat' }
"#
        )
        .contains(".exe")
    );
    assert!(
        problems(
            r#"
[[rule]]
name = "Relative"
match = { hosts = ["a.com"] }
open = { program = 'app.exe' }
"#
        )
        .contains("full path")
    );
    for scheme in ["https://evil.com/{path}", "file:///C:/x", "javascript:alert(1)"] {
        let text = format!("[[rule]]\nname = \"Web uri\"\nmatch = {{ hosts = [\"a.com\"] }}\nopen = {{ uri = \"{scheme}\" }}\n");
        assert!(problems(&text).contains("cannot be used"), "{scheme}");
    }
    assert!(
        problems(
            r#"
[[rule]]
name = "Scheme from a variable"
match = { hosts = ["a.com"] }
open = { uri = "{seg1}:x" }
"#
        )
        .contains("scheme written out")
    );
    assert!(
        problems(
            r#"
[[rule]]
name = "Two targets"
match = { hosts = ["a.com"] }
open = { uri = "x:y", ignore = true }
"#
        )
        .contains("exactly one")
    );
}

#[test]
fn uri_values_come_from_the_cleaned_up_link() {
    // The link is parsed first, so spaces and quotes arrive percent-encoded.
    let r = router(
        r#"
[[rule]]
name = "Raw"
match = { hosts = ["a.com"], path_regex = '^/(?<v>.*)$' }
open = { uri = "x-app:{v}" }
"#,
    );
    assert_eq!(uri(&r, "https://a.com/a b\"c"), "x-app:a%20b%22c");
}

#[test]
fn brave_profiles_and_containers() {
    let r = router(
        r#"
[[rule]]
name = "Work in a container"
match = { domains = ["work.example"] }
open = { browser = "brave", profile = "Profile 1", container = "Work" }
"#,
    );
    let d = r.route("https://app.work.example/x", Context::default()).unwrap();
    let Outcome::Open(step) = d.outcome else { panic!() };
    assert_eq!(step.container.as_deref(), Some("Work"));
    assert_eq!(step.label, "Brave (Work)");
    let Plan::Run { args, .. } = step.plan else { panic!() };
    assert_eq!(args, ["--profile-directory=Profile 1", "--container=Work", "--single-argument", "https://app.work.example/x"]);
    assert!(!d.hands_out_web_url);
    assert!(problems("[[rule]]\nname = \"c\"\nmatch = { hosts = [\"a.com\"] }\nopen = { browser = \"firefox\", container = \"Work\" }").contains("Chromium"));
}

#[test]
fn rule_fallback_replaces_the_global_one() {
    let r = router(
        r#"
[[rule]]
name = "App with Firefox fallback"
match = { hosts = ["a.com"] }
open = { uri = "x-app:{path}" }
fallback = { browser = "firefox" }
"#,
    );
    let d = r.route("https://a.com/p", Context::default()).unwrap();
    assert_eq!(d.fallback.label, "Firefox");
}

#[test]
fn bad_links_are_refused() {
    let r = router("");
    for bad in ["", "not a link", "https://", "https://a.com/\u{0007}", &format!("https://a.com/{}", "x".repeat(40_000))] {
        assert!(r.route(bad, Context::default()).is_err(), "{bad:.40}");
    }
}

#[test]
fn all_errors_are_reported_together() {
    let text = problems(
        r#"
[[rule]]
name = "One"
match = { hosts = ["*.a.com"] }
open = { ignore = true }

[[rule]]
name = "Two"
match = { hosts = ["b.com"] }
open = { uri = "x:{missing}" }
"#,
    );
    assert!(text.contains("custom rule 1 (\"One\")") && text.contains("custom rule 2 (\"Two\")"), "{text}");
}

#[test]
fn candidate_sites_for_the_extension() {
    let sites = router("").candidate_sites().unwrap();
    assert_eq!(sites, ["open.spotify.com", "spotify.app.link", "spotify.link"]);
    let any = router("[[rule]]\nname = \"All PDFs\"\nmatch = { path = [\"*.pdf\"] }\nopen = { browser = \"firefox\" }");
    assert!(any.candidate_sites().is_none());
}

#[test]
fn catch_all_rules_are_warned_about() {
    let r = router("[[rule]]\nname = \"Everything\"\nmatch = {}\nopen = { browser = \"firefox\" }");
    assert!(r.warnings().iter().any(|w| w.contains("every web link")));
}

#[test]
fn private_links_are_marked() {
    let d = router("").route(TRACK, Context { private: true, ..Context::default() }).unwrap();
    assert!(d.private);
}

#[test]
fn finds_the_first_link_in_text() {
    use linkrouter_core::router::first_link;
    assert_eq!(first_link("join my jam! https://spotify.link/AbC123. see you").as_deref(), Some("https://spotify.link/AbC123"));
    assert_eq!(first_link("(see https://en.wikipedia.org/wiki/Rust_(language))").as_deref(), Some("https://en.wikipedia.org/wiki/Rust_(language)"));
    assert_eq!(first_link("HTTPS://A.COM/x, and http://b.com").as_deref(), Some("HTTPS://A.COM/x"));
    assert_eq!(first_link("no links here"), None);
    assert_eq!(first_link("https://"), None);
}
