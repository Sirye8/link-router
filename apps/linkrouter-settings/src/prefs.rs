//! General, Browser, Appearance, Advanced and About. A search looks through these.

use linkrouter_ui::gfx::*;
use linkrouter_ui::theme::{ACCENTS, Accent, Look, Material, THEMES, Theme};
use linkrouter_ui::ui::*;

use crate::actions::Act;
use crate::appearance::parse_hex;
use crate::panel::*;

const REPO: &str = "https://github.com/Sirye8/link-router";

impl Panel {
    pub fn general(&mut self, f: &mut Form) {
        let (st, cfg) = (&self.status, &self.settings);
        let mut acts = Vec::new();
        f.group("Startup and routing");
        let about = if st.is_default {
            "Link Router opens web links from every app.".to_owned()
        } else {
            format!("Web links open with {}. Only links clicked in a browser with the extension are routed.", st.default_app)
        };
        if st.is_default {
            let w = f.ui.s.measure("Link Router", CAPTION, 400.0).0 + 16.0;
            let a = f.row("Default for web links", &about, w);
            if a.x > AWAY {
                badge(f.ui, "Link Router", f.ui.t.good, a.x, a.y + 6.0);
            }
        } else if f.button("Default for web links", &about, "Choose in Windows", Kind::Primary) {
            acts.push(Act::OpenDefaultApps);
        }
        if let Some(on) = f.toggle("Start with Windows", "", cfg.startup) {
            acts.push(Act::SetStartup(on));
        }
        if let Some(on) =
            f.toggle("Show the icon in the notification area", "Hiding it keeps Link Router running. Open Settings again from the Start menu.", cfg.tray_icon)
        {
            acts.push(Act::SetFlag("show_tray_icon", on));
        }
        let about = if st.routing_on { "On" } else { "Off. Links open in the fallback browser." };
        if let Some(on) = f.toggle("Routing", about, st.routing_on) {
            acts.push(Act::SetRouting(on));
        }
        if f.button("Exit Link Router", "Links open in the fallback browser until you start it again.", "Exit", Kind::Danger) {
            acts.push(Act::ExitRouter);
        }

        f.group("Opening links");
        let names: Vec<&str> = cfg.browser_names.iter().map(String::as_str).collect();
        if let Some(n) = f.choice("Fallback browser", "Opens links no rule claims, and links an app could not take.", &names, cfg.fallback) {
            acts.push(Act::SetFallback(n));
        }
        let notices = ["Always", "First three times", "Never"];
        if let Some(n) = f.choice("Notices", "A short notice after a link opens in an app, with Open in browser instead.", &notices, cfg.notices) {
            acts.push(Act::SetSetting("notices", ["always", "first-three", "never"][n].into()));
        }
        if let Some(on) = f.toggle("Hold Alt to open in the browser", "Hold Alt while clicking a link to skip the rules once.", cfg.alt_bypass) {
            acts.push(Act::SetSetting("bypass_key", if on { "alt" } else { "off" }.into()));
        }
        let shortcut = cfg.shortcut.clone();
        let a = f.row("Open copied link shortcut", "Routes the first link on the clipboard. Saved when you leave the box.", 180.0);
        if let Some(v) = self.entry(f, "shortcut", &shortcut, "Ctrl+Alt+L", a) {
            acts.push(Act::SetSetting("open_copied_link_shortcut", v));
        }
        let cfg = &self.settings;
        if let Some(on) = f.toggle(
            "Remove tracking from links",
            "Removes known tracking parts such as utm_source. Sign-in and payment sites are never changed.",
            cfg.tracking,
        ) {
            acts.push(Act::SetFlag("tracking_cleanup", on));
        }

        f.group("Games and presentations");
        let modes = ["Keep links until it ends", "Open links anyway", "Don't check"];
        let about = "Keeping links means nothing takes you out of the game. They open when it ends.";
        if let Some(n) = f.choice("While a full-screen game or presentation is in front", about, &modes, cfg.game_mode) {
            acts.push(Act::SetSetting("game_mode", ["hold", "open", "off"][n].into()));
        }
        let programs = cfg.game_programs.clone();
        let a = f.row("Also count these programs as games", "File names, separated by commas, such as game.exe.", 260.0);
        if let Some(v) = self.entry(f, "games", &programs, "game.exe, other.exe", a) {
            acts.push(Act::SetSetting("game_programs", v));
        }
        self.acts.extend(acts);
    }

