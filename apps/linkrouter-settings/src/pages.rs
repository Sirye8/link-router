//! Home, Apps, Rules, Activity and the rule editor.

use linkrouter_core::choices::{Clicks, Scope};
use linkrouter_ui::gfx::*;
use linkrouter_ui::ui::*;

use crate::actions::Act;
use crate::data::*;
use crate::panel::*;

const H2: Ts = ts(20.0, 600);
const BIG: Ts = ts(28.0, 600);

impl Panel {
    /// Something drawn on the title's line, at its right end.
    fn header(f: &Form, w: f32) -> R {
        r(f.x + f.w - w, f.top + 1.0, w, 32.0)
    }

    pub fn home(&mut self, f: &mut Form) {
        let (s, t) = (f.ui.s, *f.ui.t);
        let problem = if self.settings.problem.is_empty() { &self.status.problem } else { &self.settings.problem };
        f.y += banner(f.ui, problem, t.danger, f.x, f.y, f.w);

        // Status
        let st = &self.status;
        let on = st.engine_running && st.routing_on && !st.paused;
        let (c, g) = match () {
            _ if st.paused => (t.warn, glyph::PAUSE),
            _ if on => (t.good, glyph::CHECK),
            _ => (t.danger, glyph::POWER),
        };
        let a = r(f.x, f.y, f.w, 88.0);
        card(f.ui, a);
        if !on {
            s.fill(a, 7.0, c.alpha(0.08));
        }
        s.circle(a.x + 44.0, a.y + 44.0, 24.0, c.alpha(0.16));
        s.icon(g, r(a.x + 20.0, a.y + 20.0, 48.0, 48.0), 20.0, c);
        let buttons: Vec<(&str, Act, Kind)> = match () {
            _ if !st.engine_running => vec![("Start", Act::StartEngine, Kind::Primary)],
            _ if st.paused => vec![("Resume now", Act::Resume, Kind::Primary)],
            _ if st.routing_on => vec![
                ("Pause 15 min", Act::Pause("15m"), Kind::Normal),
                ("1 hour", Act::Pause("1h"), Kind::Normal),
                ("Until tomorrow", Act::Pause("tomorrow"), Kind::Normal),
            ],
            _ => vec![("Turn on", Act::SetRouting(true), Kind::Primary)],
        };
        let mut bx = a.right() - 20.0;
        let mut hit = None;
        for (label, act, kind) in buttons.into_iter().rev() {
            let bw = s.measure(label, BODY, 300.0).0 + 32.0;
            bx -= bw;
            if f.ui.button(&format!("home{label}"), label, r(bx, a.y + 28.0, bw, 32.0), kind) {
                hit = Some(act);
            }
            bx -= 8.0;
        }
        self.acts.extend(hit);
        let tw = bx - (a.x + 84.0) - 8.0;
        s.text(&st.title, r(a.x + 84.0, a.y + 18.0, tw, 28.0), H2, t.text);
        s.text(&st.text, r(a.x + 84.0, a.y + 48.0, tw, 22.0), BODY, t.text2);
        f.y += a.h + 16.0;

        if st.links_waiting > 0 {
            let text = format!("{} link(s) clicked during a game are waiting. They open when the game or presentation ends.", st.links_waiting);
            f.y += banner(f.ui, &text, t.accent_text, f.x, f.y, f.w);
        }

        // Numbers
        let sw = ((f.w - 36.0) / 4.0).floor();
        let stats = [
            (glyph::APPS, "Apps on", format!("{} of {}", self.settings.apps_on, self.settings.apps_installed)),
            (icon::LINK, "Link types", self.settings.categories_on.to_string()),
            (icon::RULES, "Custom rules", self.settings.rules.len().to_string()),
            (glyph::HISTORY, "Links today", self.history.links_today.to_string()),
        ];
        for (n, (g, label, value)) in stats.iter().enumerate() {
            let b = r(f.x + n as f32 * (sw + 12.0), f.y, sw, 92.0);
            card(f.ui, b);
            s.icon(*g, r(b.x + 14.0, b.y + 14.0, 20.0, 20.0), 15.0, t.accent_text);
            s.text(label, r(b.x + 40.0, b.y + 14.0, b.w - 50.0, 20.0), CAPTION, t.text2);
            s.text(value, r(b.x + 16.0, b.y + 42.0, b.w - 28.0, 38.0), BIG, t.text);
        }
        f.y += 92.0 + 16.0;

        let mut bx = f.x;
        for (label, act) in [("Open copied link", Act::OpenCopied), ("Open last link in browser", Act::OpenLast)] {
            let bw = s.measure(label, BODY, 400.0).0 + 32.0;
            if f.ui.button(label, label, r(bx, f.y, bw, 32.0), Kind::Normal) {
                self.acts.push(act);
            }
            bx += bw + 8.0;
        }
        f.y += 32.0 + 16.0;

        // Recent links beside health
        let lw = ((f.w - 12.0) * 0.58).floor();
        let rw = f.w - 12.0 - lw;
        let health: Vec<(String, String, Rgba, f32)> =
            self.status.health.iter().map(|l| (l.label.clone(), l.value.clone(), tone(&t, l.tone), s.measure(&l.value, CAPTION.wrap(), rw - 48.0).1)).collect();
        let hh = 52.0 + health.iter().map(|h| h.3 + 30.0).sum::<f32>();
        let recent = &self.history.recent;
        let lh = 52.0 + if recent.is_empty() { 64.0 } else { recent.len() as f32 * 34.0 };
        let ch = hh.max(lh);
        let left = r(f.x, f.y, lw, ch);
        card(f.ui, left);
        s.text("Recent links", r(left.x + 16.0, left.y + 14.0, 200.0, 22.0), STRONG, t.text);
        if f.ui.button("allactivity", "All activity", r(left.right() - 112.0, left.y + 10.0, 100.0, 30.0), Kind::Normal) {
            self.acts.push(Act::Go(Page::Activity, 0));
        }
        if recent.is_empty() {
            s.text("No links yet. Links you open are listed here.", r(left.x + 16.0, left.y + 56.0, lw - 32.0, 40.0), BODY.wrap(), t.text2);
        }
        for (n, l) in recent.iter().enumerate() {
            let y = left.y + 50.0 + n as f32 * 34.0;
            if n > 0 {
                s.fill(r(left.x + 16.0, y, lw - 32.0, 1.0), 0.0, t.line);
            }
            s.text(l, r(left.x + 16.0, y, lw - 32.0, 34.0), CAPTION, t.text);
        }
        let right = r(f.x + lw + 12.0, f.y, rw, ch);
        card(f.ui, right);
        s.text("Health", r(right.x + 16.0, right.y + 14.0, 200.0, 22.0), STRONG, t.text);
        let mut y = right.y + 48.0;
        for (label, value, c, vh) in &health {
            s.circle(right.x + 22.0, y + 9.0, 4.0, *c);
            s.text(label, r(right.x + 34.0, y, rw - 48.0, 18.0), ts(12.0, 600), t.text);
            s.text(value, r(right.x + 34.0, y + 19.0, rw - 48.0, *vh), CAPTION.wrap(), t.text2);
            y += vh + 30.0;
        }
        f.y += ch + 16.0;
    }

