//! The Settings window. Every frame describes the whole window; `Mem` keeps
//! what must last between frames. Pages push `Act`s, which run after the frame.

use std::collections::HashMap;
use std::time::Instant;

use linkrouter_ui::gfx::*;
use linkrouter_ui::theme::{Corners, Material, Theme};
use linkrouter_ui::ui::*;
use linkrouter_ui::win::{self, Next, View};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::actions::Act;
use crate::appearance::{self, Appearance};
use crate::data::*;

/// Segoe Fluent Icons code points the pages use beyond the kit's own.
pub mod icon {
    pub const HOME: char = '\u{E80F}';
    pub const RULES: char = '\u{E71C}';
    pub const REPAIR: char = '\u{E90F}';
    pub const INFO: char = '\u{E946}';
    pub const LINK: char = '\u{E71B}';
    pub const ADD: char = '\u{E710}';
    pub const UP: char = '\u{E70E}';
    pub const RIGHT: char = '\u{E76C}';
    pub const GRIP: char = '\u{E76F}';
    pub const SEARCH: char = '\u{E721}';
    pub const ERROR: char = '\u{E783}';
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Home,
    Apps,
    Rules,
    Activity,
    General,
    Browser,
    Look,
    Advanced,
    About,
}

pub const PAGES: &[(Page, char, &str)] = &[
    (Page::Home, icon::HOME, "Home"),
    (Page::Apps, glyph::APPS, "Apps"),
    (Page::Rules, icon::RULES, "Rules"),
    (Page::Activity, glyph::HISTORY, "Activity"),
    (Page::General, glyph::GEAR, "General"),
    (Page::Browser, glyph::GLOBE, "Browser"),
    (Page::Look, glyph::BRUSH, "Appearance"),
    (Page::Advanced, icon::REPAIR, "Advanced"),
    (Page::About, icon::INFO, "About"),
];

/// The pages a search looks through.
const SEARCHED: &[Page] = &[Page::General, Page::Browser, Page::Look, Page::Advanced, Page::About];

impl Page {
    /// The names `--page` and the tray menu use. Some are kept from version 1.2.
    pub fn named(name: &str) -> Option<(Page, usize)> {
        Some(match name.trim() {
            "home" => (Page::Home, 0),
            "apps" => (Page::Apps, 0),
            "catalog" => (Page::Apps, 1),
            "rules" => (Page::Rules, 0),
            "simulator" => (Page::Rules, 1),
            "activity" => (Page::Activity, 0),
            "settings" | "general" => (Page::General, 0),
            "brave" | "browser" => (Page::Browser, 0),
            "appearance" => (Page::Look, 0),
            "advanced" => (Page::Advanced, 0),
            "about" | "updates" => (Page::About, 0),
            _ => return None,
        })
    }
    pub fn title(self) -> &'static str {
        PAGES.iter().find(|p| p.0 == self).map_or("", |p| p.2)
    }
}

pub struct Toast {
    pub text: String,
    pub bad: bool,
    pub at: Instant,
}

/// A rule being dragged to a new place.
#[derive(Clone, Copy)]
pub struct Drag {
    pub from: usize,
    pub to: usize,
    pub start: f32,
    pub dy: f32,
}

pub const SIDE: f32 = 220.0;

pub struct Panel {
    pub page: Page,
    surface: Option<Surface>,
    pub theme: Theme,
    pub look: Appearance,
    pub mem: Mem,
    input: Input,
    pub logo: Option<ID2D1Bitmap1>,
    pub settings: Settings,
    pub status: Status,
    pub history: History,
    pub other: Vec<Scheme>,
    pub sim: Simulation,
    pub sim_url: String,
    /// Activity's search box.
    pub search: String,
    /// "Find a setting".
    pub find: String,
    pub apps_tab: usize,
    pub rules_tab: usize,
    /// The app card that shows its link types.
    pub open_app: Option<String>,
    /// The rule editor, when it is open.
    pub draft: Option<Draft>,
    pub drag: Option<Drag>,
    /// Waiting for a second click before something that can't be undone.
    pub sure: Option<u64>,
    pub toast: Option<Toast>,
    /// What is typed in a text box, until it is saved.
    pub texts: HashMap<String, String>,
    /// The behaviour and length picked for a site that is being added.
    pub new_choice: (usize, usize),
    pub acts: Vec<Act>,
    /// Screenshot mode: a fixed scale, and each frame is kept.
    pub shot: Option<f32>,
    pub grabbed: Option<Pixels>,
}