    pub fn browser(&mut self, f: &mut Form) {
        let mut acts = Vec::new();
        f.group("Browser extension");
        for l in self.status.browser.clone() {
            let a = f.row(&l.label, &l.value, 12.0);
            if a.x > AWAY {
                f.ui.s.circle(a.x + 6.0, a.y + 16.0, 5.0, tone(f.ui.t, l.tone));
            }
        }
        if f.button("Check the connection", "Asks the engine what it sends the extension.", "Test", Kind::Normal) {
            acts.push(Act::TestBrowser);
        }

        f.group("Install the extension");
        let steps = "In Brave, Chrome or Edge, open the extensions page (brave://extensions, chrome://extensions or edge://extensions), turn on Developer mode, choose Load unpacked and pick the folder below. Developer mode must stay on. Repeat for each browser and profile you use.";
        if f.wants(&format!("{steps} extension folder unpacked")) {
            f.open_group();
            f.divider();
            let (s, t) = (f.ui.s, *f.ui.t);
            let w = f.w - 32.0;
            let h = s.measure(steps, BODY.wrap(), w).1;
            s.text(steps, r(f.x + 16.0, f.y + 14.0, w, h), BODY.wrap(), t.text);
            f.y += h + 26.0;
            let path = self.settings.extension_path.clone();
            let b = r(f.x + 16.0, f.y, w - 2.0 * 92.0 - 16.0, 32.0);
            s.fill(b, 5.0, t.raised);
            s.stroke(b, 5.0, t.edge, 1.0);
            s.text(&path, r(b.x + 10.0, b.y, b.w - 20.0, b.h), CAPTION, t.text);
            if f.ui.button("extcopy", "Copy", r(b.right() + 8.0, f.y, 84.0, 32.0), Kind::Normal) {
                acts.push(Act::Copy(path.clone()));
            }
            if f.ui.button("extshow", "Show", r(b.right() + 100.0, f.y, 84.0, 32.0), Kind::Normal) {
                acts.push(Act::OpenPath(path));
            }
            f.y += 48.0;
            let note = "Browsers only let the extension hold clicks on links in web pages. Typing an address, bookmarks and redirects are not affected.";
            let h = s.measure(note, CAPTION.wrap(), w).1;
            s.text(note, r(f.x + 16.0, f.y, w, h), CAPTION.wrap(), t.text2);
            f.y += h + 16.0;
        }

        f.group("Private windows");
        let about = "Also allow the extension in private windows (Brave's private windows, Chrome's Incognito or Edge's InPrivate) in the browser's extension details. Opening an app leaves a Tor window's protection.";
        if let Some(on) = f.toggle("Route links clicked in private windows", about, self.settings.private_windows) {
            acts.push(Act::SetFlag("brave_private_windows", on));
        }
        self.acts.extend(acts);
    }