    pub fn apps(&mut self, f: &mut Form) {
        let mut tab = self.apps_tab;
        let h = Self::header(f, 220.0);
        if f.ui.segmented("appstab", &["Installed", "Catalog"], &mut tab, h) {
            self.apps_tab = tab;
            f.ui.m.scroll = 0.0;
        }
        let items = self.settings.integrations.clone();
        if self.apps_tab == 0 {
            f.note("Turn on an app to open its links there instead of the browser. Each kind of link can be turned off on its own.");
            for it in items.iter().filter(|i| i.installed || i.enabled) {
                self.app_card(f, it);
            }
            if self.settings.apps_installed == 0 {
                let a = r(f.x, f.y, f.w, 0.0);
                f.y += empty(
                    f.ui,
                    glyph::APPS,
                    "None of the supported apps are installed",
                    "See the Catalog tab for what Link Router supports, or send any site to any app with a custom rule.",
                    a,
                );
            }
            return;
        }
        let (s, t) = (f.ui.s, *f.ui.t);
        let text = format!("Built-in integrations, catalog {}. Updates are signed and checked daily.", self.settings.catalog_version);
        let th = s.measure(&text, BODY.wrap(), f.w - 140.0).1;
        s.text(&text, r(f.x, f.y, f.w - 140.0, th.max(32.0)), if th > 32.0 { BODY.wrap() } else { BODY }, t.text2);
        if f.ui.button("rescan", "Scan again", r(f.x + f.w - 120.0, f.y, 120.0, 32.0), Kind::Normal) {
            self.acts.push(Act::Rescan);
        }
        f.y += th.max(32.0) + 16.0;
        for it in &items {
            self.app_card(f, it);
        }
        f.y += 12.0;
        s.text("Other apps that open links", r(f.x, f.y, f.w, 20.0), STRONG, t.text);
        f.y += 26.0;
        f.note("These apps register their own kind of link. Send a website to one of them with a custom rule.");
        let other = self.other.clone();
        if other.is_empty() {
            let a = r(f.x, f.y, f.w, 0.0);
            f.y += empty(f.ui, icon::SEARCH, "Nothing found", "Choose Scan again after installing an app.", a) + 16.0;
            return;
        }
        let a = r(f.x, f.y, f.w, other.len() as f32 * 48.0);
        card(f.ui, a);
        for (n, sc) in other.iter().enumerate() {
            let y = a.y + n as f32 * 48.0;
            if n > 0 {
                s.fill(r(a.x + 16.0, y, a.w - 32.0, 1.0), 0.0, t.line);
            }
            s.text(&format!("{}:", sc.scheme), r(a.x + 16.0, y, 200.0, 48.0), CAPTION, t.text);
            s.text(&sc.app, r(a.x + 228.0, y, a.w - 340.0, 48.0), BODY, t.text);
            let key = format!("scheme{}", sc.scheme);
            let b = r(a.right() - 96.0, y + 8.0, 84.0, 32.0);
            if f.ui.button(&key, "+ Rule", b, Kind::Normal) {
                self.acts.push(Act::NewRuleForScheme(sc.scheme.clone()));
            }
            f.ui.tip(&key, &format!("New rule that opens links in {}", sc.app), b, f.ui.over(b));
        }
        f.y += a.h + 16.0;
    }

