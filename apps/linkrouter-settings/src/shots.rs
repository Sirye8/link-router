//! `linkrouter-settings --screenshots <folder>`: draws each page with sample
//! data into PNG files, in a window that is never shown, without reading
//! anything from this PC. Used for the README.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use linkrouter_ui::gfx::encode_png;
use linkrouter_ui::theme::{Accent, Look, Material};
use linkrouter_ui::win::{self, View};
use windows::Win32::Foundation::RECT;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

use linkrouter_core::choices::{Clicks, Scope};

use crate::appearance::Appearance;
use crate::data::*;
use crate::panel::{Page, Panel};

fn cat(id: &str, name: &str, verified: &'static str, example: &str, on: bool) -> Category {
    Category { id: id.into(), name: name.into(), enabled: on, verified, example: example.into(), notes: String::new(), clicks: None }
}

fn app(id: &str, name: &str, publisher: &str, scheme: &str, categories: Vec<Category>) -> Integration {
    Integration {
        id: id.into(),
        name: name.into(),
        publisher: publisher.into(),
        installed: true,
        enabled: true,
        app: name.into(),
        schemes: format!("{scheme}:"),
        categories,
    }
}

fn line(label: &str, value: &str) -> Line {
    Line { label: label.into(), value: value.into(), tone: Tone::Good }
}

#[allow(clippy::too_many_arguments)]
fn entry(id: i64, time: &str, day: &str, link: &str, source: &'static str, rule: &str, ok: bool, detail: &str) -> Entry {
    Entry { id, time: time.into(), day: day.into(), link: link.into(), source, rule: rule.into(), ok, detail: detail.into(), can_open: true }
}

