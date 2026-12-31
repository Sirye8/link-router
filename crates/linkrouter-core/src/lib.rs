//! The routing engine shared by every part of Link Router: the Windows link
//! handler, the browser extension's helper and the settings app all call this
//! one implementation. It decides what to do with a link and launches nothing;
//! launching is done by `linkrouter-windows`.

pub mod catalog;
pub mod choices;
pub mod config;
pub mod edit;
pub mod guard;
pub mod ipc;
pub mod matcher;
pub mod model;
pub mod redact;
pub mod resolve;
pub mod router;
pub mod signing;
pub mod state;
pub mod template;
pub mod tracking;

pub use router::{Context, Decision, Outcome, Plan, Problems, Router, RuleMatch, Step, Tier};
