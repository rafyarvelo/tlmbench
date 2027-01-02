//! The pure part of the shared-configuration reader: what a `.tlmbench/` folder holds that lives in the app's settings
//! (categories, widgets, icons), read through a [`Tree`] rather than paths. The app reads a folder on disk
//! (`config.rs`); the browser-only page reads the folder it was given by a directory handle (`crates/web` includes this
//! file as source), so both take a folder's objects by the same rules. Nothing here writes.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::events_core::Event;
use crate::plugin_settings::{self, PluginSettings};

pub const SCHEMA: u32 = 1;

/// A folder to read: files by their path inside it (`/`-separated, `widgets/dial/widget.toml`).
pub trait Tree {
    /// The text of the file at `rel`, if there is one.
    fn text(&self, rel: &str) -> Option<String>;
    /// The directories directly in `rel`, by name, in name order.
    fn dirs(&self, rel: &str) -> Vec<String>;
    /// The files directly in `rel` whose names end with `ext`, by name, in name order.
    fn files(&self, rel: &str, ext: &str) -> Vec<String>;
}

/// A file name for something called `name`: lower case, letters and digits joined by dashes.
pub fn slug(name: &str, empty: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let s = s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    if s.is_empty() { empty.into() } else { s }
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() { name.to_owned() } else { format!("{dir}/{name}") }
}

/// An event category, as the folder's `categories.toml` holds it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Category {
    /// What events and rules name the category by.
    pub id: String,
    /// The name shown.
    pub name: String,
    /// `"#rrggbb"`.
    pub color: String,
    /// Its events are marked on the charts.
    #[serde(default = "yes")]
    pub show_on_charts: bool,
    /// The name of an icon in `.tlmbench/icons/`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

fn yes() -> bool {
    true
}

/// A widget of your own: a declarative SVG or code.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Widget {
    pub id: String,
    pub name: String,
    pub icon: Option<String>,
    pub svg: Option<String>,
    pub angle: Option<[f64; 2]>,
    pub code: Option<String>,
    pub by: Option<String>,
    /// A code widget's inputs by role (`pitch`, `roll`, `series`): each is bound to a channel per widget.
    pub inputs: Vec<WidgetInput>,
    /// A code widget's parameters, valued per widget.
    pub params: Vec<WidgetParam>,
}

/// One input of a code widget: a role it reads, bound to a channel in the layout.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WidgetInput {
    /// The input's name in the code (`pitch`, `roll`, `series`).
    pub role: String,
    /// What the widget's settings call it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

/// One parameter of a code widget: a `number`, a `text` or a `choice` among `choices`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WidgetParam {
    /// The parameter's name in the code.
    pub name: String,
    /// What the widget's settings call it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// `number`, `text` or `choice`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Its value until one is set, as text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<String>,
    /// For `choice`: the values offered.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
}

/// An icon: an SVG that uses `currentColor`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Icon {
    pub name: String,
    pub svg: String,
}

/// How a new pair of files from a folder lines up when nothing aligned that pair before (owner, Dec 3): a method and
/// what it needs, as `.tlmbench/alignment.toml` (the folder's) or your rule for the folder (the app's settings).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AlignRule {
    /// The Alignment section's method: `starts`, `clock`, `timesrc`, `xcorr`, `events` or `plugin`.
    pub method: String,
    /// The channel matched on (the time channel in file 1, the cross-correlation's, the events' name).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub channel: String,
    /// Time channel: the other file's own name for it (`GPS_TOW` against `gps_time`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub in_target: String,
    /// For the `plugin` method: the estimator plugin's name.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub plugin: String,
    /// For the `plugin` method: the parameters handed to it (JSON text).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub params: String,
}

/// `.tlmbench/alignment.toml`.
#[derive(Serialize, Deserialize)]
pub(crate) struct AlignmentFile {
    /// The file format's version: `1`.
    pub(crate) schema: u32,
    #[serde(flatten)]
    pub(crate) rule: AlignRule,
}

/// The methods a rule may name (a pair's own offset or sync points don't carry to other files).
pub const RULE_METHODS: [&str; 6] = ["starts", "clock", "timesrc", "xcorr", "events", "plugin"];

/// A channel's colour: a palette slot (1–8) or `#rrggbb`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ChannelColor {
    Slot(u8),
    Hex(String),
}

