//! The install, update and remove window, taken from Hookshot's setup: it
//! asks once, shows each step while a worker thread does it, and says how it
//! went. The work itself is the caller's.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;
use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
use windows::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::HSTRING;

use crate::gfx::*;
use crate::theme::{Accent, Corners, Look, Material, Theme};
use crate::ui::*;
use crate::win::{self, Next, View};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Job {
    Install,
    Update,
    Remove,
}

/// A line with an icon. `warn` draws it in the danger colour.
pub struct Row {
    pub glyph: char,
    pub text: String,
    pub warn: bool,
}

impl Row {
    pub fn new(glyph: char, text: impl Into<String>) -> Row {
        Row { glyph, text: text.into(), warn: false }
    }
    pub fn warn(glyph: char, text: impl Into<String>) -> Row {
        Row { glyph, text: text.into(), warn: true }
    }
}

/// Tells the window which step the work has reached.
#[derive(Clone, Default)]
pub struct Progress(Arc<Mutex<Work>>);

#[derive(Default)]
struct Work {
    at: usize,
    end: Option<Result<(), String>>,
}

impl Progress {
    pub fn step(&self, at: usize) {
        if let Ok(mut w) = self.0.lock() {
            w.at = at;
        }
        // Long enough to read each step; the work itself takes a moment at most.
        std::thread::sleep(Duration::from_millis(260));
    }
}

pub type Worker = Arc<dyn Fn(&Progress, bool) -> Result<(), String> + Send + Sync>;

pub struct Plan {
    pub job: Job,
    /// The program's name, as in "Install Link Router".
    pub name: &'static str,
    pub version: String,
    /// The version being updated.
    pub from: Option<String>,
    /// A PNG of the program's icon.
    pub icon: &'static [u8],
    pub accent: u32,
    pub ask: Vec<Row>,
    pub done: Vec<Row>,
    /// Shown when done unless the settings were deleted.
    pub kept: Option<String>,
    pub steps: Vec<&'static str>,
    /// The label of an "also delete its settings" switch.
    pub wipe: Option<&'static str>,
    /// When done: a line, a button and what the button does. The window stays open.
    pub extra: Option<(Row, &'static str, fn())>,
    /// What the main button says when an install or update is done.
    pub open: String,
    /// The work. Its flag is the wipe switch.
    pub work: Worker,
}

pub struct Outcome {
    pub done: bool,
    /// The person chose to open the program.
    pub open: bool,
    pub wipe: bool,
}

enum Step {
    Ask,
    Working,
    Done,
    Failed(String),
}

const W: f32 = 500.0;
const H: f32 = 400.0;

struct Wizard {
    plan: Plan,
    step: Step,
    wipe: bool,
    open: bool,
    work: Option<Progress>,
    done_at: Option<Instant>,
    theme: Theme,
    surface: Option<Surface>,
    icon: Option<ID2D1Bitmap1>,
    mem: Mem,
    input: Input,
    since: Instant,
}

/// Shows the window until it closes.
pub fn run(plan: Plan) -> Outcome {
    let look = Look { theme: 0, accent: Accent::Custom(plan.accent), material: Material::Mica, opacity: 0.8 };
    let mut mem = Mem::default();
    mem.still = !win::animations_on();
    let v = Rc::new(RefCell::new(Wizard {
        plan,
        step: Step::Ask,
        wipe: false,
        open: false,
        work: None,
        done_at: None,
        theme: Theme::resolve(&look),
        surface: None,
        icon: None,
        mem,
        input: Input::default(),
        since: Instant::now(),
    }));
    show(v.clone());
    let w = v.borrow();
    Outcome { done: matches!(w.step, Step::Done), open: w.open, wipe: w.wipe }
}

fn show(v: Rc<RefCell<Wizard>>) {
    let (title, theme) = {
        let s = v.borrow();
        let title = match s.plan.job {
            Job::Remove => format!("Remove {}", s.plan.name),
            _ => format!("{} Setup", s.plan.name),
        };
        (HSTRING::from(title), s.theme)
    };
    // SAFETY: plain Win32 calls on this thread's own window.
    unsafe {
        let (info, k) = win::monitor_info(MonitorFromPoint(win::cursor(), MONITOR_DEFAULTTONEAREST));
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let mut rc = RECT { left: 0, top: 0, right: (W * k) as i32, bottom: (H * k) as i32 };
        let _ = AdjustWindowRectExForDpi(&mut rc, style, false, WINDOW_EX_STYLE(0), (k * 96.0) as u32);
        let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
        let a = info.rcWork;
        let (x, y) = ((a.left + a.right - w) / 2, (a.top + a.bottom - h) / 2);
        let at = RECT { left: x, top: y, right: x + w, bottom: y + h };
        let Ok(hwnd) = win::create(v, windows::core::PCWSTR(title.as_ptr()), WINDOW_EX_STYLE(0), style, at) else { return };
        win::dress(hwnd, &theme, Corners::Round, false);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        win::redraw(hwnd);
        let (mut m, mut t) = (MSG::default(), MSG::default());
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
            // Timers wait while there is painting to do, and an animation always has some.
            while m.message == WM_PAINT && PeekMessageW(&mut t, None, WM_TIMER, WM_TIMER, PM_REMOVE).as_bool() {
                DispatchMessageW(&t);
            }
        }
    }
}

