//! The one path every link takes from outside the engine: ask the engine,
//! launch what it decided, and report back. If the engine cannot answer in
//! time, the link opens in the fallback browser, so a link is never lost.
//! Once that happened, a late answer is ignored because nobody reads it.

use std::time::Duration;

use linkrouter_core::ipc::{Request, Response, Source};
use linkrouter_core::model::{Browser, BrowserKind};
use linkrouter_core::router::{browser_step, parse_link};
use linkrouter_core::{Context, Step};

use crate::client::{ANSWER_LIMIT, Engine, START_LIMIT, Unavailable, WORKING_LIMIT};
use crate::{browsers, launch, paths, setup};

/// What happened, in words for the user or a log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub text: String,
    /// The engine was not used; the link went to the browser directly.
    pub engine_unavailable: bool,
}

/// Routes and opens a link.
pub fn open_link(url: &str, ctx: Context, source: Source) -> Result<Outcome, String> {
    let mut engine = match Engine::connect(true) {
        Ok(e) => e,
        Err(why) => return open_in_browser(url, &why.describe()).map(|text| Outcome { text, engine_unavailable: true }),
    };
    let first_limit = if engine.started { START_LIMIT } else { ANSWER_LIMIT };
    if let Err(e) = engine.send(Request::Route { url: url.to_owned(), ctx, source, page: None }) {
        return open_in_browser(url, &format!("The engine could not be reached: {e}")).map(|text| Outcome { text, engine_unavailable: true });
    }
    let mut limit = first_limit;
    loop {
        match engine.receive(limit) {
            Ok(Response::Working { .. }) => limit = WORKING_LIMIT,
            Ok(Response::Route { id, decision }) => {
                let result = launch::execute(&decision);
                let (ok, used_fallback, text) = match &result {
                    Ok(r) => (true, r.used_fallback, r.text.clone()),
                    Err(e) => (false, true, e.clone()),
                };
                let _ = engine.send(Request::Report { id, ok, used_fallback, text: text.clone() });
                return result.map(|r| Outcome { text: r.text, engine_unavailable: false });
            }
            Ok(Response::Skip { reason }) => return Ok(Outcome { text: reason, engine_unavailable: false }),
            Ok(Response::Error { message }) => return open_in_browser(url, &message).map(|text| Outcome { text, engine_unavailable: true }),
            Ok(other) => {
                return open_in_browser(url, &format!("Unexpected answer from the engine: {other:?}")).map(|text| Outcome { text, engine_unavailable: true });
            }
            Err(e) => return open_in_browser(url, &format!("The engine {e}.")).map(|text| Outcome { text, engine_unavailable: true }),
        }
    }
}

/// Sends a request that needs no launching, such as pause or status.
pub fn ask(request: Request) -> Result<Response, Unavailable> {
    let mut engine = Engine::connect(false)?;
    engine.ask(request, Duration::from_secs(3)).map_err(Unavailable::Failed)
}

/// Opens a step the engine handed back, such as "open last link in browser".
pub fn ask_and_launch(request: Request) -> Result<String, String> {
    match ask(request).map_err(|e| e.describe())? {
        Response::Launch { step, text } => launch::run_step(&step).map(|()| text),
        Response::Done { message } => Ok(message),
        Response::Error { message } => Err(message),
        other => Err(format!("Unexpected answer from the engine: {other:?}")),
    }
}

/// Opens a web link in the fallback browser without the engine: the
/// configured one if the configuration loads, otherwise the browser Link
/// Router would pick first. Never through the Windows default, which could
/// be Link Router itself.
pub fn open_in_browser(url: &str, reason: &str) -> Result<String, String> {
    let parsed = parse_link(url).map_err(|e| format!("{reason} The link was not opened: {e}"))?;
    let step = match setup::load(&paths::config_file()) {
        Ok((_, router)) => router.fallback_step(&parsed),
        Err(_) => fallback_without_config(parsed.as_str()).ok_or_else(|| format!("{reason} No browser was found to open the link."))?,
    };
    launch::run_step(&step).map_err(|e| format!("{reason} The browser could not be started: {e}"))?;
    Ok(format!("{reason} Opened in {}.", step.label))
}

fn fallback_without_config(url: &str) -> Option<Step> {
    let found = browsers::installed();
    let b = browsers::preferred(&found)?;
    let browser =
        Browser { name: b.name.clone(), path: b.path.clone(), kind: b.kind, args: if b.kind == BrowserKind::Other { vec!["{url}".into()] } else { vec![] } };
    Some(browser_step(&browser, url, None, None))
}