    fn app_card(&mut self, f: &mut Form, it: &Integration) {
        let (s, t) = (f.ui.s, *f.ui.t);
        let open = self.open_app.as_deref() == Some(it.id.as_str());
        let k = f.ui.m.ease(hash(&format!("open{}", it.id)), open as u8 as f32, 200.0);
        let (x, w) = (f.x, f.w);
        let tw = w - 324.0;
        let rows: Vec<f32> = it
            .categories
            .iter()
            .map(|c| {
                let notes = if c.notes.is_empty() { 0.0 } else { s.measure(&c.notes, CAPTION.wrap(), tw).1 + 4.0 };
                let example = if c.example.is_empty() { 0.0 } else { 18.0 };
                (34.0 + example + notes).max(f.tall)
            })
            .collect();
        let head = 68.0;
        let body = rows.iter().sum::<f32>() + 8.0;
        let a = r(x, f.y, w, head + body * k);
        card(f.ui, a);

        let nw = s.measure(&it.name, STRONG, 400.0).0;
        s.text(&it.name, r(x + 16.0, a.y + 14.0, nw + 2.0, 22.0), STRONG, t.text);
        if it.installed {
            badge(f.ui, "Installed", t.good, x + 26.0 + nw, a.y + 15.0);
        } else {
            badge(f.ui, "Not installed", t.text2, x + 26.0 + nw, a.y + 15.0);
        }
        let n = it.categories.len();
        let sub = if it.installed {
            format!("Opened with {} \u{00B7} {n} {}", it.app, if n == 1 { "link type" } else { "link types" })
        } else {
            format!("{} \u{00B7} {}", it.publisher, it.schemes)
        };
        let label = if open { "Hide link types" } else { "Show link types" };
        let bw = s.measure(label, BODY, 300.0).0 + 32.0;
        let bx = x + w - 60.0 - 12.0 - bw;
        s.text(&sub, r(x + 16.0, a.y + 38.0, bx - x - 24.0, 18.0), CAPTION, t.text2);
        if n > 0 && f.ui.button(&format!("types{}", it.id), label, r(bx, a.y + 18.0, bw, 32.0), Kind::Normal) {
            self.open_app = if open { None } else { Some(it.id.clone()) };
        }
        let mut on = it.enabled;
        if f.ui.toggle(&format!("app{}", it.id), &mut on, r(x + w - 60.0, a.y + 18.0, 44.0, 32.0)) {
            self.acts.push(Act::SetApp(it.id.clone(), on));
        }
        if k > 0.01 {
            let clip = r(x, a.y + head, w, body * k);
            s.clip(clip);
            s.fill(r(x + 16.0, a.y + head, w - 32.0, 1.0), 0.0, t.line);
            let mut y = a.y + head + 4.0;
            for (c, h) in it.categories.iter().zip(&rows) {
                let cw = s.measure(&c.name, BODY, 400.0).0;
                s.text(&c.name, r(x + 16.0, y + 8.0, cw + 2.0, 20.0), BODY, if it.enabled { t.text } else { t.text2 });
                let bc = match c.verified {
                    "Verified" => t.good,
                    "Community" => t.text2,
                    _ => t.warn,
                };
                badge(f.ui, c.verified, bc, x + 26.0 + cw, y + 8.0);
                let mut ty = y + 30.0;
                if !c.example.is_empty() {
                    s.text(&c.example, r(x + 16.0, ty, tw, 16.0), CAPTION, t.text2);
                    ty += 18.0;
                }
                if !c.notes.is_empty() {
                    s.text(&c.notes, r(x + 16.0, ty, tw, h - (ty - y)), CAPTION.wrap(), t.text2);
                }
                // What clicks in a browser do with this kind of link.
                let d = r(x + w - 276.0, y + (h - 32.0) / 2.0, 200.0, 32.0);
                if it.enabled && c.enabled && clip.has(d.x, d.y + 16.0) {
                    let names: Vec<String> = std::iter::once("In browsers: as usual").chain(crate::prefs::CLICKS).map(str::to_owned).collect();
                    let mut n = c.clicks.map_or(0, |v| crate::prefs::clicks_index(v) + 1);
                    let key = format!("clicks{}/{}", it.id, c.id);
                    if f.ui.dropdown(&key, &names, &mut n, d) {
                        let scope = Scope::Links(format!("{}.{}", it.id, c.id));
                        self.acts.push(Act::Choose(scope, n.checked_sub(1).map(|n| Clicks::ALL[n]), None));
                    }
                }
                let mut on = c.enabled;
                let b = r(x + w - 60.0, y + (h - 32.0) / 2.0, 44.0, 32.0);
                if clip.has(b.x, b.y + 16.0) && f.ui.toggle(&format!("cat{}/{}", it.id, c.id), &mut on, b) {
                    self.acts.push(Act::SetCategory(it.id.clone(), c.id.clone(), on));
                }
                y += h;
            }
            s.unclip();
        }
        f.y += a.h + 10.0;
    }

