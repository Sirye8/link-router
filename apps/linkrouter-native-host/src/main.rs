//! `linkrouter-native-host`: the bridge between the browser extension and the
//! engine. Brave, Chrome or Edge starts it when the extension connects and
//! ends it when the connection closes, so it holds nothing of its own and never runs the engine
//! as a child: it starts the engine as a separate process if needed.
//!
//! Messages are Chromium native messaging frames: a 4-byte length in this
//! machine's byte order, then JSON. Only a few kinds of message are accepted,
//! and none of them can name a program or arguments.

#![windows_subsystem = "windows"]

use std::io::{self, Read, Write};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use linkrouter_core::choices::{Clicks, Found, Scope};
use linkrouter_core::ipc::{BrowserState, Request, Response, Source};
use linkrouter_core::state::{PauseChoice, unix_now};
use linkrouter_core::{Context, Outcome, Plan, Step};
use linkrouter_windows::client::{ANSWER_LIMIT, Engine, START_LIMIT, WORKING_LIMIT};
use linkrouter_windows::extension::{Browser, calling_browser};
use linkrouter_windows::{input, launch, paths, registry, setup};
use serde::{Deserialize, Serialize};

/// The extension's ID, fixed by the `key` in its manifest.
pub const EXTENSION_ID: &str = "cldobngabhgdckkngbohlknaeihlblag";
/// The browser that started this helper, found once.
static CALLER: OnceLock<Option<(&'static Browser, PathBuf)>> = OnceLock::new();

fn caller_name() -> &'static str {
    CALLER.get_or_init(calling_browser).as_ref().map_or("the browser", |(b, _)| b.name)
}

/// True if the step would open the link in the browser it was clicked in. Such
/// links are handed back, so the browser opens them in the same tab and
/// profile. A step to another browser is carried out instead. If the calling
/// browser is unknown, every browser step counts as this one, as before 1.1.
fn stays_here(step: &Step) -> bool {
    if !step.browser {
        return false;
    }
    let (Some((_, here)), Plan::Run { program, .. }) = (CALLER.get_or_init(calling_browser), &step.plan) else { return true };
    let same = |a: &std::path::Path, b: &std::path::Path| a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy());
    same(program, here) || program.file_name().zip(here.file_name()).is_some_and(|(a, b)| same(a.as_ref(), b.as_ref()))
}

/// Largest message accepted from the browser.
const MAX_IN: usize = 64 * 1024;

/// A request from the extension. `req` is echoed in the reply.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    req: u64,
    body: In,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum In {
    /// A clicked link, or "Open in desktop application" (`menu`).
    Route {
        url: String,
        bypass: bool,
        private: bool,
        menu: bool,
        /// The host of the page it was clicked on.
        #[serde(default)]
        page: Option<String>,
    },
    /// What clicks do on a site, or for one kind of link. No `clicks` takes the choice back.
    Choose {
        scope: Scope,
        clicks: Option<Clicks>,
        /// "1h", "tomorrow" or "forever".
        length: String,
    },
    /// The general settings for clicks in a browser.
    SetClicks {
        clicks: Option<Clicks>,
        ask_again_minutes: Option<u32>,
    },
    SetRouting {
        enabled: bool,
    },
    Status {},
    Explain {
        url: String,
    },
    Pause {
        choice: String,
    },
    Resume {},
    OpenSettings {},
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Out {
    /// Sent when connecting and whenever the engine's state changes.
    State {
        connected: bool,
        state: Option<BrowserState>,
        error: Option<String>,
    },
    /// `handled`: the link was opened outside the browser, or deliberately
    /// skipped. Otherwise the extension lets the click go ahead.
    Routed {
        handled: bool,
        text: String,
    },
    /// The engine is following a short link; wait longer.
    Working {},
    Status {
        version: String,
        recent: Vec<String>,
        links_waiting: usize,
        config_problem: Option<String>,
    },
    Explained {
        display: String,
        rule: Option<String>,
        destination: String,
        opens_app: bool,
        /// The app that would open, if it is installed.
        app: Option<String>,
        /// The kind of link, such as "Albums".
        kind: Option<String>,
        /// An invitation or another link that may carry a secret.
        sensitive: bool,
        choice: Option<Choice>,
    },
    Done {
        message: String,
    },
    Error {
        message: String,
    },
}

/// What clicks on a link like the explained one do.
#[derive(Debug, Serialize)]
struct Choice {
    clicks: Clicks,
    site: String,
    key: String,
    for_site: Option<Found>,
    for_links: Option<Found>,
    quiet: bool,
}

/// A message to the extension. `req` is 0 for messages nobody asked for.
#[derive(Debug, Serialize)]
struct Reply<'a> {
    req: u64,
    #[serde(flatten)]
    body: &'a Out,
}

