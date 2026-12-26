//! The app's commands with the real core, as the page calls them: each test starts `tlmbench-app --daemon` (no window)
//! under a home folder of its own, and asks it over its socket. The UI's tests answer these commands with a fake core
//! (`app/ui/tests/fakecore.js`), so what a command does with a file, a folder or the cache is checked here.
//!
//! Unix only: on Windows the settings and data folders come from the system, not from the environment, so a test would
//! write into the real ones. What asks the OS to open or show a file (`reveal_path`, `manual_open`'s
//! viewer, …) is answered by stand-ins, on Linux only (`system.rs`).
#![cfg(unix)]

mod app;
mod closed;
mod config;
mod daemon;
mod derived;
#[cfg(target_os = "linux")]
#[path = "../../../../crates/decode/tests/disk/mod.rs"]
mod disk;
mod export;
mod folder;
#[cfg(target_os = "linux")]
mod full_disk;
mod group;
mod live;
mod reading;
#[cfg(target_os = "linux")]
mod system;
