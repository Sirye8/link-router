//! Messages between the engine and the programs that talk to it (the link
//! handler, the browser helper, the command line and the settings app).
//!
//! Each message is a 4-byte little-endian length followed by that many bytes
//! of JSON. Messages are small; anything larger than `MAX_MESSAGE` is refused
//! before it is read.

use std::io::{Read, Write};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::choices::{Clicks, Found, Scope, Timed};
use crate::router::{Context, Decision, Step};

/// Largest message either side accepts.
pub const MAX_MESSAGE: usize = 64 * 1024;

/// Every program must be the same version as the engine.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Where a link came from, as far as Link Router can tell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    /// Clicked in another application and passed on by Windows.
    Windows,
    /// Clicked in a browser (Brave, Chrome or Edge) and passed on by the extension.
    /// Saved as "brave" before version 1.1.
    #[serde(alias = "brave")]
    Extension,
    /// Sent to the app on purpose, from the extension's popup or right-click menu.
    ExtensionMenu,
    /// Opened from the clipboard.
    Clipboard,
    /// `linkrouter open`.
    CommandLine,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Envelope<T> {
    pub version: String,
    pub body: T,
}

impl<T> Envelope<T> {
    pub fn new(body: T) -> Self {
        Self { version: VERSION.to_owned(), body }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    /// Decide what to do with a link. The caller launches the answer and
    /// then sends `Report` on the same connection.
    Route {
        url: String,
        ctx: Context,
        source: Source,
        /// The host of the page the link was clicked on, from the extension.
        #[serde(default)]
        page: Option<String>,
    },
    /// What happened when the caller launched a routed link.
    Report {
        id: u64,
        ok: bool,
        used_fallback: bool,
        text: String,
    },
    Status,
    /// Pause until this Unix time, or resume when `None`.
    Pause {
        until: Option<u64>,
    },
    /// The last routed link, to open in the fallback browser.
    LastLink,
    /// The "Open in browser instead" button of a notice.
    Undo {
        token: String,
    },
    /// Routing on or off. Off is what "Exit" leaves behind.
    SetRouting {
        enabled: bool,
    },
    /// Turn a rule back on after the loop guard turned it off.
    EnableRule {
        id: String,
    },
    /// What the browser extension needs to decide which clicks to hold.
    BrowserState,
    /// Like `BrowserState`, answered once it differs from `generation`, or
    /// after about 25 seconds so the connection is checked.
    WatchBrowserState {
        generation: u64,
    },
    /// What would happen to a link, without opening it (the extension popup).
    Explain {
        url: String,
    },
    /// Choose what clicks in a browser do. `None` takes the choice back.
    /// With `until` (Unix time) it ends by itself.
    SetChoice {
        scope: Scope,
        clicks: Option<Clicks>,
        until: Option<u64>,
    },
    /// The general settings for clicks in a browser. `None` leaves one as it is.
    SetBrowserClicks {
        clicks: Option<Clicks>,
        ask_again_minutes: Option<u32>,
    },
    /// Routing history, newest first.
    History {
        search: String,
        limit: u32,
    },
    ClearHistory,
    /// "Open in browser" on a history entry, while the full link is still in memory.
    OpenFromHistory {
        id: i64,
    },
}

/// One routed link in the history. `link` has no query values or tokens,
/// or is only the site name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: i64,
    pub at: u64,
    pub link: String,
    pub source: String,
    pub rule: Option<String>,
    pub app: Option<String>,
    pub category: Option<String>,
    pub destination: String,
    pub ok: bool,
    pub detail: String,
    /// The full link is still in memory, so "Open in browser" works.
    pub can_open: bool,
}

/// What the extension holds. No paths, arguments or rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BrowserState {
    /// Changes whenever anything below may have changed.
    pub generation: u64,
    /// Routing is on, not paused, and the configuration is loaded.
    pub routing_on: bool,
    pub paused_until: Option<u64>,
    /// `alt` or `off`.
    pub bypass_key: String,
    /// Sites with links some rule matches: `host` or `*.domain`. `None` means every
    /// site, because some rule is not limited to particular sites.
    pub sites: Option<Vec<String>>,
    /// The part of `sites` whose clicks must be held, because the user chose
    /// to open the app there. Clicks elsewhere are left alone.
    #[serde(default)]
    pub hold: Option<Vec<String>>,
    /// What a click does where nothing else was chosen.
    #[serde(default)]
    pub browser_clicks: Clicks,
    /// Minutes before the popup may appear again on the same site.
    #[serde(default)]
    pub ask_again_minutes: u32,
    /// Route links clicked in private windows too.
    pub private_windows: bool,
}

