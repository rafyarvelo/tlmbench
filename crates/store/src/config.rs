//! Shared configuration: the `.tlmbench/` folder next to the recordings (design: Shared configuration and version
//! control). Everything a team defines is personal by default (the app cache, the app's settings) and shared as
//! small files here: one file per object, fixed key order, no timestamps, so a change is a one-file diff and
//! re-sharing an unchanged object rewrites nothing.
//!
//! The module is file-level. It turns what the cache holds (and what the app's settings hold, passed in as [`Own`])
//! into [`Item`]s, reads a folder's items back, compares the two ([`compare`]), and writes either way: [`share`]
//! (to a folder, which only ever happens by a person's action), [`pull`] (a folder's objects into the cache) and
//! [`export`] (everything to any directory, for CI: `tlmbench config export`). Caches (pyramids, check results) are
//! never part of it. The CLI and the app both read the nearest `.tlmbench/` ([`nearest`]) or `--config` folders
//! (later ones win).

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use tlmbench_decode::plugin_settings::{self, PluginSettings};

use crate::events::Event;
use crate::{Error, Result};

pub use crate::config_core::{
    AlignRule, Category, ChannelColor, ChannelEntry, FromFolder, Icon, RULE_METHODS, SCHEMA, Tree, Widget, WidgetInput,
    WidgetParam, from_tree,
};
use crate::config_core::{AlignmentFile, ChannelsFile};
use crate::config_core::{CategoryFile, WidgetFile, schema_ok};

/// The kinds of object a `.tlmbench/` holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Views,
    Events,
    Checks,
    Categories,
    Recipes,
    Profiles,
    Decoders,
    Widgets,
    Icons,
    Timemaps,
    /// `alignment.toml`: how new pairs of the folder's files line up (one file, as categories).
    Alignment,
    /// `channels.toml`: units, decimals, value labels, limits and looks by channel name (one file).
    Channels,
    /// `plugin-settings/`: the values a plugin's settings have for the folder's data.
    #[serde(rename = "plugin-settings")]
    PluginSettings,
}

impl Kind {
    pub const ALL: [Kind; 13] = [
        Kind::Views,
        Kind::Events,
        Kind::Checks,
        Kind::Categories,
        Kind::Recipes,
        Kind::Profiles,
        Kind::Decoders,
        Kind::Widgets,
        Kind::Icons,
        Kind::Timemaps,
        Kind::Alignment,
        Kind::Channels,
        Kind::PluginSettings,
    ];

    /// Where its objects live in the folder (a directory; categories are the one single file).
    pub fn path(self) -> &'static str {
        match self {
            Kind::Views => "views",
            Kind::Events => "events",
            Kind::Checks => "checks",
            Kind::Categories => "categories.toml",
            Kind::Recipes => "recipes",
            Kind::Profiles => "profiles",
            Kind::Decoders => "decoders",
            Kind::Widgets => "widgets",
            Kind::Icons => "icons",
            Kind::Timemaps => "timemaps",
            Kind::Alignment => "alignment.toml",
            Kind::Channels => "channels.toml",
            Kind::PluginSettings => plugin_settings::DIR,
        }
    }
}

/// One object: a few files (a widget has its definition and its code, everything else is one file), paths relative
/// to the `.tlmbench/` folder with `/` separators.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Item {
    pub kind: Kind,
    /// What it's called to a person (a recipe's name, a recording's file name).
    pub name: String,
    pub files: Vec<(String, Vec<u8>)>,
}

impl Item {
    /// The object's key: its first file's path (a widget's folder).
    pub fn key(&self) -> String {
        match self.kind {
            Kind::Widgets => {
                self.files.first().and_then(|f| f.0.rsplit_once('/')).map_or(String::new(), |p| p.0.into())
            }
            _ => self.files.first().map(|f| f.0.clone()).unwrap_or_default(),
        }
    }
}

/// A file name for something called `name`: lower case, letters and digits joined by dashes.
pub fn slug(name: &str, empty: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let s = s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    if s.is_empty() { empty.into() } else { s }
}

// ---------------------------------------------------------------------------------------------------------------
// What the app's settings own (they reach the core as JSON, and come out in the same shape)

/// A layout, by its file name (`flight-review.tlmview.json`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub file: String,
    pub view: serde_json::Value,
}

/// A recording whose events are shared: its path relative to the folder and its identity (the cache key). The app
/// sends the name and the open file's id, and the identity is filled in from the file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Recording {
    pub name: String,
    pub identity: String,
    /// An open file's id, from which the app fills `identity` in.
    pub file: Option<u32>,
}

/// What the app's settings and open tabs hold, and the cache doesn't.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Own {
    pub categories: Vec<Category>,
    pub widgets: Vec<Widget>,
    pub icons: Vec<Icon>,
    pub views: Vec<View>,
    pub recordings: Vec<Recording>,
    /// Your alignment rule for the folder being shared to or compared with.
    pub alignment: Option<AlignRule>,
    /// Channel entries for the folder (the app merges yours with the folder's by their precedence).
    pub channels: BTreeMap<String, ChannelEntry>,
    /// Your settings of each plugin that has any to share, by its name (never a personal one: the app leaves those out).
    pub plugin_settings: BTreeMap<String, BTreeMap<String, String>>,
}

// ---------------------------------------------------------------------------------------------------------------
// File formats

/// An import profile with the header it belongs to, as `.tlmbench/profiles/<profile>.toml`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct ProfileFile {
    /// The file format's version: `1`.
    schema: u32,
    /// The column (or array) names the profile is for, as the file spells them, units in brackets included; their order doesn't matter.
    header: Vec<String>,
    /// The choices for those files.
    profile: tlmbench_decode::profile::ImportProfile,
}

impl ProfileFile {
    /// What a list calls it: its own name, else the first columns.
    fn name(&self) -> String {
        match self.profile.name.as_deref().map(str::trim) {
            Some(n) if !n.is_empty() => n.into(),
            _ => self.header.iter().take(3).cloned().collect::<Vec<_>>().join(", "),
        }
    }
}

#[derive(Serialize, Deserialize)]
struct EventFile {
    /// The file format's version: `1`.
    schema: u32,
    /// The recording's path, relative to the folder.
    recording: String,
    /// The recording's identity (size and content hash), to find it again when renamed or moved.
    identity: String,
    /// The events.
    #[serde(default, rename = "event")]
    events: Vec<EventRow>,
}

