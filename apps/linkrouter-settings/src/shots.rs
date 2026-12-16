//! `linkrouter-settings --screenshots <folder>`: draws each page with sample
//! data into PNG files, without a window and without reading anything from
//! this PC. Used for the README.

use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, Model, ModelRc, PhysicalSize, Rgb8Pixel, SharedString, VecModel};

use crate::{Backend, CategoryItem, HistoryItem, IntegrationItem, MainWindow, MatchItem, RuleDraft, RuleItem, SchemeItem, StatusLine, Theme};

struct Shots {
    window: Rc<MinimalSoftwareWindow>,
    start: Instant,
}

impl Platform for Shots {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }
    fn duration_since_start(&self) -> Duration {
        // Far ahead, so every animation has finished.
        self.start.elapsed() + Duration::from_secs(3600)
    }
}

fn m<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

fn s(t: &str) -> SharedString {
    t.into()
}

fn cat(id: &str, name: &str, verified: &str, example: &str, on: bool) -> CategoryItem {
    CategoryItem { id: s(id), name: s(name), enabled: on, verified: s(verified), example: s(example), notes: s("") }
}

fn fill_demo(ui: &MainWindow) {
    let b = ui.global::<Backend>();
    b.set_version(s(linkrouter_core::ipc::VERSION));
    b.set_engine_running(true);
    b.set_routing_on(true);
    b.set_status_title(s("Routing is on"));
    b.set_status_text(s("11 rules are checked for every link."));
    b.set_apps_on(3);
    b.set_apps_installed(3);
    b.set_categories_on(11);
    b.set_custom_rules(4);
    b.set_links_today(23);
    b.set_catalog_version(s("2026.12.15"));
    b.set_recent(m(vec![
        s("https://open.spotify.com/socialsession/… (private link hidden) \u{2192} Sent to Spotify."),
        s("https://store.steampowered.com/app/1145360 \u{2192} Sent to Steam."),
        s("https://discord.com/channels/… \u{2192} Sent to Discord."),
        s("https://github.com/rust-lang/rust/pull/… \u{2192} Opened in GitHub Desktop."),
        s("https://mail.example.com/inbox \u{2192} Opened in Brave, container Work."),
    ]));
    let line = |l: &str, v: &str, t: i32| StatusLine { label: s(l), value: s(v), tone: t };
    b.set_health(m(vec![
        line("Engine", concat!("Running, version ", env!("CARGO_PKG_VERSION")), 1),
        line("Default for web links", "Link Router", 1),
        line("Browser extension", "Loaded in Brave (Personal), Chrome (Work)", 1),
        line("Catalog", "2026.12.15, signed", 1),
    ]));
    b.set_brave(m(vec![
        line("Browsers", "Brave 1.101.63, Chrome 158.0.8127, Edge 158.0.3405", 1),
        line("Helper", "Registered for Brave, Chrome and Edge", 1),
        line("Extension", "Loaded in Brave (Personal), Chrome (Work)", 1),
    ]));
    b.set_extension_path(s(r"C:\Users\you\AppData\Local\Programs\LinkRouter\extension"));

    b.set_integrations(m(vec![
        IntegrationItem {
            id: s("spotify"),
            name: s("Spotify"),
            publisher: s("Spotify AB"),
            installed: true,
            enabled: true,
            app: s("Spotify"),
            schemes: s("spotify:"),
            categories: m(vec![
                cat("track", "Tracks", "verified", "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC", true),
                cat("album", "Albums", "verified", "https://open.spotify.com/album/1DFixLWuPkv3KT3TnV35m3", true),
                cat("artist", "Artists", "verified", "https://open.spotify.com/artist/0OdUWJ0sBjDrqHygGUXeCF", true),
                cat("playlist", "Playlists", "verified", "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M", true),
                cat("episode", "Episodes", "verified", "https://open.spotify.com/episode/512ojhOuo1ktJprKbVcKyQ", true),
                cat("show", "Shows", "verified", "https://open.spotify.com/show/2MAi0BvDc6GTFvKFPXnkCL", false),
                cat("jam", "Jam invitations", "verified", "https://open.spotify.com/socialsession/\u{2026}", true),
                cat("short-link", "Short links and Jam invitations", "verified", "https://spotify.link/\u{2026}", true),
            ]),
        },
        IntegrationItem {
            id: s("steam"),
            name: s("Steam"),
            publisher: s("Valve"),
            installed: true,
            enabled: true,
            app: s("Steam"),
            schemes: s("steam:"),
            categories: m(vec![
                cat("store", "Store pages", "community", "https://store.steampowered.com/app/1145360", true),
                cat("community", "Community, profiles and workshop", "community", "https://steamcommunity.com/id/\u{2026}", true),
            ]),
        },
        IntegrationItem {
            id: s("discord"),
            name: s("Discord"),
            publisher: s("Discord Inc."),
            installed: true,
            enabled: true,
            app: s("Discord"),
            schemes: s("discord:"),
            categories: m(vec![
                cat("invite", "Server invitations", "community", "https://discord.gg/\u{2026}", true),
                cat("channel", "Channels and messages", "community", "https://discord.com/channels/\u{2026}", true),
            ]),
        },
    ]));
    b.set_other_apps(m(vec![
        SchemeItem { scheme: s("x-github-client"), app: s("GitHub Desktop") },
        SchemeItem { scheme: s("vscode"), app: s("Visual Studio Code") },
        SchemeItem { scheme: s("tg"), app: s("Telegram Desktop") },
        SchemeItem { scheme: s("slack"), app: s("Slack") },
        SchemeItem { scheme: s("zoommtg"), app: s("Zoom") },
    ]));
    let rule = |i: i32, n: &str, c: &str, d: &str, on: bool, g: &str| RuleItem {
        index: i,
        name: s(n),
        condition: s(c),
        destination: s(d),
        enabled: on,
        group: s(g),
        warning: s(""),
    };
    b.set_rules(m(vec![
        rule(0, "Work mail in its container", "Links on mail.example.com", "Brave, container Work", true, "Work"),
        rule(1, "Pull requests in GitHub Desktop", "Links starting with https://github.com/", "App: x-github-client://openRepo/{url}", true, ""),
        rule(2, "Docs in the reading profile", "Links on *.readthedocs.io and subdomains", "Brave, profile Profile 2", true, "Reading"),
        rule(3, "Zoom meetings", "Links matching ^https://([a-z0-9-]+\\.)?zoom\\.us/j/(\\d+)", "App: zoommtg://zoom.us/join?confno={1}", false, ""),
    ]));
    b.set_browser_names(m(vec![s("Brave"), s("Microsoft Edge"), s("Firefox")]));
    b.set_sim_url(s("https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC"));
    b.set_sim_summary(s("\"Spotify \u{203a} Tracks\" is the first matching catalog rule (position 3)."));
    b.set_sim_destination(s("Spotify"));
    b.set_sim_matches(m(vec![MatchItem { name: s("Spotify \u{203a} Tracks"), tier: s("catalog rule"), winner: true }]));

    let h = |id: i32, time: &str, day: &str, link: &str, src: &str, rule: &str, ok: bool, detail: &str| HistoryItem {
        id,
        time: s(time),
        day: s(day),
        link: s(link),
        source: s(src),
        rule: s(rule),
        destination: s(""),
        ok,
        detail: s(detail),
        can_open: true,
    };
    b.set_history(m(vec![
        h(9, "18:42", "Today", "https://open.spotify.com/socialsession/…", "Windows", "Spotify \u{203a} Jam invitations", true, "Sent to Spotify."),
        h(8, "18:05", "Today", "https://store.steampowered.com/app/1145360", "Brave", "Steam \u{203a} Store pages", true, "Sent to Steam."),
        h(7, "17:51", "Today", "https://discord.com/channels/…", "Windows", "Discord \u{203a} Channels and messages", true, "Sent to Discord."),
        h(6, "16:20", "Today", "https://mail.example.com/inbox", "Windows", "Work mail in its container", true, "Opened in Brave, container Work."),
        h(5, "15:02", "Today", "https://example.org/article?ref=…", "Windows", "", true, "No rule matches this link. Opened in Brave."),
        h(4, "22:14", "Yesterday", "https://open.spotify.com/album/…", "Clipboard", "Spotify \u{203a} Albums", true, "Sent to Spotify."),
        h(3, "21:40", "Yesterday", "https://zoom.us/j/…", "Windows", "Zoom meetings", false, "Zoom is not installed. Opened in Brave."),
        h(2, "19:11", "Yesterday", "https://github.com/rust-lang/rust/pull/…", "Brave", "Pull requests in GitHub Desktop", true, "Opened in GitHub Desktop."),
    ]));
    b.set_history_note(s("8 links. Links keep no query values or tokens."));

    b.set_startup(true);
    b.set_tray_icon(true);
    b.set_notices(1);
    b.set_shortcut(s("Ctrl+Alt+L"));
    b.set_is_default(true);
    b.set_default_app(s("Link Router"));
    b.set_resolve_short(true);
    b.set_catalog_updates(true);
    b.set_app_updates(true);
    b.set_history_days(30);
    b.set_config_path(s(r"C:\Users\you\AppData\Roaming\LinkRouter\config.toml"));
    b.set_backups_path(s(r"C:\Users\you\AppData\Roaming\LinkRouter\backups"));
    b.set_logs_path(s(r"C:\Users\you\AppData\Local\LinkRouter\logs"));
}