fn demo(p: &mut Panel) {
    p.status = Status {
        engine_running: true,
        routing_on: true,
        title: "Routing is on".into(),
        text: "11 rules are checked for every link.".into(),
        is_default: true,
        default_app: "Link Router".into(),
        health: vec![
            line("Engine", concat!("Running, version ", env!("CARGO_PKG_VERSION"))),
            line("Default for web links", "Link Router"),
            line("Browser extension", "Loaded in Brave (Personal), Chrome (Work)"),
            line("Catalog", "2026.12.15, signed"),
        ],
        browser: vec![
            line("Browsers", "Brave 1.101.63, Chrome 158.0.8127, Edge 158.0.3405"),
            line("Helper", "Registered for Brave, Chrome and Edge"),
            line("Extension", "Loaded in Brave (Personal), Chrome (Work)"),
        ],
        ..Default::default()
    };
    let spotify = [
        ("track", "Tracks", "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC", true),
        ("album", "Albums", "https://open.spotify.com/album/1DFixLWuPkv3KT3TnV35m3", true),
        ("artist", "Artists", "https://open.spotify.com/artist/0OdUWJ0sBjDrqHygGUXeCF", true),
        ("playlist", "Playlists", "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M", true),
        ("episode", "Episodes", "https://open.spotify.com/episode/512ojhOuo1ktJprKbVcKyQ", true),
        ("show", "Shows", "https://open.spotify.com/show/2MAi0BvDc6GTFvKFPXnkCL", false),
        ("jam", "Jam invitations", "https://open.spotify.com/socialsession/\u{2026}", true),
        ("short-link", "Short links and Jam invitations", "https://spotify.link/\u{2026}", true),
    ];
    p.settings = Settings {
        catalog_version: "2026.12.15".into(),
        apps_on: 3,
        apps_installed: 3,
        categories_on: 11,
        integrations: vec![
            app(
                "spotify",
                "Spotify",
                "Spotify AB",
                "spotify",
                spotify.iter().map(|c| Category { clicks: (c.0 == "playlist").then_some(Clicks::Browser), ..cat(c.0, c.1, "Verified", c.2, c.3) }).collect(),
            ),
            app(
                "steam",
                "Steam",
                "Valve",
                "steam",
                vec![
                    cat("store", "Store pages", "Verified", "https://store.steampowered.com/app/1145360", true),
                    cat("community", "Community, profiles and workshop", "Verified", "https://steamcommunity.com/id/\u{2026}", true),
                ],
            ),
            app(
                "discord",
                "Discord",
                "Discord Inc.",
                "discord",
                vec![
                    cat("invite", "Server invitations", "Verified", "https://discord.gg/\u{2026}", true),
                    cat("channel", "Channels and messages", "Verified", "https://discord.com/channels/\u{2026}", true),
                ],
            ),
        ],
        rules: vec![
            RuleRow {
                name: "Work mail in its container".into(),
                condition: "Links on mail.example.com".into(),
                destination: "Brave, container Work".into(),
                enabled: true,
                group: "Work".into(),
            },
            RuleRow {
                name: "Pull requests in GitHub Desktop".into(),
                condition: "Links starting with https://github.com/".into(),
                destination: "App: x-github-client://openRepo/{url}".into(),
                enabled: true,
                group: String::new(),
            },
            RuleRow {
                name: "Docs in the reading profile".into(),
                condition: "Links on *.readthedocs.io and subdomains".into(),
                destination: "Brave, profile Profile 2".into(),
                enabled: true,
                group: "Reading".into(),
            },
            RuleRow {
                name: "Zoom meetings".into(),
                condition: "Links matching ^https://([a-z0-9-]+\\.)?zoom\\.us/j/(\\d+)".into(),
                destination: "App: zoommtg://zoom.us/join?confno={1}".into(),
                enabled: false,
                group: String::new(),
            },
        ],
        browser_names: vec!["Brave".into(), "Microsoft Edge".into(), "Firefox".into()],
        startup: true,
        tray_icon: true,
        notices: 1,
        alt_bypass: true,
        shortcut: "Ctrl+Alt+L".into(),
        tracking: true,
        history_days: 30,
        ask_again_minutes: 30,
        choices: vec![
            (Scope::Site("store.steampowered.com".into()), "store.steampowered.com".into(), Clicks::App),
            (Scope::Links("spotify.playlist".into()), "Spotify \u{203a} Playlists".into(), Clicks::Browser),
        ],
        resolve_short: true,
        catalog_updates: true,
        app_updates: true,
        config_path: r"C:\Users\you\AppData\Roaming\LinkRouter\config.toml".into(),
        backups_path: r"C:\Users\you\AppData\Roaming\LinkRouter\backups".into(),
        logs_path: r"C:\Users\you\AppData\Local\LinkRouter\logs".into(),
        extension_path: r"C:\Users\you\AppData\Local\Programs\LinkRouter\extension".into(),
        ..Default::default()
    };
    p.other = [("x-github-client", "GitHub Desktop"), ("vscode", "Visual Studio Code"), ("tg", "Telegram Desktop"), ("slack", "Slack"), ("zoommtg", "Zoom")]
        .iter()
        .map(|(s, a)| Scheme { scheme: s.to_string(), app: a.to_string() })
        .collect();
    p.sim_url = "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC".into();
    p.sim = Simulation {
        summary: "\"Spotify \u{203a} Tracks\" is the first matching catalog rule (position 3).".into(),
        destination: "Spotify".into(),
        matches: vec![("Spotify \u{203a} Tracks".into(), "catalog rule".into(), true)],
    };
    let entries = vec![
        entry(9, "18:42", "Today", "https://open.spotify.com/socialsession/\u{2026}", "Windows", "Spotify \u{203a} Jam invitations", true, "Sent to Spotify."),
        entry(8, "18:05", "Today", "https://store.steampowered.com/app/1145360", "Extension", "Steam \u{203a} Store pages", true, "Sent to Steam."),
        entry(7, "17:51", "Today", "https://discord.com/channels/\u{2026}", "Windows", "Discord \u{203a} Channels and messages", true, "Sent to Discord."),
        entry(6, "16:20", "Today", "https://mail.example.com/inbox", "Windows", "Work mail in its container", true, "Opened in Brave, container Work."),
        entry(5, "15:02", "Today", "https://example.org/article?ref=\u{2026}", "Windows", "", true, "No rule matches this link. Opened in Brave."),
        entry(4, "22:14", "Yesterday", "https://open.spotify.com/album/\u{2026}", "Clipboard", "Spotify \u{203a} Albums", true, "Sent to Spotify."),
        entry(3, "21:40", "Yesterday", "https://zoom.us/j/\u{2026}", "Windows", "Zoom meetings", false, "Zoom is not installed. Opened in Brave."),
        entry(
            2,
            "19:11",
            "Yesterday",
            "https://github.com/rust-lang/rust/pull/\u{2026}",
            "Extension",
            "Pull requests in GitHub Desktop",
            true,
            "Opened in GitHub Desktop.",
        ),
    ];
    p.history = History {
        recent: entries.iter().take(5).map(|e| format!("{} \u{2192} {}", e.link, e.detail)).collect(),
        links_today: 23,
        note: "8 links. Links keep no query values or tokens.".into(),
        entries,
    };
}