/// What a click in a browser does with one link, and the choices behind it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BrowserClicks {
    pub now: Found,
    /// The host and the kind of link that a new choice would be about.
    pub site: String,
    pub key: String,
    pub for_site: Option<Found>,
    pub for_links: Option<Found>,
    /// The user has just sent a link on this site to the browser, so don't ask.
    pub quiet: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case")]
pub enum Response {
    /// Launch this decision.
    Route {
        id: u64,
        decision: Box<Decision>,
    },
    /// Still working, for example resolving a short link. Wait longer.
    Working {
        message: String,
    },
    /// Do nothing, for example the second half of a double click.
    Skip {
        reason: String,
    },
    /// Open this step, such as the fallback browser for the last link.
    Launch {
        step: Step,
        text: String,
    },
    Status(Box<EngineStatus>),
    BrowserState(BrowserState),
    /// The answer to `Explain`.
    Explained {
        decision: Box<Decision>,
        /// What a click in a browser does, if a rule matched.
        #[serde(default)]
        clicks: Option<BrowserClicks>,
    },
    History {
        entries: Vec<HistoryEntry>,
    },
    Done {
        message: String,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
pub struct EngineStatus {
    pub version: String,
    pub pid: u32,
    pub routing_enabled: bool,
    pub paused_until: Option<u64>,
    pub active_rules: usize,
    pub config_problem: Option<String>,
    pub rules_off_after_loop: Vec<String>,
    pub has_last_link: bool,
    pub links_waiting: usize,
    #[serde(default)]
    pub browser_choices: Vec<Timed>,
    /// The latest routed links, newest first, without private ones.
    #[serde(default)]
    pub recent: Vec<String>,
}

pub fn write_message<W: Write, T: Serialize>(w: &mut W, value: &T) -> Result<(), String> {
    let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_MESSAGE {
        return Err("the message is too large".into());
    }
    let mut frame = Vec::with_capacity(bytes.len() + 4);
    frame.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    frame.extend_from_slice(&bytes);
    w.write_all(&frame).and_then(|()| w.flush()).map_err(|e| e.to_string())
}

pub fn read_message<R: Read, T: DeserializeOwned>(r: &mut R) -> Result<T, String> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len).map_err(|e| e.to_string())?;
    let len = u32::from_le_bytes(len) as usize;
    if len > MAX_MESSAGE {
        return Err(format!("a message of {len} bytes is larger than allowed"));
    }
    let mut buf = vec![0u8; len];
    r.read_exact(&mut buf).map_err(|e| e.to_string())?;
    serde_json::from_slice(&buf).map_err(|e| format!("a message could not be read: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let msg = Envelope::new(Request::Route { url: "https://a.com/".into(), ctx: Context::default(), source: Source::Windows, page: None });
        let mut buf = Vec::new();
        write_message(&mut buf, &msg).unwrap();
        let back: Envelope<Request> = read_message(&mut buf.as_slice()).unwrap();
        assert_eq!(back, msg);
    }

    #[test]
    fn oversized_and_broken_messages_are_refused() {
        let mut huge = (MAX_MESSAGE as u32 + 1).to_le_bytes().to_vec();
        huge.extend_from_slice(b"{}");
        assert!(read_message::<_, Envelope<Request>>(&mut huge.as_slice()).unwrap_err().contains("larger"));
        let mut bad = 3u32.to_le_bytes().to_vec();
        bad.extend_from_slice(b"{x}");
        assert!(read_message::<_, Envelope<Request>>(&mut bad.as_slice()).is_err());
        let mut short = 10u32.to_le_bytes().to_vec();
        short.extend_from_slice(b"{}");
        assert!(read_message::<_, Envelope<Request>>(&mut short.as_slice()).is_err());
    }

    #[test]
    fn unknown_operations_are_refused() {
        let body = br#"{"version":"0.1.0","body":{"op":"format_disk"}}"#;
        let mut frame = (body.len() as u32).to_le_bytes().to_vec();
        frame.extend_from_slice(body);
        assert!(read_message::<_, Envelope<Request>>(&mut frame.as_slice()).is_err());
    }

    #[test]
    fn clicks_saved_by_version_1_0_still_read() {
        assert_eq!(serde_json::from_str::<Source>("\"brave\"").unwrap(), Source::Extension);
        assert_eq!(serde_json::to_string(&Source::Extension).unwrap(), "\"extension\"");
    }
}