impl Panel {
    pub fn new(look: Appearance) -> Panel {
        let mut mem = Mem::default();
        mem.still = !appearance::animate(&look);
        Panel {
            page: Page::Home,
            surface: None,
            theme: Theme::resolve(&look.look),
            look,
            mem,
            input: Input::default(),
            logo: None,
            settings: Settings::default(),
            status: Status::default(),
            history: History::default(),
            other: Vec::new(),
            sim: Simulation::default(),
            sim_url: String::new(),
            search: String::new(),
            find: String::new(),
            apps_tab: 0,
            rules_tab: 0,
            open_app: None,
            draft: None,
            drag: None,
            sure: None,
            toast: None,
            texts: HashMap::new(),
            new_choice: (1, 0),
            acts: Vec::new(),
            shot: None,
            grabbed: None,
        }
    }

    pub fn go(&mut self, page: Page, tab: usize) {
        if self.page != page {
            self.page = page;
            self.find.clear();
            self.mem.forget();
            (self.sure, self.drag) = (None, None);
        }
        match page {
            Page::Apps => self.apps_tab = tab,
            Page::Rules => self.rules_tab = tab,
            _ => {}
        }
    }

    pub fn retheme(&mut self, h: HWND) {
        self.theme = Theme::resolve(&self.look.look);
        if self.shot.is_some() {
            self.theme.material = Material::Solid;
        }
        self.mem.still = self.shot.is_some() || !appearance::animate(&self.look);
        win::dress(h, &self.theme, Corners::Round, false);
        win::redraw(h);
    }

    pub fn say(&mut self, text: impl Into<String>, bad: bool) {
        self.toast = Some(Toast { text: text.into(), bad, at: Instant::now() });
        self.mem.start(hash("toast"), 0.0);
    }

    pub fn report(&mut self, r: Result<String, String>) {
        match r {
            Ok(t) => self.say(t, false),
            Err(e) => self.say(e, true),
        }
    }

    /// The same two-click guard everywhere something is gone for good.
    pub fn confirm(&mut self, id: u64) -> bool {
        if self.sure == Some(id) {
            self.sure = None;
            true
        } else {
            self.sure = Some(id);
            false
        }
    }

    fn sidebar(&mut self, ui: &mut Ui, ht: f32) -> Option<Page> {
        let (s, t) = (ui.s, *ui.t);
        if let Some(b) = &self.logo {
            s.image(b, r(20.0, 18.0, 26.0, 26.0), 1.0);
        }
        s.text("Link Router", r(56.0, 16.0, SIDE - 64.0, 30.0), ts(16.0, 600), t.text);
        if ui.field("find", &mut self.find, "Find a setting", false, r(12.0, 58.0, SIDE - 24.0, 32.0)) {
            ui.m.scroll = 0.0;
        }
        let searching = !self.find.trim().is_empty();
        let mut to = None;
        let mut y = 102.0;
        for (n, (p, g, label)) in PAGES.iter().enumerate() {
            if n == 4 {
                y += 10.0;
                s.fill(r(20.0, y - 6.0, SIDE - 40.0, 1.0), 0.0, t.line);
            }
            if ui.nav(label, *g, label, self.page == *p && !searching, r(8.0, y, SIDE - 16.0, 35.0)) {
                to = Some(*p);
            }
            y += 37.0;
        }
        let (dot, text) = match (self.status.engine_running, self.status.paused, self.status.routing_on) {
            (false, ..) => (t.danger, "Engine stopped"),
            (_, true, _) => (t.warn, "Paused"),
            (_, _, false) => (t.warn, "Routing is off"),
            _ => (t.good, "Engine running"),
        };
        if ht - 40.0 > y {
            s.circle(26.0, ht - 26.0, 4.0, dot);
            s.text(text, r(38.0, ht - 38.0, SIDE - 46.0, 24.0), CAPTION, t.text2);
        }
        to
    }