/// One event in a file: times are whole nanoseconds (TOML integers are 64-bit), and who added it.
#[derive(Clone, Serialize, Deserialize)]
struct EventRow {
    /// Stable, so a shared event can be merged and edited by id.
    id: String,
    /// The event's name.
    name: String,
    /// When it starts: nanoseconds on the recording's own clock.
    start: i64,
    /// Nanoseconds; `0` is an instant.
    #[serde(default)]
    duration: i64,
    /// A category's `id` (empty: uncategorized).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    category: String,
    /// Channels it concerns, by name.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    channels: Vec<String>,
    /// Who added it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    by: Option<String>,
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

impl TimeMapFile {
    /// The name its file has: both files' names.
    pub fn file_name(&self) -> String {
        let stem = |p: &str| {
            let n = p.rsplit(['/', '\\']).next().unwrap_or(p);
            slug(n.rsplit_once('.').map_or(n, |s| s.0), "file")
        };
        format!("{}--{}.toml", stem(&self.primary), stem(&self.file))
    }
}

pub fn timemap_to_toml(t: &TimeMapFile) -> String {
    toml::to_string(&TimeMapFile { schema: SCHEMA, ..t.clone() }).expect("time maps serialize")
}

pub fn timemap_from_toml(text: &str) -> std::result::Result<TimeMapFile, String> {
    let t: TimeMapFile = toml::from_str(text).map_err(|e| e.to_string())?;
    if t.schema != SCHEMA {
        return Err(format!("time map schema {} isn't supported (this version reads {SCHEMA})", t.schema));
    }
    Ok(t)
}

fn toml_of<T: Serialize>(v: &T) -> Vec<u8> {
    toml::to_string(v).expect("configuration serializes").into_bytes()
}

fn json_of(v: &serde_json::Value) -> Vec<u8> {
    (serde_json::to_string_pretty(v).expect("a view serializes") + "\n").into_bytes()
}

fn channels_to_toml(c: &BTreeMap<String, ChannelEntry>) -> Vec<u8> {
    toml_of(&ChannelsFile { schema: SCHEMA, channels: c.clone() })
}

/// The value labels and warn/alarm limits that expressions name (`past_warn(x)`, `x == 'Armed'`), from the
/// `channels.toml` of `dirs` (later folders win, channel by channel), for the CLI and Python: the app sends its own.
pub fn expr_env(dirs: &[PathBuf]) -> crate::ExprEnv {
    let mut by: BTreeMap<String, ChannelEntry> = BTreeMap::new();
    for d in dirs {
        if let Some(f) = fs::read_to_string(d.join(Kind::Channels.path()))
            .ok()
            .and_then(|t| toml::from_str::<ChannelsFile>(&t).ok())
            .filter(|f| f.schema == SCHEMA)
        {
            by.extend(f.channels);
        }
    }
    let mut env = crate::ExprEnv::default();
    for (name, e) in by {
        for (v, text) in &e.labels {
            if let Ok(v) = v.trim().parse::<f64>() {
                env.labels.insert((name.clone(), text.clone()), v);
            }
        }
        for (alarm, lo, hi) in [(false, e.warn_low, e.warn_high), (true, e.alarm_low, e.alarm_high)] {
            if lo.is_some() || hi.is_some() {
                env.limits.insert((name.clone(), alarm), (lo, hi));
            }
        }
    }
    env
}

fn alignment_to_toml(r: &AlignRule) -> Vec<u8> {
    toml_of(&AlignmentFile { schema: SCHEMA, rule: r.clone() })
}

fn categories_to_toml(c: &[Category]) -> Vec<u8> {
    toml_of(&CategoryFile { schema: SCHEMA, categories: c.to_vec() })
}

/// A profile file's name: the header's first names and the header's key.
fn profile_file_name(header: &[String]) -> String {
    let first: Vec<&str> = header.iter().take(3).map(String::as_str).collect();
    let key = tlmbench_decode::profile::header_key(header);
    format!("{}-{}.toml", slug(&first.join(" "), "profile"), &key[..key.len().min(6)])
}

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
        })
        .collect();
    v.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| a.id.cmp(&b.id)));
    v
}

fn events_of(rows: &[EventRow]) -> Vec<Event> {
    rows.iter()
        .map(|r| Event {
            id: r.id.clone(),
            name: r.name.clone(),
            start: r.start.to_string(),
            duration: r.duration.to_string(),
            category: r.category.clone(),
            source: "user".into(),
            channels: r.channels.clone(),
            by: r.by.clone(),
        })
        .collect()
}

fn event_file(rec: &Recording, events: &[Event]) -> Vec<u8> {
    toml_of(&EventFile {
        schema: SCHEMA,
        recording: rec.name.clone(),
        identity: rec.identity.clone(),
        events: event_rows(events),
    })
}

fn widget_files(w: &Widget) -> Vec<(String, Vec<u8>)> {
    let dir = format!("widgets/{}", slug(&w.name, "widget"));
    let (kind, entry, body) = match (&w.code, &w.svg) {
        (Some(code), _) => ("code", "widget.js", code.clone()),
        (None, svg) => ("svg", "widget.svg", svg.clone().unwrap_or_default()),
    };
    let head = WidgetFile {
        schema: SCHEMA,
        name: w.name.clone(),
        kind: kind.into(),
        entry: entry.into(),
        icon: w.icon.as_ref().map(|_| "icon.svg".to_owned()),
        angle: if kind == "svg" { w.angle } else { None },
        by: w.by.clone(),
        inputs: if kind == "code" { w.inputs.clone() } else { Vec::new() },
        params: if kind == "code" { w.params.clone() } else { Vec::new() },
    };
    let mut files = vec![(format!("{dir}/widget.toml"), toml_of(&head)), (format!("{dir}/{entry}"), body.into_bytes())];
    if let Some(icon) = &w.icon {
        files.push((format!("{dir}/icon.svg"), icon.clone().into_bytes()));
    }
    files
}

// ---------------------------------------------------------------------------------------------------------------
// Reading a folder, and the cache

/// Files directly in `dir` with this extension, in name order.
fn files_in(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.file_name().is_some_and(|n| n.to_string_lossy().ends_with(ext)))
        .collect();
    v.sort();
    v
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// A folder on disk, read as a [`Tree`] (the browser reads its folder's `.tlmbench/` through one over a listing).
struct FsTree<'a>(&'a Path);

impl Tree for FsTree<'_> {
    fn text(&self, rel: &str) -> Option<String> {
        fs::read_to_string(self.0.join(rel)).ok()
    }
    fn dirs(&self, rel: &str) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(self.0.join(rel))
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().is_dir())
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }
    fn files(&self, rel: &str, ext: &str) -> Vec<String> {
        files_in(&self.0.join(rel), ext).iter().map(|p| name_of(p)).collect()
    }
}

fn read_widget(dir: &Path) -> std::result::Result<Widget, String> {
    crate::config_core::read_widget(&FsTree(dir), "")
}

/// What a folder holds that lives in the app's settings: categories, widgets and icons.
pub fn from_folder(dir: &Path) -> FromFolder {
    from_tree(&FsTree(dir))
}

/// Makes a file's text canonical: its name to a person and its bytes.
type Canon = dyn Fn(&str) -> std::result::Result<(String, Vec<u8>), String>;

/// One TOML kind: every file in `dir/<sub>` made canonical by `canon` (name, bytes), or the problems.
fn read_dir_items(dir: &Path, kind: Kind, ext: &str, canon: &Canon, problems: &mut Vec<Problem>) -> Vec<Item> {
    let mut out = Vec::new();
    for p in files_in(&dir.join(kind.path()), ext) {
        let rel = format!("{}/{}", kind.path(), name_of(&p));
        match fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| canon(&t)) {
            Ok((name, body)) => out.push(Item { kind, name, files: vec![(rel, body)] }),
            Err(why) => problems.push(Problem { path: rel, why }),
        }
    }
    out
}

/// A file in a folder that can't be read as what it should be.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Problem {
    pub path: String,
    pub why: String,
}