    pub fn appearance(&mut self, f: &mut Form) {
        let mut a = self.look;
        f.group("Theme");
        // Small previews say more than names.
        let (s, t) = (f.ui.s, *f.ui.t);
        let tile = ((f.w - 32.0 - 36.0) / 4.0).floor();
        let rows = THEMES.len().div_ceil(4) as f32;
        if f.wants("Theme light dark oled black colours sand midnight forest catppuccin plum windows") {
            f.open_group();
            for (n, name) in THEMES.iter().enumerate() {
                let b = r(f.x + 16.0 + (n % 4) as f32 * (tile + 12.0), f.y + 16.0 + (n / 4) as f32 * 98.0, tile, 66.0);
                let p = Theme::resolve(&Look { theme: n, ..a.look });
                let id = hash(name);
                let hit = f.ui.act(id, r(b.x, b.y, b.w, 88.0));
                s.fill(b, 6.0, p.bg);
                if n == 0 {
                    // Windows' choice: half light, half dark.
                    let other = Theme::resolve(&Look { theme: if p.dark { 1 } else { 2 }, ..a.look });
                    s.clip(r(b.x + b.w / 2.0, b.y, b.w / 2.0, b.h));
                    s.fill(b, 6.0, other.bg);
                    s.unclip();
                }
                s.fill(r(b.x + 10.0, b.y + 12.0, b.w * 0.5, 6.0), 3.0, p.text.alpha(0.85));
                s.fill(r(b.x + 10.0, b.y + 24.0, b.w * 0.34, 5.0), 2.5, p.text2.alpha(0.7));
                s.fill(r(b.x + 10.0, b.y + 42.0, 34.0, 13.0), 3.5, p.accent);
                let on = a.look.theme == n;
                let k = f.ui.m.ease(id ^ 7, (on || hit.hover) as u8 as f32, 130.0);
                s.stroke(b, 6.0, t.edge.mix(if on { t.accent } else { t.text2 }, k), if on { 2.0 } else { 1.0 });
                f.ui.ring(id, b, 6.0);
                s.text(name, r(b.x, b.bottom() + 3.0, b.w, 20.0), CAPTION.center(), if on { t.text } else { t.text2 });
                if hit.clicked {
                    a.look.theme = n;
                }
            }
            f.y += 16.0 + rows * 98.0;
        }

        f.group("Accent");
        let mode = match a.look.accent {
            Accent::Windows => 0,
            Accent::Theme => 1,
            Accent::Custom(_) => 2,
        };
        if let Some(n) = f.choice("Accent colour", "", &["Windows accent", "The theme's own", "Pick a colour"], mode) {
            a.look.accent = match n {
                0 => Accent::Windows,
                1 => Accent::Theme,
                _ => Accent::Custom(match a.look.accent {
                    Accent::Custom(v) => v,
                    _ => ACCENTS[0].0,
                }),
            };
        }
        if let Accent::Custom(v) = a.look.accent {
            let b = f.row("Colour", "", ACCENTS.len() as f32 * 32.0);
            for (n, (hex, name)) in ACCENTS.iter().enumerate() {
                if f.ui.swatch(name, Rgba::hex(*hex), v == *hex, r(b.x + n as f32 * 32.0, b.y, 32.0, 32.0)) {
                    a.look.accent = Accent::Custom(*hex);
                }
            }
            let b = f.row("Your own colour", "Six-digit hex, such as 3B82C4.", 160.0);
            if b.x > AWAY {
                f.ui.s.fill(r(b.x, b.y, 32.0, 32.0), 5.0, Rgba::hex(v));
                f.ui.s.stroke(r(b.x, b.y, 32.0, 32.0), 5.0, f.ui.t.edge, 1.0);
            }
            let shown = format!("{v:06X}");
            if let Some(text) = self.entry(f, "hex", &shown, "3B82C4", r(b.x + 40.0, b.y, b.w - 40.0, b.h)) {
                match parse_hex(&text) {
                    Some(n) => a.look.accent = Accent::Custom(n),
                    None => self.say("Type a colour such as 3B82C4.", true),
                }
            }
        }

        f.group("Window");
        if a.look.theme == 3 {
            f.row("Background", "OLED black is always solid, so the pixels stay off.", 0.0);
        } else {
            let kinds = ["Mica", "Acrylic", "Solid"];
            let now = match a.look.material {
                Material::Mica => 0,
                Material::Acrylic => 1,
                Material::Solid => 2,
            };
            if let Some(n) = f.choice("Background", "Mica and Acrylic let the desktop show through. They need transparency effects on in Windows.", &kinds, now)
            {
                a.look.material = [Material::Mica, Material::Acrylic, Material::Solid][n];
            }
            if a.look.material != Material::Solid {
                let mut see = 1.0 - a.look.opacity;
                let key = f.key("Transparency");
                let b = f.row("Transparency", "", 260.0);
                let shown = format!("{:.0}%", see * 100.0);
                f.ui.slider(&key, &mut see, 0.0, 0.8, 0.02, &shown, b);
                a.look.opacity = 1.0 - see;
            }
        }

        f.group("Layout and motion");
        if let Some(n) = f.choice("Density", "Compact fits more rows on the screen.", &["Comfortable", "Compact"], a.density) {
            a.density = n;
        }
        let about = "Follow Windows turns them off when Windows' own animation effects are off.";
        if let Some(n) = f.choice("Animations", about, &["Follow Windows", "On", "Off"], a.animations) {
            a.animations = n;
        }
        if a != self.look {
            self.acts.push(Act::Look(Box::new(a)));
        }
    }