type Writer = Arc<Mutex<io::Stdout>>;

fn send(out: &Writer, req: u64, msg: &Out) {
    let Ok(body) = serde_json::to_vec(&Reply { req, body: msg }) else { return };
    let mut w = out.lock().unwrap_or_else(|e| e.into_inner());
    let _ = w.write_all(&(body.len() as u32).to_ne_bytes());
    let _ = w.write_all(&body);
    let _ = w.flush();
}

/// One message from the browser, or `None` when it closed the connection.
fn read_frame(input: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut len = [0u8; 4];
    match input.read_exact(&mut len) {
        Ok(()) => {}
        Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e),
    }
    let len = u32::from_ne_bytes(len) as usize;
    if len > MAX_IN {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "message too large"));
    }
    let mut body = vec![0; len];
    input.read_exact(&mut body)?;
    Ok(Some(body))
}

/// Brave passes the caller's origin as the first argument.
fn caller_allowed(args: &[String]) -> bool {
    let expected = format!("chrome-extension://{EXTENSION_ID}/");
    args.first().is_some_and(|origin| origin == &expected)
}

fn main() {
    let log = setup::Log::new(&paths::log_dir(), "native-host");
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !caller_allowed(&args) {
        log.write("Refused a connection from an unknown extension.");
        return;
    }
    let out: Writer = Arc::new(Mutex::new(io::stdout()));
    start_watch(Arc::clone(&out));
    let mut stdin = io::stdin().lock();
    loop {
        let body = match read_frame(&mut stdin) {
            Ok(Some(b)) => b,
            Ok(None) => return,
            Err(e) => {
                log.write(&format!("Closed the connection: {e}."));
                return;
            }
        };
        let msg: Envelope = match serde_json::from_slice(&body) {
            Ok(m) => m,
            Err(_) => {
                send(&out, 0, &Out::Error { message: "Unknown message.".into() });
                continue;
            }
        };
        let out = Arc::clone(&out);
        // Routing can take a few seconds (short links), so it must not hold up other messages.
        std::thread::spawn(move || {
            let reply = handle(msg.body, &|| send(&out, msg.req, &Out::Working {}));
            send(&out, msg.req, &reply);
        });
    }
}

/// Sends the state when connecting, then each time it changes.
fn start_watch(out: Writer) {
    std::thread::spawn(move || {
        let mut generation = 0;
        loop {
            let result = Engine::connect(true).map_err(|e| e.describe()).and_then(|mut engine| {
                let limit = if engine.started { START_LIMIT } else { ANSWER_LIMIT } + Duration::from_secs(30);
                engine.ask(Request::WatchBrowserState { generation }, limit)
            });
            match result {
                Ok(Response::BrowserState(state)) => {
                    if state.generation != generation {
                        generation = state.generation;
                        send(&out, 0, &Out::State { connected: true, state: Some(state), error: None });
                    }
                }
                Ok(other) => {
                    send(&out, 0, &Out::State { connected: false, state: None, error: Some(format!("Unexpected answer: {other:?}")) });
                    generation = 0;
                    std::thread::sleep(Duration::from_secs(5));
                }
                Err(e) => {
                    send(&out, 0, &Out::State { connected: false, state: None, error: Some(e) });
                    generation = 0;
                    std::thread::sleep(Duration::from_secs(5));
                }
            }
        }
    });
}

fn ask(request: Request) -> Result<Response, String> {
    let mut engine = Engine::connect(true).map_err(|e| e.describe())?;
    let limit = if engine.started { START_LIMIT } else { ANSWER_LIMIT };
    engine.ask(request, limit)
}