/// Every object in a `.tlmbench/` folder `dir` (canonical bytes, so equal meaning compares equal), and the files
/// that don't read. A folder with no `.tlmbench/` has nothing.
pub fn read_folder(dir: &Path) -> (Vec<Item>, Vec<Problem>) {
    let mut items = Vec::new();
    let mut problems = Vec::new();
    items.extend(read_dir_items(
        dir,
        Kind::Views,
        ".tlmview.json",
        &|t| {
            let v: serde_json::Value = serde_json::from_str(t).map_err(|e| e.to_string())?;
            let name = v.get("name").and_then(|n| n.as_str()).unwrap_or("view").to_owned();
            Ok((name, json_of(&v)))
        },
        &mut problems,
    ));
    items.extend(read_dir_items(
        dir,
        Kind::Events,
        ".toml",
        &|t| {
            let f: EventFile = toml::from_str(t).map_err(|e| e.to_string())?;
            schema_ok(f.schema, "event file")?;
            Ok((f.recording.clone(), toml_of(&EventFile { events: sorted_rows(f.events), ..f })))
        },
        &mut problems,
    ));
    items.extend(read_dir_items(
        dir,
        Kind::Checks,
        ".toml",
        &|t| crate::checks::from_toml(t).map(|s| (s.name.clone(), crate::checks::to_toml(&s).into_bytes())),
        &mut problems,
    ));
    items.extend(read_dir_items(
        dir,
        Kind::Recipes,
        ".toml",
        &|t| {
            let v = tlmbench_expr::recipe::from_toml(t)?;
            let name = v.iter().map(|r| r.name.as_str()).collect::<Vec<_>>().join(", ");
            Ok((name, tlmbench_expr::recipe::to_toml(&v).into_bytes()))
        },
        &mut problems,
    ));
    items.extend(read_dir_items(
        dir,
        Kind::Profiles,
        ".toml",
        &|t| {
            let f: ProfileFile = toml::from_str(t).map_err(|e| e.to_string())?;
            schema_ok(f.schema, "profile")?;
            f.profile.validate()?;
            Ok((f.name(), toml_of(&f)))
        },
        &mut problems,
    ));
    items.extend(read_dir_items(
        dir,
        Kind::Decoders,
        ".toml",
        &|t| {
            let d = tlmbench_decode::descriptor::Descriptor::parse(t).map_err(|e| e.to_string())?;
            Ok((d.name.clone().unwrap_or_default(), d.to_toml().into_bytes()))
        },
        &mut problems,
    ));
    items.extend(read_dir_items(
        dir,
        Kind::Timemaps,
        ".toml",
        &|t| {
            let f = timemap_from_toml(t)?;
            Ok((format!("{} · {}", f.primary, f.file), timemap_to_toml(&f).into_bytes()))
        },
        &mut problems,
    ));
    items.extend(read_dir_items(
        dir,
        Kind::PluginSettings,
        ".toml",
        &|t| PluginSettings::parse(t).map(|f| (f.plugin.clone(), f.to_toml().into_bytes())),
        &mut problems,
    ));
    // categories: one file
    let cat = dir.join(Kind::Categories.path());
    if let Ok(t) = fs::read_to_string(&cat) {
        match toml::from_str::<CategoryFile>(&t)
            .map_err(|e| e.to_string())
            .and_then(|f| schema_ok(f.schema, "categories").map(|()| f))
            .and_then(|f| crate::config_core::categories_ok(&f.categories).map(|()| f))
        {
            Ok(f) => items.push(Item {
                kind: Kind::Categories,
                name: "Event categories".into(),
                files: vec![("categories.toml".into(), categories_to_toml(&f.categories))],
            }),
            Err(why) => problems.push(Problem { path: "categories.toml".into(), why }),
        }
    }
    // the alignment rule: one file
    if let Ok(t) = fs::read_to_string(dir.join(Kind::Alignment.path())) {
        match toml::from_str::<AlignmentFile>(&t)
            .map_err(|e| e.to_string())
            .and_then(|f| schema_ok(f.schema, "alignment").map(|()| f))
            .and_then(|f| {
                if RULE_METHODS.contains(&f.rule.method.as_str()) {
                    Ok(f)
                } else {
                    Err(format!("method {:?} isn't one of {}", f.rule.method, RULE_METHODS.join(", ")))
                }
            }) {
            Ok(f) => items.push(Item {
                kind: Kind::Alignment,
                name: "Alignment of new files".into(),
                files: vec![("alignment.toml".into(), alignment_to_toml(&f.rule))],
            }),
            Err(why) => problems.push(Problem { path: "alignment.toml".into(), why }),
        }
    }
    // channels: one file
    if let Ok(t) = fs::read_to_string(dir.join(Kind::Channels.path())) {
        match toml::from_str::<ChannelsFile>(&t)
            .map_err(|e| e.to_string())
            .and_then(|f| schema_ok(f.schema, "channels").map(|()| f))
            .and_then(|f| crate::config_core::channels_ok(&f.channels).map(|()| f))
        {
            Ok(f) => items.push(Item {
                kind: Kind::Channels,
                name: "Channel units, limits and looks".into(),
                files: vec![("channels.toml".into(), channels_to_toml(&f.channels))],
            }),
            Err(why) => problems.push(Problem { path: "channels.toml".into(), why }),
        }
    }
    // widgets: a folder each
    if let Ok(rd) = fs::read_dir(dir.join("widgets")) {
        let mut dirs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        dirs.sort();
        for d in dirs {
            let rel = format!("widgets/{}", name_of(&d));
            match read_widget(&d) {
                Ok(w) => {
                    let files = widget_files(&w)
                        .into_iter()
                        .map(|(p, b)| (p.replacen(&format!("widgets/{}", slug(&w.name, "widget")), &rel, 1), b))
                        .collect();
                    items.push(Item { kind: Kind::Widgets, name: w.name, files });
                }
                Err(why) => problems.push(Problem { path: format!("{rel}/widget.toml"), why }),
            }
        }
    }
    // icons: SVG files
    for p in files_in(&dir.join("icons"), ".svg") {
        if let Ok(b) = fs::read(&p) {
            let stem = name_of(&p);
            items.push(Item {
                kind: Kind::Icons,
                name: stem.trim_end_matches(".svg").into(),
                files: vec![(format!("icons/{stem}"), b)],
            });
        }
    }
    (items, problems)
}

fn sorted_rows(mut v: Vec<EventRow>) -> Vec<EventRow> {
    v.sort_by(|a, b| a.start.cmp(&b.start).then_with(|| a.id.cmp(&b.id)));
    v
}

/// What Share… offers a folder (`dir`, its `.tlmbench/`) of `items`: your copy of a folder's descriptor (the cache
/// keeps a `<id>.base` beside it) only where that descriptor is, so sharing it writes over the original; a copy of a
/// subfolder's descriptor shared from a folder above landed beside it and changed nothing (owner, rc.7 14.16).
pub fn for_folder(root: &Path, dir: &Path, mut items: Vec<Item>) -> Vec<Item> {
    items.retain(|i| {
        let Some((file, _)) = i.files.first().filter(|_| i.kind == Kind::Decoders) else { return true };
        let id = file.trim_start_matches("decoders/").trim_end_matches(".toml");
        !root.join("decoders").join(format!("{id}.base")).exists() || dir.join(file).exists()
    });
    items
}