    pub fn rules(&mut self, f: &mut Form) {
        let mut tab = self.rules_tab;
        let h = Self::header(f, 220.0);
        if f.ui.segmented("rulestab", &["My rules", "Simulator"], &mut tab, h) {
            self.rules_tab = tab;
            f.ui.m.scroll = 0.0;
        }
        if self.rules_tab == 1 {
            return self.simulator(f);
        }
        let (s, t) = (f.ui.s, *f.ui.t);
        let text = "Your rules are checked first, from the top down. The first one that matches decides. Drag the handle to change the order.";
        let th = s.measure(text, BODY.wrap(), f.w - 140.0).1;
        s.text(text, r(f.x, f.y, f.w - 140.0, th), BODY.wrap(), t.text2);
        if f.ui.button("newrule", "New rule", r(f.x + f.w - 120.0, f.y, 120.0, 32.0), Kind::Primary) {
            self.acts.push(Act::NewRule);
        }
        f.y += th.max(32.0) + 16.0;
        let rules = self.settings.rules.clone();
        if rules.is_empty() {
            let a = r(f.x, f.y, f.w, 0.0);
            f.y += empty(
                f.ui,
                icon::RULES,
                "No custom rules yet",
                "Send any website to any app or browser profile. Start with New rule, or use Create a rule on a link in Activity.",
                a,
            ) + 16.0;
            return;
        }
        let row = 64.0;
        let n = rules.len();
        let list = r(f.x, f.y, f.w, n as f32 * row);
        card(f.ui, list);
        // Dragging: the grip follows the mouse, the others make room.
        let mut drag = self.drag.filter(|d| d.from < n);
        let mut order: Vec<usize> = (0..n).collect();
        if let Some(d) = drag {
            order.retain(|&i| i != d.from);
            order.push(d.from);
        }
        for i in order {
            let rule = &rules[i];
            let slot = match drag {
                Some(d) if i == d.from => i as f32 + d.dy / row,
                Some(d) if i > d.from && i <= d.to => i as f32 - 1.0,
                Some(d) if i < d.from && i >= d.to => i as f32 + 1.0,
                _ => i as f32,
            };
            let at = if drag.is_some_and(|d| d.from == i) { slot } else { f.ui.m.ease(hash(&format!("rule{i}")) ^ n as u64, slot, 140.0) };
            let y = list.y + at * row;
            let dragging = drag.is_some_and(|d| d.from == i);
            if dragging {
                for k in 1..=4 {
                    let d = k as f32 * 1.6;
                    s.fill(r(list.x - d, y - d + 3.0, list.w + 2.0 * d, row + 2.0 * d), 7.0 + d, Rgba(0.0, 0.0, 0.0, 0.05));
                }
                s.fill(r(list.x, y, list.w, row), 7.0, t.raised);
            } else if i > 0 && drag.is_none() {
                s.fill(r(list.x + 16.0, y, list.w - 32.0, 1.0), 0.0, t.line);
            }
            let grip = r(list.x + 4.0, y + 12.0, 28.0, 40.0);
            let gid = hash(&format!("grip{i}"));
            let p = f.ui.act(gid, grip);
            if p.down {
                let d = drag.get_or_insert(Drag { from: i, to: i, start: f.ui.i.y, dy: 0.0 });
                if d.from == i {
                    d.dy = (f.ui.i.y - d.start).clamp(-(i as f32) * row, (n - 1 - i) as f32 * row);
                    d.to = ((i as f32 + d.dy / row).round() as usize).min(n - 1);
                }
            } else if drag.is_some_and(|d| d.from == i) {
                let d = drag.take().unwrap_or(Drag { from: i, to: i, start: 0.0, dy: 0.0 });
                if d.to != d.from {
                    self.acts.push(Act::MoveRule(d.from, d.to));
                    // Start the moved row where it was dropped, so it settles instead of jumping.
                    f.ui.m.start(hash(&format!("rule{}", d.to)) ^ n as u64, d.from as f32 + d.dy / row);
                }
            }
            s.icon(icon::GRIP, grip, 14.0, if p.hover || dragging { t.text } else { t.text2.alpha(0.6) });
            s.text(&(i + 1).to_string(), r(list.x + 34.0, y, 22.0, row), CAPTION.center(), t.text2);
            let tx = list.x + 62.0;
            let buttons = 5.0 * 34.0 + 60.0 + 8.0;
            let tw = list.w - (tx - list.x) - buttons - 16.0;
            let dim = if rule.enabled { t.text } else { t.text2 };
            let nw = s.measure(&rule.name, STRONG, tw).0.min(tw - 60.0);
            s.text(&rule.name, r(tx, y + 12.0, nw + 2.0, 20.0), STRONG, dim);
            if !rule.group.is_empty() {
                badge(f.ui, &rule.group, t.text2, tx + nw + 10.0, y + 12.0);
            }
            s.text(&format!("{}  \u{2192}  {}", rule.condition, rule.destination), r(tx, y + 34.0, tw, 18.0), CAPTION, t.text2);
            let mut bx = list.right() - buttons;
            let tools = [
                (icon::UP, "Move up", i > 0, Act::MoveRule(i, i.saturating_sub(1))),
                (glyph::DOWN, "Move down", i + 1 < n, Act::MoveRule(i, (i + 1).min(n - 1))),
                (glyph::EDIT, "Edit", true, Act::EditRule(i)),
                (glyph::COPY, "Duplicate", true, Act::DuplicateRule(i)),
                (glyph::DELETE, "Delete", true, Act::DeleteRule(i)),
            ];
            for (g, tip, enabled, act) in tools {
                let b = r(bx, y + 15.0, 32.0, 34.0);
                let key = format!("{tip}{i}");
                if enabled && drag.is_none() {
                    let p = f.ui.icon_button(&key, g, b, if tip == "Delete" { t.danger } else { t.text2 });
                    f.ui.tip(&key, tip, b, p.hover);
                    if p.clicked {
                        self.acts.push(act);
                    }
                } else {
                    s.icon(g, b, 15.0, t.text2.alpha(0.3));
                }
                bx += 34.0;
            }
            let mut on = rule.enabled;
            if f.ui.toggle(&format!("ruleon{i}"), &mut on, r(list.right() - 60.0, y + 16.0, 44.0, 32.0)) {
                self.acts.push(Act::SetRule(i, on));
            }
        }
        self.drag = drag;
        f.y += list.h + 16.0;
    }

