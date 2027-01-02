//! Events you add (markers and ranges), kept per recording in the app cache by the recording's identity: nothing is
//! written beside the data. An event is a name, a start, a duration (0 is an instant), a category and a source; it may
//! list the channels it concerns and hold a note. Times are decimal strings on the wire: JSON numbers lose i64 nanoseconds.

use std::fs;
use std::path::{Path, PathBuf};

use crate::events_core::put;
pub use crate::events_core::{Event, MAX_FILE_EVENTS, MAX_NOTE, from_channels};
use crate::{Error, Opened, Result};

fn path(root: &Path, fingerprint: &str) -> PathBuf {
    root.join("events").join(format!("{fingerprint}.json"))
}

/// The events kept for the recording with this fingerprint, in start order.
pub fn list(root: &Path, fingerprint: &str) -> Result<Vec<Event>> {
    let p = path(root, fingerprint);
    let text = match fs::read_to_string(&p) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(Error::io(&p)(e)),
    };
    let mut v: Vec<Event> =
        serde_json::from_str(&text).map_err(|e| Error::Damaged { path: p.clone(), why: e.to_string() })?;
    v.sort_by_key(|e| e.start.parse::<i64>().unwrap_or(0));
    Ok(v)
}

fn write(root: &Path, fingerprint: &str, events: &[Event]) -> Result<()> {
    let p = path(root, fingerprint);
    let dir = p.parent().expect("a file in events/");
    fs::create_dir_all(dir).map_err(Error::io(dir))?;
    let tmp = p.with_extension("json.tmp");
    let json = serde_json::to_string_pretty(events).expect("events serialize");
    fs::write(&tmp, json).map_err(Error::io(&tmp))?;
    fs::rename(&tmp, &p).map_err(Error::io(&p))
}

/// Adds `event` or replaces the one with its id; the events now.
pub fn save(root: &Path, fingerprint: &str, event: Event) -> Result<Vec<Event>> {
    let mut all = list(root, fingerprint)?;
    put(&mut all, event).map_err(Error::Invalid)?;
    write(root, fingerprint, &all)?;
    Ok(all)
}

/// Removes the event with this id; the events now.
pub fn delete(root: &Path, fingerprint: &str, id: &str) -> Result<Vec<Event>> {
    let mut all = list(root, fingerprint)?;
    all.retain(|e| e.id != id);
    write(root, fingerprint, &all)?;
    Ok(all)
}

impl Opened {
    /// The identity events are kept under: the source file's contents (a derived or adjusted view of it shares it).
    pub fn identity(&self) -> &str {
        &self.fingerprint
    }
}