    fn draw_toast(&mut self, ui: &mut Ui, view: R) {
        let Some(toast) = &self.toast else { return };
        let (s, t) = (ui.s, *ui.t);
        let life = if toast.bad { 6000 } else { 3000 };
        let left = life as i64 - toast.at.elapsed().as_millis() as i64;
        let k = ui.m.ease(hash("toast"), (left > 0) as u8 as f32, 180.0);
        if left <= 0 && k < 0.01 {
            self.toast = None;
            return;
        }
        if left > 0 {
            ui.m.wake = Some(ui.m.wake.map_or(left as u32 + 10, |w| w.min(left as u32 + 10)));
        }
        let maxw = (view.w - 80.0).min(560.0);
        let (tw, th) = s.measure(&toast.text, BODY.wrap(), maxw - 56.0);
        let (w, h) = (tw + 56.0, th + 22.0);
        let a = r(view.x + (view.w - w) / 2.0, view.bottom() - h - 24.0 + (1.0 - k) * 12.0, w, h);
        for n in 1..=5 {
            let d = n as f32 * 1.6;
            s.fill(r(a.x - d, a.y - d + 4.0, a.w + 2.0 * d, a.h + 2.0 * d), 8.0 + d, Rgba(0.0, 0.0, 0.0, 0.04 * k));
        }
        let (bg, fg) = (t.text, t.bg);
        s.fill(a, 8.0, bg.fade(k));
        let tone = if toast.bad {
            if t.dark { Rgba::hex(0xB3303C) } else { Rgba::hex(0xF0808A) }
        } else if t.dark {
            Rgba::hex(0x23763B)
        } else {
            Rgba::hex(0x7CCB92)
        };
        s.icon(if toast.bad { icon::ERROR } else { glyph::CHECK }, r(a.x + 12.0, a.y, 20.0, a.h), 14.0, tone.fade(k));
        s.text(&toast.text, r(a.x + 40.0, a.y + 11.0, tw + 4.0, th), BODY.wrap(), fg.fade(k));
    }

    fn content(&mut self, f: &mut Form, searching: bool) {
        if searching {
            f.find = self.find.to_lowercase().split_whitespace().map(String::from).collect();
            for p in SEARCHED {
                f.end_group();
                (f.page, f.title) = (p.title(), String::new());
                self.settings_page(*p, f);
            }
            if f.found == 0 {
                f.find.clear();
                f.note("No setting matches that. Try a shorter word, such as \u{201C}browser\u{201D} or \u{201C}history\u{201D}.");
            }
            return;
        }
        f.page = self.page.title();
        match self.page {
            Page::Home => self.home(f),
            Page::Apps => self.apps(f),
            Page::Rules => self.rules(f),
            Page::Activity => self.activity(f),
            p => self.settings_page(p, f),
        }
    }

    fn settings_page(&mut self, p: Page, f: &mut Form) {
        match p {
            Page::General => self.general(f),
            Page::Browser => self.browser(f),
            Page::Look => self.appearance(f),
            Page::Advanced => self.advanced(f),
            Page::About => self.about(f),
            _ => {}
        }
    }

    /// The text a box shows: what is being typed, or what is saved. Returns
    /// the text to save once the box is left with something new in it.
    pub fn entry(&mut self, f: &mut Form, key: &str, saved: &str, hint: &str, a: R) -> Option<String> {
        let mut text = self.texts.get(key).cloned().unwrap_or_else(|| saved.to_owned());
        f.ui.field(key, &mut text, hint, false, a);
        if f.ui.m.editing(key) {
            self.texts.insert(key.to_owned(), text);
            return None;
        }
        self.texts.remove(key);
        (text.trim() != saved.trim()).then_some(text)
    }
}

impl View for Panel {
    fn input(&mut self) -> &mut Input {
        &mut self.input
    }
    fn scale(&self, h: HWND) -> f32 {
        self.shot.unwrap_or_else(|| win::dpi(h))
    }
    fn message(&mut self, h: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
        match m {
            WM_GETMINMAXINFO => {
                let k = win::dpi(h);
                // SAFETY: Windows passes a MINMAXINFO with this message.
                unsafe { (*(l.0 as *mut MINMAXINFO)).ptMinTrackSize = POINT { x: (820.0 * k) as i32, y: (560.0 * k) as i32 } };
                Some(LRESULT(0))
            }
            WM_TIMER if w.0 == crate::TICK => {
                // Nothing is drawn unless something shown changed.
                if crate::actions::tick(self) {
                    win::redraw(h);
                }
                Some(LRESULT(0))
            }
            crate::STATUS => {
                if crate::actions::take_status(self) {
                    win::redraw(h);
                }
                Some(LRESULT(0))
            }
            crate::SHOW => {
                crate::actions::show(self, h);
                Some(LRESULT(0))
            }
            WM_SETTINGCHANGE | WM_DWMCOLORIZATIONCOLORCHANGED | WM_THEMECHANGED => {
                self.retheme(h);
                None
            }
            WM_DESTROY => {
                // SAFETY: ends this thread's message loop.
                unsafe { PostQuitMessage(0) };
                None
            }
            _ => None,
        }
    }