    fn simulator(&mut self, f: &mut Form) {
        let (s, t) = (f.ui.s, *f.ui.t);
        f.note("Paste a link to see which rule would handle it. Nothing is opened unless you choose Open.");
        let fw = f.w - 2.0 * 96.0;
        if f.ui.field("simurl", &mut self.sim_url, "https://open.spotify.com/track/\u{2026}", false, r(f.x, f.y, fw, 32.0)) {
            self.acts.push(Act::Simulate);
        }
        if f.ui.button("simtest", "Test", r(f.x + fw + 8.0, f.y, 88.0, 32.0), Kind::Primary) {
            self.acts.push(Act::Simulate);
        }
        if f.ui.button("simopen", "Open", r(f.x + fw + 104.0, f.y, 88.0, 32.0), Kind::Normal) && !self.sim_url.trim().is_empty() {
            self.acts.push(Act::SimOpen);
        }
        f.y += 48.0;
        let sim = &self.sim;
        if sim.summary.is_empty() {
            return;
        }
        let w = f.w - 32.0;
        let sh = s.measure(&sim.summary, STRONG.wrap(), w).1;
        let dest = format!("Opens: {}", sim.destination);
        let dh = s.measure(&dest, BODY.wrap(), w).1;
        let list = if sim.matches.is_empty() { 0.0 } else { 46.0 + sim.matches.len() as f32 * 32.0 };
        let a = r(f.x, f.y, f.w, 32.0 + sh + 6.0 + dh + list);
        card(f.ui, a);
        s.text(&sim.summary, r(a.x + 16.0, a.y + 16.0, w, sh), STRONG.wrap(), t.text);
        if !sim.destination.is_empty() {
            s.text(&dest, r(a.x + 16.0, a.y + 22.0 + sh, w, dh), BODY.wrap(), t.text2);
        }
        if !sim.matches.is_empty() {
            let mut y = a.y + 32.0 + sh + dh;
            s.fill(r(a.x + 16.0, y, w, 1.0), 0.0, t.line);
            s.text("Rules that match, in the order they are checked", r(a.x + 16.0, y + 12.0, w, 20.0), ts(12.0, 600), t.text2);
            y += 40.0;
            for (name, tier, winner) in &sim.matches {
                s.icon(if *winner { glyph::CHECK } else { icon::RIGHT }, r(a.x + 14.0, y, 22.0, 28.0), 12.0, if *winner { t.good } else { t.text2 });
                s.text(name, r(a.x + 44.0, y, w - 200.0, 28.0), if *winner { STRONG } else { BODY }, t.text);
                let bw = s.measure(tier, CAPTION, 300.0).0 + 16.0;
                badge(f.ui, tier, if *winner { t.good } else { t.text2 }, a.right() - 16.0 - bw, y + 4.0);
                y += 32.0;
            }
        }
        f.y += a.h + 16.0;
    }