/// A widget folder (`widget.toml` and its entry) read as a [`Widget`].
/// Every object the cache (under `root`) and `own` hold, in the form a folder holds them.
pub fn cache_items(root: &Path, own: &Own) -> Vec<Item> {
    // the cache keeps these in the folder's own formats
    let (mut items, _) = read_folder(root);
    items.retain(|i| matches!(i.kind, Kind::Recipes | Kind::Checks | Kind::Decoders | Kind::Timemaps));
    // profiles are JSON in the cache; shared they are TOML
    for sp in tlmbench_decode::profile::list(root) {
        let f = ProfileFile { schema: SCHEMA, header: sp.header.clone(), profile: sp.profile.clone() };
        items.push(Item {
            kind: Kind::Profiles,
            name: f.name(),
            files: vec![(format!("profiles/{}", profile_file_name(&sp.header)), toml_of(&f))],
        });
    }
    for rec in &own.recordings {
        let events: Vec<Event> = crate::events::list(root, &rec.identity)
            .unwrap_or_default()
            .into_iter()
            .filter(|e| e.source == "user")
            .collect();
        if !events.is_empty() {
            items.push(Item {
                kind: Kind::Events,
                name: rec.name.clone(),
                files: vec![(
                    format!("events/{}.toml", slug(&rec.name.replace('/', " "), "recording")),
                    event_file(rec, &events),
                )],
            });
        }
    }
    if !own.categories.is_empty() {
        items.push(Item {
            kind: Kind::Categories,
            name: "Event categories".into(),
            files: vec![("categories.toml".into(), categories_to_toml(&own.categories))],
        });
    }
    if let Some(r) = &own.alignment {
        items.push(Item {
            kind: Kind::Alignment,
            name: "Alignment of new files".into(),
            files: vec![("alignment.toml".into(), alignment_to_toml(r))],
        });
    }
    if !own.channels.is_empty() {
        items.push(Item {
            kind: Kind::Channels,
            name: "Channel units, limits and looks".into(),
            files: vec![("channels.toml".into(), channels_to_toml(&own.channels))],
        });
    }
    for (plugin, settings) in &own.plugin_settings {
        let f = PluginSettings::new(plugin, settings.clone());
        let file = format!("{}/{}", plugin_settings::DIR, f.file_name());
        let files = vec![(file, f.to_toml().into_bytes())];
        items.push(Item { kind: Kind::PluginSettings, name: plugin.clone(), files });
    }
    for w in own.widgets.iter().filter(|w| w.svg.is_some() || w.code.is_some()) {
        items.push(Item { kind: Kind::Widgets, name: w.name.clone(), files: widget_files(w) });
    }
    for i in &own.icons {
        items.push(Item {
            kind: Kind::Icons,
            name: i.name.clone(),
            files: vec![(format!("icons/{}.svg", slug(&i.name, "icon")), i.svg.clone().into_bytes())],
        });
    }
    for v in &own.views {
        let name = v.view.get("name").and_then(|n| n.as_str()).unwrap_or("view").to_owned();
        items.push(Item { kind: Kind::Views, name, files: vec![(format!("views/{}", v.file), json_of(&v.view))] });
    }
    items.sort_by_key(|i| (i.kind, i.key()));
    items
}

// ---------------------------------------------------------------------------------------------------------------
// Comparing and writing

/// How an object in the cache stands against the folder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Only you have it.
    New,
    /// Both have it, and they differ.
    Changed,
    /// Both have it, equal.
    Same,
    /// Only the folder has it.
    Folder,
}

/// One row of the Share dialog.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Row {
    pub kind: Kind,
    pub key: String,
    pub name: String,
    pub state: State,
    /// For events: how many of yours the folder lacks and how many it has that you lack.
    pub detail: Option<String>,
}

/// What a shared view has beyond its layout: who shared it, and the files and time range it opens with. A layout of
/// yours is the same as the folder's when the rest matches.
const VIEW_EXTRAS: [&str; 3] = ["by", "files", "view"];

/// An object's files as they are compared: without who shared it, for a layout or a widget (Share signs what it writes,
/// so yours would read as changed right after you shared it).
fn comparable(i: &Item) -> Vec<(String, Vec<u8>)> {
    let bare = |p: &str, b: &[u8]| match i.kind {
        Kind::Views => {
            let mut v: serde_json::Value = serde_json::from_slice(b).unwrap_or_default();
            if let Some(o) = v.as_object_mut() {
                VIEW_EXTRAS.iter().for_each(|k| drop(o.remove(*k)));
            }
            json_of(&v)
        }
        Kind::Widgets if p.ends_with("/widget.toml") => {
            let text = std::str::from_utf8(b).unwrap_or_default();
            let Ok(mut t) = text.parse::<toml::Table>() else { return b.to_vec() };
            t.remove("by");
            t.to_string().into_bytes()
        }
        _ => b.to_vec(),
    };
    i.files.iter().map(|(p, b)| (p.clone(), bare(p, b))).collect()
}

/// The cache's objects against the folder's.
pub fn compare(cache: &[Item], folder: &[Item]) -> Vec<Row> {
    let theirs: BTreeMap<(Kind, String), &Item> = folder.iter().map(|i| ((i.kind, i.key()), i)).collect();
    let mut seen = std::collections::BTreeSet::new();
    let mut rows = Vec::new();
    for i in cache {
        let key = (i.kind, i.key());
        seen.insert(key.clone());
        let (state, detail) = match theirs.get(&key) {
            None => (State::New, None),
            Some(t) if comparable(t) == comparable(i) => (State::Same, None),
            Some(t) => (State::Changed, event_detail(i, t)),
        };
        // events merge by id: the file is "same" when the folder already has all of yours
        let state = if i.kind == Kind::Events && state == State::Changed && detail.as_deref() == Some("") {
            State::Same
        } else {
            state
        };
        // the values themselves, so a person sees what they share
        let detail = if i.kind == Kind::PluginSettings { settings_detail(i) } else { detail };
        rows.push(Row {
            kind: i.kind,
            key: key.1,
            name: i.name.clone(),
            state,
            detail: detail.filter(|d| !d.is_empty()),
        });
    }
    for f in folder {
        if !seen.contains(&(f.kind, f.key())) {
            rows.push(Row { kind: f.kind, key: f.key(), name: f.name.clone(), state: State::Folder, detail: None });
        }
    }
    tell_profiles_apart(&mut rows, cache.iter().chain(folder));
    rows.sort_by(|a, b| (a.kind, &a.name).cmp(&(b.kind, &b.name)));
    rows
}

/// Profiles of the same name (files that start with the same columns) get the columns only they have, or lack, after
/// it: "time, altitude, speed (with temp)". Where that leaves two alike (the app never writes two for the same columns,
/// but a file in a folder can be copied by hand) their files' names follow: "(without temp, copy.toml)".
fn tell_profiles_apart<'a>(rows: &mut [Row], items: impl Iterator<Item = &'a Item>) {
    let columns: BTreeMap<String, Vec<String>> = items
        .filter(|i| i.kind == Kind::Profiles)
        .filter_map(|i| {
            let f: ProfileFile = toml::from_str(&String::from_utf8_lossy(&i.files.first()?.1)).ok()?;
            Some((i.key(), f.header))
        })
        .collect();
    let mut same: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (k, r) in rows.iter().enumerate().filter(|(_, r)| columns.contains_key(&r.key)) {
        same.entry(r.name.clone()).or_default().push(k);
    }
    let some = |c: &[&String]| {
        let first = c.iter().take(2).map(|s| s.as_str()).collect::<Vec<_>>().join(", ");
        if c.len() > 2 { format!("{first} and {} more", c.len() - 2) } else { first }
    };
    for ks in same.into_values().filter(|ks| ks.len() > 1) {
        let headers: Vec<&Vec<String>> = ks.iter().map(|&k| &columns[&rows[k].key]).collect();
        let mut apart: Vec<String> = Vec::new();
        for h in &headers {
            let own: Vec<&String> = h.iter().filter(|c| headers.iter().any(|o| !o.contains(c))).collect();
            let mut lacks: Vec<&String> = Vec::new();
            for c in headers.iter().flat_map(|o| o.iter()).filter(|c| !h.contains(c)) {
                if !lacks.contains(&c) {
                    lacks.push(c);
                }
            }
            lacks.sort();
            apart.push(match (own.is_empty(), lacks.is_empty()) {
                (false, _) => format!("with {}", some(&own)),
                (true, false) => format!("without {}", some(&lacks)),
                (true, true) => String::new(),
            });
        }
        for (a, &k) in apart.iter().zip(&ks) {
            let file = rows[k].key.rsplit('/').next().unwrap_or_default();
            let words = match (apart.iter().filter(|x| *x == a).count() > 1, a.is_empty()) {
                (false, _) => a.clone(),
                (true, true) => file.to_string(),
                (true, false) => format!("{a}, {file}"),
            };
            rows[k].name = format!("{} ({words})", rows[k].name);
        }
    }
}

