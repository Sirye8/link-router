//! Everything that talks to Windows: opening application addresses, starting
//! programs, reading the registry, and the engine's process signals.

#![cfg(windows)]

pub mod browsers;
pub mod client;
pub mod discovery;
pub mod dispatch;
pub mod extension;
pub mod input;
pub mod install;
pub mod launch;
pub mod notify;
pub mod paths;
pub mod pipe;
pub mod register;
pub mod registry;
pub mod setup;
pub mod signals;
mod wide;