fn handle(msg: In, working: &dyn Fn()) -> Out {
    match msg {
        In::Route { url, bypass, private, menu, page } => route(&url, bypass, private, menu, page, working),
        In::Status {} => match ask(Request::Status) {
            Ok(Response::Status(st)) => {
                Out::Status { version: st.version, recent: st.recent, links_waiting: st.links_waiting, config_problem: st.config_problem }
            }
            Ok(other) => Out::Error { message: format!("Unexpected answer: {other:?}") },
            Err(e) => Out::Error { message: e },
        },
        In::Explain { url } => match ask(Request::Explain { url }) {
            Ok(Response::Explained { decision, clicks }) => {
                let winner = decision.winner.map(|i| &decision.matches[i]);
                let (destination, opens_app) = match &decision.outcome {
                    Outcome::Open(step) => (step.label.clone(), !stays_here(step)),
                    Outcome::Resolve { .. } => ("the app the short link points to".into(), true),
                    Outcome::Fallback { reason } => (format!("{} ({reason})", caller_name()), false),
                    other => (format!("{other:?}"), false),
                };
                let app = match &decision.outcome {
                    Outcome::Open(step) if opens_app && !matches!(&step.plan, Plan::OpenUri { scheme, .. } if !registry::scheme_registered(scheme)) => {
                        Some(step.label.clone())
                    }
                    _ => None,
                };
                Out::Explained {
                    rule: winner.map(|w| w.name.clone()),
                    kind: winner.map(|w| if w.app.is_some() { w.category.clone() } else { None }.unwrap_or_else(|| w.name.clone())),
                    sensitive: decision.sensitive,
                    choice: clicks.map(|c| Choice {
                        clicks: c.now.clicks,
                        site: c.site,
                        key: c.key,
                        for_site: c.for_site,
                        for_links: c.for_links,
                        quiet: c.quiet,
                    }),
                    display: decision.display.clone(),
                    destination,
                    opens_app,
                    app,
                }
            }
            Ok(Response::Error { message }) => Out::Error { message },
            Ok(other) => Out::Error { message: format!("Unexpected answer: {other:?}") },
            Err(e) => Out::Error { message: e },
        },
        In::Choose { scope, clicks, length } => {
            let until = match PauseChoice::parse(&length) {
                Some(PauseChoice::UntilResumed) => None,
                Some(c) => Some(c.until(unix_now(), input::local_offset_secs())),
                None => return Out::Error { message: "Unknown length of time.".into() },
            };
            done(ask(Request::SetChoice { scope, clicks, until }))
        }
        In::SetClicks { clicks, ask_again_minutes } => done(ask(Request::SetBrowserClicks { clicks, ask_again_minutes })),
        In::SetRouting { enabled } => done(ask(Request::SetRouting { enabled })),
        In::Pause { choice } => {
            let Some(choice) = PauseChoice::parse(&choice) else { return Out::Error { message: "Unknown pause length.".into() } };
            done(ask(Request::Pause { until: Some(choice.until(unix_now(), input::local_offset_secs())) }))
        }
        In::Resume {} => done(ask(Request::Pause { until: None })),
        In::OpenSettings {} => match launch::shell_open("linkrouter:settings") {
            Ok(()) => Out::Done { message: "Opening Settings.".into() },
            Err(e) => Out::Error { message: e },
        },
    }
}

fn done(r: Result<Response, String>) -> Out {
    match r {
        Ok(Response::Done { message }) => Out::Done { message },
        Ok(Response::Error { message }) => Out::Error { message },
        Ok(other) => Out::Error { message: format!("Unexpected answer: {other:?}") },
        Err(e) => Out::Error { message: e },
    }
}