    pub fn advanced(&mut self, f: &mut Form) {
        let mut acts = Vec::new();
        let cfg = self.settings.clone();
        f.group("History");
        let modes = ["Links without private parts", "Site names only", "Off"];
        if let Some(n) = f.choice("Keep history", "History stays on this PC. Links from private windows are never kept.", &modes, cfg.history_mode) {
            acts.push(Act::SetSetting("history", ["full", "sites", "off"][n].into()));
        }
        let a = f.row("Days to keep", "From 1 to 3650. Saved when you leave the box.", 90.0);
        if let Some(v) = self.entry(f, "days", &cfg.history_days.to_string(), "30", a) {
            acts.push(Act::SetSetting("history_days", v));
        }

        f.group("Network");
        let about = "Looks up spotify.link and similar short links to find the app link. Only the short link's own site is contacted.";
        if let Some(on) = f.toggle("Follow short links", about, cfg.resolve_short) {
            acts.push(Act::SetFlag("resolve_short_links", on));
        }
        if let Some(on) = f.toggle("Check for catalog updates", "New and fixed integrations, signed by the project. Checked once a day.", cfg.catalog_updates) {
            acts.push(Act::SetFlag("check_catalog_updates", on));
        }
        if let Some(on) = f.toggle("Tell me about new versions", "", cfg.app_updates) {
            acts.push(Act::SetFlag("check_app_updates", on));
        }

        f.group("Files");
        for (title, path) in [("Configuration", &cfg.config_path), ("Backups", &cfg.backups_path), ("Logs", &cfg.logs_path)] {
            if f.button(title, path, "Show", Kind::Normal) {
                acts.push(Act::OpenPath(path.clone()));
            }
        }

        f.group("Troubleshooting");
        if f.button("Diagnostic report", "Checks every part of Link Router. Links and tokens are left out.", "Create report", Kind::Normal) {
            acts.push(Act::ExportDiagnostics);
        }
        if f.button("Clear caches", "The list of found apps and resolved short links. Rebuilt when needed.", "Clear", Kind::Normal) {
            acts.push(Act::ClearCache);
        }
        let id = hash("resetconfig");
        let label = if self.sure == Some(id) { "Really reset?" } else { "Reset configuration" };
        let about = "Saves a backup, then writes a fresh configuration with the browsers found on this PC.";
        if f.button("Start over", about, label, Kind::Danger) && self.confirm(id) {
            acts.push(Act::ResetConfig);
        }
        if f.button("Remove Link Router", "Takes it off this PC. You choose whether its settings stay.", "Remove", Kind::Danger) {
            acts.push(Act::Uninstall);
        }
        self.acts.extend(acts);
    }

    pub fn about(&mut self, f: &mut Form) {
        if f.find.is_empty() {
            let (s, t) = (f.ui.s, *f.ui.t);
            let a = r(f.x, f.y, f.w, 104.0);
            card(f.ui, a);
            if let Some(b) = &self.logo {
                s.image(b, r(a.x + 20.0, a.y + 20.0, 64.0, 64.0), 1.0);
            }
            s.text("Link Router", r(a.x + 104.0, a.y + 18.0, a.w - 120.0, 30.0), ts(22.0, 600), t.text);
            let v = format!("Version {}  \u{00B7}  Catalog {}", linkrouter_core::ipc::VERSION, self.settings.catalog_version);
            s.text(&v, r(a.x + 104.0, a.y + 50.0, a.w - 120.0, 20.0), BODY, t.text2);
            s.text("Opens web links in the right Windows app.", r(a.x + 104.0, a.y + 72.0, a.w - 120.0, 20.0), BODY, t.text2);
            f.y += a.h + 24.0;
        }
        f.group("");
        let mut open = None;
        if f.button("Source code and releases", "github.com/Sirye8/link-router", "Open", Kind::Normal) {
            open = Some(REPO.to_owned());
        }
        if f.button("Report a problem", "", "Open", Kind::Normal) {
            open = Some(format!("{REPO}/issues"));
        }
        let about = "Free software under the GNU GPL, version 3 or later. You may share and change it under the same terms.";
        if f.button("Licence", about, "Read", Kind::Normal) {
            open = Some(format!("{REPO}/blob/main/LICENSE"));
        }
        if f.button("Third-party notices", "The parts by other people that Link Router uses, and their licences.", "Read", Kind::Normal) {
            open = Some(format!("{REPO}/blob/main/NOTICE"));
        }
        self.acts.extend(open.map(Act::OpenPath));
    }
}