/// One channel's entry in `.tlmbench/channels.toml`, by channel name (owner, Dec 3). What the data means (unit,
/// decimals, value labels, limits) is the folder's and wins over yours; how it looks (colour, line) is yours, the
/// folder's being the default.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChannelEntry {
    /// The channel's unit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// Decimals shown in readouts and tables.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub decimals: Option<u8>,
    /// Value labels: a stored value (as text, `"3"`) to what it reads as.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub labels: BTreeMap<String, String>,
    /// The alarm limit below: lower values are an alarm (red).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alarm_low: Option<f64>,
    /// The warning limit below (amber).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warn_low: Option<f64>,
    /// The warning limit above (amber).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warn_high: Option<f64>,
    /// The alarm limit above: higher values are an alarm (red).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alarm_high: Option<f64>,
    /// The line's colour: a palette slot (1 to 8) or `"#rrggbb"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<ChannelColor>,
    /// Line width: 1 thin, 2 thick, 3 heavy.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u8>,
    /// A dashed line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dash: Option<bool>,
    /// Drawn as steps (each value holds until the next), for modes and states.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub step: Option<bool>,
}

/// `.tlmbench/channels.toml`.
#[derive(Serialize, Deserialize)]
pub(crate) struct ChannelsFile {
    /// The file format's version: `1`.
    pub(crate) schema: u32,
    /// One entry per channel name: `[channels.battery_v]`.
    #[serde(default)]
    pub(crate) channels: BTreeMap<String, ChannelEntry>,
}

/// What a folder holds of those, for the app to take into its settings.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct FromFolder {
    pub categories: Vec<Category>,
    pub widgets: Vec<Widget>,
    pub icons: Vec<Icon>,
    /// The folder's alignment rule for new pairs of its files.
    pub alignment: Option<AlignRule>,
    /// The folder's channel entries, by channel name.
    pub channels: BTreeMap<String, ChannelEntry>,
    /// The settings it shares for plugins, by the plugin's name.
    pub plugin_settings: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct CategoryFile {
    /// The file format's version: `1`.
    pub(crate) schema: u32,
    /// The categories, in the order they are listed.
    #[serde(default, rename = "category")]
    pub(crate) categories: Vec<Category>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct WidgetFile {
    /// The file format's version: `1`.
    pub(crate) schema: u32,
    /// The widget's name in the widget picker.
    pub(crate) name: String,
    /// `svg` or `code`.
    pub(crate) kind: String,
    /// Its file in the widget's folder: the SVG, or the code's `.js`.
    pub(crate) entry: String,
    /// An icon's name in `.tlmbench/icons/`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) icon: Option<String>,
    /// An SVG gauge's needle sweep, in degrees: `[-120, 120]` by default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) angle: Option<[f64; 2]>,
    /// Who made it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) by: Option<String>,
    /// A code widget's inputs.
    #[serde(default, rename = "input", skip_serializing_if = "Vec::is_empty")]
    pub(crate) inputs: Vec<WidgetInput>,
    /// A code widget's parameters.
    #[serde(default, rename = "param", skip_serializing_if = "Vec::is_empty")]
    pub(crate) params: Vec<WidgetParam>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct EventFile {
    /// The file format's version: `1`.
    pub(crate) schema: u32,
    /// The recording's path, relative to the folder.
    pub(crate) recording: String,
    /// The recording's identity (size and content hash), to find it again when renamed or moved.
    pub(crate) identity: String,
    /// The events.
    #[serde(default, rename = "event")]
    pub(crate) events: Vec<EventRow>,
}

/// One event in a file: times are whole nanoseconds (TOML integers are 64-bit), and who added it.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct EventRow {
    /// Stable, so a shared event can be merged and edited by id.
    pub(crate) id: String,
    /// The event's name.
    pub(crate) name: String,
    /// When it starts: nanoseconds on the recording's own clock.
    pub(crate) start: i64,
    /// Nanoseconds; `0` is an instant.
    #[serde(default)]
    pub(crate) duration: i64,
    /// A category's `id` (empty: uncategorized).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub(crate) category: String,
    /// Channels it concerns, by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) channels: Vec<String>,
    /// Who added it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) by: Option<String>,
    /// A longer comment on it, in as many lines as it takes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) note: Option<String>,
}

/// A file's events, as events of `source` (`shared`: read-only; `user`: taken into yours).
pub(crate) fn events_of(rows: &[EventRow], source: &str) -> Vec<Event> {
    rows.iter()
        .map(|r| Event {
            id: r.id.clone(),
            name: r.name.clone(),
            start: r.start.to_string(),
            duration: r.duration.to_string(),
            category: r.category.clone(),
            source: source.into(),
            channels: r.channels.clone(),
            by: r.by.clone(),
            // (the file is anyone's: a note is cut at what one may hold)
            note: r.note.as_ref().map(|n| n.chars().take(crate::events_core::MAX_NOTE).collect()),
        })
        .collect()
}

/// The events you added, as an events file's rows: in start order, those from elsewhere left out.
fn event_rows(events: &[Event]) -> Vec<EventRow> {
    let mut v: Vec<EventRow> = events
        .iter()
        .filter(|e| e.source == "user")
        .map(|e| EventRow {
            id: e.id.clone(),
            name: e.name.clone(),
            start: e.start.parse().unwrap_or(0),
            duration: e.duration.parse().unwrap_or(0),
            category: e.category.clone(),
            channels: e.channels.clone(),
            by: e.by.clone(),
            note: e.note.clone(),
        })
        .collect();
    v.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| a.id.cmp(&b.id)));
    v
}