enum Act {
    None,
    Start,
    Close,
    Open,
    Extra,
}

impl Wizard {
    fn go(&mut self, step: Step) {
        self.step = step;
        self.since = Instant::now();
        self.mem.start(hash("fade"), 0.0);
        self.mem.forget();
    }

    fn start(&mut self) {
        let p = Progress::default();
        self.work = Some(p.clone());
        self.done_at = None;
        self.mem.start(hash("bar"), 0.0);
        self.go(Step::Working);
        let (work, wipe) = (self.plan.work.clone(), self.wipe);
        std::thread::spawn(move || {
            // SAFETY: COM for this thread, for shortcuts and the shell.
            unsafe {
                let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            }
            let result = work(&p, wipe);
            if let Ok(mut w) = p.0.lock() {
                w.end = Some(result);
            }
        });
    }

    fn heading(&self) -> (String, String) {
        let (name, version) = (self.plan.name, &self.plan.version);
        let what = match self.plan.job {
            Job::Install => "installed",
            Job::Update => "updated",
            Job::Remove => "removed",
        };
        match (&self.step, self.plan.job) {
            (Step::Ask, Job::Install) => (format!("Install {name}"), format!("Version {version}")),
            (Step::Ask, Job::Update) => (
                format!("Update {name}"),
                match &self.plan.from {
                    Some(f) if f != version => format!("From version {f} to {version}"),
                    _ => format!("Version {version} is already here. This puts it in again."),
                },
            ),
            (Step::Ask, Job::Remove) => (format!("Remove {name}"), "Take it off this PC".into()),
            (Step::Working, Job::Install) => (format!("Installing {name}"), "This takes a few seconds.".into()),
            (Step::Working, Job::Update) => (format!("Updating {name}"), "This takes a few seconds.".into()),
            (Step::Working, Job::Remove) => (format!("Removing {name}"), "This takes a few seconds.".into()),
            (Step::Done, Job::Remove) => (format!("{name} is {what}"), "Thanks for giving it a try.".into()),
            (Step::Done, _) => (format!("{name} is {what}"), format!("Version {version}")),
            (Step::Failed(_), Job::Remove) => (format!("{name} couldn't be removed"), "You can try again.".into()),
            (Step::Failed(_), _) => (format!("{name} couldn't be {what}"), "You can try again.".into()),
        }
    }
}

impl View for Wizard {
    fn input(&mut self) -> &mut Input {
        &mut self.input
    }
    fn message(&mut self, _h: HWND, m: u32, _w: WPARAM, _l: LPARAM) -> Option<LRESULT> {
        match m {
            // Half a setup is worse than a slow one.
            WM_CLOSE if matches!(self.step, Step::Working) => Some(LRESULT(0)),
            WM_DESTROY => {
                // SAFETY: ends this thread's message loop.
                unsafe { PostQuitMessage(0) };
                None
            }
            _ => None,
        }
    }