/// "gain 2.5, unit mV" for a plugin's settings.
fn settings_detail(i: &Item) -> Option<String> {
    let f = PluginSettings::parse(&String::from_utf8_lossy(&i.files[0].1)).ok()?;
    Some(f.settings.iter().map(|(k, v)| format!("{k} {v}")).collect::<Vec<_>>().join(", "))
}

/// "2 of yours not shared, 1 of theirs not yours" for two event files ("" when yours are all there).
fn event_detail(mine: &Item, theirs: &Item) -> Option<String> {
    if mine.kind != Kind::Events {
        return None;
    }
    let ids = |i: &Item| -> Vec<(String, Vec<u8>)> {
        let f: EventFile = toml::from_str(&String::from_utf8_lossy(&i.files[0].1)).unwrap_or(EventFile {
            schema: 1,
            recording: String::new(),
            identity: String::new(),
            events: vec![],
        });
        f.events.iter().map(|e| (e.id.clone(), toml_of(&e_pack(e)))).collect()
    };
    let (m, t) = (ids(mine), ids(theirs));
    let mine_new = m.iter().filter(|e| !t.contains(e)).count();
    let theirs_new = t.iter().filter(|e| !m.iter().any(|x| x.0 == e.0)).count();
    let mut parts = Vec::new();
    if mine_new > 0 {
        parts.push(format!("{mine_new} of yours not shared"));
    }
    if theirs_new > 0 {
        parts.push(format!("{theirs_new} of theirs not yours"));
    }
    Some(parts.join(", "))
}

fn e_pack(e: &EventRow) -> EventFile {
    EventFile { schema: 0, recording: String::new(), identity: String::new(), events: vec![e.clone()] }
}

/// Writes `bytes` to `path` when it differs (nothing is rewritten when it doesn't), through a temp file.
fn write_if_changed(path: &Path, bytes: &[u8]) -> Result<bool> {
    if fs::read(path).is_ok_and(|old| old == bytes) {
        return Ok(false);
    }
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(Error::io(dir))?;
    }
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, bytes).map_err(Error::io(&tmp))?;
    fs::rename(&tmp, path).map_err(Error::io(path))?;
    Ok(true)
}

/// The union of two event files' events by id: the cache's version of an event wins over the folder's.
fn merge_events(mine: &[u8], theirs: &[u8]) -> Vec<u8> {
    let parse = |b: &[u8]| toml::from_str::<EventFile>(&String::from_utf8_lossy(b)).ok();
    let (Some(mut m), Some(t)) = (parse(mine), parse(theirs)) else { return mine.to_vec() };
    for e in t.events {
        if !m.events.iter().any(|x| x.id == e.id) {
            m.events.push(e);
        }
    }
    m.events = sorted_rows(m.events);
    toml_of(&m)
}

/// A layout written over a shared view keeps the files, time range and author the view had, unless the new one has its own.
fn keep_view_extras(new: &[u8], old: &[u8]) -> Vec<u8> {
    let (Ok(mut n), Ok(o)) =
        (serde_json::from_slice::<serde_json::Value>(new), serde_json::from_slice::<serde_json::Value>(old))
    else {
        return new.to_vec();
    };
    if let (Some(no), Some(oo)) = (n.as_object_mut(), o.as_object()) {
        for k in VIEW_EXTRAS {
            if let (false, Some(v)) = (no.contains_key(k), oo.get(k)) {
                no.insert(k.into(), v.clone());
            }
        }
    }
    json_of(&n)
}

/// Writes `items` into the folder `dir` (a `.tlmbench/`), creating it when needed; events merge by id with the ones
/// already there. Returns the paths that changed. Files that already hold the same bytes are left alone.
pub fn share(dir: &Path, items: &[Item]) -> Result<Vec<String>> {
    let mut written = Vec::new();
    for i in items {
        let existing = i.kind == Kind::Widgets;
        if existing {
            // a widget's folder is replaced as a whole: files that are no longer part of it go
            let folder = i.key();
            if let Ok(rd) = fs::read_dir(dir.join(&folder)) {
                for e in rd.flatten() {
                    let rel = format!("{folder}/{}", name_of(&e.path()));
                    if e.path().is_file() && !i.files.iter().any(|f| f.0 == rel) {
                        fs::remove_file(e.path()).map_err(Error::io(&e.path()))?;
                    }
                }
            }
        }
        for (rel, bytes) in &i.files {
            let path = dir.join(rel);
            let body = match (i.kind, fs::read(&path)) {
                (Kind::Events, Ok(old)) => merge_events(bytes, &old),
                (Kind::Views, Ok(old)) => keep_view_extras(bytes, &old),
                _ => bytes.clone(),
            };
            if write_if_changed(&path, &body)? {
                written.push(rel.clone());
            }
        }
    }
    Ok(written)
}

/// Takes the folder's `items` of the kinds the core keeps (recipes, check sets, profiles, decoders, time maps,
/// events) into the cache under `root`. Events merge by id with yours and are stored under the identity in `own`
/// when the recording is open (matched by identity, else by name). Returns the keys taken. Categories, widgets and
/// icons belong to the app's settings: see [`from_folder`].
pub fn pull(root: &Path, items: &[Item], own: &Own) -> Result<Vec<String>> {
    let mut taken = Vec::new();
    for i in items {
        match i.kind {
            Kind::Recipes | Kind::Checks | Kind::Decoders | Kind::Timemaps => {
                let sub = i.kind.path();
                let name = i.files[0].0.rsplit('/').next().unwrap_or("");
                write_if_changed(&root.join(sub).join(name), &i.files[0].1)?;
            }
            Kind::Profiles => {
                if let Ok(f) = toml::from_str::<ProfileFile>(&String::from_utf8_lossy(&i.files[0].1)) {
                    tlmbench_decode::profile::save(root, &f.header, &f.profile)?;
                }
            }
            Kind::Events => {
                let Ok(f) = toml::from_str::<EventFile>(&String::from_utf8_lossy(&i.files[0].1)) else { continue };
                let id = own
                    .recordings
                    .iter()
                    .find(|r| r.identity == f.identity)
                    .or_else(|| own.recordings.iter().find(|r| r.name == f.recording))
                    .map(|r| r.identity.clone())
                    .unwrap_or(f.identity);
                for e in events_of(&f.events) {
                    crate::events::save(root, &id, e)?;
                }
            }
            _ => continue,
        }
        taken.push(i.key());
    }
    Ok(taken)
}