    fn frame(&mut self, h: HWND) -> Next {
        if !self.mem.wants_escape() && self.input.take(VK_ESCAPE) {
            if self.draft.is_some() {
                self.draft = None;
            } else if !self.find.is_empty() {
                self.find.clear();
                self.mem.scroll = 0.0;
            }
        }
        if let Some(n) = self.input.keys.iter().position(|k| k.1 && (k.0 == VK_F.0 || (0x31..=0x39).contains(&k.0))) {
            let (key, _, _) = self.input.keys.remove(n);
            if key == VK_F.0 {
                (self.mem.focus, self.mem.keyboard) = (hash("find"), true);
            } else if self.draft.is_none() {
                self.go(PAGES[(key - 0x31) as usize].0, 0);
            }
        }
        let (pw, ph) = win::client_px(h);
        let k = self.scale(h);
        let ok = match &mut self.surface {
            Some(s) => s.resize(pw, ph, k),
            none => Surface::new(h, pw, ph, k).map(|s| *none = Some(s)),
        };
        if ok.is_err() {
            return Next::Close;
        }
        // Moved out so the page code can borrow the rest of the panel.
        let s = self.surface.take().unwrap();
        if self.logo.is_none() {
            self.logo = decode(crate::ICON_PNG, 128).ok().and_then(|(p, _)| s.bitmap(&p).ok());
        }
        let (mut mem, mut input) = (std::mem::take(&mut self.mem), std::mem::take(&mut self.input));
        let t = self.theme;
        let (w, ht) = s.size();
        s.begin();
        s.fill(r(0.0, 0.0, SIDE, ht), 0.0, t.backdrop(t.side));
        // Text needs a calm background, so the page itself lets less through.
        let page = t.backdrop(t.bg);
        s.fill(r(SIDE, 0.0, w - SIDE, ht), 0.0, page.alpha(page.3.max(0.5 + page.3 / 2.0)));
        if t.material == Material::Solid {
            s.fill(r(SIDE, 0.0, 1.0, ht), 0.0, t.line);
        }

        let mut ui = Ui::new(&s, &t, &mut mem, &mut input);
        let editor = self.draft.is_some();
        ui.blocked |= editor;
        let to = self.sidebar(&mut ui, ht);
        let searching = !self.find.trim().is_empty();
        let view = r(SIDE, 0.0, w - SIDE, ht);
        let total = hash("total") ^ if searching { 99 << 8 } else { (self.page as u64) << 8 };
        let old = ui.height(total);
        let y = ui.scroll(view, old);
        s.clip(view);
        ui.live = r(view.x, view.y, view.w - 12.0, view.h);
        // Centred, so a maximised window keeps the rows close together.
        let cw = (view.w - 96.0).min(900.0);
        let x = view.x + ((view.w - cw) / 2.0).floor();
        let tall = if self.look.density == 1 { 44.0 } else { 52.0 };
        let mut f = Form::new(&mut ui, x, cw, 24.0 - y, view, tall);
        let title = if searching { "Search results" } else { self.page.title() };
        s.text(title, r(x, f.y, cw, 34.0), TITLE, t.text);
        f.top = f.y;
        f.y += 50.0;
        self.content(&mut f, searching);
        f.end_group();
        let bottom = f.y + y + 16.0;
        ui.set_height(total, bottom);
        s.unclip();
        ui.live = r(0.0, 0.0, w, ht);
        ui.blocked = ui.m.menu_open();
        if editor {
            self.editor(&mut ui, view);
        }
        self.draw_toast(&mut ui, view);
        ui.finish();
        let drawn = if self.shot.is_some() { s.end_grab().map(|p| self.grabbed = Some(p)) } else { s.end() };
        let (busy, wake) = (mem.busy, mem.wake);
        (self.mem, self.input, self.surface) = (mem, input, Some(s));
        if drawn.is_err() {
            self.surface = None;
            self.logo = None;
            return Next::Now;
        }
        if let Some(p) = to {
            self.find.clear();
            self.go(p, 0);
        }
        crate::actions::run_all(self, h);
        if busy { Next::Now } else { wake.map_or(Next::Idle, Next::After) }
    }
}