    fn frame(&mut self, h: HWND) -> Next {
        // News from the worker.
        if let Some(p) = &self.work {
            let end = p.0.lock().ok().and_then(|mut w| w.end.take());
            match end {
                Some(Ok(())) => self.done_at = Some(Instant::now()),
                Some(Err(e)) => {
                    self.work = None;
                    self.go(Step::Failed(e));
                }
                None => {}
            }
        }
        let at = self.work.as_ref().and_then(|p| p.0.lock().ok().map(|w| w.at)).unwrap_or(0);
        let finished = self.done_at.is_some();
        // Let the bar fill up before saying it's done.
        if self.done_at.is_some_and(|d| d.elapsed() > Duration::from_millis(450)) {
            self.work = None;
            self.done_at = None;
            self.go(Step::Done);
        }
        let working = matches!(self.step, Step::Working);
        let enter = !self.mem.keyboard && self.input.take(VK_RETURN);
        let esc = self.input.take(VK_ESCAPE) && !working;

        let (pw, ph) = win::client_px(h);
        let k = win::dpi(h);
        let ok = match &mut self.surface {
            Some(s) => s.resize(pw, ph, k),
            none => Surface::new(h, pw, ph, k).map(|s| *none = Some(s)),
        };
        if ok.is_err() {
            return Next::Close;
        }
        let s = self.surface.as_ref().unwrap();
        if self.icon.is_none() {
            self.icon = decode(self.plan.icon, 256).ok().and_then(|(p, _)| s.bitmap(&p).ok());
        }
        let t = self.theme;
        let (w, ht) = s.size();
        let (title, sub) = self.heading();
        let mut act = Act::None;
        s.begin();
        s.fill(r(0.0, 0.0, w, ht), 0.0, t.backdrop(t.bg));
        let mut ui = Ui::new(s, &t, &mut self.mem, &mut self.input);
        let fade = ui.m.ease(hash("fade"), 1.0, 260.0);
        let lift = (1.0 - fade) * 8.0;
        let c = |c: Rgba| c.fade(fade);

        // Heading, with the program's own icon.
        let icon = r(32.0, 30.0, 60.0, 60.0);
        if let Some(b) = &self.icon {
            s.image(b, icon, 1.0);
        }
        if matches!(self.step, Step::Done) {
            let (x, y) = (icon.right() - 6.0, icon.bottom() - 6.0);
            let pop = 0.6 + 0.4 * fade;
            s.circle(x, y, 13.0 * pop, t.bg);
            s.circle(x, y, 11.0 * pop, if self.plan.job == Job::Remove { t.text2 } else { t.good });
            s.icon(glyph::CHECK, r(x - 11.0, y - 11.0, 22.0, 22.0), 11.0 * pop, t.bg);
        }
        s.text(&title, r(110.0, 30.0 + lift, w - 142.0, 34.0), TITLE, c(t.text));
        s.text(&sub, r(110.0, 64.0 + lift, w - 142.0, 22.0), BODY, c(t.text2));

        let y0 = 122.0 + lift;
        // The first line of text sits level with the middle of its icon.
        let line = s.measure("Ag", BODY, 400.0).1;
        let mut y = y0;
        let mut row = |row: &Row| {
            let gc = if row.warn { t.danger } else { t.accent_text };
            s.fill(r(32.0, y, 30.0, 30.0), 7.0, c(gc.alpha(0.14)));
            s.icon(row.glyph, r(32.0, y, 30.0, 30.0), 14.0, c(gc));
            let th = s.measure(&row.text, BODY.wrap(), w - 108.0).1;
            s.text(&row.text, r(76.0, y + (30.0 - line) / 2.0, w - 108.0, th), BODY.wrap(), c(t.text));
            y += (th + (30.0 - line)).max(30.0) + 12.0;
        };
        let foot = ht - 68.0;
        match &self.step {
            Step::Ask => {
                for r in &self.plan.ask {
                    row(r);
                }
                if let Some(label) = self.plan.wipe {
                    let a = r(32.0, y + 4.0, w - 64.0, 30.0);
                    s.text(label, r(a.x, a.y, a.w - 56.0, a.h), BODY, c(t.text));
                    ui.toggle("wipe", &mut self.wipe, r(a.right() - 44.0, a.y, 44.0, a.h));
                }
            }
            Step::Working | Step::Done if working => {
                let steps = &self.plan.steps;
                let n = steps.len() as f32;
                let target = if finished { 1.0 } else { (at as f32 + 0.6) / n };
                let v = ui.m.ease(hash("bar"), target, 420.0);
                let bar = r(32.0, y0 + 4.0, w - 64.0, 6.0);
                s.fill(bar, 3.0, t.text.alpha(0.1));
                let fill = r(bar.x, bar.y, (bar.w * v).max(6.0), bar.h);
                s.fill(fill, 3.0, t.accent);
                // A soft light that runs along the bar while it works.
                let el = self.since.elapsed().as_secs_f32();
                let band = 90.0;
                let x = fill.x - band + ((el * 0.8) % 1.0) * (fill.w + band);
                s.clip(fill);
                for i in 0..6 {
                    let d = i as f32 * 9.0;
                    s.fill(r(x + d, bar.y, band - 2.0 * d, bar.h), 3.0, Rgba(1.0, 1.0, 1.0, 0.07));
                }
                s.unclip();
                s.text(&format!("{}%", (v * 100.0).round()), r(32.0, y0 - 26.0, w - 64.0, 20.0), CAPTION.right(), t.text2);
                for (i, name) in steps.iter().enumerate() {
                    let y = y0 + 30.0 + i as f32 * 30.0;
                    let dot = r(34.0, y + 3.0, 18.0, 18.0);
                    let (mx, my) = dot.mid();
                    let (done, now) = (finished || i < at, !finished && i == at);
                    if done {
                        s.circle(mx, my, 9.0, t.good.alpha(0.18));
                        s.icon(glyph::CHECK, dot, 10.0, t.good);
                    } else if now {
                        let p = 0.5 + 0.5 * (el * 5.0).sin();
                        s.circle(mx, my, 9.0, t.accent.alpha(0.16 + 0.14 * p));
                        s.circle(mx, my, 4.0, t.accent);
                    } else {
                        s.circle(mx, my, 4.0, t.text.alpha(0.22));
                    }
                    let tc = if now {
                        t.text
                    } else if done {
                        t.text2
                    } else {
                        t.text2.alpha(0.55)
                    };
                    s.text(name, r(64.0, y, w - 96.0, 24.0), if now { STRONG } else { BODY }, tc);
                }
            }
            Step::Done => {
                for r in &self.plan.done {
                    row(r);
                }
                if let Some(kept) = self.plan.kept.as_ref().filter(|_| !self.wipe) {
                    row(&Row::new(glyph::FOLDER, kept.clone()));
                }
                if let Some((r, _, _)) = &self.plan.extra {
                    row(r);
                }
            }
            Step::Failed(e) => row(&Row::warn(glyph::WARN, e.clone())),
            Step::Working => {}
        }

        // Footer with the actions.
        if !working {
            s.fill(r(0.0, foot, w, ht - foot), 0.0, t.text.alpha(if t.dark { 0.035 } else { 0.03 }));
            s.fill(r(0.0, foot, w, 1.0), 0.0, t.line);
            let open = self.plan.open.as_str();
            let mw = s.measure(open, BODY, 300.0).0.max(96.0) + 32.0;
            let main = |label: &str| {
                let lw = s.measure(label, BODY, 300.0).0.max(96.0) + 32.0;
                r(w - 32.0 - lw, foot + 18.0, lw, 32.0)
            };
            let (label, kind, second) = match (&self.step, self.plan.job) {
                (Step::Ask, Job::Install) => ("Install", Kind::Primary, Some("Cancel")),
                (Step::Ask, Job::Update) => ("Update", Kind::Primary, Some("Cancel")),
                (Step::Ask, Job::Remove) => ("Remove", Kind::Danger, Some("Cancel")),
                (Step::Done, Job::Remove) => ("Close", Kind::Primary, None),
                (Step::Done, _) => (open, Kind::Primary, Some("Close")),
                (Step::Failed(_), _) => ("Try again", Kind::Primary, Some("Close")),
                _ => ("", Kind::Normal, None),
            };
            let m = if label == open { r(w - 32.0 - mw, foot + 18.0, mw, 32.0) } else { main(label) };
            let other = r(m.x - 8.0 - 96.0, m.y, 96.0, 32.0);
            if let Some(l) = second
                && (ui.button("second", l, other, Kind::Normal) || esc)
            {
                act = Act::Close;
            }
            if ui.button("main", label, m, kind) || enter {
                act = match &self.step {
                    Step::Ask | Step::Failed(_) => Act::Start,
                    Step::Done if self.plan.job != Job::Remove => Act::Open,
                    _ => Act::Close,
                };
            }
            if second.is_none() && esc {
                act = Act::Close;
            }
            let left = r(32.0, foot + 18.0, (if second.is_some() { other.x } else { m.x }) - 40.0, 32.0);
            match (&self.step, &self.plan.extra) {
                (Step::Done, Some((_, label, _))) => {
                    let bw = s.measure(label, BODY, 300.0).0 + 32.0;
                    if ui.button("extra", label, r(left.x, left.y, bw.min(left.w), 32.0), Kind::Normal) {
                        act = Act::Extra;
                    }
                }
                (Step::Ask, _) if self.plan.job == Job::Install => s.text("Free and open source", left, CAPTION, t.text2),
                _ => {}
            }
        }
        let (busy, wake) = (ui.m.busy, ui.m.wake);
        ui.finish();
        if s.end().is_err() {
            return Next::Close;
        }
        match act {
            Act::Start => self.start(),
            Act::Close => return Next::Close,
            Act::Open => {
                self.open = true;
                return Next::Close;
            }
            Act::Extra => {
                if let Some((_, _, f)) = &self.plan.extra {
                    f();
                }
            }
            Act::None => {}
        }
        if matches!(self.step, Step::Working) {
            Next::After(16)
        } else if busy {
            Next::Now
        } else {
            wake.map_or(Next::Idle, Next::After)
        }
    }
}