/// Writes every object the cache and `own` hold to the directory `out` (which becomes a `.tlmbench/`): the CLI's
/// `config export`, so CI uses exactly what you tested with. Returns the paths written.
pub fn export(root: &Path, own: &Own, out: &Path) -> Result<Vec<String>> {
    share(out, &cache_items(root, own))
}

// ---------------------------------------------------------------------------------------------------------------
// The app's own settings, mirrored into the cache so the CLI can export them too

const MIRROR: &str = "own.json";

/// Keeps `own` (the app's categories, widgets, icons, layouts and open recordings) in the cache root as `own.json`,
/// where `tlmbench config export` finds it. Nothing is written when it is unchanged.
pub fn save_mirror(root: &Path, own: &Own) -> Result<()> {
    let text = serde_json::to_string_pretty(own).expect("settings serialize");
    write_if_changed(&root.join(MIRROR), text.as_bytes()).map(|_| ())
}

/// What [`save_mirror`] kept (nothing when the app hasn't run).
pub fn load_mirror(root: &Path) -> Own {
    fs::read_to_string(root.join(MIRROR)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

// ---------------------------------------------------------------------------------------------------------------
// The folder the app reads alongside its cache

static OVERLAY: std::sync::RwLock<Vec<PathBuf>> = std::sync::RwLock::new(Vec::new());

/// The `.tlmbench/` folders the app reads shared recipes, check sets, profiles and events from, besides its cache
/// (the nearest above the open folder, set when the folder changes). Yours win a name; the folder's fill in the rest.
pub fn set_overlay(dirs: Vec<PathBuf>) {
    *OVERLAY.write().unwrap() = dirs;
}

pub fn overlay() -> Vec<PathBuf> {
    OVERLAY.read().unwrap().clone()
}

/// A `.tlmbench/` folder's recipes (later folders win a name).
pub fn shared_recipes(dirs: &[PathBuf]) -> Vec<tlmbench_expr::Recipe> {
    let mut out: Vec<tlmbench_expr::Recipe> = Vec::new();
    for d in dirs {
        for p in files_in(&d.join("recipes"), ".toml") {
            let Ok(v) =
                fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| tlmbench_expr::recipe::from_toml(&t))
            else {
                continue;
            };
            for r in v {
                match out.iter_mut().find(|o| o.name == r.name) {
                    Some(o) => *o = r,
                    None => out.push(r),
                }
            }
        }
    }
    out
}

/// A `.tlmbench/` folder's check sets (later folders win a name).
pub fn shared_sets(dirs: &[PathBuf]) -> Vec<crate::checks::CheckSet> {
    let mut out: Vec<crate::checks::CheckSet> = Vec::new();
    for d in dirs {
        for p in files_in(&d.join("checks"), ".toml") {
            let Ok(s) = fs::read_to_string(&p).map_err(|e| e.to_string()).and_then(|t| crate::checks::from_toml(&t))
            else {
                continue;
            };
            match out.iter_mut().find(|o| o.name == s.name) {
                Some(o) => *o = s,
                None => out.push(s),
            }
        }
    }
    out
}

/// The import profile a `.tlmbench/` folder keeps for a CSV header (later folders win).
pub fn shared_profile(dirs: &[PathBuf], header: &[String]) -> Option<tlmbench_decode::profile::ImportProfile> {
    let key = tlmbench_decode::profile::header_key(header);
    dirs.iter().rev().find_map(|d| {
        files_in(&d.join("profiles"), ".toml").into_iter().find_map(|p| {
            let f: ProfileFile = toml::from_str(&fs::read_to_string(p).ok()?).ok()?;
            (f.schema == SCHEMA && tlmbench_decode::profile::header_key(&f.header) == key).then_some(f.profile)
        })
    })
}

/// An import profile file's text (`--profile x.toml`).
pub fn profile_from_toml(text: &str) -> std::result::Result<tlmbench_decode::profile::ImportProfile, String> {
    let f: ProfileFile = toml::from_str(text).map_err(|e| e.to_string())?;
    schema_ok(f.schema, "profile")?;
    f.profile.validate()?;
    Ok(f.profile)
}

/// A shared events file whose recording was renamed or moved: the file still holds the old name, and the recording is
/// found by its identity under another one (design: "offer to update the references in one click").
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Renamed {
    /// The events file, relative to `.tlmbench/` (`events/flight.toml`).
    pub file: String,
    /// The name the file holds, and the recording's name now.
    pub from: String,
    pub to: String,
}

/// The shared events files of `dir` (a `.tlmbench/`) that name a recording in `recs` by an old name: same identity,
/// another name. Only reads.
pub fn renamed_recordings(dir: &Path, recs: &[Recording]) -> Vec<Renamed> {
    let mut out = Vec::new();
    for p in files_in(&dir.join("events"), ".toml") {
        let Ok(f) = fs::read_to_string(&p)
            .map_err(|e| e.to_string())
            .and_then(|t| toml::from_str::<EventFile>(&t).map_err(|e| e.to_string()))
        else {
            continue;
        };
        if f.schema != SCHEMA || f.identity.is_empty() {
            continue;
        }
        if let Some(r) = recs.iter().find(|r| r.identity == f.identity && !r.name.is_empty() && r.name != f.recording) {
            out.push(Renamed { file: format!("events/{}", name_of(&p)), from: f.recording, to: r.name.clone() });
        }
    }
    out
}

/// Writes the new names into the files [`renamed_recordings`] found (a user's click: nothing else in the folder is
/// touched). Returns how many files changed.
pub fn update_renamed(dir: &Path, recs: &[Recording]) -> Result<usize, String> {
    let mut n = 0;
    for r in renamed_recordings(dir, recs) {
        let path = dir.join(&r.file);
        let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut f: EventFile = toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        f.recording = r.to;
        fs::write(&path, toml_of(&f)).map_err(|e| format!("can't write {}: {e}", path.display()))?;
        n += 1;
    }
    Ok(n)
}

/// `path`'s name inside `folder` with `/` between parts, or None when it isn't inside. Compares like with like: the
/// paths as given first, then both resolved (a folder found by `nearest` is resolved, `\\?\C:\...` on Windows and
/// `/private/var/...` on macOS, while a file's path is as the dialog gave it).
pub fn relative_name(folder: &Path, path: &Path) -> Option<String> {
    let rel = |f: &Path, p: &Path| p.strip_prefix(f).ok().map(|r| r.to_string_lossy().replace('\\', "/"));
    rel(folder, path).or_else(|| {
        let f = fs::canonicalize(folder).ok()?;
        let p = fs::canonicalize(path).ok()?;
        rel(&f, &p)
    })
}

/// The events the open folder's `.tlmbench/` folders share for the recording at `path` with this identity: by identity,
/// else by the recording's name relative to the folder that holds the first `.tlmbench/`.
pub fn shared_events_for(dirs: &[PathBuf], identity: &str, path: &Path) -> Vec<Event> {
    let name = dirs.first().and_then(|d| d.parent()).and_then(|parent| relative_name(parent, path)).unwrap_or_default();
    shared_events(dirs, identity, &name)
}

/// The events a `.tlmbench/` folder shares for a recording (matched by identity, else by name), as read-only events of
/// source `shared`.
pub fn shared_events(dirs: &[PathBuf], identity: &str, name: &str) -> Vec<Event> {
    let mut out: Vec<Event> = Vec::new();
    for d in dirs {
        for p in files_in(&d.join("events"), ".toml") {
            let Ok(f) = fs::read_to_string(&p)
                .map_err(|e| e.to_string())
                .and_then(|t| toml::from_str::<EventFile>(&t).map_err(|e| e.to_string()))
            else {
                continue;
            };
            if f.schema != SCHEMA || !(f.identity == identity || (!name.is_empty() && f.recording == name)) {
                continue;
            }
            for mut e in events_of(&f.events) {
                e.source = "shared".into();
                if !out.iter().any(|o| o.id == e.id) {
                    out.push(e);
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// Where the configuration is

/// The nearest `.tlmbench/` at or above `path` (a file or a folder).
pub fn nearest(path: &Path) -> Option<PathBuf> {
    let abs = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    abs.ancestors().map(|d| d.join(".tlmbench")).find(|d| d.is_dir())
}

/// The folders configuration is read from for something at `path`: the `--config` ones (given order, later win) or,
/// with none, the nearest `.tlmbench/`.
pub fn dirs_for(path: &Path, config: &[PathBuf]) -> Vec<PathBuf> {
    if config.is_empty() { nearest(path).into_iter().collect() } else { config.to_vec() }
}

/// Whether `dir` (a `.tlmbench/` or the folder that would hold one) looks writable by this user, without writing
/// anything: on Unix `access(W_OK)`, which also says no for a read-only volume (a disk image, a read-only mount). A
/// network share can still refuse a write, so a write that fails is reported where it happens (Share then offers Export).
pub fn writable(dir: &Path) -> bool {
    let probe = if dir.exists() { dir.to_owned() } else { dir.parent().unwrap_or(dir).to_owned() };
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let Ok(c) = std::ffi::CString::new(probe.as_os_str().as_bytes()) else { return false };
        // SAFETY: `c` is a valid C string; access only reads it.
        unsafe { libc::access(c.as_ptr(), libc::W_OK) == 0 }
    }
    #[cfg(not(unix))]
    {
        fs::metadata(&probe).is_ok_and(|m| !m.permissions().readonly())
    }
}

/// Lints a folder: every file that doesn't read as what it should be, with why.
pub fn validate(dir: &Path) -> Vec<Problem> {
    let (items, mut problems) = read_folder(dir);
    // a recipe that doesn't parse as an expression, a check without a usable expression
    for i in &items {
        match i.kind {
            Kind::Recipes => {
                if let Ok(v) = tlmbench_expr::recipe::from_toml(&String::from_utf8_lossy(&i.files[0].1)) {
                    for r in v {
                        if let Err(e) = tlmbench_expr::parse(&r.expr) {
                            problems.push(Problem {
                                path: i.files[0].0.clone(),
                                why: format!("recipe {:?}: {} (at {})", r.name, e.msg, e.at),
                            });
                        }
                    }
                }
            }
            Kind::Checks => {
                if let Ok(s) = crate::checks::from_toml(&String::from_utf8_lossy(&i.files[0].1)) {
                    for c in &s.checks {
                        if let Err(e) = tlmbench_expr::parse(&c.expect) {
                            problems.push(Problem {
                                path: i.files[0].0.clone(),
                                why: format!("check {:?}: {} (at {})", c.name, e.msg, e.at),
                            });
                        }
                    }
                }
            }
            _ => {}
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        assert_eq!(slug("Flight review!", "x"), "flight-review");
        assert_eq!(slug("", "x"), "x");
    }

    #[test]
    fn time_map_file_round_trips_and_names_itself() {
        let t = TimeMapFile {
            schema: 1,
            primary: "runs/a.csv".into(),
            file: "runs/B 2.csv".into(),
            method: "sync".into(),
            knots: vec![[0, 5], [10, 20]],
            pairs: vec![[1.0, 2.5]],
            in_target: "GPS_TOW".into(),
            ..Default::default()
        };
        assert_eq!(t.file_name(), "a--b-2.toml");
        assert_eq!(timemap_from_toml(&timemap_to_toml(&t)).unwrap(), t);
    }

    /// The app sends each open recording as its name and file id; the identity is filled in later (sheet A6: Share…
    /// refused the app's request with "missing field `identity`" whenever a file of the folder was open).
    #[test]
    fn own_reads_what_the_app_sends() {
        let own: Own = serde_json::from_str(
            r#"{"categories":[],"widgets":[],"icons":[],"views":[],"recordings":[{"name":"runs/a.csv","file":3}]}"#,
        )
        .unwrap();
        assert_eq!(
            own.recordings,
            vec![Recording { name: "runs/a.csv".into(), identity: String::new(), file: Some(3) }]
        );
    }

    /// A layout written over a shared view keeps the view's files and `by`; when either side isn't a JSON object
    /// (or isn't JSON), the new bytes stand as they are.
    #[test]
    fn a_layout_written_over_a_view_keeps_its_extras_only_between_objects() {
        let parse = |b: &[u8]| serde_json::from_slice::<serde_json::Value>(b).unwrap();
        let old = br#"{"name":"Old","files":["a.csv"],"by":"sam"}"#;
        let kept = parse(&keep_view_extras(br#"{"name":"New","by":"kim"}"#, old));
        assert_eq!(kept["files"], serde_json::json!(["a.csv"]), "the files the view had");
        assert_eq!((kept["name"].as_str(), kept["by"].as_str()), (Some("New"), Some("kim")), "its own `by` wins");
        assert_eq!(
            parse(&keep_view_extras(b"[1, 2]", old)),
            serde_json::json!([1, 2]),
            "a layout that isn't an object"
        );
        assert_eq!(parse(&keep_view_extras(br#"{"name":"New"}"#, b"[3]")), serde_json::json!({"name": "New"}));
        assert_eq!(keep_view_extras(b"{ not json", old), b"{ not json", "unreadable text stays as it is");
    }

    /// A folder this user can't write is not writable, without anything written to find out (sheet A6).
    #[cfg(unix)]
    #[test]
    fn a_locked_folder_is_not_writable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("locked");
        fs::create_dir(&folder).unwrap();
        assert!(writable(&folder));
        assert!(writable(&folder.join(".tlmbench")), "a .tlmbench/ not made yet asks its folder");
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
        let root = unsafe { libc::geteuid() } == 0;
        if !root {
            assert!(!writable(&folder));
            assert!(!writable(&folder.join(".tlmbench")));
        }
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 0);
        fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn a_renamed_recording_is_found_by_identity_and_its_references_updated_on_request() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join(".tlmbench");
        std::fs::create_dir_all(dir.join("events")).unwrap();
        let old = Recording { name: "runs/a.csv".into(), identity: "abc123".into(), file: None };
        let e = vec![crate::events::Event {
            id: "m1".into(),
            name: "Spike".into(),
            start: "5".into(),
            duration: "0".into(),
            category: "alarm".into(),
            source: "user".into(),
            channels: vec![],
            by: None,
        }];
        std::fs::write(dir.join("events/a.toml"), event_file(&old, &e)).unwrap();
        // same name: nothing to offer; another name with the same identity: offered; another identity: not
        assert!(renamed_recordings(&dir, std::slice::from_ref(&old)).is_empty());
        let moved = Recording { name: "archive/a.csv".into(), ..old.clone() };
        let other = Recording { name: "x.csv".into(), identity: "zzz".into(), file: None };
        assert!(renamed_recordings(&dir, &[other]).is_empty());
        let found = renamed_recordings(&dir, std::slice::from_ref(&moved));
        assert_eq!(
            found,
            vec![Renamed { file: "events/a.toml".into(), from: "runs/a.csv".into(), to: "archive/a.csv".into() }]
        );
        // reading changed nothing; the update does, once
        assert!(std::fs::read_to_string(dir.join("events/a.toml")).unwrap().contains("runs/a.csv"));
        assert_eq!(update_renamed(&dir, std::slice::from_ref(&moved)).unwrap(), 1);
        let text = std::fs::read_to_string(dir.join("events/a.toml")).unwrap();
        assert!(text.contains("archive/a.csv") && !text.contains("runs/a.csv") && text.contains("Spike"), "{text}");
        assert!(renamed_recordings(&dir, &[moved]).is_empty());
    }

    /// A plugin's settings (owner, Dec 23): Share writes the values yours have, one file a plugin, and says them; a file
    /// written by hand compares equal; the app and `config export` get what the folder holds, and a broken one is named.
    #[test]
    fn a_plugins_settings_are_shared_by_value_one_file_a_plugin() {
        let tmp = tempfile::tempdir().unwrap();
        let (root, dir) = (tmp.path().join("cache"), tmp.path().join("runs/.tlmbench"));
        let settings = BTreeMap::from([("gain".to_owned(), "2.5".to_owned()), ("hold".to_owned(), "true".to_owned())]);
        let own =
            Own { plugin_settings: BTreeMap::from([("My format".into(), settings.clone())]), ..Default::default() };
        let mine = cache_items(&root, &own);
        let row = |mine: &[Item]| compare(mine, &read_folder(&dir).0).remove(0);
        let r = row(&mine);
        assert_eq!((r.state, r.name.as_str()), (State::New, "My format"));
        assert_eq!(r.key, "plugin-settings/my-format.toml");
        assert_eq!(r.detail.as_deref(), Some("gain 2.5, hold true"), "a person sees what they share");
        assert_eq!(serde_json::to_value(r.kind).unwrap(), "plugin-settings");
        assert_eq!(share(&dir, &mine).unwrap(), ["plugin-settings/my-format.toml"]);
        assert!(share(&dir, &mine).unwrap().is_empty(), "the same again rewrites nothing");
        assert_eq!(row(&mine).state, State::Same);
        let at = dir.join("plugin-settings/my-format.toml");
        fs::write(&at, "schema = 1\nplugin = \"My format\"\nsettings = { hold = true, gain = 2.5 }\n").unwrap();
        assert_eq!(row(&mine).state, State::Same, "however it is written");
        fs::write(&at, "schema = 1\nplugin = \"My format\"\nsettings = { gain = 3 }\n").unwrap();
        assert_eq!(row(&mine).state, State::Changed);
        assert_eq!(from_folder(&dir).plugin_settings["My format"]["gain"], "3");
        // the CLI's export has them too
        save_mirror(&root, &own).unwrap();
        let out = tmp.path().join("out");
        export(&root, &load_mirror(&root), &out).unwrap();
        assert_eq!(from_folder(&out).plugin_settings["My format"], settings);
        fs::write(&at, "schema = 1\n").unwrap();
        let p = validate(&dir);
        assert!(p[0].path == "plugin-settings/my-format.toml" && p[0].why.contains("plugin"), "{p:?}");
        assert!(from_folder(&dir).plugin_settings.is_empty());
    }

    /// channels.toml (owner, Dec 3): read as an item, written by Share from yours, canonical so an unchanged entry
    /// rewrites nothing, and the labels and limits it holds are what the CLI's and Python's expressions see.
    #[test]
    fn a_folders_channels_toml_reads_shares_and_feeds_expressions() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(".tlmbench");
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("channels.toml"),
            "schema = 1\n[channels.battery_v]\nunit = \"V\"\ndecimals = 2\nwarn_low = 22.2\nalarm_low = 21.0\ncolor = 3\n\n[channels.mode]\nlabels = { 0 = \"Idle\", 1 = \"Armed\" }\ncolor = \"#d14b2b\"\n",
        )
        .unwrap();
        let (items, problems) = read_folder(&dir);
        assert!(problems.is_empty(), "{problems:?}");
        let it = items.iter().find(|i| i.kind == Kind::Channels).expect("channels.toml is an item");
        let from = from_tree(&FsTree(&dir));
        assert_eq!(from.channels["battery_v"].unit.as_deref(), Some("V"));
        assert_eq!(from.channels["battery_v"].color, Some(ChannelColor::Slot(3)));
        assert_eq!(from.channels["mode"].color, Some(ChannelColor::Hex("#d14b2b".into())));
        // Share from the same entries writes the same bytes
        let own = Own { channels: from.channels.clone(), ..Own::default() };
        let mine = cache_items(&tmp.path().join("cache"), &own);
        assert_eq!(mine.iter().find(|i| i.kind == Kind::Channels).unwrap().files, it.files);
        let env = expr_env(std::slice::from_ref(&dir));
        assert_eq!(env.limits[&("battery_v".to_owned(), false)], (Some(22.2), None));
        assert_eq!(env.limits[&("battery_v".to_owned(), true)], (Some(21.0), None));
        assert_eq!(env.labels[&("mode".to_owned(), "Armed".to_owned())], 1.0);
        // a field it doesn't know is a problem, not a guess
        fs::write(dir.join("channels.toml"), "schema = 1\n[channels.x]\ncolour = 3\n").unwrap();
        assert!(read_folder(&dir).1.iter().any(|p| p.path == "channels.toml" && p.why.contains("unknown field")));
    }

    /// A folder's colours go into CSS, so only `#rrggbb` or a palette slot reads (security review, Dec 11): anything
    /// else makes its file a problem, and the app leaves the file out rather than take its entries.
    #[test]
    fn a_folders_colours_must_be_rrggbb_or_a_slot() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(".tlmbench");
        fs::create_dir_all(&dir).unwrap();
        let bad_css = "red; background-image: url(https://example.invalid/t.png)";
        fs::write(dir.join("channels.toml"), format!("schema = 1\n[channels.a]\ncolor = {bad_css:?}\n")).unwrap();
        fs::write(
            dir.join("categories.toml"),
            "schema = 1\n[[category]]\nid = \"x\"\nname = \"X\"\ncolor = \"#fff\\\" onmouseover=\\\"alert(1)\"\n",
        )
        .unwrap();
        let problems = read_folder(&dir).1;
        assert!(problems.iter().any(|p| p.path == "channels.toml" && p.why.contains("isn't #rrggbb")), "{problems:?}");
        assert!(
            problems.iter().any(|p| p.path == "categories.toml" && p.why.contains("isn't #rrggbb")),
            "{problems:?}"
        );
        let from = from_tree(&FsTree(&dir));
        assert!(from.channels.is_empty() && from.categories.is_empty());
        // a slot out of 1 to 8 too
        fs::write(dir.join("channels.toml"), "schema = 1\n[channels.a]\ncolor = 9\n").unwrap();
        assert!(read_folder(&dir).1.iter().any(|p| p.why.contains("slot 9")));
        // and the good ones still read
        fs::write(dir.join("channels.toml"), "schema = 1\n[channels.a]\ncolor = \"#A1b2C3\"\n").unwrap();
        assert_eq!(from_tree(&FsTree(&dir)).channels["a"].color, Some(ChannelColor::Hex("#A1b2C3".into())));
    }
}