/// Lays settings out as groups of rows, and filters them for a search.
pub struct Form<'u, 'a> {
    pub ui: &'u mut Ui<'a>,
    pub x: f32,
    pub w: f32,
    pub y: f32,
    /// Where the page title sits, for controls on its line.
    pub top: f32,
    pub view: R,
    /// Shortest row.
    pub tall: f32,
    title: String,
    pub page: &'static str,
    /// Words being searched for, in lower case. Empty on a normal page.
    pub find: Vec<String>,
    group: Option<(u64, f32)>,
    rows: usize,
    pub found: usize,
}

/// Where controls go that a search filtered out. `Ui::act` ignores them there.
pub const AWAY: f32 = -9999.0;

impl<'u, 'a> Form<'u, 'a> {
    fn new(ui: &'u mut Ui<'a>, x: f32, w: f32, y: f32, view: R, tall: f32) -> Self {
        Form { ui, x, w, y, top: y, view, tall, title: String::new(), page: "", find: vec![], group: None, rows: 0, found: 0 }
    }
    pub fn end_group(&mut self) {
        if let Some((id, y)) = self.group.take() {
            self.ui.set_height(id, self.y - y);
            self.y += 24.0;
        }
    }
    pub fn group(&mut self, title: &str) {
        self.end_group();
        self.title = title.into();
    }
    pub fn open_group(&mut self) {
        if self.group.is_some() {
            return;
        }
        let title = match (self.find.is_empty(), self.title.is_empty()) {
            (true, _) => self.title.clone(),
            (_, true) => self.page.to_string(),
            _ => format!("{}  \u{203A}  {}", self.page, self.title),
        };
        if !title.is_empty() {
            self.ui.s.text(&title, r(self.x, self.y, self.w, 20.0), STRONG, self.ui.t.text);
            self.y += 28.0;
        }
        let id = hash(&title) ^ ((self.page.len() as u64) << 50) ^ self.x.to_bits() as u64;
        let a = r(self.x, self.y, self.w, self.ui.height(id));
        card(self.ui, a);
        (self.group, self.rows) = (Some((id, self.y)), 0);
    }
    /// Does the search want this row?
    pub fn wants(&mut self, text: &str) -> bool {
        let all = format!("{} {text}", self.title).to_lowercase();
        let yes = self.find.iter().all(|w| all.contains(w));
        self.found += yes as usize;
        yes
    }
    pub fn note(&mut self, text: &str) {
        if !self.find.is_empty() {
            return;
        }
        let h = self.ui.s.measure(text, BODY.wrap(), self.w).1;
        self.ui.s.text(text, r(self.x, self.y, self.w, h), BODY.wrap(), self.ui.t.text2);
        self.y += h + 16.0;
    }
    pub fn divider(&mut self) {
        if self.rows > 0 {
            self.ui.s.fill(r(self.x + 16.0, self.y, self.w - 32.0, 1.0), 0.0, self.ui.t.line);
        }
        self.rows += 1;
    }
    /// One setting. Returns the space for its control.
    pub fn row(&mut self, title: &str, about: &str, cw: f32) -> R {
        if !self.wants(&format!("{title} {about}")) {
            return r(AWAY, AWAY, cw, 32.0);
        }
        self.open_group();
        self.divider();
        let tw = self.w - cw - 48.0;
        let th = self.ui.s.measure(title, BODY.wrap(), tw).1;
        let ah = if about.is_empty() { 0.0 } else { self.ui.s.measure(about, CAPTION.wrap(), tw).1 + 2.0 };
        let h = (th + ah + 24.0).max(self.tall);
        let top = self.y + (h - th - ah) / 2.0;
        self.ui.s.text(title, r(self.x + 16.0, top, tw, th), BODY.wrap(), self.ui.t.text);
        if ah > 0.0 {
            self.ui.s.text(about, r(self.x + 16.0, top + th + 2.0, tw, ah), CAPTION.wrap(), self.ui.t.text2);
        }
        let a = r(self.x + self.w - cw - 16.0, self.y + (h - 32.0) / 2.0, cw, 32.0);
        self.y += h;
        a
    }
    /// After a control: keep it in view if the keyboard moved there.
    pub fn seen(&mut self, key: &str, a: R) {
        if a.x > AWAY && self.ui.focused(hash(key)) && !self.ui.m.busy {
            let v = self.view;
            self.ui.reveal(a, v);
        }
    }
    /// The same title can appear on two pages, and a search shows both.
    pub fn key(&self, title: &str) -> String {
        format!("{}/{}/{title}", self.page, self.title)
    }
    pub fn toggle(&mut self, title: &str, about: &str, v: bool) -> Option<bool> {
        let (a, key) = (self.row(title, about, 44.0), self.key(title));
        let mut on = v;
        let ch = self.ui.toggle(&key, &mut on, a);
        self.seen(&key, a);
        ch.then_some(on)
    }
    pub fn choice(&mut self, title: &str, about: &str, items: &[&str], v: usize) -> Option<usize> {
        let (a, key) = (self.row(title, about, 230.0), self.key(title));
        let names: Vec<String> = items.iter().map(|s| s.to_string()).collect();
        let mut n = v.min(items.len().saturating_sub(1));
        let ch = self.ui.dropdown(&key, &names, &mut n, a);
        self.seen(&key, a);
        ch.then_some(n)
    }
    pub fn button(&mut self, title: &str, about: &str, label: &str, kind: Kind) -> bool {
        let w = self.ui.s.measure(label, BODY, 400.0).0 + 32.0;
        let a = self.row(title, about, w);
        let key = format!("{}{label}", self.key(title));
        let hit = self.ui.button(&key, label, a, kind);
        self.seen(&key, a);
        hit
    }
}