    pub fn activity(&mut self, f: &mut Form) {
        let (s, t) = (f.ui.s, *f.ui.t);
        let h = Self::header(f, 430.0);
        if f.ui.field("search", &mut self.search, "Search links, rules and apps", false, r(h.x, h.y, 280.0, 32.0)) {
            self.acts.push(Act::Search);
        }
        let id = hash("clearhistory");
        let label = if self.sure == Some(id) { "Really clear?" } else { "Clear history" };
        if f.ui.button("clearhistory", label, r(h.x + 290.0, h.y, 140.0, 32.0), Kind::Danger) && self.confirm(id) {
            self.acts.push(Act::ClearHistory);
        }
        if !self.history.note.is_empty() {
            let note = self.history.note.clone();
            f.note(&note);
        }
        let entries = &self.history.entries;
        if entries.is_empty() {
            let (title, text) = if self.search.is_empty() {
                ("No activity yet", "Links Link Router opens are listed here for the days you choose in Settings.")
            } else {
                ("Nothing matches", "Try other words.")
            };
            let a = r(f.x, f.y, f.w, 0.0);
            f.y += empty(f.ui, glyph::HISTORY, title, text, a) + 16.0;
            return;
        }
        let (row, day) = (58.0, 32.0);
        let heads = entries.iter().enumerate().filter(|(i, e)| *i == 0 || entries[i - 1].day != e.day).count();
        let a = r(f.x, f.y, f.w, entries.len() as f32 * row + heads as f32 * day);
        card(f.ui, a);
        let view = f.view;
        let mut y = a.y;
        let mut acts = Vec::new();
        for (i, e) in entries.iter().enumerate() {
            if i == 0 || entries[i - 1].day != e.day {
                if y + day > view.y && y < view.bottom() {
                    let band = r(a.x + 1.0, y + if i == 0 { 1.0 } else { 0.0 }, a.w - 2.0, day - if i == 0 { 1.0 } else { 0.0 });
                    s.fill(band, if i == 0 { 6.0 } else { 0.0 }, t.text.alpha(0.035));
                    s.text(&e.day, r(a.x + 16.0, y, 200.0, day), ts(11.5, 600), t.text2);
                }
                y += day;
            } else if y > view.y && y < view.bottom() {
                s.fill(r(a.x + 16.0, y, a.w - 32.0, 1.0), 0.0, t.line);
            }
            // Only rows in view are drawn: the list can hold hundreds.
            if y + row < view.y || y > view.bottom() {
                y += row;
                continue;
            }
            s.text(&e.time, r(a.x + 16.0, y, 44.0, row), CAPTION, t.text2);
            s.icon(if e.ok { glyph::CHECK } else { icon::ERROR }, r(a.x + 62.0, y, 18.0, row), 12.0, if e.ok { t.good } else { t.danger });
            let tx = a.x + 92.0;
            let bw = s.measure(e.source, CAPTION, 200.0).0 + 16.0;
            let tw = a.w - (tx - a.x) - 2.0 * 34.0 - bw - 36.0;
            s.text(&e.link, r(tx, y + 10.0, tw, 20.0), BODY, t.text);
            let detail = if e.rule.is_empty() { e.detail.clone() } else { format!("{}  \u{00B7}  {}", e.rule, e.detail) };
            s.text(&detail, r(tx, y + 31.0, tw, 18.0), CAPTION, t.text2);
            badge(f.ui, e.source, t.text2, tx + tw + 8.0, y + 19.0);
            let ob = r(a.right() - 80.0, y + 12.0, 32.0, 34.0);
            let key = format!("hopen{}", e.id);
            if e.can_open {
                let p = f.ui.icon_button(&key, glyph::GLOBE, ob, t.text2);
                f.ui.tip(&key, "Open in browser", ob, p.hover);
                if p.clicked {
                    acts.push(Act::OpenHistory(e.id));
                }
            } else {
                s.icon(glyph::GLOBE, ob, 15.0, t.text2.alpha(0.3));
                f.ui.tip(&key, "The full link is no longer kept", ob, f.ui.over(ob));
            }
            let rb = r(a.right() - 46.0, y + 12.0, 32.0, 34.0);
            let key = format!("hrule{}", e.id);
            let p = f.ui.icon_button(&key, icon::ADD, rb, t.text2);
            f.ui.tip(&key, "Create a rule", rb, p.hover);
            if p.clicked {
                acts.push(Act::RuleFromHistory(e.id));
            }
            y += row;
        }
        self.acts.extend(acts);
        f.y += a.h + 16.0;
    }