/// Draws every page into `dir`.
/// With `live`, the pages show this PC's real configuration and history instead.
pub fn run(dir: &Path, live: bool) -> Result<(), String> {
    let scale = 1.5f32;
    let (w, h) = ((1080.0 * scale) as i32, (760.0 * scale) as i32);
    let mut p = Panel::new(Appearance::default());
    p.shot = Some(scale);
    if live {
        crate::actions::refresh_settings(&mut p);
        crate::actions::refresh_history(&mut p);
        p.status = load_status();
        p.other = other_apps(false);
    } else {
        demo(&mut p);
    }
    let p = Rc::new(RefCell::new(p));
    let rect = RECT { left: -20000, top: -20000, right: -20000 + w, bottom: -20000 + h };
    let hwnd = win::create(p.clone(), w!("Link Router"), WS_EX_TOOLWINDOW, WS_POPUP, rect).map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;

    // (file, page, tab, theme, editor open)
    let shots: [(&str, Page, usize, usize, bool); 9] = [
        ("home", Page::Home, 0, 1, false),
        ("home-dark", Page::Home, 0, 2, false),
        ("apps", Page::Apps, 0, 1, false),
        ("rules", Page::Rules, 0, 1, false),
        ("rule-editor", Page::Rules, 0, 1, true),
        ("simulator", Page::Rules, 1, 2, false),
        ("activity", Page::Activity, 0, 1, false),
        ("settings", Page::General, 0, 2, false),
        ("browser", Page::Browser, 0, 7, false),
    ];
    for (name, page, tab, theme, editor) in shots {
        {
            let mut v = p.borrow_mut();
            v.look.look = Look { theme, accent: Accent::Custom(0x5b5bf0), material: Material::Solid, opacity: 1.0 };
            v.retheme(hwnd);
            v.go(page, tab);
            v.open_app = (name == "apps").then(|| "spotify".to_owned());
            v.draft = editor.then(|| Draft {
                index: Some(0),
                name: "Work mail in its container".into(),
                match_kind: 0,
                match_value: "mail.example.com".into(),
                open_kind: 1,
                browser: 0,
                container: "Work".into(),
                enabled: true,
                ..Default::default()
            });
            // Draw a few times so measured heights settle.
            for _ in 0..4 {
                v.frame(hwnd);
            }
        }
        let shot = p.borrow_mut().grabbed.take().ok_or("Nothing was drawn.")?;
        let png = encode_png(&shot).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(format!("{name}.png")), png).map_err(|e| e.to_string())?;
        println!("{name}.png");
    }
    // SAFETY: our own window.
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
    Ok(())
}