// ---- small drawing helpers shared by the pages ----

pub fn card(ui: &Ui, a: R) {
    ui.s.fill(a, 7.0, ui.t.panel);
    ui.s.stroke(a, 7.0, ui.t.line, 1.0);
}

pub fn tone(t: &Theme, tone: Tone) -> Rgba {
    match tone {
        Tone::Good => t.good,
        Tone::Warn => t.warn,
        Tone::Bad => t.danger,
        Tone::Plain => t.text2,
    }
}

/// A small label with a tinted background. Returns its width.
pub fn badge(ui: &Ui, text: &str, c: Rgba, x: f32, y: f32) -> f32 {
    let w = ui.s.measure(text, CAPTION, 400.0).0 + 16.0;
    let a = r(x, y, w, 20.0);
    ui.s.fill(a, 10.0, c.alpha(0.14));
    ui.s.text(text, a, CAPTION.center(), c);
    w
}

/// A message across the page, tinted by how serious it is. Returns its height.
pub fn banner(ui: &Ui, text: &str, c: Rgba, x: f32, y: f32, w: f32) -> f32 {
    if text.is_empty() {
        return 0.0;
    }
    let th = ui.s.measure(text, BODY.wrap(), w - 52.0).1;
    let a = r(x, y, w, th + 20.0);
    ui.s.fill(a, 7.0, c.alpha(0.12));
    ui.s.stroke(a, 7.0, c.alpha(0.35), 1.0);
    ui.s.icon(glyph::WARN, r(a.x + 10.0, a.y + 10.0, 20.0, 20.0), 14.0, c);
    ui.s.text(text, r(a.x + 40.0, a.y + 10.0, w - 52.0, th), BODY.wrap(), ui.t.text);
    a.h + 16.0
}

/// An icon, a title and a line, in the middle of an empty card. Returns its height.
pub fn empty(ui: &Ui, g: char, title: &str, text: &str, a: R) -> f32 {
    let (s, t) = (ui.s, ui.t);
    let th = s.measure(text, BODY.wrap().center(), a.w - 80.0).1;
    let h = 40.0 + 36.0 + 28.0 + th + 32.0;
    card(ui, r(a.x, a.y, a.w, h));
    s.circle(a.x + a.w / 2.0, a.y + 52.0, 22.0, t.accent.alpha(0.14));
    s.icon(g, r(a.x, a.y + 30.0, a.w, 44.0), 18.0, t.accent_text);
    s.text(title, r(a.x, a.y + 84.0, a.w, 24.0), STRONG.center(), t.text);
    s.text(text, r(a.x + 40.0, a.y + 110.0, a.w - 80.0, th), BODY.wrap().center(), t.text2);
    h
}
