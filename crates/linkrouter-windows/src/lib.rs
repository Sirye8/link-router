//! Everything that talks to Windows: opening application addresses, starting
//! programs, reading the registry, and the engine's process signals.

#![cfg(windows)]

pub mod browsers;
pub mod launch;
pub mod paths;
pub mod registry;
pub mod setup;
pub mod signals;
mod wide;