/// A recording's own events as its events file.
pub(crate) fn events_file(recording: &str, identity: &str, events: &[Event]) -> EventFile {
    EventFile { schema: SCHEMA, recording: recording.into(), identity: identity.into(), events: event_rows(events) }
}

/// An events file's name in a folder's `events/`.
pub(crate) fn events_file_name(recording: &str) -> String {
    format!("{}.toml", slug(&recording.replace('/', " "), "recording"))
}

/// An event file's text, if this version reads it.
pub(crate) fn events_from_toml(text: &str) -> std::result::Result<EventFile, String> {
    let f: EventFile = toml::from_str(text).map_err(|e| e.to_string())?;
    schema_ok(f.schema, "event file")?;
    Ok(f)
}

/// The alignment of one file against a tab's primary: the method and what it found, so it opens exactly as it was
/// left. `knots` are `[file time, shared time]` in nanoseconds (the map itself); the rest says how they were made
/// and lets the method run again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct TimeMapFile {
    /// The file format's version: `1`.
    pub schema: u32,
    /// The tab's primary file and this one: paths relative to the folder.
    pub primary: String,
    /// This file, relative to the folder.
    pub file: String,
    /// Their identities (size and content hash), to find them again when renamed or moved.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub primary_id: String,
    /// This file's identity.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub file_id: String,
    /// How it was aligned: `starts`, `clock`, `manual`, `sync`, `timesrc`, `xcorr`, `events` or `plugin`.
    pub method: String,
    /// For `manual`: the offset in seconds.
    #[serde(default)]
    pub seconds: f64,
    /// The channel matched on (the time channel, the cross-correlation's, the events' name).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub channel: String,
    /// Time channel: the other file's own name for it, when it differs from `channel` (`GPS_TOW` against `gps_time`).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub in_target: String,
    /// For the `plugin` method: the estimator plugin's name and the parameters it was given (JSON text).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub plugin: String,
    /// For the `plugin` method: the parameters handed to it (JSON text).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub params: String,
    /// Locked in the Alignment section: nothing realigns it.
    #[serde(default)]
    pub locked: bool,
    /// The map: `[file time, shared time]` pairs in nanoseconds.
    #[serde(default)]
    pub knots: Vec<[i64; 2]>,
    /// Sync points as seconds from each file's first sample.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pairs: Vec<[f64; 2]>,
}

pub fn timemap_from_toml(text: &str) -> std::result::Result<TimeMapFile, String> {
    let t: TimeMapFile = toml::from_str(text).map_err(|e| e.to_string())?;
    if t.schema != SCHEMA {
        return Err(format!("time map schema {} isn't supported (this version reads {SCHEMA})", t.schema));
    }
    Ok(t)
}

pub(crate) fn schema_ok(n: u32, what: &str) -> std::result::Result<(), String> {
    if n == SCHEMA { Ok(()) } else { Err(format!("{what} schema {n} isn't supported (this version reads {SCHEMA})")) }
}