    /// The rule editor, over the page.
    pub fn editor(&mut self, ui: &mut Ui, view: R) {
        let Some(mut d) = self.draft.take() else { return };
        let (s, t) = (ui.s, *ui.t);
        let (w, h) = s.size();
        let k = ui.m.ease(hash("editor"), 1.0, 160.0);
        s.fill(r(0.0, 0.0, w, h), 0.0, Rgba(0.0, 0.0, 0.0, 0.45 * k));
        let cw = (view.w - 64.0).min(640.0);
        let pad = 24.0;
        let iw = cw - 2.0 * pad;
        let hints = ["app.slack.com", "slack.com", "https://example.com/page", "https://example.com/page", "^https://example\\.com/(\\d+)"];
        let foot = "In addresses and arguments you can use {url}, {host}, {path}, {query} and {seg1}, {seg2}\u{2026} for parts of the path.";
        let fh = s.measure(foot, CAPTION.wrap(), iw).1;
        let eh = if d.error.is_empty() { 0.0 } else { s.measure(&d.error, BODY.wrap(), iw - 52.0).1 + 36.0 };
        let body = if d.advanced {
            24.0 + 260.0 + 16.0
        } else {
            3.0 * 62.0
                + match d.open_kind {
                    1 => 62.0,
                    2 => 24.0 + 70.0 + 12.0,
                    _ => 0.0,
                }
                + fh
                + 16.0
        };
        let ch = pad + 36.0 + 16.0 + eh + body + 32.0 + pad;
        let a = r(view.x + (view.w - cw) / 2.0, ((h - ch) / 2.0).max(16.0) + (1.0 - k) * 12.0, cw, ch);
        for n in 1..=6 {
            let dd = n as f32 * 2.0;
            s.fill(r(a.x - dd, a.y - dd + 6.0, a.w + 2.0 * dd, a.h + 2.0 * dd), 10.0 + dd, Rgba(0.0, 0.0, 0.0, 0.04 * k));
        }
        s.fill(a, 10.0, t.bg);
        s.fill(a, 10.0, t.panel);
        s.stroke(a, 10.0, t.edge, 1.0);
        let x = a.x + pad;
        let mut y = a.y + pad;
        s.text(if d.index.is_none() { "New rule" } else { "Edit rule" }, r(x, y, iw - 220.0, 32.0), H2, t.text);
        let mut mode = d.advanced as usize;
        if ui.segmented("edmode", &["Simple", "Advanced"], &mut mode, r(x + iw - 200.0, y, 200.0, 32.0)) {
            if mode == 1 {
                self.acts.push(Act::DraftToAdvanced);
            } else {
                d.advanced = false;
            }
        }
        y += 52.0;
        if !d.error.is_empty() {
            y += banner(ui, &d.error, t.danger, x, y, iw);
        }
        let label = |y: f32, text: &str| s.text(text, r(x, y, iw, 18.0), CAPTION, t.text2);
        if d.advanced {
            label(y, "The rule as it is written in config.toml. See docs/configuration.md for every option.");
            ui.area("edtoml", &mut d.toml, "", r(x, y + 24.0, iw, 260.0));
            y += 24.0 + 260.0 + 16.0;
        } else {
            label(y, "Name");
            ui.field("edname", &mut d.name, "For example: Work chat in Slack", false, r(x, y + 22.0, iw, 32.0));
            y += 62.0;
            label(y, "Links to match");
            let kinds: Vec<String> =
                ["On this site", "On this site and its subdomains", "Starting with", "This exact link", "Matching a pattern"].map(String::from).to_vec();
            ui.dropdown("edmatch", &kinds, &mut d.match_kind, r(x, y + 22.0, 230.0, 32.0));
            ui.field("edmatchv", &mut d.match_value, hints[d.match_kind.min(4)], false, r(x + 238.0, y + 22.0, iw - 238.0, 32.0));
            y += 62.0;
            label(y, "Open them in");
            let kinds: Vec<String> = ["An app (its address)", "A browser", "A program"].map(String::from).to_vec();
            ui.dropdown("edopen", &kinds, &mut d.open_kind, r(x, y + 22.0, 230.0, 32.0));
            let b = r(x + 238.0, y + 22.0, iw - 238.0, 32.0);
            match d.open_kind {
                0 => drop(ui.field("edopenv", &mut d.open_value, "slack://open  or  myapp://{path}", false, b)),
                1 => drop(ui.dropdown("edbrowser", &self.settings.browser_names, &mut d.browser, b)),
                _ => drop(ui.field("edprogram", &mut d.open_value, "C:\\Program Files\\App\\app.exe", false, b)),
            }
            y += 62.0;
            if d.open_kind == 1 {
                let half = (iw - 8.0) / 2.0;
                label(y, "Profile folder (optional)");
                s.text("Brave container (optional)", r(x + half + 8.0, y, half, 18.0), CAPTION, t.text2);
                ui.field("edprofile", &mut d.profile, "Profile 1", false, r(x, y + 22.0, half, 32.0));
                ui.field("edcontainer", &mut d.container, "Work", false, r(x + half + 8.0, y + 22.0, half, 32.0));
                y += 62.0;
            } else if d.open_kind == 2 {
                label(y, "Arguments, one per line. {url} is the link.");
                ui.area("edargs", &mut d.args, "{url}", r(x, y + 24.0, iw, 70.0));
                y += 24.0 + 70.0 + 12.0;
            }
            s.text(foot, r(x, y, iw, fh), CAPTION.wrap(), t.text2);
            y += fh + 16.0;
        }
        let save = r(x + iw - 100.0, y, 100.0, 32.0);
        if ui.button("edcancel", "Cancel", r(save.x - 108.0, y, 100.0, 32.0), Kind::Normal) {
            return;
        }
        if ui.button("edsave", "Save", save, Kind::Primary) {
            self.acts.push(Act::SaveDraft);
        }
        self.draft = Some(d);
    }
}