/// Asks the engine about a clicked link. Opens it only if it goes to an app;
/// links that stay in this browser are handed back so it opens them in the
/// same tab, window and container as it would have.
fn route(url: &str, bypass: bool, private: bool, menu: bool, page: Option<String>, working: &dyn Fn()) -> Out {
    let not_handled = |text: String| Out::Routed { handled: false, text };
    let mut engine = match Engine::connect(true) {
        Ok(e) => e,
        Err(why) => return not_handled(why.describe()),
    };
    let ctx = Context { bypass, private, ..Context::default() };
    let source = if menu { Source::ExtensionMenu } else { Source::Extension };
    if let Err(e) = engine.send(Request::Route { url: url.to_owned(), ctx, source, page }) {
        return not_handled(e);
    }
    let mut limit = if engine.started { START_LIMIT } else { ANSWER_LIMIT };
    loop {
        match engine.receive(limit) {
            Ok(Response::Working { .. }) => {
                limit = WORKING_LIMIT;
                working();
            }
            Ok(Response::Route { id: rid, decision }) => {
                let elsewhere = matches!(&decision.outcome, Outcome::Open(step) if !stays_here(step));
                if !elsewhere {
                    let name = caller_name();
                    let _ = engine.send(Request::Report { id: rid, ok: true, used_fallback: false, text: format!("Left to {name}.") });
                    return not_handled(format!("Opens in {name}."));
                }
                let result = launch::execute(&decision);
                let (ok, used_fallback, text) = match &result {
                    Ok(r) => (true, r.used_fallback, r.text.clone()),
                    Err(e) => (false, true, e.clone()),
                };
                let _ = engine.send(Request::Report { id: rid, ok, used_fallback, text: text.clone() });
                return Out::Routed { handled: ok, text };
            }
            Ok(Response::Skip { reason }) => return Out::Routed { handled: true, text: reason },
            Ok(Response::Error { message }) => return not_handled(message),
            Ok(other) => return not_handled(format!("Unexpected answer: {other:?}")),
            Err(e) => return not_handled(format!("The engine {e}.")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip_and_large_ones_are_refused() {
        let body = br#"{"req":3,"body":{"type":"status"}}"#;
        let mut data = (body.len() as u32).to_ne_bytes().to_vec();
        data.extend_from_slice(body);
        let frame = read_frame(&mut &data[..]).unwrap().unwrap();
        let env: Envelope = serde_json::from_slice(&frame).unwrap();
        assert!(env.req == 3 && matches!(env.body, In::Status {}));
        assert!(read_frame(&mut &[][..]).unwrap().is_none());
        let big = ((MAX_IN + 1) as u32).to_ne_bytes();
        assert!(read_frame(&mut &big[..]).is_err());
    }

    #[test]
    fn only_known_messages_are_accepted() {
        assert!(serde_json::from_str::<In>(r#"{"type":"run","program":"cmd.exe"}"#).is_err());
        assert!(serde_json::from_str::<In>(r#"{"type":"resume","extra":1}"#).is_err());
        assert!(serde_json::from_str::<In>(r#"{"type":"route","url":"https://a.b","bypass":false,"private":false,"menu":false}"#).is_ok());
        assert!(serde_json::from_str::<In>(r#"{"type":"choose","scope":{"site":"a.b"},"clicks":"app","length":"1h"}"#).is_ok());
        assert!(serde_json::from_str::<In>(r#"{"type":"choose","scope":{"links":"spotify.album"},"clicks":null,"length":"forever"}"#).is_ok());
        assert!(serde_json::from_str::<In>(r#"{"type":"set_clicks","clicks":"browser","ask_again_minutes":null}"#).is_ok());
        assert!(serde_json::from_str::<In>(r#"{"type":"set_routing","enabled":false}"#).is_ok());
        assert!(serde_json::from_str::<In>(r#"{"type":"choose","scope":{"program":"cmd.exe"},"clicks":"app","length":"1h"}"#).is_err());
    }

    #[test]
    fn replies_carry_the_request_number() {
        let json = serde_json::to_string(&Reply { req: 7, body: &Out::Routed { handled: true, text: "Sent".into() } }).unwrap();
        assert_eq!(json, r#"{"req":7,"type":"routed","handled":true,"text":"Sent"}"#);
    }

    #[test]
    fn only_our_extension_may_connect() {
        assert!(caller_allowed(&[format!("chrome-extension://{EXTENSION_ID}/")]));
        assert!(!caller_allowed(&["chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/".into()]));
        assert!(!caller_allowed(&[]));
    }
}