/// `#rrggbb`: the only colour text a folder's files may give, since the app puts it in CSS (security review, Dec 11:
/// `red; background: url(…)` added styles, and a `"` could end the attribute where HTML is built as text).
pub(crate) fn hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

/// A folder's event categories, if every colour is `#rrggbb`.
pub(crate) fn categories_ok(c: &[Category]) -> std::result::Result<(), String> {
    match c.iter().find(|c| !hex_color(&c.color)) {
        Some(bad) => Err(format!("category {:?}: colour {:?} isn't #rrggbb", bad.id, bad.color)),
        None => Ok(()),
    }
}

/// A folder's channel entries, if every colour is a palette slot (1–8) or `#rrggbb`.
pub(crate) fn channels_ok(c: &BTreeMap<String, ChannelEntry>) -> std::result::Result<(), String> {
    for (name, e) in c {
        match &e.color {
            Some(ChannelColor::Slot(n)) if !(1..=8).contains(n) => {
                return Err(format!("channel {name:?}: colour slot {n} isn't 1 to 8"));
            }
            Some(ChannelColor::Hex(h)) if !hex_color(h) => {
                return Err(format!("channel {name:?}: colour {h:?} isn't #rrggbb or a slot 1 to 8"));
            }
            _ => {}
        }
    }
    Ok(())
}

/// The widget in folder `dir` of `t`: its `widget.toml`, entry and icon.
pub(crate) fn read_widget(t: &dyn Tree, dir: &str) -> std::result::Result<Widget, String> {
    let head = t.text(&join(dir, "widget.toml")).ok_or("widget.toml: not found")?;
    let f: WidgetFile = toml::from_str(&head).map_err(|e| e.to_string())?;
    schema_ok(f.schema, "widget")?;
    if f.entry.contains(['/', '\\']) || f.entry.starts_with('.') {
        return Err("the entry must be a file in the widget's folder".into());
    }
    let body = t.text(&join(dir, &f.entry)).ok_or_else(|| format!("{}: not found", f.entry))?;
    let icon = match &f.icon {
        Some(i) if !i.contains(['/', '\\']) => t.text(&join(dir, i)),
        _ => None,
    };
    let mut w = Widget { id: String::new(), name: f.name, icon, by: f.by, ..Default::default() };
    match f.kind.as_str() {
        "code" => {
            w.code = Some(body);
            w.inputs = f.inputs;
            w.params = f.params;
        }
        "svg" => {
            w.svg = Some(body);
            w.angle = f.angle;
        }
        other => return Err(format!("widget kind {other:?} isn't svg or code")),
    }
    Ok(w)
}

/// What a folder holds that lives in the app's settings: categories, widgets and icons.
pub fn from_tree(t: &dyn Tree) -> FromFolder {
    let mut out = FromFolder::default();
    if let Some(f) = t.text("categories.toml").and_then(|text| toml::from_str::<CategoryFile>(&text).ok())
        && f.schema == SCHEMA
        && categories_ok(&f.categories).is_ok()
    {
        out.categories = f.categories;
    }
    if let Some(f) = t.text("alignment.toml").and_then(|text| toml::from_str::<AlignmentFile>(&text).ok())
        && f.schema == SCHEMA
        && RULE_METHODS.contains(&f.rule.method.as_str())
    {
        out.alignment = Some(f.rule);
    }
    if let Some(f) = t.text("channels.toml").and_then(|text| toml::from_str::<ChannelsFile>(&text).ok())
        && f.schema == SCHEMA
        && channels_ok(&f.channels).is_ok()
    {
        out.channels = f.channels;
    }
    for name in t.files(plugin_settings::DIR, ".toml") {
        if let Some(Ok(f)) = t.text(&join(plugin_settings::DIR, &name)).map(|text| PluginSettings::parse(&text)) {
            out.plugin_settings.entry(f.plugin).or_insert(f.settings);
        }
    }
    for d in t.dirs("widgets") {
        if let Ok(mut w) = read_widget(t, &join("widgets", &d)) {
            w.id = d;
            out.widgets.push(w);
        }
    }
    for name in t.files("icons", ".svg") {
        if let Some(svg) = t.text(&join("icons", &name)) {
            out.icons.push(Icon { name: name.trim_end_matches(".svg").into(), svg });
        }
    }
    out
}
