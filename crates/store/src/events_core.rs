//! The pure part of events: what an event is, and the ones a recording's own columns make. The app keeps events on disk
//! (`events.rs`); the browser-only page includes this file as source (`crates/web`). Nothing here reads or writes a file.

use serde::{Deserialize, Serialize};

/// One event.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Stable, so a shared event can be merged and edited by id.
    pub id: String,
    pub name: String,
    /// Nanoseconds, as the recording's own times are.
    pub start: String,
    /// Nanoseconds; "0" is an instant.
    pub duration: String,
    /// A category's id (empty: uncategorized).
    #[serde(default)]
    pub category: String,
    /// `user` for what you added; `file`, `rule` and `check` are read-only and come from elsewhere.
    #[serde(default = "user")]
    pub source: String,
    /// Channels it concerns, by name.
    #[serde(default)]
    pub channels: Vec<String>,
    /// Who added it (the account name), shown with the event and kept when it is shared.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<String>,
    /// What there is to say about it, in as many lines as it takes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

fn user() -> String {
    "user".into()
}

/// Adds `event` to a recording's own events or replaces the one with its id, keeping them in start order; an event with
/// times that aren't, or a note longer than [`MAX_NOTE`], is refused. A note of nothing but spaces is none.
pub fn put(events: &mut Vec<Event>, mut event: Event) -> Result<(), String> {
    for (what, t) in [("start", &event.start), ("duration", &event.duration)] {
        t.parse::<i64>().map_err(|_| format!("An event's {what} is a whole number of nanoseconds"))?;
    }
    if event.duration.starts_with('-') {
        return Err("An event can't last a negative time".into());
    }
    // lines end one way, so a note typed on Windows is the same text in a shared file
    event.note = event.note.map(|n| n.replace("\r\n", "\n").trim().to_owned()).filter(|n| !n.is_empty());
    if event.note.as_ref().is_some_and(|n| n.chars().count() > MAX_NOTE) {
        return Err(format!("An event's note is at most {MAX_NOTE} characters"));
    }
    match events.iter_mut().find(|e| e.id == event.id) {
        Some(e) => *e = event,
        None => events.push(event),
    }
    events.sort_by_key(|e| e.start.parse::<i64>().unwrap_or(0));
    Ok(())
}

/// The most characters in an event's note: pages of text, and still small enough to draw in a list.
pub const MAX_NOTE: usize = 10_000;

/// The most events one recording's marked columns make: a noisy column can't flood the list.
pub const MAX_FILE_EVENTS: usize = 20_000;

/// The events a recording's marked channels make: one at each change of the shown value, named for the new value (its
/// text for a text channel) and listing the channel. Read-only, source `file`, in the `mode` category; the first sample
/// is the starting state, not a change. Missing values are skipped.
pub fn from_channels<R: tlmbench_core::Recording + ?Sized>(rec: &R, channels: &[usize]) -> Vec<Event> {
    let info = rec.info();
    let held = tlmbench_core::chunks::Held::default();
    let mut out = Vec::new();
    for &ch in channels {
        let Some(c) = info.channels.get(ch) else { continue };
        let mut prev: Option<f64> = None;
        for i in 0..info.samples {
            let v = rec.value_at(ch, i, &held);
            if v.is_nan() {
                continue;
            }
            if prev.is_some_and(|p| p != v) {
                let text = if v >= 0.0 && v.fract() == 0.0 && (v as usize) < c.labels.len() {
                    c.labels[v as usize].clone()
                } else {
                    format!("{v}")
                };
                out.push(Event {
                    id: format!("file-{ch}-{i}"),
                    name: text,
                    start: rec.time_at(i).to_string(),
                    duration: "0".into(),
                    category: "mode".into(),
                    source: "file".into(),
                    channels: vec![c.name.clone()],
                    by: None,
                    note: None,
                });
                if out.len() >= MAX_FILE_EVENTS {
                    return out;
                }
            }
            prev = Some(v);
        }
    }
    out.sort_by_key(|e| e.start.parse::<i64>().unwrap_or(0));
    out
}