/// Draws every page into `dir`.
/// With `live`, the pages show this PC's real configuration and history instead.
pub fn run(dir: &Path, live: bool) -> Result<(), String> {
    let (w, h) = (1080u32, 760u32);
    let scale = 1.5f32;
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Shots { window: window.clone(), start: Instant::now() })).map_err(|e| e.to_string())?;
    window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: scale });
    window.set_size(PhysicalSize::new((w as f32 * scale) as u32, (h as f32 * scale) as u32));
    let ui = MainWindow::new().map_err(|e| e.to_string())?;
    if live {
        let path = linkrouter_windows::paths::config_file();
        crate::view::fill_config(&ui, &path, &linkrouter_windows::setup::catalog());
        crate::view::fill_status(&ui);
        crate::view::fill_history(&ui, "");
        crate::view::fill_other_apps(&ui, false);
    } else {
        fill_demo(&ui);
    }
    ui.show().map_err(|e| e.to_string())?;
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;

    // (file, page, tab, theme mode, editor open)
    let shots: [(&str, i32, i32, i32, bool); 9] = [
        ("home", 0, 0, 0, false),
        ("home-dark", 0, 0, 1, false),
        ("apps", 1, 0, 0, false),
        ("rules", 2, 0, 0, false),
        ("rule-editor", 2, 0, 0, true),
        ("simulator", 2, 1, 1, false),
        ("activity", 3, 0, 0, false),
        ("settings", 4, 0, 1, false),
        ("browser", 4, 1, 2, false),
    ];
    for (name, page, tab, mode, editor) in shots {
        let b = ui.global::<Backend>();
        let t = ui.global::<Theme>();
        t.set_mode(mode);
        t.set_accent(slint::Color::from_rgb_u8(0x5b, 0x5b, 0xf0));
        t.set_animations(false);
        b.set_page(page);
        b.set_apps_tab(0);
        b.set_rules_tab(if page == 2 { tab } else { 0 });
        b.set_settings_tab(if page == 4 { tab } else { 0 });
        b.set_editing(false);
        b.set_expanded_app(s(if name == "apps" { "spotify" } else { "" }));
        if editor {
            b.set_draft(RuleDraft {
                index: 0,
                name: s("Work mail in its container"),
                match_kind: 0,
                match_value: s("mail.example.com"),
                open_kind: 1,
                browser: 0,
                container: s("Work"),
                enabled: true,
                ..Default::default()
            });
            b.set_editing(true);
        }
        // Lay out and draw twice so lists and images settle.
        for _ in 0..2 {
            slint::platform::update_timers_and_animations();
            window.request_redraw();
            let size = window.size();
            let (pw, ph) = (size.width as usize, size.height as usize);
            let mut buf = vec![Rgb8Pixel::new(0, 0, 0); pw * ph];
            window.draw_if_needed(|r| {
                r.render(&mut buf, pw);
            });
            if buf.iter().any(|p| *p != Rgb8Pixel::new(0, 0, 0)) {
                save_png(&dir.join(format!("{name}.png")), pw as u32, ph as u32, &buf)?;
            }
        }
        println!("{name}.png");
    }
    let _ = b_models_len(&ui);
    Ok(())
}

fn b_models_len(ui: &MainWindow) -> usize {
    ui.global::<Backend>().get_rules().row_count()
}

fn save_png(path: &Path, w: u32, h: u32, pixels: &[Rgb8Pixel]) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    let data: Vec<u8> = pixels.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
    writer.write_image_data(&data).map_err(|e| e.to_string())
}
