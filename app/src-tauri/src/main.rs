//! TelemetryBench desktop app: the core runs in this process, and the web UI asks it for viewport reductions over
//! Tauri IPC, which return the binary wire format (`tlmbench_core::wire`) as raw bytes: one batch per request, for
//! every pane and the overview.
//!
//! Recordings open through the store (`tlmbench_store`): read-only, with their pyramid and gap index built in the
//! background into the shared cache root, never beside the data. While a build runs, views are exact from the
//! summarized part and the UI hatches the rest; its progress streams over a channel.
//!
//! `tlmbench-app <file>` opens a file at launch. `TLMBENCH_GATE=<file>` runs the Phase 1 gate and
//! `TLMBENCH_GATE4=<manifest>` the Phase 4 format matrix in the app (`just gate4 app`).
//! `TLMBENCH_GATE2=<file>` the Phase 2 gate (`just gate`, `just gate2`): a scripted run, then the report on stdout
//! and exit code 0 (pass) or 1.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::async_runtime::spawn_blocking;
use tauri::ipc::{Channel, Response};
use tauri::{AppHandle, Emitter, Manager, State};
use tlmbench_core::gaps::DEFAULT_FACTOR;
use tlmbench_core::m4::{self, Trace};
use tlmbench_core::summary;
use tlmbench_core::table::{self, Col, Filter, SortKey};
use tlmbench_core::timemap::TimeMap;
use tlmbench_core::{RecordingInfo, Viewport, wire};
use tlmbench_decode::profile::ImportProfile;
use tlmbench_store::group::Group;
use tlmbench_store::{Opened as StoreOpened, Precision, Request, Status, Store};

/// Open files, by id, and live sources (each a file that grows). Each window keeps its own view; files are shared.
struct Files {
    store: Store,
    next: AtomicU32,
    /// Which windows use each open file, group or live source (by id): closing in one window releases only its hold.
    holds: Holds,
    /// What a window made by moving a tab opens with, by the window's label (taken once, by that window).
    handoffs: Mutex<HashMap<String, serde_json::Value>>,
    /// The number the next window's label takes (`win-2`, `win-3`, …).
    next_window: AtomicU32,
    open: Mutex<HashMap<u32, Arc<StoreOpened>>>,
    /// A file with derived channels shows them joined to its recording: the recording alone, to join again when the
    /// recipes change.
    bases: Mutex<HashMap<u32, Arc<StoreOpened>>>,
    live: Mutex<HashMap<u32, Arc<LiveEntry>>>,
    /// A tab's several files on one timeline, by the id the tab shows (the members stay open under their own ids).
    groups: Mutex<HashMap<u32, Arc<Group>>>,
    /// Sorted and filtered row lists, by query token (the latest per table; see `table_query`).
    queries: Mutex<HashMap<u32, Arc<RowQuery>>>,
    /// Running queries' cancel flags, by token.
    cancels: Mutex<HashMap<u32, Arc<AtomicBool>>>,
    /// The plugins found in the plugins folders and which native ones are on.
    plugins: Arc<plugins::State>,
    /// What each set's checks found so far on a live source, by source and set: the next run looks only at what is new
    /// (S5.3-06).
    live_checks: Arc<Mutex<HashMap<(u32, String), tlmbench_store::checks::LiveSet>>>,
}

/// Windows holding each id. An id nobody holds is closed at once.
#[derive(Default)]
struct Holds(Mutex<HashMap<u32, std::collections::BTreeSet<String>>>);

impl Holds {
    fn add(&self, id: u32, window: &str) {
        self.0.lock().unwrap().entry(id).or_default().insert(window.to_string());
    }

    /// Drops the window's hold; true when nobody holds the id any more (it is to be closed).
    fn release(&self, id: u32, window: &str) -> bool {
        let mut m = self.0.lock().unwrap();
        let Some(set) = m.get_mut(&id) else { return true };
        set.remove(window);
        if set.is_empty() {
            m.remove(&id);
            true
        } else {
            false
        }
    }

    /// Every id the window holds.
    fn of(&self, window: &str) -> Vec<u32> {
        self.0.lock().unwrap().iter().filter(|(_, w)| w.contains(window)).map(|(i, _)| *i).collect()
    }

    /// The other windows holding the id.
    fn others(&self, id: u32, window: &str) -> Vec<String> {
        self.0
            .lock()
            .unwrap()
            .get(&id)
            .map(|s| s.iter().filter(|w| *w != window).cloned().collect())
            .unwrap_or_default()
    }
}

impl Files {
    /// The group a tab shows, if it has several files.
    fn group(&self, id: u32) -> Option<Arc<Group>> {
        let g = self.groups.lock().unwrap().get(&id).cloned()?;
        // a live source's recording is a new snapshot after every refresh: the group is made again from the newest ones
        // (same files, same maps), so a tab of live sources grows with them
        let live = self.live.lock().unwrap();
        if !g.file_ids().iter().any(|i| live.contains_key(i)) {
            return Some(g);
        }
        drop(live);
        let parts: Option<Vec<_>> =
            g.files().into_iter().zip(g.file_ids()).map(|((_, m), &i)| self.get(i).ok().map(|o| (o, m))).collect();
        let fresh = Arc::new(Group::new(parts?, g.file_ids().to_vec()));
        self.groups.lock().unwrap().insert(id, fresh.clone());
        Some(fresh)
    }

    /// The file as opened (before derived channels join it), or a live source's as of its last refresh: what events
    /// and checks are kept against.
    fn base(&self, id: u32) -> Result<Arc<StoreOpened>, String> {
        if let Some(o) = self.bases.lock().unwrap().get(&id) {
            return Ok(o.clone());
        }
        // a tab of several files: events and checks are kept against its primary (looked up with the groups let go: a
        // live primary asks for them again)
        let group = self.groups.lock().unwrap().get(&id).cloned();
        if let Some(g) = group {
            return self.base(g.file_ids()[0]);
        }
        // a live source's events are kept against the recording itself, not its derived channels' join
        let live = self.live.lock().unwrap().get(&id).cloned();
        live.map(|l| l.follow.read().unwrap().opened()).ok_or_else(|| "that file is not open".into())
    }

    /// The file's recording, or a live source's as of its last refresh.
    fn get(&self, id: u32) -> Result<Arc<StoreOpened>, String> {
        if let Some(o) = self.open.lock().unwrap().get(&id) {
            return Ok(o.clone());
        }
        // commands that don't know several files act on the primary's
        if let Some(g) = self.group(id) {
            return Ok(g.primary().clone());
        }
        let live = self.live.lock().unwrap().get(&id).cloned();
        live.map(|l| l.opened()).ok_or_else(|| "that file is not open".into())
    }
}

/// A live source: recorded into a session (tlmbench_live) and followed as its file grows (Store::open_live).
struct LiveEntry {
    source: Mutex<Option<tlmbench_live::Source>>,
    /// The source's newest part, followed (a tailed file's rotation starts a new one).
    follow: RwLock<Arc<tlmbench_store::Live>>,
    /// Recipes computed over it as it grows, joined to it (set by `derive_apply`).
    derived: RwLock<Option<Arc<tlmbench_store::LiveDerived>>>,
    part: AtomicUsize,
    session: std::path::PathBuf,
    /// What the Sources panel calls it.
    name: String,
    /// The session it records into (shared by the sources added to it) and its place there.
    recording: Arc<Mutex<tlmbench_live::Session>>,
    slot: usize,
    /// How many recording files `session.json` lists for it (a reconnect or a rotation adds a part).
    noted: AtomicUsize,
    /// Whether the session is kept: one that isn't recorded lives in the cache and goes with its last source.
    keep: bool,
    /// The last health while the source ran (kept once it stops).
    last: Mutex<tlmbench_live::Health>,
    closed: AtomicBool,
    /// A raw stream's decoded records, followed by `follow`: kept until the entry goes (last, so after `follow`).
    _scratch: Option<Arc<tlmbench_live::raw::Scratch>>,
}

impl LiveEntry {
    /// The recording with its derived channels (if it has some), as of the last refresh.
    fn opened(&self) -> Arc<StoreOpened> {
        match self.derived.read().unwrap().as_ref() {
            Some(d) => d.opened(),
            None => self.follow.read().unwrap().opened(),
        }
    }

    fn health(&self) -> tlmbench_live::Health {
        let g = self.source.lock().unwrap();
        match g.as_ref() {
            Some(s) => {
                let h = s.health();
                *self.last.lock().unwrap() = h.clone();
                h
            }
            None => self.last.lock().unwrap().clone(),
        }
    }
}

#[derive(Serialize)]
struct Opened {
    id: u32,
    info: RecordingInfo,
    /// First and last sample times as decimal strings: JSON numbers lose i64 nanoseconds past 2^53.
    range: Option<(String, String)>,
    status: Status,
    /// The derived channels among `info.channels` (they come after the recording's own).
    derived: Vec<DerivedInfo>,
    /// Recipes asked for that don't apply to this file, and why.
    skipped: Vec<Skipped>,
    /// Channels with samples called missing (see `Adjust`): how many, and for how long.
    missing: Vec<Missing>,
    /// The import profile the file was read with (given, else the saved one), for what it carries besides the decode:
    /// check sets, recipes, a starter layout and the channel prefix rule.
    #[serde(skip_serializing_if = "Option::is_none")]
    profile: Option<ImportProfile>,
    /// Channels (by name) whose changes are events from the file: the profile's event columns and the descriptor's
    /// `events`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    event_channels: Vec<String>,
}

/// How much of a channel is missing.
#[derive(Serialize)]
struct Missing {
    channel: usize,
    count: usize,
    /// Nanoseconds the missing samples stand for (each lasts until the next sample).
    ns: i64,
}

/// Missing samples of `rec`'s channels in samples `a..b`, for those with any.
fn missing_in(
    rec: &dyn tlmbench_core::Recording,
    channels: impl Iterator<Item = usize>,
    a: usize,
    b: usize,
) -> Vec<Missing> {
    let n = rec.info().samples;
    channels
        .filter_map(|channel| {
            let mask = rec.missing_mask(channel);
            let (mut count, mut ns) = (0usize, 0i64);
            for r in mask.runs() {
                let (s, e) = (r.start.max(a), r.end.min(b));
                if s >= e {
                    continue;
                }
                count += e - s;
                let end = if e < n { rec.time_at(e) } else { rec.time_at(n - 1) };
                ns += end - rec.time_at(s);
            }
            (count > 0).then_some(Missing { channel, count, ns })
        })
        .collect()
}

/// Every channel's missing samples over the whole recording.
fn missing_all(rec: &dyn tlmbench_core::Recording) -> Vec<Missing> {
    missing_in(rec, 0..rec.info().channels.len(), 0, rec.info().samples)
}

/// One channel's adjustments from the app's settings (see `tlmbench_store::Adjust`).
#[derive(Deserialize)]
struct AdjustIn {
    channel: String,
    scale: Option<f64>,
    offset: Option<f64>,
    values: Option<Vec<f64>>,
    lo: Option<f64>,
    hi: Option<f64>,
    when: Option<String>,
}

fn adjusts(a: Option<Vec<AdjustIn>>) -> Vec<(String, tlmbench_store::Adjust)> {
    a.unwrap_or_default()
        .into_iter()
        .map(|a| {
            (
                a.channel,
                tlmbench_store::Adjust {
                    scale: a.scale.unwrap_or(1.0),
                    offset: a.offset.unwrap_or(0.0),
                    values: a.values.unwrap_or_default(),
                    lo: a.lo,
                    hi: a.hi,
                    when: a.when.filter(|w| !w.trim().is_empty()),
                },
            )
        })
        .collect()
}

/// A derived channel: where it is in the channel list, and the recipe it comes from.
#[derive(Serialize)]
struct DerivedInfo {
    channel: usize,
    name: String,
    expr: String,
    automatic: bool,
}

#[derive(Serialize)]
struct Skipped {
    name: String,
    why: String,
}

/// What a file shows once its recipes are applied: the recording (joined with its derived channels), the channels
/// derived, and the attached recipes that didn't apply.
type Shown = (Arc<StoreOpened>, Vec<DerivedInfo>, Vec<Skipped>);

/// `base` with the library's recipes that apply to it (those named in `attached`, in that order, then the automatic
/// ones) as channels after its own: what the file shows, the channels derived, and the attached recipes that didn't apply.
fn with_derived(
    store: &Store,
    base: &Arc<StoreOpened>,
    attached: &[String],
    exclude: &[String],
    foreign: &[tlmbench_store::Foreign],
) -> Result<Shown, String> {
    let (recipes, mut skipped) = pick_recipes(store, attached, exclude);
    if recipes.is_empty() {
        return Ok((base.clone(), Vec::new(), skipped));
    }
    let d = store.open_derived_cross(base, &recipes, foreign).map_err(|e| e.to_string())?;
    // an automatic recipe that needs channels the file lacks just doesn't apply; one the user attached is reported
    skipped.extend(
        d.skipped
            .iter()
            .filter(|(n, _)| attached.contains(n))
            .map(|(n, e)| Skipped { name: n.clone(), why: e.msg.clone() }),
    );
    let Some(opened) = d.opened else { return Ok((base.clone(), Vec::new(), skipped)) };
    let first = base.recording().info().channels.len();
    let derived = derived_infos(&recipes, &d.names, first);
    let joined = store.join(base.clone(), Arc::new(opened)).map_err(|e| e.to_string())?;
    Ok((Arc::new(joined), derived, skipped))
}

fn derived_infos(recipes: &[tlmbench_expr::Recipe], names: &[String], first: usize) -> Vec<DerivedInfo> {
    names
        .iter()
        .enumerate()
        .map(|(k, name)| {
            let r = recipes.iter().find(|r| &r.name == name).expect("computed from a recipe in the list");
            DerivedInfo { channel: first + k, name: name.clone(), expr: r.expr.clone(), automatic: r.automatic }
        })
        .collect()
}

/// The library's recipes a file gets: those named in `attached` in that order, then the automatic ones not excluded;
/// and the attached names that aren't in the library.
fn pick_recipes(store: &Store, attached: &[String], exclude: &[String]) -> (Vec<tlmbench_expr::Recipe>, Vec<Skipped>) {
    let lib = tlmbench_store::Library::new(store.root());
    // the attached ones in the order given (so a channel keeps its number when others come and go), then the
    // automatic ones that weren't named, by name
    let all = lib.list();
    let mut recipes: Vec<tlmbench_expr::Recipe> = Vec::new();
    for n in attached {
        if let Some(r) = all.iter().find(|r| &r.name == n).filter(|r| !recipes.iter().any(|x| x.name == r.name)) {
            recipes.push(r.clone());
        }
    }
    let rest: Vec<_> = all
        .into_iter()
        .filter(|r| r.automatic && !exclude.contains(&r.name) && !recipes.iter().any(|x| x.name == r.name))
        .collect();
    recipes.extend(rest);
    let skipped: Vec<Skipped> = attached
        .iter()
        .filter(|n| !recipes.iter().any(|r| &r.name == *n))
        .map(|n| Skipped { name: n.clone(), why: "There is no recipe with that name".into() })
        .collect();
    (recipes, skipped)
}

/// Builds `o`'s pyramid in the background, reporting progress (the part of `open` shared with applying recipes).
fn build_in_background(o: Arc<StoreOpened>, progress: Channel<Progress>) {
    std::thread::spawn(move || {
        let rec = o.recording();
        let send = |done: u64, total: u64, error: Option<String>| {
            let built_until = done.checked_sub(1).map(|i| rec.time_at(i as usize).to_string());
            let _ = progress.send(Progress { done, total, built_until, error });
        };
        if let Err(e) = o.build(&mut |done, total| send(done, total, None)) {
            send(0, rec.info().samples as u64, Some(e.to_string()));
        }
    });
}

/// Build progress, streamed while the pyramid is built.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Progress {
    done: u64,
    total: u64,
    /// Samples up to this time (a decimal string) are summarized.
    built_until: Option<String>,
    error: Option<String>,
}

fn parse_time(s: &str) -> Result<i64, String> {
    s.parse::<i64>().map_err(|e| format!("time {s:?}: {e}"))
}

/// The saved import profile for a CSV file's header, if there is exactly one (the app applies it on every open).
/// The saved profile for a header, yours first, else the one the folder's `.tlmbench/profiles/` shares.
fn find_profile(root: &Path, header: &[String]) -> tlmbench_decode::profile::Found {
    let mut found = tlmbench_decode::profile::find(root, header);
    if found.exact.is_none() {
        found.exact = tlmbench_store::config::shared_profile(&tlmbench_store::config::overlay(), header);
    }
    found
}

fn saved_profile(root: &Path, path: &Path) -> Option<ImportProfile> {
    let i = tlmbench_decode::inspect_for_import(path)?.ok()?;
    let header: Vec<String> = i.columns.into_iter().map(|c| c.source).collect();
    find_profile(root, &header).exact
}

/// What the import dialog needs about one file: its columns and first rows as the core reads them, and the saved
/// profile for its header (exact: applied without asking; near: offered).
#[derive(Serialize)]
struct Inspected {
    path: String,
    inspection: Option<tlmbench_decode::csv::Inspection>,
    error: Option<String>,
    found: tlmbench_decode::profile::Found,
}

#[tauri::command]
async fn import_inspect(paths: Vec<String>, files: State<'_, Files>) -> Result<Vec<Inspected>, String> {
    let root = files.store.root().to_owned();
    spawn_blocking(move || {
        paths
            .into_iter()
            .map(|path| {
                let Some(inspected) = tlmbench_decode::inspect_for_import(Path::new(&path)) else {
                    let error = Some("not a CSV, TSV, TXT, HDF5 or MAT file".to_owned());
                    return Inspected { path, inspection: None, error, found: Default::default() };
                };
                match inspected {
                    Ok(i) => {
                        let header: Vec<String> = i.columns.iter().map(|c| c.source.clone()).collect();
                        let found = find_profile(&root, &header);
                        Inspected { path, inspection: Some(i), error: None, found }
                    }
                    Err(e) => {
                        Inspected { path, inspection: None, error: Some(e.to_string()), found: Default::default() }
                    }
                }
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

/// Keeps an import profile for a header in the app cache (`header` as the core names the columns).
#[tauri::command]
async fn profile_save(header: Vec<String>, profile: ImportProfile, files: State<'_, Files>) -> Result<(), String> {
    profile.validate()?;
    let root = files.store.root().to_owned();
    spawn_blocking(move || tlmbench_decode::profile::save(&root, &header, &profile).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

/// Settings › Import profiles: every profile the app cache holds, by its header (owner decision 1).
#[tauri::command]
async fn profile_list(files: State<'_, Files>) -> Result<Vec<tlmbench_decode::profile::SavedProfile>, String> {
    let root = files.store.root().to_owned();
    spawn_blocking(move || tlmbench_decode::profile::list(&root)).await.map_err(|e| e.to_string())
}

/// Forgets the import profile for one header: the import dialog comes back for files with it.
#[tauri::command]
async fn profile_delete(header: Vec<String>, files: State<'_, Files>) -> Result<(), String> {
    let root = files.store.root().to_owned();
    spawn_blocking(move || tlmbench_decode::profile::remove(&root, &header)).await.map_err(|e| e.to_string())
}

/// The packet types of the descriptor that names `path` (each opens as its own recording); none when the file has no
/// packet types.
#[tauri::command]
async fn packet_parts(path: String, files: State<'_, Files>) -> Result<Vec<String>, String> {
    let root = files.store.root().to_owned();
    spawn_blocking(move || {
        let Some(found) = tlmbench_decode::descriptor::discover(Path::new(&path), &root) else { return Vec::new() };
        let d = tlmbench_decode::descriptor::Descriptor::load(&found).ok();
        d.map(|d| d.packet_types.into_iter().map(|t| t.name).collect()).unwrap_or_default()
    })
    .await
    .map_err(|e| e.to_string())
}

/// Opens a file with the recipes and adjustments it should have (one IPC argument each, as the UI sends them).
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn open<R: tauri::Runtime>(
    path: String,
    profile: Option<ImportProfile>,
    part: Option<String>,
    recipes: Option<Vec<String>>,
    exclude: Option<Vec<String>>,
    adjust: Option<Vec<AdjustIn>>,
    progress: Channel<Progress>,
    window: tauri::Window<R>,
    files: State<'_, Files>,
) -> Result<Opened, String> {
    let store = files.store.clone();
    let adjust = adjusts(adjust);
    let mut attached = recipes.unwrap_or_default();
    let exclude = exclude.unwrap_or_default();
    let (base, shown, derived, skipped, profile) = spawn_blocking(move || -> Result<_, String> {
        let profile = profile.or_else(|| saved_profile(store.root(), Path::new(&path)));
        // the recipes a profile picks apply to its files, as if attached to each (a file can still turn one off)
        for r in profile.iter().flat_map(|p| &p.recipes) {
            if !attached.contains(r) && !exclude.contains(r) {
                attached.push(r.clone());
            }
        }
        let base = store
            .clone()
            .with_profile(profile.clone())
            .with_adjust(adjust)
            .open_part(Path::new(&path), None, part.as_deref())
            .map_err(|e| e.to_string())?;
        let base = Arc::new(base);
        let (shown, derived, skipped) = with_derived(&store, &base, &attached, &exclude, &[])?;
        Ok((base, shown, derived, skipped, profile))
    })
    .await
    .map_err(|e| e.to_string())??;
    let id = files.next.fetch_add(1, Ordering::Relaxed) + 1;
    let info = shown.recording().info().clone();
    let event_channels = event_channels_of(&files.store, &info, profile.as_ref());
    let range = info.t_first.zip(info.t_last).map(|(a, b)| (a.to_string(), b.to_string()));
    let status = shown.status();
    files.holds.add(id, window.label());
    files.open.lock().unwrap().insert(id, shown.clone());
    files.bases.lock().unwrap().insert(id, base);
    if status != Status::Built {
        build_in_background(shown.clone(), progress);
    }
    let missing = missing_all(shown.recording());
    Ok(Opened { id, info, range, status, derived, skipped, missing, profile, event_channels })
}

/// The channels (by name) a file's profile or descriptor marks as events.
fn event_channels_of(store: &Store, info: &RecordingInfo, profile: Option<&ImportProfile>) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    if let Some(p) = profile {
        // a column's channel is named as its choice says, else as the header does
        for src in &p.event_columns {
            names.push(p.column(src).and_then(|c| c.name.clone()).unwrap_or_else(|| src.clone()));
        }
    }
    if let (Some(dir), Some(file)) = (info.path.parent(), info.path.file_name().and_then(|n| n.to_str())) {
        for k in tlmbench_decode::descriptor::known(dir, store.root()) {
            if k.descriptor.files.iter().any(|p| tlmbench_decode::descriptor::name_matches(p, file)) {
                names.extend(k.descriptor.events.iter().cloned());
                break;
            }
        }
    }
    names.retain(|n| info.channels.iter().any(|c| &c.name == n));
    names.dedup();
    names
}

/// The events a file's marked channels make (one at each change), by channel name: read-only, source `file`.
#[tauri::command]
async fn file_events(
    file: u32,
    channels: Vec<String>,
    files: State<'_, Files>,
) -> Result<Vec<tlmbench_store::events::Event>, String> {
    let base = files.base(file)?;
    spawn_blocking(move || {
        let rec = base.recording();
        let idx: Vec<usize> =
            channels.iter().filter_map(|n| rec.info().channels.iter().position(|c| &c.name == n)).collect();
        tlmbench_store::events::from_channels(rec, &idx)
    })
    .await
    .map_err(|e| e.to_string())
}

/// One file of a tab with several, as asked for.
#[derive(Deserialize)]
struct MemberIn {
    file: u32,
    /// `(t_file, t_shared)` in nanoseconds as decimal strings; none is the identity.
    knots: Vec<(String, String)>,
}

/// One file of a group as it is now.
#[derive(Serialize)]
struct SlotOut {
    file: u32,
    /// The file's first channel in the group's numbering, and how many it has.
    first: usize,
    count: usize,
    knots: Vec<(String, String)>,
    /// The file's own first and last times.
    own: Option<(String, String)>,
}

/// A tab's files on one timeline.
#[derive(Serialize)]
struct GroupOpened {
    id: u32,
    info: RecordingInfo,
    range: Option<(String, String)>,
    status: Status,
    slots: Vec<SlotOut>,
}

fn knots_in(k: &[(String, String)]) -> Result<TimeMap, String> {
    let v: Result<Vec<(i64, i64)>, String> = k.iter().map(|(a, b)| Ok((parse_time(a)?, parse_time(b)?))).collect();
    TimeMap::new(v?).map_err(|e| e.to_string())
}

fn knots_out(m: &TimeMap) -> Vec<(String, String)> {
    m.knots.iter().map(|&(a, b)| (a.to_string(), b.to_string())).collect()
}

fn group_out(id: u32, g: &Group) -> GroupOpened {
    let mut info = g.info().clone();
    let (a, b) = g.bounds_now();
    (info.t_first, info.t_last) = (a, b);
    GroupOpened {
        id,
        range: a.zip(b).map(|(a, b)| (a.to_string(), b.to_string())),
        status: g.status(),
        slots: g
            .slots()
            .iter()
            .enumerate()
            .map(|(i, s)| {
                let own = s.opened.recording().info();
                let _ = i;
                SlotOut {
                    file: g.file_ids()[i],
                    first: s.first,
                    count: s.count,
                    knots: knots_out(&s.map()),
                    own: own.t_first.zip(own.t_last).map(|(a, b)| (a.to_string(), b.to_string())),
                }
            })
            .collect(),
        info,
    }
}

/// Puts the files in `members` (the first is the primary) on one timeline, as the tab's file: the group with `group`'s
/// id when it is given (the same id, so the tab's panes stay), else a new one. The members stay open under their own
/// ids. Channels are numbered slot after slot.
#[tauri::command]
async fn group_set<R: tauri::Runtime>(
    group: Option<u32>,
    members: Vec<MemberIn>,
    progress: Channel<Progress>,
    window: tauri::Window<R>,
    files: State<'_, Files>,
) -> Result<GroupOpened, String> {
    if members.is_empty() {
        return Err("A tab needs a file".into());
    }
    let mut parts = Vec::new();
    let mut ids = Vec::new();
    for m in &members {
        let o = files.get(m.file).map_err(|_| "that file is not open".to_string())?;
        parts.push((o, knots_in(&m.knots)?));
        ids.push(m.file);
    }
    let g = Arc::new(Group::new(parts, ids));
    let id = group.unwrap_or_else(|| files.next.fetch_add(1, Ordering::Relaxed) + 1);
    // the files it held stay open (and building): only closing one stops its build
    files.holds.add(id, window.label());
    files.groups.lock().unwrap().insert(id, g.clone());
    let out = group_out(id, &g);
    if out.status != Status::Built {
        let g = g.clone();
        std::thread::spawn(move || {
            let send = |done: u64, total: u64, error: Option<String>| {
                let _ = progress.send(Progress { done, total, built_until: None, error });
            };
            if let Err(e) = g.build(&mut |d, t| send(d, t, None)) {
                send(0, 0, Some(e.to_string()));
            }
        });
    }
    Ok(out)
}

/// The tab's files as they are now: a tab of live sources grows with them.
#[tauri::command]
fn group_state(group: u32, files: State<'_, Files>) -> Result<GroupOpened, String> {
    let g = files.group(group).ok_or("that tab has one file")?;
    Ok(group_out(group, &g))
}

/// Replaces one file's time map in a group (a nudge, a method's result): nothing is rebuilt.
#[tauri::command]
fn group_map(
    group: u32,
    slot: usize,
    knots: Vec<(String, String)>,
    files: State<'_, Files>,
) -> Result<GroupOpened, String> {
    let g = files.group(group).ok_or("that tab has one file")?;
    if slot >= g.slots().len() {
        return Err("no such file in this tab".into());
    }
    g.set_map(slot, knots_in(&knots)?);
    Ok(group_out(group, &g))
}

/// What an alignment method finds for one file of a group against the primary, without applying it: the map, how far
/// each matched point is from it, a quality in 0..1 and a note.
#[tauri::command]
async fn align_estimate(
    group: u32,
    slot: usize,
    method: tlmbench_store::align::Method,
    files: State<'_, Files>,
) -> Result<AlignOut, String> {
    let g = files.group(group).ok_or("that tab has one file")?;
    let root = files.store.root().to_owned();
    if slot == 0 || slot >= g.slots().len() {
        return Err("the primary file is what the others line up with".into());
    }
    spawn_blocking(move || {
        let (r, t) = (&g.slots()[0], &g.slots()[slot]);
        let a = tlmbench_store::align::estimate(&root, &r.opened, &r.map(), &t.opened, &method)
            .map_err(|e| e.to_string())?;
        Ok(AlignOut {
            knots: knots_out(&a.map),
            residuals: a.residuals.iter().map(|&(t, r)| (t.to_string(), r)).collect(),
            quality: a.quality,
            note: a.note,
            channel: a.channel,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[derive(Serialize)]
struct AlignOut {
    knots: Vec<(String, String)>,
    residuals: Vec<(String, f64)>,
    quality: f64,
    note: Option<String>,
    channel: Option<String>,
}

/// Changes which recipes an open file shows (the automatic ones, and these): the same file id, with its channels
/// recomputed. The recording's own channels keep their numbers; derived ones come after.
#[tauri::command]
async fn derive_apply(
    file: u32,
    recipes: Vec<String>,
    exclude: Vec<String>,
    // the tab's group, when the file is the primary of several: recipes may read the other files' channels
    group: Option<u32>,
    // each file's short name in slot order, so `"MS Close"` names file 2's Close as `"Close·2"` does
    prefixes: Option<Vec<String>>,
    progress: Channel<Progress>,
    files: State<'_, Files>,
) -> Result<Opened, String> {
    // a live source: the recipes follow it as it grows
    let live = files.live.lock().unwrap().get(&file).cloned();
    if let Some(l) = live {
        let store = files.store.clone();
        return spawn_blocking(move || -> Result<Opened, String> {
            let (recipes, mut skipped) = pick_recipes(&store, &recipes, &exclude);
            let base = l.follow.read().unwrap().clone();
            let first = base.opened().recording().info().channels.len();
            let mut derived = Vec::new();
            *l.derived.write().unwrap() = None;
            if !recipes.is_empty() {
                let d = store.open_live_derived(base, &recipes).map_err(|e| e.to_string())?;
                skipped.extend(d.skipped.iter().map(|(n, why)| Skipped { name: n.clone(), why: why.clone() }));
                derived = derived_infos(&recipes, &d.names, first);
                if !d.names.is_empty() {
                    *l.derived.write().unwrap() = Some(Arc::new(d.live));
                }
            }
            let o = l.opened();
            let info = o.recording().info().clone();
            let range = info.t_first.zip(info.t_last).map(|(a, b)| (a.to_string(), b.to_string()));
            Ok(Opened {
                id: file,
                info,
                range,
                status: Status::Built,
                derived,
                skipped,
                missing: Vec::new(),
                profile: None,
                event_channels: Vec::new(),
            })
        })
        .await
        .map_err(|e| e.to_string())?;
    }
    let base = files.bases.lock().unwrap().get(&file).cloned().ok_or("that file is not open")?;
    let store = files.store.clone();
    let b = base.clone();
    let foreign = group.and_then(|g| files.group(g)).map_or_else(Vec::new, |g| foreign_named(&g, prefixes.as_deref()));
    let (shown, derived, skipped) = spawn_blocking(move || with_derived(&store, &b, &recipes, &exclude, &foreign))
        .await
        .map_err(|e| e.to_string())??;
    // another recording is shown over the file's own: what a table left out of the own one mustn't be back with it later
    // (the tables leave their rows out of the new one again)
    if !Arc::ptr_eq(&shown, &base) {
        base.drop_masks(|_| true);
    }
    let info = shown.recording().info().clone();
    let range = info.t_first.zip(info.t_last).map(|(a, b)| (a.to_string(), b.to_string()));
    let status = shown.status();
    if let Some(old) = files.open.lock().unwrap().insert(file, shown.clone()) {
        old.cancel();
    }
    if status != Status::Built {
        build_in_background(shown.clone(), progress);
    }
    let missing = missing_all(shown.recording());
    Ok(Opened { id: file, info, range, status, derived, skipped, missing, profile: None, event_channels: Vec::new() })
}

/// The other files' channels as a recipe of the primary may name them: `Close·2`, and with the file's short name
/// `MS Close` (design: "the file's prefix such as `MS Close`"), each read through the file's map.
fn foreign_named(g: &Group, prefixes: Option<&[String]>) -> Vec<tlmbench_store::Foreign> {
    let mut out = g.foreign();
    for (i, s) in g.slots().iter().enumerate().skip(1) {
        let Some(p) = prefixes.and_then(|p| p.get(i)).map(|p| p.trim()).filter(|p| !p.is_empty()) else { continue };
        let map = s.map();
        for (k, c) in s.opened.recording().info().channels.iter().enumerate() {
            out.push(tlmbench_store::Foreign {
                name: format!("{p} {}", c.name),
                opened: s.opened.clone(),
                channel: k,
                map: map.clone(),
            });
        }
    }
    out
}

/// One value label: channel `channel`'s stored number `value` is called `text`.
#[derive(Deserialize)]
struct LabelIn {
    channel: String,
    text: String,
    value: f64,
}

/// One channel's warn or alarm limits.
#[derive(Deserialize)]
struct LimitIn {
    channel: String,
    alarm: bool,
    lo: Option<f64>,
    hi: Option<f64>,
}

/// The value labels and limits that derived channels' expressions read (`state == 'flight'`, `past_warn(x)`), from the
/// app's settings. Set before files open and again when they change.
#[tauri::command]
fn set_expr_env(labels: Vec<LabelIn>, limits: Vec<LimitIn>, files: State<'_, Files>) {
    files.store.set_expr_env(tlmbench_store::ExprEnv {
        labels: labels.into_iter().map(|l| ((l.channel, l.text), l.value)).collect(),
        limits: limits.into_iter().map(|l| ((l.channel, l.alarm), (l.lo, l.hi))).collect(),
    });
}

/// Opens an open file again with other adjustments (scale and offset, missing values) and the recipes it has now:
/// the same file id, a new pyramid for the new values.
#[tauri::command]
async fn adjust_apply(
    file: u32,
    adjust: Vec<AdjustIn>,
    recipes: Vec<String>,
    exclude: Vec<String>,
    progress: Channel<Progress>,
    files: State<'_, Files>,
) -> Result<Opened, String> {
    let old = files.bases.lock().unwrap().get(&file).cloned().ok_or("that file is not open")?;
    let store = files.store.clone();
    let adjust = adjusts(Some(adjust));
    let (base, shown, derived, skipped) = spawn_blocking(move || -> Result<_, String> {
        let info = old.recording().info();
        let base = old
            .store()
            .clone()
            .with_adjust(adjust)
            .open_part(&info.path, None, info.part.as_deref())
            .map_err(|e| e.to_string())?;
        let base = Arc::new(base);
        let (shown, derived, skipped) = with_derived(&store, &base, &recipes, &exclude, &[])?;
        Ok((base, shown, derived, skipped))
    })
    .await
    .map_err(|e| e.to_string())??;
    let info = shown.recording().info().clone();
    let range = info.t_first.zip(info.t_last).map(|(a, b)| (a.to_string(), b.to_string()));
    let status = shown.status();
    if let Some(prev) = files.open.lock().unwrap().insert(file, shown.clone()) {
        prev.cancel();
    }
    files.bases.lock().unwrap().insert(file, base);
    if status != Status::Built {
        build_in_background(shown.clone(), progress);
    }
    let missing = missing_all(shown.recording());
    Ok(Opened { id: file, info, range, status, derived, skipped, missing, profile: None, event_channels: Vec::new() })
}

/// Yours, then the events the folder's `.tlmbench/events/` shares for this recording that you don't have (read-only,
/// source `shared`).
fn with_shared(
    mut mine: Vec<tlmbench_store::events::Event>,
    path: &str,
    identity: &str,
) -> Vec<tlmbench_store::events::Event> {
    let dirs = tlmbench_store::config::overlay();
    if !dirs.is_empty() {
        for e in tlmbench_store::config::shared_events_for(&dirs, identity, Path::new(path)) {
            if !mine.iter().any(|m| m.id == e.id) {
                mine.push(e);
            }
        }
        mine.sort_by_key(|e| e.start.parse::<i64>().unwrap_or(0));
    }
    mine
}

/// The events you added to an open file (kept in the app cache under the file's identity), in start order, and the
/// ones the folder shares.
#[tauri::command]
async fn events_list(file: u32, files: State<'_, Files>) -> Result<Vec<tlmbench_store::events::Event>, String> {
    let base = files.base(file)?;
    let root = files.store.root().to_owned();
    spawn_blocking(move || {
        let mine = tlmbench_store::events::list(&root, base.identity()).map_err(|e| e.to_string())?;
        Ok(with_shared(mine, &base.recording().info().path.to_string_lossy(), base.identity()))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Adds an event or replaces the one with its id; the events now.
#[tauri::command]
async fn event_save(
    file: u32,
    mut event: tlmbench_store::events::Event,
    files: State<'_, Files>,
) -> Result<Vec<tlmbench_store::events::Event>, String> {
    let base = files.base(file)?;
    let root = files.store.root().to_owned();
    if event.by.is_none() && event.source == "user" {
        event.by = user_name();
    }
    spawn_blocking(move || {
        let mine = tlmbench_store::events::save(&root, base.identity(), event).map_err(|e| e.to_string())?;
        Ok(with_shared(mine, &base.recording().info().path.to_string_lossy(), base.identity()))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Removes an event; the events now.
#[tauri::command]
async fn event_delete(
    file: u32,
    id: String,
    files: State<'_, Files>,
) -> Result<Vec<tlmbench_store::events::Event>, String> {
    let base = files.base(file)?;
    let root = files.store.root().to_owned();
    spawn_blocking(move || {
        let mine = tlmbench_store::events::delete(&root, base.identity(), &id).map_err(|e| e.to_string())?;
        Ok(with_shared(mine, &base.recording().info().path.to_string_lossy(), base.identity()))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Missing samples of the given channels between two times (the cursors, or the view).
#[tauri::command]
async fn missing_between(
    file: u32,
    channels: Vec<u32>,
    t0: String,
    t1: String,
    files: State<'_, Files>,
) -> Result<Vec<Missing>, String> {
    let o = files.get(file)?;
    let (t0, t1): (i64, i64) = (t0.parse().map_err(|_| "bad time")?, t1.parse().map_err(|_| "bad time")?);
    spawn_blocking(move || {
        let rec = o.recording();
        let (a, b) = (rec.lower_bound(t0), rec.lower_bound(t1.saturating_add(1)));
        missing_in(rec, channels.into_iter().map(|c| c as usize), a, b)
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn recipes_list(files: State<'_, Files>) -> Vec<tlmbench_expr::Recipe> {
    tlmbench_store::Library::new(files.store.root()).list()
}

/// Saves a recipe; `replacing` is its name before an edit (a rename).
#[tauri::command]
fn recipe_save(
    recipe: tlmbench_expr::Recipe,
    replacing: Option<String>,
    files: State<'_, Files>,
) -> Result<(), String> {
    // the expression must at least parse: a recipe that can't is never saved
    tlmbench_expr::parse(&recipe.expr).map_err(|e| format!("{} (at {})", e.msg, e.at))?;
    tlmbench_store::Library::new(files.store.root()).save(&recipe, replacing.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
fn recipe_delete(name: String, files: State<'_, Files>) -> Result<(), String> {
    tlmbench_store::Library::new(files.store.root()).delete(&name).map_err(|e| e.to_string())
}

/// Adds the recipes in a recipe file's text; their names.
#[tauri::command]
fn recipes_import(text: String, files: State<'_, Files>) -> Result<Vec<String>, String> {
    tlmbench_store::Library::new(files.store.root()).import(&text)
}

/// The named recipes (all when none are named) as a recipe file's text.
#[tauri::command]
fn recipes_export(names: Vec<String>, files: State<'_, Files>) -> String {
    tlmbench_store::Library::new(files.store.root()).export(&names)
}

/// The check sets the app keeps (the cache's `checks/`).
#[tauri::command]
fn check_sets_list(files: State<'_, Files>) -> Vec<tlmbench_store::checks::CheckSet> {
    tlmbench_store::checks::Sets::new(files.store.root()).list()
}

/// Saves a set; `replacing` is its name before an edit (a rename).
#[tauri::command]
fn check_set_save(
    set: tlmbench_store::checks::CheckSet,
    replacing: Option<String>,
    files: State<'_, Files>,
) -> Result<(), String> {
    tlmbench_store::checks::Sets::new(files.store.root()).save(&set, replacing.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
fn check_set_delete(name: String, files: State<'_, Files>) -> Result<(), String> {
    tlmbench_store::checks::Sets::new(files.store.root()).delete(&name).map_err(|e| e.to_string())
}

/// A set's results on a file, and the read-only events they make.
#[derive(Serialize)]
struct CheckRun {
    set: String,
    result: tlmbench_store::checks::SetResult,
    events: Vec<tlmbench_store::events::Event>,
    /// The file's first sample (ns, decimal), for ordering a folder run by date.
    t_first: String,
}

/// Runs sets (by name) on an open file, or reads the results kept for its contents and the sets' versions.
#[tauri::command]
async fn checks_run(file: u32, sets: Vec<String>, files: State<'_, Files>) -> Result<Vec<CheckRun>, String> {
    let live = files.live.lock().unwrap().contains_key(&file);
    let base = if live { files.get(file)? } else { files.base(file)? };
    let store = files.store.clone();
    let live_checks = files.live_checks.clone();
    spawn_blocking(move || -> Result<Vec<CheckRun>, String> {
        let library = tlmbench_store::checks::Sets::new(store.root());
        let recipes = tlmbench_store::Library::new(store.root()).list();
        let path = base.recording().info().path.clone();
        sets.iter()
            .filter_map(|n| library.get(n))
            .filter(|set| set.is_for(&path))
            .map(|set| {
                // a recording that grows is checked afresh each time, and not kept
                let result = if live {
                    // the state is taken out while it runs, so another window's run of the same set starts afresh
                    let at = (file, set.name.clone());
                    let mut state = live_checks.lock().unwrap().remove(&at).unwrap_or_default();
                    let r = store.run_checks_live(&base, &set, &recipes, &mut state);
                    live_checks.lock().unwrap().insert(at, state);
                    r
                } else {
                    store.run_checks(&base, &set, &recipes).map_err(|e| e.to_string())?
                };
                let events = tlmbench_store::checks::events_of(&set, &result);
                Ok(CheckRun {
                    set: set.name,
                    result,
                    events,
                    t_first: base.recording().info().t_first.unwrap_or(0).to_string(),
                })
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Sets run on a file that isn't open (the folder run): opened as `open` would, not kept; nothing is shown of it.
#[tauri::command]
async fn checks_run_path(
    path: String,
    sets: Vec<String>,
    adjust: Option<Vec<AdjustIn>>,
    files: State<'_, Files>,
) -> Result<Vec<CheckRun>, String> {
    let store = files.store.clone();
    let adjust = adjusts(adjust);
    spawn_blocking(move || -> Result<Vec<CheckRun>, String> {
        let library = tlmbench_store::checks::Sets::new(store.root());
        // the sets this file is for, before it is opened: a folder's other files are listed, never read
        let sets: Vec<_> =
            sets.iter().filter_map(|n| library.get(n)).filter(|set| set.is_for(Path::new(&path))).collect();
        if sets.is_empty() {
            return Ok(Vec::new());
        }
        let profile = saved_profile(store.root(), Path::new(&path));
        let base = store
            .clone()
            .with_profile(profile)
            .with_adjust(adjust)
            .open_part(Path::new(&path), None, None)
            .map_err(|e| e.to_string())?;
        let recipes = tlmbench_store::Library::new(store.root()).list();
        // a set the file isn't for (left out above), or one for any file with nothing that runs here, isn't in the
        // reply: the report shows it as not for this file
        sets.into_iter()
            .map(|set| store.run_checks(&base, &set, &recipes).map(|r| (set, r)).map_err(|e| e.to_string()))
            .filter(|r| r.as_ref().map_or(true, |(set, res)| set.counts(res)))
            .map(|r| {
                let (set, result) = r?;
                let events = tlmbench_store::checks::events_of(&set, &result);
                Ok(CheckRun {
                    set: set.name,
                    result,
                    events,
                    t_first: base.recording().info().t_first.unwrap_or(0).to_string(),
                })
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The File stats tab's row of a file that isn't open (one per packet type): what `Store::file_stats` gives for the
/// channels named, the file read as `open` would read it (its import profile, your adjustments, the recipes it has).
/// `file_stats_stop` with its token stops it: None then.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn file_stats(
    path: String,
    channels: Vec<String>,
    recipes: Option<Vec<String>>,
    exclude: Option<Vec<String>>,
    adjust: Option<Vec<AdjustIn>>,
    token: u32,
    files: State<'_, Files>,
) -> Result<Option<Vec<tlmbench_store::filestats::FileStats>>, String> {
    let store = files.store.clone().with_adjust(adjusts(adjust));
    let stop = files.cancels.lock().unwrap().entry(token).or_default().clone();
    let got = spawn_blocking(move || {
        let (attached, exclude) = (recipes.unwrap_or_default(), exclude.unwrap_or_default());
        stats_of(&store, Path::new(&path), &channels, attached, &exclude, &|| stop.load(Ordering::Relaxed))
    })
    .await
    .map_err(|e| e.to_string());
    files.cancels.lock().unwrap().remove(&token);
    got?
}

/// Stops the `file_stats` with this token, one that hasn't begun too: the page's calls run side by side, so a stop sent
/// right after a read can get here first.
#[tauri::command]
fn file_stats_stop(token: u32, files: State<'_, Files>) {
    files.cancels.lock().unwrap().entry(token).or_default().store(true, Ordering::Relaxed);
}

/// The rows of the file at `path`, read as `open` reads it: with its header's import profile, and the recipes attached to
/// it, picked by the profile or automatic, but not those turned off for it.
fn stats_of(
    store: &Store,
    path: &Path,
    channels: &[String],
    mut attached: Vec<String>,
    exclude: &[String],
    stop: &(dyn Fn() -> bool + Sync),
) -> Result<Option<Vec<tlmbench_store::filestats::FileStats>>, String> {
    use tlmbench_store::filestats::{Ask, Want};
    let profile = saved_profile(store.root(), path);
    attached.extend(profile.iter().flat_map(|p| &p.recipes).filter(|r| !exclude.contains(r)).cloned());
    let (library, _) = pick_recipes(store, &attached, exclude);
    let ask = Ask { channels: Want::Named(channels), recipes: &library, ..Ask::default() };
    store.clone().with_profile(profile).file_stats(path, &ask, stop).map_err(|e| e.to_string())
}

/// How far each number of each column is from its column's middle one, for those that stand out (0 for the rest): the
/// rule `tlmbench stats` marks files by.
#[tauri::command]
fn stand_out(columns: Vec<Vec<Option<f64>>>) -> Vec<Vec<f64>> {
    columns.iter().map(|c| tlmbench_core::odd::stand_out(c)).collect()
}

/// One file of a printable report: an open one by its id (`file`), else by its path, with the sets to run on it.
#[derive(Deserialize)]
struct ReportFile {
    path: String,
    #[serde(default)]
    file: Option<u32>,
    sets: Vec<String>,
}

/// How it is written: the choices of its menu, the open folder, and how many files a stopped run never got to.
#[derive(Deserialize)]
struct ReportOptions {
    format: String,
    charts: String,
    paper: String,
    root: Option<String>,
    #[serde(default)]
    unreached: usize,
}

/// Save report…: the check results of files and their charts as one PDF or HTML file, written by the core as
/// `tlmbench check --pdf` and `--html` write it, with the top bar's progress. `root`: the open folder, which the files are
/// named from.
#[tauri::command]
async fn save_check_report<R: tauri::Runtime>(
    entries: Vec<ReportFile>,
    adjust: Option<Vec<AdjustIn>>,
    options: ReportOptions,
    out: String,
    files: State<'_, Files>,
    app: AppHandle<R>,
) -> Result<tlmbench_export::check_report::Written, String> {
    use tlmbench_export::check_report::{Charts, Format, Options, Paper, now};
    let store = files.store.clone();
    // the open files as they are: with their import settings, and a packet file's type
    let open: Vec<Option<Arc<StoreOpened>>> =
        entries.iter().map(|e| e.file.map(|id| files.base(id)).transpose()).collect::<Result<_, _>>()?;
    let opts = Options {
        format: if options.format == "html" { Format::Html } else { Format::Pdf },
        charts: match options.charts.as_str() {
            "all" => Charts::All,
            "none" => Charts::None,
            _ => Charts::Failing,
        },
        paper: if options.paper == "a4" { Paper::A4 } else { Paper::Letter },
        made: now(),
        by: format!("TelemetryBench {}", env!("CARGO_PKG_VERSION")),
        root: options.root.map(PathBuf::from),
        unreached: options.unreached,
        gone: Vec::new(),
    };
    spawn_blocking(move || {
        write_check_report(&store, &entries, &open, &adjusts(adjust), &opts, Path::new(&out), &|done, total| {
            let _ = app.emit("check-report-progress", serde_json::json!({ "done": done, "total": total }));
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Runs the checks of `entries` (or reads their kept results, so a report opened again from its last run, which keeps
/// only the verdicts, prints whole) and writes the report. `open`: each entry's recording when it is open in a tab.
/// Files are done one at a time: once for the checks, once for the charts.
fn write_check_report(
    store: &Store,
    entries: &[ReportFile],
    open: &[Option<Arc<StoreOpened>>],
    adjust: &[(String, tlmbench_store::Adjust)],
    opts: &tlmbench_export::check_report::Options,
    out: &Path,
    progress: &dyn Fn(usize, usize),
) -> Result<tlmbench_export::check_report::Written, String> {
    use tlmbench_export::check_report::{self as report, FileResult, Source};
    use tlmbench_store::checks::{CheckSet, SetResult};
    struct Ran {
        path: PathBuf,
        error: Option<String>,
        sets: Vec<(CheckSet, SetResult)>,
        not_for: Vec<String>,
    }
    let library = tlmbench_store::checks::Sets::new(store.root());
    let recipes = tlmbench_store::Library::new(store.root()).list();
    let total = 2 * entries.len();
    // a set renamed or deleted since the run can't be run again: the report says which
    let mut opts = opts.clone();
    for n in entries.iter().flat_map(|e| &e.sets) {
        if !opts.gone.contains(n) && library.get(n).is_none() {
            opts.gone.push(n.clone());
        }
    }
    let recording = |k: usize| -> Result<Arc<StoreOpened>, String> {
        if let Some(o) = &open[k] {
            return Ok(o.clone());
        }
        let path = Path::new(&entries[k].path);
        let store = store.clone().with_profile(saved_profile(store.root(), path)).with_adjust(adjust.to_vec());
        store.open_part(path, None, None).map(Arc::new).map_err(|e| e.to_string())
    };
    let mut ran = Vec::with_capacity(entries.len());
    for (k, e) in entries.iter().enumerate() {
        progress(k, total);
        let path = open[k].as_ref().map_or_else(|| PathBuf::from(&e.path), |o| o.recording().info().path.clone());
        let mut r = Ran { path, error: None, sets: Vec::new(), not_for: Vec::new() };
        let (mine, other): (Vec<_>, Vec<_>) =
            e.sets.iter().filter_map(|n| library.get(n)).partition(|s| s.is_for(&r.path));
        r.not_for = other.into_iter().map(|s| s.name).collect();
        // a file no set is for is listed, never read
        if !mine.is_empty() {
            match recording(k) {
                Err(why) => r.error = Some(why),
                Ok(o) => {
                    for set in mine {
                        match store.run_checks(&o, &set, &recipes) {
                            Ok(res) if !set.counts(&res) => r.not_for.push(set.name),
                            Ok(res) => r.sets.push((set, res)),
                            Err(why) => r.error = Some(why.to_string()),
                        }
                    }
                }
            }
        }
        ran.push(r);
    }
    let results: Vec<FileResult<'_>> = ran
        .iter()
        .map(|r| FileResult {
            path: &r.path,
            error: r.error.as_deref(),
            sets: &r.sets,
            not_for: &r.not_for,
            view: None,
        })
        .collect();
    let mut source = |k: usize| Ok(Source { opened: recording(k)?, recipes: recipes.clone() });
    report::write(&results, &mut source, &opts, out, &mut |done, _| progress(entries.len() + done, total))
        .map_err(|e| e.to_string())
}

/// Writes text to a file the person chose in a save dialog (a CSV).
#[tauri::command]
fn write_text_file(path: String, text: String) -> Result<(), String> {
    tlmbench_decode::whole::write(Path::new(&path), text).map_err(|e| format!("{path}: {e}"))
}

/// One row run on the file in front, for the editor's preview (nothing is kept).
#[tauri::command]
async fn check_preview(
    file: u32,
    check: tlmbench_store::checks::Check,
    files: State<'_, Files>,
) -> Result<tlmbench_store::checks::Outcome, String> {
    let base = files.base(file)?;
    let store = files.store.clone();
    spawn_blocking(move || {
        let recipes = tlmbench_store::Library::new(store.root()).list();
        store.check_one(&base, &check, &recipes)
    })
    .await
    .map_err(|e| e.to_string())
}

#[derive(Serialize)]
struct CheckError {
    msg: String,
    at: usize,
}

/// What the Derive dialog's check found: a preview of the result, or the mistake.
#[derive(Serialize)]
struct CheckReply {
    preview: Option<tlmbench_store::Preview>,
    error: Option<CheckError>,
}

/// The Derive dialog's check: an expression against a file's channels, with a summary of what it gives over the start
/// of the file, or the mistake and the character it is at.
#[tauri::command]
async fn derive_check(
    file: u32,
    expr: String,
    prefixes: Option<Vec<String>>,
    files: State<'_, Files>,
) -> Result<CheckReply, String> {
    let o = files.get(file)?;
    let foreign = files.group(file).map_or_else(Vec::new, |g| foreign_named(&g, prefixes.as_deref()));
    spawn_blocking(move || match tlmbench_store::check_cross(o.recording(), &expr, &foreign) {
        Ok(p) => CheckReply { preview: Some(p), error: None },
        Err(e) => CheckReply { preview: None, error: Some(CheckError { msg: e.msg, at: e.at }) },
    })
    .await
    .map_err(|e| e.to_string())
}

/// A channel's spectrum over a time view.
#[derive(Serialize)]
struct SpectrumReply {
    channel: u32,
    /// Hz between bins, and the Nyquist frequency.
    df: f64,
    nyquist: f64,
    peak_hz: f64,
    peak_amp: f64,
    /// Samples transformed.
    n: usize,
    /// Amplitude per bin, DC first.
    mag: Vec<f32>,
}

/// The Spectrum view: each channel's frequency content over `t0..t1` (none for a view under 16 samples).
#[tauri::command]
async fn spectrum(
    file: u32,
    channels: Vec<u32>,
    t0: String,
    t1: String,
    files: State<'_, Files>,
) -> Result<Vec<SpectrumReply>, String> {
    let o = files.get(file)?;
    // in a tab of several files each channel is read from its own file, over the view in that file's clock
    let group = files.group(file);
    let (t0, t1) = (parse_time(&t0)?, parse_time(&t1)?);
    spawn_blocking(move || {
        channels
            .iter()
            .filter_map(|&c| {
                let s = channel_spectrum(&o, group.as_deref(), c as usize, t0, t1)?;
                Some(SpectrumReply {
                    channel: c,
                    df: s.df,
                    nyquist: s.nyquist,
                    peak_hz: s.peak_hz,
                    peak_amp: s.peak_amp,
                    n: s.n,
                    mag: s.mag.iter().map(|&m| m as f32).collect(),
                })
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

/// One channel's spectrum over the shared span `t0..t1`: in a tab of several files, read from the channel's own file
/// over the span in that file's clock (S5.6-12).
fn channel_spectrum(
    o: &StoreOpened,
    group: Option<&Group>,
    c: usize,
    t0: i64,
    t1: i64,
) -> Option<tlmbench_expr::Spectrum> {
    let Some(g) = group else { return o.spectrum(c, t0, t1, tlmbench_expr::fft::MAX_POINTS) };
    let (slot, local) = g.route(c)?;
    let s = &g.slots()[slot];
    let m = s.map();
    s.opened.spectrum(local, m.inverse(t0), m.inverse(t1), tlmbench_expr::fft::MAX_POINTS)
}

/// The Spectrogram view: how one channel's frequencies change over `t0..t1` (see
/// [`tlmbench_expr::spectrogram::encode`] for the reply's bytes), without the rows the tab's Apply to charts leaves out.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn spectrogram<R: tauri::Runtime>(
    file: u32,
    channel: u32,
    t0: String,
    t1: String,
    ask: tlmbench_expr::spectrogram::Ask,
    tab: Option<u32>,
    window: tauri::Window<R>,
    files: State<'_, Files>,
) -> Result<Response, String> {
    let o = files.get(file)?;
    let group = files.group(file);
    let mask = tab_mask(&o, window.label(), tab);
    let span = (parse_time(&t0)?, parse_time(&t1)?);
    spawn_blocking(move || {
        let s = match &group {
            Some(g) => g.spectrogram(channel as usize, span, &ask, &mask),
            None => o.spectrogram(channel as usize, span, |t| t, &ask, &mask),
        };
        Response::new(tlmbench_expr::spectrogram::encode(s.as_ref(), span))
    })
    .await
    .map_err(|e| e.to_string())
}

/// A window stops using a file, group or source: it closes when no window holds it.
#[tauri::command]
fn close<R: tauri::Runtime>(file: u32, window: tauri::Window<R>, files: State<'_, Files>) {
    if files.holds.release(file, window.label()) {
        close_now(file, &files);
    }
}

/// Another window starts using an open file, group or live source (a tab moved or shown there too).
#[tauri::command]
fn hold<R: tauri::Runtime>(file: u32, window: tauri::Window<R>, files: State<'_, Files>) -> Result<(), String> {
    let known = files.open.lock().unwrap().contains_key(&file)
        || files.groups.lock().unwrap().contains_key(&file)
        || files.live.lock().unwrap().contains_key(&file);
    if !known {
        return Err("that file is not open".into());
    }
    files.holds.add(file, window.label());
    Ok(())
}

/// The other windows using a file (a live source stopped in one window asks before stopping everywhere).
#[tauri::command]
fn holders<R: tauri::Runtime>(file: u32, window: tauri::Window<R>, files: State<'_, Files>) -> Vec<String> {
    files.holds.others(file, window.label())
}

/// Where the settings shared by every window are kept.
fn settings_path<R: tauri::Runtime>(app: &AppHandle<R>) -> Result<std::path::PathBuf, String> {
    Ok(app.path().app_config_dir().map_err(|e| e.to_string())?.join("settings.json"))
}

/// The settings every window shares, as the last window saved them (none before the first save).
#[tauri::command]
fn settings_get<R: tauri::Runtime>(app: AppHandle<R>) -> Option<String> {
    std::fs::read_to_string(settings_path(&app).ok()?).ok()
}

/// The shared settings `old` (the saved file's text, if any) with `changes` (a JSON object of the settings a window
/// changed) written over them, key by key: two windows that change different settings at once keep both.
fn merge_settings(old: Option<&str>, changes: &str) -> Result<String, String> {
    let changes: serde_json::Map<String, serde_json::Value> =
        serde_json::from_str(changes).map_err(|e| format!("the settings to save aren't a JSON object: {e}"))?;
    // a file that isn't an object (a hand edit gone wrong) is started over, as reading it gives the defaults
    let mut all = old
        .and_then(|t| serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(t).ok())
        .unwrap_or_default();
    all.extend(changes);
    serde_json::to_string(&serde_json::Value::Object(all)).map_err(|e| e.to_string())
}

/// One save at a time: each reads the file, writes its changes over it and writes it back.
static SETTINGS_SAVE: Mutex<()> = Mutex::new(());

/// Saves the shared settings a window changed (only those: another window's change it hasn't heard of yet stays), and
/// tells the other windows, which apply them at once.
#[tauri::command]
fn settings_save<R: tauri::Runtime>(
    changes: String,
    window: tauri::Window<R>,
    app: AppHandle<R>,
) -> Result<(), String> {
    let path = settings_path(&app)?;
    let _one = SETTINGS_SAVE.lock().unwrap_or_else(|e| e.into_inner());
    let text = merge_settings(std::fs::read_to_string(&path).ok().as_deref(), &changes)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, &text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    let _ = app.emit("settings-changed", serde_json::json!({ "from": window.label(), "text": text }));
    Ok(())
}

/// A window's place on the screen, in logical pixels.
#[derive(Serialize, Deserialize, Clone, Copy)]
struct Frame {
    x: f64,
    y: f64,
    w: f64,
    h: f64,
}

/// Opens a window (`win-2`, …) showing what `handoff` carries (a tab moved from another window, or a saved window),
/// and returns its name. The new window asks for the handoff once it has started (`window_take`).
#[tauri::command]
async fn window_new<R: tauri::Runtime>(
    handoff: Option<serde_json::Value>,
    frame: Option<Frame>,
    hold: Option<Vec<u32>>,
    app: AppHandle<R>,
    files: State<'_, Files>,
) -> Result<String, String> {
    let label = format!("win-{}", files.next_window.fetch_add(1, Ordering::Relaxed));
    // held from the start, so the window that hands a live source over can let go of it at once
    for id in hold.unwrap_or_default() {
        files.holds.add(id, &label);
    }
    if let Some(h) = handoff {
        files.handoffs.lock().unwrap().insert(label.clone(), h);
    }
    let mut b = tauri::WebviewWindowBuilder::new(&app, &label, tauri::WebviewUrl::App("index.html".into()))
        .title("TelemetryBench")
        .inner_size(1200.0, 760.0)
        .min_inner_size(480.0, 320.0);
    if let Some(f) = frame {
        b = b.inner_size(f.w, f.h).position(f.x, f.y);
    }
    b.build().map_err(|e| e.to_string())?;
    Ok(label)
}

/// What this window was opened with, once.
#[tauri::command]
fn window_take<R: tauri::Runtime>(window: tauri::Window<R>, files: State<'_, Files>) -> Option<serde_json::Value> {
    files.handoffs.lock().unwrap().remove(window.label())
}

/// Where this window is.
#[tauri::command]
fn window_frame<R: tauri::Runtime>(window: tauri::Window<R>) -> Option<Frame> {
    let scale = window.scale_factor().ok()?;
    let pos = window.outer_position().ok()?.to_logical::<f64>(scale);
    let size = window.inner_size().ok()?.to_logical::<f64>(scale);
    Some(Frame { x: pos.x, y: pos.y, w: size.width, h: size.height })
}

/// Puts this window back where it was.
#[tauri::command]
fn window_place<R: tauri::Runtime>(frame: Frame, window: tauri::Window<R>) {
    let _ = window.set_size(tauri::LogicalSize::new(frame.w, frame.h));
    let _ = window.set_position(tauri::LogicalPosition::new(frame.x, frame.y));
}

/// The other window whose tab strip is under a screen point (logical pixels), if any: a dragged tab dropped there joins it.
#[tauri::command]
fn window_at<R: tauri::Runtime>(x: f64, y: f64, window: tauri::Window<R>, app: AppHandle<R>) -> Option<String> {
    // the title bar and the strip: the top of the window
    const STRIP: f64 = 84.0;
    app.webview_windows().into_iter().find_map(|(label, w)| {
        if label == window.label() {
            return None;
        }
        let scale = w.scale_factor().ok()?;
        let pos = w.outer_position().ok()?.to_logical::<f64>(scale);
        let size = w.outer_size().ok()?.to_logical::<f64>(scale);
        (x >= pos.x && x <= pos.x + size.width && y >= pos.y && y <= pos.y + STRIP).then_some(label)
    })
}

/// Hands a tab to another window, which holds what it needs from now on (`hold`: live sources).
#[tauri::command]
fn tab_send<R: tauri::Runtime>(
    to: String,
    tab: serde_json::Value,
    hold: Option<Vec<u32>>,
    app: AppHandle<R>,
    files: State<'_, Files>,
) -> Result<(), String> {
    for id in hold.unwrap_or_default() {
        files.holds.add(id, &to);
    }
    app.emit_to(to, "tab-incoming", tab).map_err(|e| e.to_string())
}

/// A window with Link time view on tells the other windows its time view (and cursors); those with it on follow.
#[tauri::command]
fn link_send<R: tauri::Runtime>(view: serde_json::Value, window: tauri::Window<R>, app: AppHandle<R>) {
    let _ = app.emit("view-linked", serde_json::json!({ "from": window.label(), "view": view }));
}

/// The scope of tab `tab`'s masks in a window: tab keys are each window's own (see [`StoreOpened::set_mask`]).
fn mask_scope(window: &str, tab: u32) -> String {
    format!("{window}#{tab}")
}

/// What tab `tab` of `window` leaves out of the file (its tables' Apply to charts); empty for a request with no tab.
fn tab_mask(o: &StoreOpened, window: &str, tab: Option<u32>) -> Arc<tlmbench_core::mask::Mask> {
    tab.map(|t| o.mask(&mask_scope(window, t))).unwrap_or_default()
}

/// A window closed: it lets go of everything it held.
fn release_window(label: &str, files: &Files) {
    // its tabs' masks go with it
    let prefix = format!("{label}#");
    let open: Vec<_> = files.open.lock().unwrap().values().cloned().collect();
    for o in open {
        o.drop_masks(|s| s.starts_with(&prefix));
    }
    for id in files.holds.of(label) {
        if files.holds.release(id, label) {
            close_now(id, files);
        }
    }
}

fn close_now(file: u32, files: &Files) {
    if let Some(g) = files.groups.lock().unwrap().remove(&file) {
        g.cancel();
    }
    files.bases.lock().unwrap().remove(&file);
    if let Some(o) = files.open.lock().unwrap().remove(&file) {
        o.cancel();
    }
    files.live_checks.lock().unwrap().retain(|(f, _), _| *f != file);
    if let Some(l) = files.live.lock().unwrap().remove(&file) {
        l.closed.store(true, Ordering::Release);
        if let Some(s) = l.source.lock().unwrap().take() {
            *l.last.lock().unwrap() = s.stop();
        }
        // a session that isn't recorded goes with its last source
        if !l.keep && Arc::strong_count(&l.recording) == 1 {
            let dir = l.session.clone();
            let live = l.follow.read().unwrap().clone();
            std::thread::spawn(move || {
                drop(live);
                let _ = std::fs::remove_dir_all(dir);
            });
        }
    }
}

/// How often a live source's file is read again (new samples folded into its pyramid). A view sees samples only from
/// then, so this is part of a sample's time to the screen (D-live-10: at 10 ms, p95 52 ms; at 3 ms, 42 ms, for about a
/// tenth more of the app's CPU while 4 M samples/s stream in, Dec 13).
const LIVE_REFRESH: Duration = Duration::from_millis(3);

/// How a live source is connected.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct LiveArgs {
    endpoint: String,
    descriptor: Option<String>,
    /// What the Sources panel and the tab call it (the endpoint when empty).
    name: Option<String>,
    /// Keep the recording (the default). Off: it lives in the app cache and is removed when the source closes.
    record: Option<bool>,
    /// Where recordings are kept (the setting; empty is the default folder).
    dir: Option<String>,
    /// Another live file whose session this source joins, as its next source.
    add_to: Option<u32>,
    /// TCP and serial: connect again when the link drops (D-live-11).
    #[serde(default)]
    reconnect: bool,
    /// A raw stream's file extension (a packet description's or a plugin's: `source-N.<ext>`); empty is the
    /// descriptor's or plugin's own.
    ext: Option<String>,
    /// A decoder plugin (its name) that decodes the stream instead of a descriptor (owner, Dec 1).
    plugin: Option<String>,
}

/// The loaded decoder plugin called `name`.
fn decoder_plugin(name: &str) -> Result<Arc<dyn tlmbench_decode::plugin::DecoderPlugin>, String> {
    tlmbench_decode::plugin::plugins().into_iter().find(|p| p.info().name == name).ok_or_else(|| {
        format!("The plugin \"{name}\" isn't loaded: Settings › Plugins lists the plugins and why one isn't")
    })
}

/// Connects a live source (`tcp://`, `udp://`, `serial://`, `file://` or `replay://`; sockets need the frames'
/// descriptor, a TOML file) into a new session in the Recordings folder (or the one of `addTo`), and returns it opened
/// like a file once its first samples are recorded.
/// What `live_connect` opened: the source, and for a packet stream the other packet types' sources from the same
/// connection, each opened as a live file of its own (owner, Nov 16; ledger D-ingest-11).
#[derive(Serialize)]
struct LiveOpened {
    #[serde(flatten)]
    opened: Opened,
    /// What its tab is called: the name given (or the endpoint), with the packet type in a packet stream.
    name: String,
    /// The other packet types, with the name of each (those with no packet yet are recorded and come later).
    siblings: Vec<LiveSibling>,
}

#[derive(Serialize)]
struct LiveSibling {
    #[serde(flatten)]
    opened: Opened,
    name: String,
}

#[tauri::command]
async fn live_connect<R: tauri::Runtime>(
    args: LiveArgs,
    window: tauri::Window<R>,
    files: State<'_, Files>,
) -> Result<LiveOpened, String> {
    let store = files.store.clone();
    let shared = match args.add_to {
        Some(id) => {
            let l = files.live.lock().unwrap().get(&id).cloned().ok_or("that session is not open")?;
            Some((l.recording.clone(), l.keep))
        }
        None => None,
    };
    let (app, asked) = (window.app_handle().clone(), args.endpoint.clone());
    let entries = spawn_blocking(move || -> Result<Vec<LiveEntry>, String> {
        let endpoint: tlmbench_live::Endpoint = args.endpoint.parse()?;
        let plugin = args.plugin.filter(|p| !p.is_empty()).map(|p| decoder_plugin(&p)).transpose()?;
        // what a plugin asks for: beside the descriptor, then in the open folder and its shared decoders
        let beside = args.descriptor.as_deref().map(Path::new).and_then(Path::parent).map(Path::to_path_buf);
        let folders = tlmbench_store::config::overlay()
            .into_iter()
            .flat_map(|d| [d.parent().map(Path::to_path_buf), Some(d.join("decoders"))])
            .flatten();
        let places =
            tlmbench_decode::companion::Places::in_dirs(beside.into_iter().chain(folders).collect(), store.root())
                .sharing(tlmbench_store::config::overlay());
        let desc = match args.descriptor.filter(|d| !d.is_empty() && plugin.is_none()) {
            Some(p) => {
                let text = std::fs::read_to_string(&p).map_err(|e| format!("{p}: {e}"))?;
                Some(tlmbench_decode_descriptor(&text).map_err(|e| format!("{p}: {e}"))?)
            }
            None => None,
        };
        let keep = shared.as_ref().map_or(args.record.unwrap_or(true), |s| s.1);
        let recording = match shared {
            Some((r, _)) => r,
            None => {
                let root = match (keep, args.dir.filter(|d| !d.trim().is_empty())) {
                    (true, Some(d)) => std::path::PathBuf::from(d),
                    (true, None) => tlmbench_live::recordings_dir(),
                    (false, _) => store.root().join("live-sessions"),
                };
                Arc::new(Mutex::new(tlmbench_live::Session::create(&root).map_err(|e| e.to_string())?))
            }
        };
        // one source, or one per packet type of a packet stream, all from one connection
        let (sources, first, session) = {
            let mut session = recording.lock().unwrap();
            let first = session.sources();
            let opts = tlmbench_live::Options {
                reconnect: args.reconnect,
                // without Reconnect, nothing answering fails in the dialog soon (owner, Dec 3); with it, the source
                // keeps trying and the tab opens at once, reconnecting
                connect_timeout: Duration::from_secs(3),
                raw_ext: args.ext.filter(|e| !e.trim().is_empty()),
                // a raw stream's decoded records go to the cache's live folders, swept after a crash (D-store-11)
                decoded_root: Some(store.root().join("live")),
                places,
                ..Default::default()
            };
            let sources = match plugin {
                Some(p) => vec![session.add_plugin_source(endpoint.clone(), p, &opts).map_err(|e| e.to_string())?],
                None => session.add_sources(endpoint.clone(), desc.as_ref(), &opts).map_err(|e| e.to_string())?,
            };
            (sources, first, session.dir().to_owned())
        };
        // the recording opens once it holds a sample, or at once with nothing yet while it is connecting again (owner,
        // Dec 3: connect first, power the rig second); the other packet types get a moment more to send theirs
        let started = Instant::now();
        let mut told = false;
        while sources[0].records_written() == 0 {
            let h = sources[0].health();
            // nothing answered yet: the dialog says so while the source keeps trying
            if !told && sources[0].unanswered() {
                told = true;
                let _ = app.emit("live-waiting", serde_json::json!({ "endpoint": asked }));
            }
            if let Some(e) = h.error {
                return Err(e);
            }
            if h.reconnecting {
                break;
            }
            if h.ended || started.elapsed() > Duration::from_secs(15) {
                return Err(format!("no data from {endpoint} yet"));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let first_data = Instant::now();
        while sources.iter().any(|s| s.records_written() == 0)
            && !sources[0].health().reconnecting
            && first_data.elapsed() < Duration::from_secs(2)
        {
            std::thread::sleep(Duration::from_millis(20));
        }
        let base = args.name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| endpoint.to_string());
        let several = sources.len() > 1;
        let mut out = Vec::new();
        for (k, source) in sources.into_iter().enumerate() {
            let files_now = source.decoded_files();
            let live = store
                .open_live(files_now.last().expect("a source's file exists from the start"))
                .map_err(|e| e.to_string())?;
            let _ = recording.lock().unwrap().update(first + k, &source);
            let noted = AtomicUsize::new(source.files().len());
            let name = match (several, source.part()) {
                (true, Some(p)) => format!("{base} · {p}"),
                _ => base.clone(),
            };
            let scratch = source.scratch();
            out.push(LiveEntry {
                last: Mutex::new(source.health()),
                source: Mutex::new(Some(source)),
                follow: RwLock::new(Arc::new(live)),
                derived: RwLock::new(None),
                part: AtomicUsize::new(files_now.len()),
                session: session.clone(),
                name,
                recording: recording.clone(),
                slot: first + k,
                noted,
                keep,
                closed: AtomicBool::new(false),
                _scratch: scratch,
            });
        }
        Ok(out)
    })
    .await
    .map_err(|e| e.to_string())??;
    let mut opened = Vec::new();
    for entry in entries {
        let name = entry.name.clone();
        opened.push((register_live(&files, &window, entry), name));
    }
    let mut it = opened.into_iter();
    let (first, name) = it.next().expect("at least one source");
    Ok(LiveOpened { opened: first, name, siblings: it.map(|(opened, name)| LiveSibling { opened, name }).collect() })
}

/// Keeps a live source open under a new file id and follows it as it grows (and a tailed file into its next part),
/// until its tab closes.
fn register_live<R: tauri::Runtime>(files: &Files, window: &tauri::Window<R>, entry: LiveEntry) -> Opened {
    let entry = Arc::new(entry);
    let id = files.next.fetch_add(1, Ordering::Relaxed) + 1;
    files.holds.add(id, window.label());
    files.live.lock().unwrap().insert(id, entry.clone());
    let store = files.store.clone();
    let follower = entry.clone();
    std::thread::spawn(move || {
        while !follower.closed.load(Ordering::Acquire) {
            // the recording's parts as they come, in session.json (a crash keeps the list)
            let files = follower.source.lock().unwrap().as_ref().map(|s| s.files());
            if let Some(files) = files
                && files.len() != follower.noted.load(Ordering::Relaxed)
                && follower.recording.lock().unwrap().update_files(follower.slot, &files).is_ok()
            {
                follower.noted.store(files.len(), Ordering::Relaxed);
            }
            let parts = follower.source.lock().unwrap().as_ref().map(|s| s.decoded_files());
            if let Some(parts) = parts
                && parts.len() > follower.part.load(Ordering::Relaxed)
                && let Some(Ok(next)) = parts.last().map(|p| store.open_live(p))
            {
                // the trigger carries over to the new part
                let status = follower.follow.read().unwrap().trigger_status();
                *follower.follow.write().unwrap() = Arc::new(next);
                // derived channels followed the old part
                *follower.derived.write().unwrap() = None;
                follower.part.store(parts.len(), Ordering::Relaxed);
                if let (true, Some(spec)) = (status.armed, status.spec) {
                    let recipes = tlmbench_store::Library::new(store.root()).list();
                    let _ = follower.follow.read().unwrap().arm_trigger(spec, &recipes);
                }
            }
            let derived = follower.derived.read().unwrap().clone();
            match derived {
                Some(d) => drop(d.refresh()),
                None => drop(follower.follow.read().unwrap().clone().refresh()),
            }
            std::thread::sleep(LIVE_REFRESH);
        }
    });
    let o = entry.opened();
    let info = o.recording().info().clone();
    let range = info.t_first.zip(info.t_last).map(|(a, b)| (a.to_string(), b.to_string()));
    Opened {
        id,
        info,
        range,
        status: Status::Built,
        derived: Vec::new(),
        skipped: Vec::new(),
        missing: Vec::new(),
        profile: None,
        event_channels: Vec::new(),
    }
}

fn tlmbench_decode_descriptor(text: &str) -> Result<tlmbench_decode::descriptor::Descriptor, String> {
    tlmbench_decode::descriptor::Descriptor::parse(text).map_err(|e| e.to_string())
}

/// A live source now: its recording's extent (as of the last refresh), which part it is in, and its health.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LiveState {
    range: Option<(String, String)>,
    samples: usize,
    part: usize,
    info: RecordingInfo,
    session: String,
    name: String,
    /// Whether the session is being kept.
    recording: bool,
    /// The source was stopped (by hand): its recording is complete.
    stopped: bool,
    health: tlmbench_live::Health,
    trigger: tlmbench_store::trigger::Status,
}

#[tauri::command]
fn live_state(file: u32, files: State<'_, Files>) -> Result<LiveState, String> {
    let l = files.live.lock().unwrap().get(&file).cloned().ok_or("that source is not open")?;
    let o = l.opened();
    let info = o.recording().info().clone();
    // read apart: the guard would otherwise live to the end of the struct, while `health` locks the same mutex
    let stopped = l.source.lock().unwrap().is_none();
    Ok(LiveState {
        range: info.t_first.zip(info.t_last).map(|(a, b)| (a.to_string(), b.to_string())),
        samples: info.samples,
        part: l.part.load(Ordering::Relaxed),
        info,
        session: l.session.display().to_string(),
        name: l.name.clone(),
        recording: l.keep,
        stopped,
        health: l.health(),
        trigger: l.follow.read().unwrap().trigger_status(),
    })
}

/// Pauses or resumes a live source: a replay stops in time; a device keeps sending and the pause leaves a gap.
#[tauri::command]
fn live_pause(file: u32, paused: bool, files: State<'_, Files>) -> Result<(), String> {
    let l = files.live.lock().unwrap().get(&file).cloned().ok_or("that source is not open")?;
    if let Some(s) = l.source.lock().unwrap().as_ref() {
        s.set_paused(paused);
    }
    Ok(())
}

/// Arms a trigger on a live source (`None` stops it); the status is in [`live_state`].
#[tauri::command]
fn live_trigger(
    file: u32,
    spec: Option<tlmbench_store::trigger::Spec>,
    files: State<'_, Files>,
) -> Result<tlmbench_store::trigger::Status, String> {
    let l = files.live.lock().unwrap().get(&file).cloned().ok_or("that source is not open")?;
    let live = l.follow.read().unwrap().clone();
    match spec {
        Some(spec) => {
            let recipes = tlmbench_store::Library::new(files.store.root()).list();
            live.arm_trigger(spec, &recipes)?;
        }
        None => live.disarm_trigger(),
    }
    Ok(live.trigger_status())
}

/// What a live source would record, before it connects: a descriptor's frames, or a file's channels.
#[derive(Serialize)]
struct LivePreview {
    /// How the frames are laid out (`16 bytes a frame, 1000 Hz`), or the file's format.
    detail: String,
    channels: Vec<(String, Option<String>)>,
    /// With a read: the latest frame's values by channel, and the frames a second brought.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    values: Vec<(String, f64)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    seen_hz: Option<f64>,
    /// A stream recorded raw (a packet description's): the file extension it gets by default.
    #[serde(skip_serializing_if = "Option::is_none")]
    raw_ext: Option<String>,
}

/// Previews how the source decodes. With `read`, a stream is also read for a second (a socket or serial port is opened,
/// a UDP port bound, then let go) and the latest frame's values and the rate seen come with it (S5.5-02).
#[tauri::command]
async fn live_preview(
    endpoint: String,
    descriptor: Option<String>,
    read: Option<bool>,
    plugin: Option<String>,
) -> Result<LivePreview, String> {
    spawn_blocking(move || -> Result<LivePreview, String> {
        use tlmbench_decode::descriptor::TimeSpec;
        let ep: tlmbench_live::Endpoint = endpoint.parse().unwrap_or(tlmbench_live::Endpoint::Tcp(String::new()));
        let read = read.unwrap_or(false);
        let plugin = plugin.filter(|p| !p.is_empty());
        match (&ep, descriptor.filter(|d| !d.is_empty())) {
            (tlmbench_live::Endpoint::Replay(r), _) => preview_file(&r.path),
            (tlmbench_live::Endpoint::File(p), _) => preview_file(p),
            // a plugin's channels are its schema, known once it reads what came: recorded raw (owner, Dec 1)
            _ if plugin.is_some() => {
                let p = decoder_plugin(plugin.as_deref().unwrap_or_default())?;
                if read {
                    return Err("A plugin's stream shows its channels in its tab once connected".into());
                }
                let i = p.info();
                Ok(LivePreview {
                    detail: format!("{} {} (plugin), recorded as received", i.name, i.version),
                    channels: Vec::new(),
                    values: Vec::new(),
                    seen_hz: None,
                    raw_ext: Some(tlmbench_live::raw::plugin_extension(i)),
                })
            }
            (_, Some(p)) => {
                let text = std::fs::read_to_string(&p).map_err(|e| format!("{p}: {e}"))?;
                let d = tlmbench_decode_descriptor(&text).map_err(|e| format!("{p}: {e}"))?;
                d.validate().map_err(|e| format!("{p}: {e}"))?;
                let (time, time_field) = match &d.time {
                    TimeSpec::Rate { rate_hz, .. } => (format!("{rate_hz} Hz"), None),
                    TimeSpec::Field { field, .. } => (format!("time from {field}"), Some(field.clone())),
                    TimeSpec::Counter { field, clock_hz, .. } => {
                        (format!("{field} counting at {clock_hz} Hz"), Some(field.clone()))
                    }
                    TimeSpec::Index => ("numbered".to_string(), None),
                };
                let raw_ext = Some(tlmbench_live::raw::default_extension(&d));
                let detail = match &d.packets {
                    // recorded raw: the bytes as received (owner, Dec 1)
                    Some(_) if !d.packet_types.is_empty() => {
                        let types: Vec<&str> = d.packet_types.iter().map(|t| t.name.as_str()).collect();
                        let n =
                            if types.len() == 1 { "one type".to_string() } else { format!("{} types", types.len()) };
                        format!("packets of {n} ({}), recorded as received", types.join(", "))
                    }
                    Some(_) => format!("packets, {time}, recorded as received"),
                    None => format!("{} bytes a frame, {time}", d.record_size),
                };
                let mut out = LivePreview {
                    detail,
                    channels: d
                        .fields
                        .iter()
                        .filter(|f| Some(&f.name) != time_field.as_ref() && Some(&f.name) != d.sequence.as_ref())
                        .map(|f| (f.name.clone(), f.unit.clone()))
                        .collect(),
                    values: Vec::new(),
                    seen_hz: None,
                    raw_ext,
                };
                if read {
                    read_stream(&ep, &d, &mut out)?;
                }
                Ok(out)
            }
            _ => Err("Choose the frames' descriptor to see how they decode".into()),
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

fn preview_file(path: &Path) -> Result<LivePreview, String> {
    let opts = tlmbench_decode::OpenOptions::default();
    let rec = tlmbench_decode::open(path, &opts).map_err(|e| e.to_string())?;
    let info = rec.info();
    Ok(LivePreview {
        detail: format!("{}, {} samples", info.format, info.samples),
        channels: info.channels.iter().map(|c| (c.name.clone(), c.unit.clone())).collect(),
        values: sample_values(rec.as_ref(), 0),
        seen_hz: None,
        raw_ext: None,
    })
}

/// The values of one sample of a recording, by channel name; a channel with none there is left out.
fn sample_values(rec: &dyn tlmbench_core::Recording, sample: usize) -> Vec<(String, f64)> {
    let info = rec.info();
    if sample >= info.samples {
        return Vec::new();
    }
    let held = tlmbench_core::chunks::Held::default();
    info.channels
        .iter()
        .enumerate()
        .map(|(k, c)| (c.name.clone(), rec.value_at(k, sample, &held)))
        .filter(|(_, v)| v.is_finite())
        .collect()
}

/// Reads a stream for a second into a temporary recording (never next to anything of yours), and says what arrived: the
/// latest frame's values and how many frames a second.
fn read_stream(
    ep: &tlmbench_live::Endpoint,
    d: &tlmbench_decode::descriptor::Descriptor,
    out: &mut LivePreview,
) -> Result<(), String> {
    if d.packets.is_some() {
        return Err("A packet stream previews in its own tab once connected".into());
    }
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let base = dir.path().join("preview");
    let src = tlmbench_live::Source::start(ep.clone(), Some(d), &base, &tlmbench_live::Options::default())
        .map_err(|e| e.to_string())?;
    std::thread::sleep(std::time::Duration::from_secs(1));
    // the decoded records, kept until read
    let _keep = src.scratch();
    let health = src.stop();
    if let Some(e) = health.error.clone() {
        return Err(e);
    }
    let tlm = health.decoded.last().cloned();
    let rec = tlm.and_then(|p| tlmbench_decode::open(&p, &tlmbench_decode::OpenOptions::default()).ok());
    match rec {
        Some(rec) if rec.info().samples > 0 => {
            out.seen_hz = Some(health.records_in as f64 / health.seconds.max(1.0));
            // the newest: what the stream says now
            out.values = sample_values(rec.as_ref(), rec.info().samples - 1);
            Ok(())
        }
        _ => Err("Nothing arrived in a second".into()),
    }
}

/// Stops reading a live source; its recording stays open (and complete) in its tab.
#[tauri::command]
fn live_stop(file: u32, files: State<'_, Files>) -> Result<tlmbench_live::Health, String> {
    let l = files.live.lock().unwrap().get(&file).cloned().ok_or("that source is not open")?;
    let h = match l.source.lock().unwrap().take() {
        Some(s) => s.stop(),
        None => return Ok(l.last.lock().unwrap().clone()),
    };
    let _ = l.recording.lock().unwrap().update_files(l.slot, &h.files);
    *l.last.lock().unwrap() = h.clone();
    Ok(h)
}

/// Draw every sample at most draws this many per channel (about 80 MB of reply).
const RAW_MAX: u32 = 10_000_000;

/// One pane (or the overview) of a view batch.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ViewEntry {
    /// Echoed in the reply (the UI's pane number, or the overview's id).
    id: u32,
    channels: Vec<u32>,
    /// Per channel: a time jump over this many median intervals breaks its line (missing: the default, 4).
    #[serde(default)]
    gap_factors: Vec<f64>,
    /// Decimal strings: a JSON number can't hold i64 nanoseconds exactly.
    t0: String,
    t1: String,
    width_px: u32,
    /// Draw every sample: up to this many in view come back raw (0: only up to four per pixel column).
    #[serde(default)]
    raw_max: u32,
    /// Connect lines across gaps (dashed) instead of breaking them (Settings → Gaps in lines).
    #[serde(default)]
    connect_gaps: bool,
    /// Following live at the zoom of the last reply (D-live-09): the time of the UI's newest real point. Only the
    /// points from the start of its bucket on are sent (`m4::tail_from`); the UI keeps the ones before.
    #[serde(default)]
    since: Option<String>,
}

/// Every pane of a tab and the overview, each reduced over its own span and width under one generation, as a
/// batch of the binary wire format (`wire::encode_batch`), so the stack redraws together. `precision` is "coarse"
/// (from the pyramid alone, drawn first on a cold file) or "exact".
#[tauri::command]
async fn view<R: tauri::Runtime>(
    file: u32,
    generation: u32,
    precision: Option<String>,
    entries: Vec<ViewEntry>,
    tab: Option<u32>,
    window: tauri::Window<R>,
    files: State<'_, Files>,
) -> Result<Response, String> {
    let o = files.get(file)?;
    let g = files.group(file);
    // the tab's own Apply to charts (owner, Dec 1: masks are per tab)
    let mask = tab_mask(&o, window.label(), tab);
    let precision = if precision.as_deref() == Some("coarse") { Precision::Coarse } else { Precision::Exact };
    let n = g.as_ref().map_or_else(|| o.recording().info().channels.len(), |g| g.info().channels.len());
    let mut ids = Vec::with_capacity(entries.len());
    let mut requests = Vec::with_capacity(entries.len());
    let mut since = Vec::with_capacity(entries.len());
    for e in entries {
        since.push(e.since.as_deref().map(parse_time).transpose()?);
        let vp = Viewport {
            t0: parse_time(&e.t0)?,
            t1: parse_time(&e.t1)?,
            width_px: e.width_px.clamp(1, 16_384),
            raw_max: e.raw_max.min(RAW_MAX),
        };
        let (channels, gap_factors) = e
            .channels
            .iter()
            .enumerate()
            .filter(|&(_, &c)| (c as usize) < n)
            .map(|(i, &c)| (c as usize, e.gap_factors.get(i).copied().unwrap_or(DEFAULT_FACTOR)))
            .unzip();
        ids.push(e.id);
        requests.push(Request { channels, gap_factors, vp, connect_gaps: e.connect_gaps });
    }
    let bytes = spawn_blocking(move || {
        let started = Instant::now();
        let batch = match &g {
            Some(g) => g.view_batch_masked(&requests, precision, &mask),
            None => o.view_batch_masked(&requests, precision, &mask),
        };
        // channels and panes reduce together: each trace reports the whole call's time
        let us = started.elapsed().as_micros().min(u32::MAX as u128) as u32;
        let parts: Vec<(u32, Vec<u8>)> = ids
            .iter()
            .zip(&requests)
            .zip(&batch)
            .zip(&since)
            .map(|(((&id, r), views), since)| {
                let built_until = views.first().and_then(|v| v.built_until);
                // following: only the points from `since`'s bucket on
                let tails: Vec<Option<(Trace, Vec<u32>)>> =
                    views.iter().map(|v| since.map(|s| m4::tail_from(&v.trace, &v.dashed, s))).collect();
                let outs: Vec<_> = views
                    .iter()
                    .zip(&tails)
                    .map(|(v, tail)| wire::Out {
                        channel: v.channel as u32,
                        trace: tail.as_ref().map_or(&v.trace, |t| &t.0),
                        reduce_us: us,
                        coarse: v.coarse,
                        from_pyramid: v.from_pyramid,
                        dashed: tail.as_ref().map_or(&v.dashed, |t| &t.1),
                    })
                    .collect();
                (id, wire::encode(generation, r.vp, built_until, &outs))
            })
            .collect();
        wire::encode_batch(generation, &parts)
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(Response::new(bytes))
}

/// A channel's sample nearest a time.
#[derive(Serialize)]
struct Nearest {
    channel: u32,
    index: u64,
    t: String,
    /// None for a missing sample (NaN).
    value: Option<f64>,
}

/// Each channel's sample nearest `t`, for hover readouts and cursors: always a real sample.
#[tauri::command]
async fn values_at<R: tauri::Runtime>(
    file: u32,
    channels: Vec<u32>,
    t: String,
    tab: Option<u32>,
    window: tauri::Window<R>,
    files: State<'_, Files>,
) -> Result<Vec<Nearest>, String> {
    let o = files.get(file)?;
    let g = files.group(file);
    let mask = tab_mask(&o, window.label(), tab);
    let t = parse_time(&t)?;
    spawn_blocking(move || {
        let n = g.as_ref().map_or_else(|| o.recording().info().channels.len(), |g| g.info().channels.len());
        let channels: Vec<u32> = channels.into_iter().filter(|&c| (c as usize) < n).collect();
        let chans: Vec<usize> = channels.iter().map(|&c| c as usize).collect();
        if let Some(g) = &g {
            return channels
                .iter()
                .zip(g.readings_masked(&chans, t, &mask))
                .filter_map(|(&c, r)| {
                    r.map(|r| Nearest {
                        channel: c,
                        index: r.index as u64,
                        t: r.t.to_string(),
                        value: (!r.value.is_nan()).then_some(r.value),
                    })
                })
                .collect();
        }
        let Some((i, ts, values)) = o.values_at_masked(&chans, t, &mask) else { return Vec::new() };
        channels
            .iter()
            .zip(values)
            .map(|(&c, v)| Nearest {
                channel: c,
                index: i as u64,
                t: ts.to_string(),
                value: (!v.is_nan()).then_some(v),
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

/// Rows a `rows` call returns at most.
const MAX_ROWS: usize = 10_000;

/// The raw samples in `[t0, t1)`, rows `offset..offset + limit` of them, for a table pane. Little-endian: `TLMR`,
/// u32 channels, u64 the first row's sample index, u64 rows in the span, u32 rows returned, u32 0; then each row's
/// time (i64 ns), then each channel's values for those rows (f64 after scale and offset, NaN where missing).
#[tauri::command]
async fn rows(
    file: u32,
    channels: Vec<u32>,
    span: Span,
    offset: u64,
    limit: u32,
    query: Option<u32>,
    files: State<'_, Files>,
) -> Result<Response, String> {
    let o = files.get(file)?;
    let g = files.group(file);
    if let Some(token) = query {
        let q = files.queries.lock().unwrap().get(&token).cloned().ok_or("that query is gone")?;
        let bytes = spawn_blocking(move || {
            let channels: Vec<usize> = channels.into_iter().map(|c| c as usize).collect();
            encode_query_rows(o.recording(), g.as_deref(), &channels, &q, offset, limit)
        })
        .await
        .map_err(|e| e.to_string())?;
        return Ok(Response::new(bytes));
    }
    let (t0, t1) = (parse_time(&span.t0)?, parse_time(&span.t1)?);
    let bytes = spawn_blocking(move || {
        let channels: Vec<usize> = channels.into_iter().map(|c| c as usize).collect();
        encode_rows(o.recording(), g.as_deref(), &channels, t0, t1, offset, limit)
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(Response::new(bytes))
}

/// A sorted and filtered list of rows (see [`table_query`]).
struct RowQuery {
    /// Index of the span's first sample; `ids` are offsets from it.
    first: usize,
    ids: Vec<u32>,
    /// The filter's matches as runs of time `(first, last)` ns, those closer than 0.25 s joined; empty without a filter.
    hits: Vec<(i64, i64)>,
    /// The rows as bits, once a summary of them was asked for.
    kept: std::sync::OnceLock<summary::Kept>,
}

impl RowQuery {
    fn new(first: usize, ids: Vec<u32>, hits: Vec<(i64, i64)>) -> Self {
        Self { first, ids, hits, kept: Default::default() }
    }

    /// The rows it lists, for a summary.
    fn rows(&self) -> summary::Rows<'_> {
        let count = self.ids.iter().max().map_or(0, |&i| i as usize + 1);
        let kept = self.kept.get_or_init(|| summary::Kept::new(count, &self.ids));
        summary::Rows { first: self.first, count, kept: Some(kept) }
    }
}

/// One column of a table query: `t` (the time) or `c<channel>`.
#[derive(Deserialize)]
struct ColSpec {
    col: String,
    /// The filter text (filters) or whether the sort is descending (sorts).
    #[serde(default)]
    expr: String,
    #[serde(default)]
    desc: bool,
    /// `samples` on the time's filter: it reads in sample numbers, as the Time column of a file with no time shows
    /// them; otherwise in seconds from the start.
    #[serde(default)]
    unit: String,
}

/// A column the table's file can sort and filter by: its own, or (in a tab of several files) any file's, held
/// between that file's samples at the rows' times.
fn own_col(o: &StoreOpened, g: Option<&Group>, c: Col) -> Result<Col, String> {
    let n = g.map_or_else(|| o.recording().info().channels.len(), |g| g.info().channels.len());
    match c {
        Col::Channel(k) if k >= n => Err(format!("no column {k}")),
        c => Ok(c),
    }
}

fn col_of(s: &str, unit: &str) -> Result<Col, String> {
    match s {
        "t" if unit == "samples" => Ok(Col::Sample),
        "t" => Ok(Col::Time),
        _ => s.strip_prefix('c').and_then(|n| n.parse().ok()).map(Col::Channel).ok_or_else(|| format!("column {s:?}")),
    }
}

/// What a table query found.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct QueryDone {
    /// Rows left after the filters.
    matched: u64,
    /// Rows in the span.
    total: u64,
    /// False when it was cancelled (nothing is kept then).
    done: bool,
    /// Matches to step through (runs closer than 0.25 s count as one); 0 without a filter.
    hits: u64,
}

/// Sorts and filters the rows with times in `[t0, t1)` over their whole columns (`token` names the result, which
/// `rows` then pages through; a new query with a token replaces the table's last one via `drop_token`). Progress goes
/// out as `table-progress` events `{ token, done }` (0..1); `table_cancel` stops it.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn table_query<R: tauri::Runtime>(
    file: u32,
    span: Span,
    filters: Vec<ColSpec>,
    sort: Vec<ColSpec>,
    token: u32,
    drop_token: Option<u32>,
    app: AppHandle<R>,
    files: State<'_, Files>,
) -> Result<QueryDone, String> {
    let o = files.get(file)?;
    let g = files.group(file);
    let (t0, t1) = (parse_time(&span.t0)?, parse_time(&span.t1)?);
    let mut fs = Vec::new();
    for f in &filters {
        if let Some(p) = Filter::parse(&f.expr)? {
            fs.push((own_col(&o, g.as_deref(), col_of(&f.col, &f.unit)?)?, p));
        }
    }
    let sort = sort
        .iter()
        .map(|k| Ok(SortKey { col: own_col(&o, g.as_deref(), col_of(&k.col, "")?)?, descending: k.desc }))
        .collect::<Result<Vec<_>, String>>()?;
    let stop = Arc::new(AtomicBool::new(false));
    files.cancels.lock().unwrap().insert(token, stop.clone());
    if let Some(d) = drop_token {
        files.queries.lock().unwrap().remove(&d);
    }
    let got = spawn_blocking(move || {
        let report = progress_events(app, token, stop);
        let total = o.recording().lower_bound(t1).saturating_sub(o.recording().lower_bound(t0)) as u64;
        let filtered = !fs.is_empty();
        let got = match &g {
            Some(g) => g.select_rows((t0, t1), fs, sort, &report),
            None => o.select_rows((t0, t1), fs, sort, &report),
        };
        got.map(|(first, rows)| {
            let hits = if filtered { match_runs(o.recording(), first, &rows.ids) } else { Vec::new() };
            (total, first, rows, hits)
        })
    })
    .await
    .map_err(|e| e.to_string())?;
    files.cancels.lock().unwrap().remove(&token);
    match got {
        None => Ok(QueryDone { matched: 0, total: 0, done: false, hits: 0 }),
        Some((total, first, rows, hits)) => {
            let matched = rows.ids.len() as u64;
            let n = hits.len() as u64;
            files.queries.lock().unwrap().insert(token, Arc::new(RowQuery::new(first, rows.ids, hits)));
            Ok(QueryDone { matched, total, done: true, hits: n })
        }
    }
}

/// A column over the rows its table lists: exact statistics, and the percentiles asked for in their order (null where
/// there is no value).
#[derive(Serialize)]
struct TableSummary {
    #[serde(flatten)]
    stats: ChannelStats,
    percentiles: Vec<Option<f64>>,
}

/// Column `channel` over the rows of query `query` (another file's column held at each row), or, without one, over its
/// samples in `[t0, t1)`, read from the samples: for the rows a filter keeps, and for percentiles (fractions: 0.95), which
/// the pyramid can't answer. No tab's mask applies: a table lists every row. Progress goes out as `table_query`'s does, by
/// `token`; `table_cancel` stops it, and the answer is then null.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn table_summary<R: tauri::Runtime>(
    file: u32,
    channel: u32,
    span: Span,
    query: Option<u32>,
    percentiles: Vec<f64>,
    token: u32,
    app: AppHandle<R>,
    files: State<'_, Files>,
) -> Result<Option<TableSummary>, String> {
    let o = files.get(file)?;
    let g = files.group(file);
    let span = (parse_time(&span.t0)?, parse_time(&span.t1)?);
    let c = channel as usize;
    own_col(&o, g.as_deref(), Col::Channel(c))?;
    let q = match query {
        Some(t) => Some(files.queries.lock().unwrap().get(&t).cloned().ok_or("that query is gone")?),
        None => None,
    };
    let stop = Arc::new(AtomicBool::new(false));
    files.cancels.lock().unwrap().insert(token, stop.clone());
    let got = spawn_blocking(move || {
        let report = progress_events(app, token, stop);
        let s = match (&g, &q) {
            (Some(g), Some(q)) => g.column_summary(c, q.rows(), &percentiles, &report),
            (None, Some(q)) => o.column_summary(c, q.rows(), &percentiles, None, &report),
            (Some(g), None) => g.span_summary(c, span, &percentiles, &report),
            (None, None) => o.column_summary(c, o.rows_in(span), &percentiles, None, &report),
        }?;
        // rows are the primary's samples; a span's are the channel's own file's
        let slot = g.as_ref().map(|g| &g.slots()[if q.is_some() { 0 } else { g.route(c).map_or(0, |(si, _)| si) }]);
        let time = |i: usize| match slot {
            Some(slot) => slot.map().apply(slot.opened.recording().time_at(i)).to_string(),
            None => o.recording().time_at(i).to_string(),
        };
        let percentiles = s.percentiles.iter().map(|&v| (!v.is_nan()).then_some(v)).collect();
        Some(TableSummary { stats: ChannelStats::new(channel, s.stats, time), percentiles })
    })
    .await
    .map_err(|e| e.to_string());
    files.cancels.lock().unwrap().remove(&token);
    got
}

/// A progress callback for a table's work: `table-progress` events `{ token, done }`, ten a second at most, until `stop`.
fn progress_events<R: tauri::Runtime>(
    app: AppHandle<R>,
    token: u32,
    stop: Arc<AtomicBool>,
) -> impl Fn(f64) -> bool + Sync {
    let last = Mutex::new(Instant::now() - Duration::from_secs(1));
    move |done: f64| {
        let mut last = last.lock().unwrap();
        if done >= 1.0 || last.elapsed() > Duration::from_millis(100) {
            *last = Instant::now();
            let _ = app.emit("table-progress", serde_json::json!({ "token": token, "done": done }));
        }
        !stop.load(Ordering::Relaxed)
    }
}

/// The matches of a filter as runs of time: `ids` (offsets from `first`, in any order) sorted by row, then rows
/// closer than 0.25 s joined, as event rules join theirs.
fn match_runs(rec: &dyn tlmbench_core::Recording, first: usize, ids: &[u32]) -> Vec<(i64, i64)> {
    let mut asc;
    let ids = if ids.is_sorted() {
        ids
    } else {
        asc = ids.to_vec();
        asc.sort_unstable();
        &asc
    };
    let times: Vec<i64> = ids.iter().map(|&i| rec.time_at(first + i as usize)).collect();
    table::runs(&times, 250_000_000)
}

/// The `k`th match of a table query's filter, for stepping with ▲ ▼: its run of time (ns as text) and the place of
/// its first row in the query's list.
#[derive(Serialize)]
struct Hit {
    t0: String,
    t1: String,
    pos: u64,
}

#[tauri::command]
fn table_hit(file: u32, token: u32, k: u64, files: State<'_, Files>) -> Result<Option<Hit>, String> {
    let o = files.get(file)?;
    let Some(q) = files.queries.lock().unwrap().get(&token).cloned() else { return Ok(None) };
    let Some(&(t0, t1)) = q.hits.get(k as usize) else { return Ok(None) };
    let row = (o.recording().lower_bound(t0).saturating_sub(q.first)) as u32;
    // the list is in row order unless sorted; either way the first row of the run is the first id at or after `row`
    let pos = if q.ids.is_sorted() {
        q.ids.partition_point(|&i| i < row)
    } else {
        let row = q.ids.iter().copied().filter(|&i| i >= row).min().unwrap_or(row);
        q.ids.iter().position(|&i| i == row).unwrap_or(0)
    };
    Ok(Some(Hit { t0: t0.to_string(), t1: t1.to_string(), pos: pos as u64 }))
}

const MARKS_MAX: usize = 4000;

/// What the charts mark over a span: where a table's filter matches and where Apply to charts leaves rows out, as
/// runs of time (ns as text).
#[derive(Serialize)]
struct Marks {
    hits: Vec<(String, String)>,
    excluded: Vec<(String, String)>,
}

/// The runs (sorted, not overlapping) that touch `[t0, t1)`, with those closer than `min_gap` joined, and joined
/// further until at most `cap` are left.
fn runs_in(runs: &[(i64, i64)], t0: i64, t1: i64, min_gap: i64, cap: usize) -> Vec<(i64, i64)> {
    let a = runs.partition_point(|r| r.1 < t0);
    let b = a + runs[a..].partition_point(|r| r.0 < t1);
    let mut gap = min_gap.max(0);
    loop {
        let mut out: Vec<(i64, i64)> = Vec::new();
        for &(x, y) in &runs[a..b] {
            match out.last_mut() {
                Some(last) if x - last.1 <= gap => last.1 = y,
                _ => out.push((x, y)),
            }
        }
        if out.len() <= cap {
            return out;
        }
        gap = (gap * 2).max(1);
    }
}

/// The marks for a span drawn `width_px` wide: the filter matches of a query (`token`, none without a filter) and
/// the rows any table's Apply to charts leaves out. Runs under a pixel apart are joined, and there are at most 4000
/// of each.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
fn table_marks<R: tauri::Runtime>(
    file: u32,
    token: Option<u32>,
    t0: String,
    t1: String,
    width_px: u32,
    tab: Option<u32>,
    window: tauri::Window<R>,
    files: State<'_, Files>,
) -> Result<Marks, String> {
    let o = files.get(file)?;
    let (t0, t1) = (parse_time(&t0)?, parse_time(&t1)?);
    let px = ((t1 as i128 - t0 as i128) / i128::from(width_px.max(1))).clamp(1, i64::MAX as i128) as i64;
    let text = |v: Vec<(i64, i64)>| v.into_iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
    let hits = token
        .and_then(|t| files.queries.lock().unwrap().get(&t).cloned())
        .map(|q| runs_in(&q.hits, t0, t1, px, MARKS_MAX))
        .unwrap_or_default();
    let rec = o.recording();
    let mask = tab_mask(&o, window.label(), tab);
    let timed: Vec<(i64, i64)> = mask.runs().iter().map(|r| (rec.time_at(r.start), rec.time_at(r.end - 1))).collect();
    Ok(Marks { hits: text(hits), excluded: text(runs_in(&timed, t0, t1, px, MARKS_MAX)) })
}

/// Apply to charts: leaves the rows the filters don't pass out of every chart, statistic and value of the file that
/// tab `tab` asks for, and no other tab's (`owner` names the table; a new call replaces its last). Always over the
/// whole file. `table_unmask` takes it back.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
async fn table_mask<R: tauri::Runtime>(
    file: u32,
    tab: u32,
    owner: u32,
    filters: Vec<ColSpec>,
    token: u32,
    app: AppHandle<R>,
    window: tauri::Window<R>,
    files: State<'_, Files>,
) -> Result<QueryDone, String> {
    let o = files.get(file)?;
    let scope = mask_scope(window.label(), tab);
    let g = files.group(file);
    let mut fs = Vec::new();
    for f in &filters {
        if let Some(p) = Filter::parse(&f.expr)? {
            fs.push((own_col(&o, g.as_deref(), col_of(&f.col, &f.unit)?)?, p));
        }
    }
    if fs.is_empty() {
        o.set_mask(&scope, owner, None);
        return Ok(QueryDone { matched: 0, total: 0, done: true, hits: 0 });
    }
    let stop = Arc::new(AtomicBool::new(false));
    files.cancels.lock().unwrap().insert(token, stop.clone());
    let info = o.recording().info().clone();
    let (t0, t1) = (info.t_first.unwrap_or(0), info.t_last.map_or(1, |t| t + 1));
    let o2 = o.clone();
    let got = spawn_blocking(move || {
        let report = move |done: f64| {
            let _ = app.emit("table-progress", serde_json::json!({ "token": token, "done": done }));
            !stop.load(Ordering::Relaxed)
        };
        match &g {
            Some(g) => g.filter_mask((t0, t1), fs, &report),
            None => o2.filter_mask((t0, t1), fs, None, &report),
        }
    })
    .await
    .map_err(|e| e.to_string())?;
    files.cancels.lock().unwrap().remove(&token);
    match got {
        None => Ok(QueryDone { matched: 0, total: 0, done: false, hits: 0 }),
        Some(mask) => {
            let total = info.samples as u64;
            let excluded = mask.excluded() as u64;
            o.set_mask(&scope, owner, Some(mask));
            Ok(QueryDone { matched: total - excluded, total, done: true, hits: 0 })
        }
    }
}

/// Takes back what `table_mask` left out for table `owner` of tab `tab`, or for every table of the tab without an
/// owner (the tab closed).
#[tauri::command]
fn table_unmask<R: tauri::Runtime>(
    file: u32,
    tab: u32,
    owner: Option<u32>,
    window: tauri::Window<R>,
    files: State<'_, Files>,
) -> Result<(), String> {
    let o = files.get(file)?;
    let scope = mask_scope(window.label(), tab);
    match owner {
        Some(owner) => o.set_mask(&scope, owner, None),
        None => o.drop_masks(|s| s == scope),
    }
    Ok(())
}

/// Stops a running `table_query`.
#[tauri::command]
fn table_cancel(token: u32, files: State<'_, Files>) {
    if let Some(c) = files.cancels.lock().unwrap().get(&token) {
        c.store(true, Ordering::Relaxed);
    }
}

/// Whether a filter's text is understood: the problem, or nothing.
#[tauri::command]
fn filter_check(expr: String) -> Option<String> {
    Filter::parse(&expr).err()
}

/// A `rows` reply for rows `offset..offset + limit` of a query's list, flagged `1` at byte 28 with each row's
/// sample index (u64) between the times and the values. Runs of consecutive rows are read together.
fn encode_query_rows(
    rec: &dyn tlmbench_core::Recording,
    group: Option<&Group>,
    channels: &[usize],
    q: &RowQuery,
    offset: u64,
    limit: u32,
) -> Vec<u8> {
    let own = rec.info().channels.len();
    let n = group.map_or(own, |g| g.info().channels.len());
    let chans: Vec<usize> = channels.iter().copied().filter(|&c| c < n).collect();
    let start = (offset as usize).min(q.ids.len());
    let end = start + (q.ids.len() - start).min(limit as usize).min(MAX_ROWS);
    let window = &q.ids[start..end];
    let k = window.len();
    let mut times: Vec<i64> = Vec::with_capacity(k);
    let mut index: Vec<u64> = Vec::with_capacity(k);
    let mut cols: Vec<Vec<f64>> = vec![Vec::with_capacity(k); chans.len()];
    let mut at = 0;
    while at < k {
        let mut e = at + 1;
        while e < k && window[e] == window[e - 1] + 1 {
            e += 1;
        }
        let (a, b) = (q.first + window[at] as usize, q.first + window[e - 1] as usize + 1);
        times.extend(rec.read_times(a, b));
        index.extend((a..b).map(|i| i as u64));
        for (col, &c) in cols.iter_mut().zip(&chans) {
            if c < own {
                let (scale, off) = rec.scale_offset(c);
                col.extend(rec.read(c, a, b).to_f64(scale, off));
            }
        }
        at = e;
    }
    // another file's columns follow the rows' times, held between their samples
    if let Some(g) = group {
        for (col, &c) in cols.iter_mut().zip(&chans) {
            if c >= own {
                *col = g.held_column(c, &times);
            }
        }
    }
    let mut out = Vec::with_capacity(32 + 8 * k * (2 + chans.len()));
    out.extend_from_slice(b"TLMR");
    out.extend_from_slice(&(chans.len() as u32).to_le_bytes());
    out.extend_from_slice(&(q.first as u64).to_le_bytes());
    out.extend_from_slice(&(q.ids.len() as u64).to_le_bytes());
    out.extend_from_slice(&(k as u32).to_le_bytes());
    out.extend_from_slice(&1u32.to_le_bytes());
    times.iter().for_each(|t| out.extend_from_slice(&t.to_le_bytes()));
    index.iter().for_each(|i| out.extend_from_slice(&i.to_le_bytes()));
    cols.iter().flatten().for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
    out
}

/// A `rows` reply (see [`rows`]); channels past the recording's are left out.
fn encode_rows(
    rec: &dyn tlmbench_core::Recording,
    group: Option<&Group>,
    channels: &[usize],
    t0: i64,
    t1: i64,
    offset: u64,
    limit: u32,
) -> Vec<u8> {
    let own = rec.info().channels.len();
    let n = group.map_or(own, |g| g.info().channels.len());
    let chans: Vec<usize> = channels.iter().copied().filter(|&c| c < n).collect();
    let a = rec.lower_bound(t0);
    let b = rec.lower_bound(t1).max(a);
    let start = (a as u64).saturating_add(offset).min(b as u64) as usize;
    let end = start + (b - start).min(limit as usize).min(MAX_ROWS);
    let k = end - start;
    let mut out = Vec::with_capacity(32 + 8 * k * (1 + chans.len()));
    out.extend_from_slice(b"TLMR");
    out.extend_from_slice(&(chans.len() as u32).to_le_bytes());
    out.extend_from_slice(&(start as u64).to_le_bytes());
    out.extend_from_slice(&((b - a) as u64).to_le_bytes());
    out.extend_from_slice(&(k as u32).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    let times = rec.read_times(start, end);
    for t in &times {
        out.extend_from_slice(&t.to_le_bytes());
    }
    for &c in &chans {
        let values = match group {
            Some(g) if c >= own => g.held_column(c, &times),
            _ => {
                let (scale, off) = rec.scale_offset(c);
                rec.read(c, start, end).to_f64(scale, off)
            }
        };
        for v in values {
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
    out
}

/// Exact statistics of a channel over a span.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ChannelStats {
    channel: u32,
    count: u64,
    min: Option<f64>,
    min_t: Option<String>,
    max: Option<f64>,
    max_t: Option<String>,
    mean: Option<f64>,
    std: Option<f64>,
}

impl ChannelStats {
    /// `time` gives a sample's time, in ns as text.
    fn new(channel: u32, s: tlmbench_core::pyramid::Stats, time: impl Fn(usize) -> String) -> Self {
        let num = |v: f64| (!v.is_nan()).then_some(v);
        ChannelStats {
            channel,
            count: s.count,
            min: s.min.map(|m| m.0),
            min_t: s.min.map(|m| time(m.1)),
            max: s.max.map(|m| m.0),
            max_t: s.max.map(|m| time(m.1)),
            mean: num(s.mean),
            std: num(s.std),
        }
    }
}

#[derive(Deserialize)]
struct Span {
    t0: String,
    t1: String,
}

/// What one widget reads (see [`widgets_frame`]).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct WidgetAsk {
    channel: u32,
    #[serde(default)]
    minmax: bool,
    #[serde(default)]
    run: bool,
    /// Pixel columns of the view's trace (0: none).
    #[serde(default)]
    trace: u32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct WidgetAnswer {
    value: Option<f64>,
    min: Option<f64>,
    max: Option<f64>,
    run_start: Option<String>,
    /// `[x0, y0, x1, y1, ...]`: fractions of the view and values (null where the line breaks).
    trace: Vec<Option<f32>>,
}

#[derive(Serialize)]
struct WidgetsFrame {
    index: u64,
    t: String,
    widgets: Vec<WidgetAnswer>,
}

/// Every widget of a Gauges pane in one call: the value at `t` (the nearest sample), the lowest and highest value
/// from the start of `view` to `t`, and the time the current run of equal values began. None (null) for an empty
/// recording; min and max are null until the pyramid is built.
#[tauri::command]
async fn widgets_frame<R: tauri::Runtime>(
    file: u32,
    t: String,
    view: Span,
    widgets: Vec<WidgetAsk>,
    tab: Option<u32>,
    window: tauri::Window<R>,
    files: State<'_, Files>,
) -> Result<Option<WidgetsFrame>, String> {
    let o = files.get(file)?;
    let g = files.group(file);
    let mask = tab_mask(&o, window.label(), tab);
    let (t, v0, v1) = (parse_time(&t)?, parse_time(&view.t0)?, parse_time(&view.t1)?);
    spawn_blocking(move || {
        let n = g.as_ref().map_or_else(|| o.recording().info().channels.len(), |g| g.info().channels.len());
        let reqs: Vec<tlmbench_store::widgets::WidgetReq> = widgets
            .iter()
            .map(|w| tlmbench_store::widgets::WidgetReq {
                channel: (w.channel as usize).min(n.saturating_sub(1)),
                minmax: w.minmax,
                run: w.run,
                trace: w.trace.min(600),
            })
            .collect();
        let frame = match &g {
            Some(g) => g.widgets_frame_masked(t, (v0, v1), &reqs, &mask),
            None => o.widgets_frame_masked(t, (v0, v1), &reqs, &mask),
        };
        frame.map(|f| WidgetsFrame {
            index: f.index as u64,
            t: f.t.to_string(),
            widgets: f
                .widgets
                .into_iter()
                .map(|w| WidgetAnswer {
                    value: w.value,
                    min: w.min,
                    max: w.max,
                    run_start: w.run_start.map(|t| t.to_string()),
                    trace: w.trace.iter().flat_map(|&(x, y)| [Some(x), (!y.is_nan()).then_some(y)]).collect(),
                })
                .collect(),
        })
    })
    .await
    .map_err(|e| e.to_string())
}

/// What an XY pane asks for (see [`xy_points`]).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct XyAsk {
    x: u32,
    ys: Vec<u32>,
    /// `[x0, x1, y0, y1]` of a zoomed pane.
    rect: Option<[f64; 4]>,
    grid: (u32, u32),
    max_points: Option<u32>,
}

/// Points of Y channels against an X channel over a span, reduced to a pixel grid (see `tlmbench_store::xy`).
/// Little-endian: `TLMX`, u32 series, u32 flags (bit 0 sampled, bit 1 has a range), u32 0, f64 x0, x1, y0, y1; then
/// per series u32 channel, u32 n, and n × i64 time (ns), n × f64 x, n × f64 y (NaN pairs break the line).
#[tauri::command]
async fn xy_points<R: tauri::Runtime>(
    file: u32,
    span: Span,
    ask: XyAsk,
    tab: Option<u32>,
    window: tauri::Window<R>,
    files: State<'_, Files>,
) -> Result<Response, String> {
    let o = files.get(file)?;
    let g = files.group(file);
    let mask = tab_mask(&o, window.label(), tab);
    let (t0, t1) = (parse_time(&span.t0)?, parse_time(&span.t1)?);
    let bytes = spawn_blocking(move || {
        let n = g.as_ref().map_or_else(|| o.recording().info().channels.len(), |g| g.info().channels.len()) as u32;
        let ok = |c: &u32| *c < n;
        let q = tlmbench_store::xy::XyReq {
            x: ask.x.min(n.saturating_sub(1)) as usize,
            ys: ask.ys.iter().filter(|c| ok(c)).map(|&c| c as usize).collect(),
            t0,
            t1,
            rect: ask.rect,
            grid: ask.grid,
            max_points: ask.max_points.unwrap_or(100_000) as usize,
        };
        let r = match &g {
            Some(g) => g.xy_points_masked(&q, &mask).ok_or_else(|| "no such channel".to_string())?,
            None => o.xy_points_masked(&q, None, &mask),
        };
        let mut out = Vec::with_capacity(48 + r.series.iter().map(|s| 8 + 24 * s.x.len()).sum::<usize>());
        out.extend_from_slice(b"TLMX");
        out.extend_from_slice(&(r.series.len() as u32).to_le_bytes());
        out.extend_from_slice(&(u32::from(r.sampled) | (u32::from(r.range.is_some()) << 1)).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        for v in r.range.unwrap_or([f64::NAN; 4]) {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for s in &r.series {
            out.extend_from_slice(&(s.channel as u32).to_le_bytes());
            out.extend_from_slice(&(s.x.len() as u32).to_le_bytes());
            s.t.iter().for_each(|t| out.extend_from_slice(&t.to_le_bytes()));
            s.x.iter().for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
            s.y.iter().for_each(|v| out.extend_from_slice(&v.to_le_bytes()));
        }
        Ok::<_, String>(out)
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(Response::new(bytes))
}

/// Exact stats of each channel over `[t0, t1)`; None until the pyramid is built (exact answers wait for it).
#[tauri::command]
async fn stats<R: tauri::Runtime>(
    file: u32,
    channels: Vec<u32>,
    span: Span,
    tab: Option<u32>,
    window: tauri::Window<R>,
    files: State<'_, Files>,
) -> Result<Option<Vec<ChannelStats>>, String> {
    let o = files.get(file)?;
    let g = files.group(file);
    let mask = tab_mask(&o, window.label(), tab);
    let (t0, t1) = (parse_time(&span.t0)?, parse_time(&span.t1)?);
    spawn_blocking(move || {
        let n = g.as_ref().map_or_else(|| o.recording().info().channels.len(), |g| g.info().channels.len());
        let channels: Vec<u32> = channels.into_iter().filter(|&c| (c as usize) < n).collect();
        let chans: Vec<usize> = channels.iter().map(|&c| c as usize).collect();
        let all = match &g {
            Some(g) => g.stats_masked(&chans, t0, t1, &mask)?,
            None => o.stats_masked(&chans, t0, t1, &mask)?,
        };
        Some(
            channels
                .iter()
                .zip(all)
                .map(|(&c, s)| {
                    ChannelStats::new(c, s, |i| {
                        match g.as_ref().and_then(|g| g.route(c as usize).map(|(si, _)| &g.slots()[si])) {
                            Some(slot) => slot.map().apply(slot.opened.recording().time_at(i)).to_string(),
                            None => o.recording().time_at(i).to_string(),
                        }
                    })
                })
                .collect(),
        )
    })
    .await
    .map_err(|e| e.to_string())
}

/// A view shared in a folder (`.tlmbench/views/<file>`): its file name and its contents, or why it can't be read.
#[derive(Serialize)]
struct SharedView {
    file: String,
    view: Option<serde_json::Value>,
    error: Option<String>,
}

/// Where a folder's shared views live.
fn views_dir(folder: &str) -> std::path::PathBuf {
    Path::new(folder).join(".tlmbench").join("views")
}

/// The views shared in `folder`, by file name (none when it has no `.tlmbench/views/`). Only reads.
#[tauri::command]
async fn shared_views(folder: String) -> Result<Vec<SharedView>, String> {
    spawn_blocking(move || {
        let Ok(dir) = std::fs::read_dir(views_dir(&folder)) else { return Vec::new() };
        let mut out: Vec<SharedView> = dir
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|f| f.ends_with(".tlmview.json"))
            .map(|file| {
                let read = std::fs::read_to_string(views_dir(&folder).join(&file))
                    .map_err(|e| e.to_string())
                    .and_then(|t| serde_json::from_str(&t).map_err(|e| e.to_string()));
                let (view, error) = match read {
                    Ok(v) => (Some(v), None),
                    Err(e) => (None, Some(e)),
                };
                SharedView { file, view, error }
            })
            .collect();
        out.sort_by(|a, b| a.file.cmp(&b.file));
        out
    })
    .await
    .map_err(|e| e.to_string())
}

/// Who shares a view: the account name.
fn user_name() -> Option<String> {
    ["USER", "USERNAME"].iter().find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
}

/// Share…: writes `view` (with `by` set to the account name) to `folder/.tlmbench/views/<file>`, the one write into a
/// folder besides exports, and only when asked. `file` is a bare `*.tlmview.json` name.
#[tauri::command]
async fn share_view(folder: String, file: String, mut view: serde_json::Value) -> Result<String, String> {
    let bare = Path::new(&file).file_name().is_some_and(|n| n == file.as_str());
    if !bare || !file.ends_with(".tlmview.json") {
        return Err(format!("{file:?} isn't a view file name"));
    }
    if let (Some(o), Some(by)) = (view.as_object_mut(), user_name()) {
        o.insert("by".into(), by.into());
    }
    spawn_blocking(move || {
        let dir = views_dir(&folder);
        std::fs::create_dir_all(&dir).map_err(|e| format!("can't write to {}: {e}", dir.display()))?;
        let path = dir.join(&file);
        let text = serde_json::to_string_pretty(&view).map_err(|e| e.to_string())? + "\n";
        tlmbench_decode::whole::write(Path::new(&path), text)
            .map_err(|e| format!("can't write {}: {e}", path.display()))?;
        Ok(path.display().to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------------------------------------------------------
// Shared configuration: the folder's `.tlmbench/` (Share…, Use the folder's, Export…)

/// The `.tlmbench/` of the folder Explorer shows.
fn tlm_dir(folder: &str) -> std::path::PathBuf {
    Path::new(folder).join(".tlmbench")
}

/// Fills in the identity of each recording the UI named by its open file's id.
fn resolve_own(own: &mut tlmbench_store::config::Own, files: &Files) {
    for r in &mut own.recordings {
        if let (true, Some(id)) = (r.identity.is_empty(), r.file)
            && let Ok(b) = files.base(id)
        {
            r.identity = b.identity().to_owned();
        }
    }
}

/// The shared events files of the folder that name an open recording by an old name (it was renamed or moved): the
/// UI offers to update them in one click. Only reads.
#[tauri::command]
async fn shared_renames(
    folder: String,
    mut recordings: Vec<tlmbench_store::config::Recording>,
    files: State<'_, Files>,
) -> Result<Vec<tlmbench_store::config::Renamed>, String> {
    let mut own = tlmbench_store::config::Own { recordings: std::mem::take(&mut recordings), ..Default::default() };
    resolve_own(&mut own, &files);
    spawn_blocking(move || tlmbench_store::config::renamed_recordings(&tlm_dir(&folder), &own.recordings))
        .await
        .map_err(|e| e.to_string())
}

/// Writes the recordings' current names into the shared events files that hold an old one: a user's click, and the
/// only thing it changes in the folder. Returns how many files it rewrote.
#[tauri::command]
async fn shared_renames_apply(
    folder: String,
    recordings: Vec<tlmbench_store::config::Recording>,
    files: State<'_, Files>,
) -> Result<usize, String> {
    let mut own = tlmbench_store::config::Own { recordings, ..Default::default() };
    resolve_own(&mut own, &files);
    spawn_blocking(move || tlmbench_store::config::update_renamed(&tlm_dir(&folder), &own.recordings))
        .await
        .map_err(|e| e.to_string())?
}

/// What `config_use` tells the UI about the folder it was pointed at.
#[derive(Serialize)]
struct ConfigFolder {
    /// The `.tlmbench/` read alongside the cache: the nearest one at or above the folder.
    dir: Option<String>,
    /// Its categories, widgets and icons (the app's settings own those).
    from: tlmbench_store::config::FromFolder,
    /// Names of the recipes and check sets it holds, so the lists can mark them as shared.
    recipes: Vec<String>,
    checks: Vec<String>,
    /// Files in it that don't read, with why.
    problems: Vec<tlmbench_store::config::Problem>,
    /// False when the folder looks read-only: Share offers Export file… from the start (sheet A6).
    writable: bool,
}

/// Points the app at a folder's shared configuration: recipes, check sets, import profiles, decoders and events of
/// the nearest `.tlmbench/` are read besides the cache from now on (yours win a name). Only reads.
#[tauri::command]
async fn config_use<R: tauri::Runtime>(folder: Option<String>, app: AppHandle<R>) -> Result<ConfigFolder, String> {
    spawn_blocking(move || {
        let dir =
            folder.as_deref().filter(|f| !f.is_empty()).and_then(|f| tlmbench_store::config::nearest(Path::new(f)));
        tlmbench_store::config::set_overlay(dir.iter().cloned().collect());
        tlmbench_decode::descriptor::set_config_dirs(Vec::new());
        // the folder's own sandboxed plugins come and go with it
        let files = app.state::<Files>();
        if files.plugins.set_shared(dir.as_ref().map(|d| d.join("plugins"))) {
            files.plugins.scan(plugins::own_dir(&app));
            // and watched with yours, so a plugin built again there reloads by itself
            files.plugins.watch(&app, plugins::own_dir(&app));
        }
        // where Share writes: the folder's own .tlmbench/ (as config_scan), not the nearest one above it
        let writable =
            folder.as_deref().filter(|f| !f.is_empty()).is_some_and(|f| tlmbench_store::config::writable(&tlm_dir(f)));
        let Some(d) = dir else {
            return ConfigFolder {
                dir: None,
                from: Default::default(),
                recipes: vec![],
                checks: vec![],
                problems: vec![],
                writable,
            };
        };
        let dirs = std::slice::from_ref(&d);
        ConfigFolder {
            dir: Some(d.display().to_string()),
            from: tlmbench_store::config::from_folder(&d),
            recipes: tlmbench_store::config::shared_recipes(dirs).into_iter().map(|r| r.name).collect(),
            checks: tlmbench_store::config::shared_sets(dirs).into_iter().map(|s| s.name).collect(),
            problems: tlmbench_store::config::validate(&d),
            writable,
        }
    })
    .await
    .map_err(|e| e.to_string())
}

/// The Share dialog's rows: every object you have against the folder's `.tlmbench/`.
#[derive(Serialize)]
struct ConfigScan {
    rows: Vec<tlmbench_store::config::Row>,
    problems: Vec<tlmbench_store::config::Problem>,
    /// False when the folder looks read-only: the dialog offers Export instead of Share.
    writable: bool,
    /// The folder is a git repository, so Share can offer a `.gitignore` line for the recordings.
    git: bool,
}

#[tauri::command]
async fn config_scan(
    folder: String,
    mut own: tlmbench_store::config::Own,
    files: State<'_, Files>,
) -> Result<ConfigScan, String> {
    resolve_own(&mut own, &files);
    let root = files.store.root().to_owned();
    spawn_blocking(move || {
        let dir = tlm_dir(&folder);
        let (theirs, problems) = tlmbench_store::config::read_folder(&dir);
        let mine = tlmbench_store::config::for_folder(&root, &dir, tlmbench_store::config::cache_items(&root, &own));
        let _ = tlmbench_store::config::save_mirror(&root, &own);
        ConfigScan {
            rows: tlmbench_store::config::compare(&mine, &theirs),
            problems,
            writable: tlmbench_store::config::writable(&dir),
            git: Path::new(&folder).join(".git").exists(),
        }
    })
    .await
    .map_err(|e| e.to_string())
}

/// Keeps the app's own settings (categories, widgets, icons, layouts, open recordings) in the cache root, where
/// `tlmbench config export` finds them.
#[tauri::command]
async fn config_mirror(mut own: tlmbench_store::config::Own, files: State<'_, Files>) -> Result<(), String> {
    resolve_own(&mut own, &files);
    let root = files.store.root().to_owned();
    spawn_blocking(move || tlmbench_store::config::save_mirror(&root, &own).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

/// A row key as the dialog sends it: `kind:path`.
fn wanted(keys: &[String], i: &tlmbench_store::config::Item) -> bool {
    let k = format!(
        "{}:{}",
        serde_json::to_value(i.kind).ok().and_then(|v| v.as_str().map(str::to_owned)).unwrap_or_default(),
        i.key()
    );
    keys.contains(&k)
}

/// Share…: writes the chosen objects to the folder's `.tlmbench/` (only what changed; events merge by id), the one
/// write into a folder besides exports, and only when asked. Returns the files written.
#[tauri::command]
async fn config_share(
    folder: String,
    mut own: tlmbench_store::config::Own,
    keys: Vec<String>,
    files: State<'_, Files>,
) -> Result<Vec<String>, String> {
    resolve_own(&mut own, &files);
    let root = files.store.root().to_owned();
    let by = user_name();
    spawn_blocking(move || {
        let mut own = own;
        for v in &mut own.views {
            if let (Some(o), Some(by)) = (v.view.as_object_mut(), &by) {
                o.entry("by").or_insert_with(|| by.clone().into());
            }
        }
        for w in &mut own.widgets {
            if w.by.is_none() {
                w.by = by.clone();
            }
        }
        let dir = tlm_dir(&folder);
        let items: Vec<_> =
            tlmbench_store::config::for_folder(&root, &dir, tlmbench_store::config::cache_items(&root, &own))
                .into_iter()
                .filter(|i| wanted(&keys, i))
                .collect();
        tlmbench_store::config::share(&dir, &items).map_err(|e| format!("can't write to {}: {e}", dir.display()))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// What Use the folder's brings back: the objects the app's settings own.
#[derive(Serialize)]
struct Pulled {
    from: tlmbench_store::config::FromFolder,
    views: Vec<tlmbench_store::config::View>,
    /// The keys taken.
    taken: Vec<String>,
}

/// Use the folder's: copies the chosen objects of the folder's `.tlmbench/` into the cache (recipes, check sets,
/// import profiles, decoders, time maps, events) and returns the ones the settings own (categories, widgets, icons,
/// layouts) for the UI to take. Reads the folder, writes only the app cache.
#[tauri::command]
async fn config_pull(
    folder: String,
    mut own: tlmbench_store::config::Own,
    keys: Vec<String>,
    files: State<'_, Files>,
) -> Result<Pulled, String> {
    resolve_own(&mut own, &files);
    let root = files.store.root().to_owned();
    spawn_blocking(move || {
        let dir = tlm_dir(&folder);
        let (theirs, _) = tlmbench_store::config::read_folder(&dir);
        let chosen: Vec<_> = theirs.into_iter().filter(|i| wanted(&keys, i)).collect();
        let taken = tlmbench_store::config::pull(&root, &chosen, &own).map_err(|e| e.to_string())?;
        let mut from = tlmbench_store::config::from_folder(&dir);
        let has = |kind, key_ends: &dyn Fn(&str) -> bool| chosen.iter().any(|i| i.kind == kind && key_ends(&i.key()));
        if !has(tlmbench_store::config::Kind::Categories, &|_| true) {
            from.categories.clear();
        }
        if !has(tlmbench_store::config::Kind::Alignment, &|_| true) {
            from.alignment = None;
        }
        if !has(tlmbench_store::config::Kind::Channels, &|_| true) {
            from.channels.clear();
        }
        from.widgets
            .retain(|w| has(tlmbench_store::config::Kind::Widgets, &|k| k.rsplit('/').next() == Some(w.id.as_str())));
        from.icons.retain(|i| has(tlmbench_store::config::Kind::Icons, &|k| k == format!("icons/{}.svg", i.name)));
        let views = chosen
            .iter()
            .filter(|i| i.kind == tlmbench_store::config::Kind::Views)
            .filter_map(|i| {
                let file = i.files[0].0.rsplit('/').next()?.to_owned();
                Some(tlmbench_store::config::View { file, view: serde_json::from_slice(&i.files[0].1).ok()? })
            })
            .collect();
        Ok(Pulled { from, views, taken })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Export…: everything you have, as a `.tlmbench/` folder at `out` (a read-only folder can't be shared to; the same
/// as `tlmbench config export`).
#[tauri::command]
async fn config_export(
    out: String,
    mut own: tlmbench_store::config::Own,
    files: State<'_, Files>,
) -> Result<Vec<String>, String> {
    resolve_own(&mut own, &files);
    let root = files.store.root().to_owned();
    spawn_blocking(move || tlmbench_store::config::export(&root, &own, Path::new(&out)).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

/// Share's `.gitignore` line for recordings: adds `*.csv`-style patterns for the folder's recording files to the
/// folder's `.gitignore` (creating it), unless they are in it. Only when asked, only in a git repository.
#[tauri::command]
async fn config_gitignore(folder: String, lines: Vec<String>) -> Result<Vec<String>, String> {
    spawn_blocking(move || {
        let path = Path::new(&folder).join(".gitignore");
        if !Path::new(&folder).join(".git").exists() {
            return Err("that folder isn't a git repository".to_owned());
        }
        let old = std::fs::read_to_string(&path).unwrap_or_default();
        let add: Vec<String> =
            lines.into_iter().filter(|l| !l.trim().is_empty() && !old.lines().any(|o| o.trim() == l.trim())).collect();
        if !add.is_empty() {
            let mut text = old;
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(&add.join("\n"));
            text.push('\n');
            tlmbench_decode::whole::write(Path::new(&path), text)
                .map_err(|e| format!("can't write {}: {e}", path.display()))?;
        }
        Ok(add)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A file's alignment as the UI keeps it, with the open files it is between.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct TimeMapIn {
    /// The folder Explorer shows (names are relative to it) and the two files' ids.
    folder: String,
    primary: u32,
    file: u32,
    method: String,
    #[serde(default)]
    seconds: f64,
    #[serde(default)]
    channel: String,
    #[serde(default)]
    in_target: String,
    #[serde(default)]
    plugin: String,
    #[serde(default)]
    params: String,
    #[serde(default)]
    locked: bool,
    /// `[t_file, t_shared]` in nanoseconds as decimal strings.
    #[serde(default)]
    knots: Vec<[String; 2]>,
    #[serde(default)]
    pairs: Vec<[f64; 2]>,
}

/// A file's name for a time map: relative to the folder with `/`, else the path.
fn rel_name(folder: &str, path: &Path) -> String {
    match tlmbench_store::config::relative_name(Path::new(folder), path) {
        Some(r) if !folder.is_empty() => r,
        _ => path.to_string_lossy().into_owned(),
    }
}

/// The alignment of a file against its tab's primary, kept per pair in the app cache (`timemaps/`) in the form
/// Share writes, so the pair opens aligned the next time.
#[tauri::command]
async fn timemap_save(map: TimeMapIn, files: State<'_, Files>) -> Result<(), String> {
    let (a, b) = (files.base(map.primary)?, files.base(map.file)?);
    let root = files.store.root().to_owned();
    spawn_blocking(move || {
        let knots = map
            .knots
            .iter()
            .map(|[f, s]| {
                Ok([f.parse::<i64>().map_err(|e| e.to_string())?, s.parse::<i64>().map_err(|e| e.to_string())?])
            })
            .collect::<Result<Vec<_>, String>>()?;
        let t = tlmbench_store::config::TimeMapFile {
            schema: tlmbench_store::config::SCHEMA,
            primary: rel_name(&map.folder, &a.recording().info().path),
            file: rel_name(&map.folder, &b.recording().info().path),
            primary_id: a.identity().to_owned(),
            file_id: b.identity().to_owned(),
            method: map.method,
            seconds: map.seconds,
            channel: map.channel,
            in_target: map.in_target,
            plugin: map.plugin,
            params: map.params,
            locked: map.locked,
            knots,
            pairs: map.pairs,
        };
        let dir = root.join("timemaps");
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let path = dir.join(t.file_name());
        let text = tlmbench_store::config::timemap_to_toml(&t);
        if std::fs::read_to_string(&path).is_ok_and(|old| old == text) {
            return Ok(());
        }
        tlmbench_decode::whole::write(Path::new(&path), text)
            .map_err(|e| format!("can't write {}: {e}", path.display()))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The saved alignment for a pair, as the UI keeps it.
#[derive(Serialize)]
struct SavedMap {
    method: String,
    seconds: f64,
    channel: String,
    in_target: String,
    plugin: String,
    params: String,
    locked: bool,
    knots: Vec<[String; 2]>,
    pairs: Vec<[f64; 2]>,
}

/// The saved alignment for two open files: yours first, then the folder's `.tlmbench/timemaps/`; matched by the
/// files' identities, else by their paths relative to the folder.
#[tauri::command]
async fn timemap_find(
    folder: String,
    primary: u32,
    file: u32,
    files: State<'_, Files>,
) -> Result<Option<SavedMap>, String> {
    let (a, b) = (files.base(primary)?, files.base(file)?);
    let root = files.store.root().to_owned();
    spawn_blocking(move || {
        let (pn, fnm) = (rel_name(&folder, &a.recording().info().path), rel_name(&folder, &b.recording().info().path));
        let mut dirs = vec![root.join("timemaps")];
        dirs.extend(tlmbench_store::config::overlay().into_iter().map(|d| d.join("timemaps")));
        for d in dirs {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            let mut maps: Vec<_> = rd
                .flatten()
                .filter_map(|e| {
                    tlmbench_store::config::timemap_from_toml(&std::fs::read_to_string(e.path()).ok()?).ok()
                })
                .collect();
            maps.sort_by_key(|m| m.file_name());
            let by_id = |m: &tlmbench_store::config::TimeMapFile| {
                !m.primary_id.is_empty() && m.primary_id == a.identity() && m.file_id == b.identity()
            };
            if let Some(m) = maps.into_iter().find(|m| by_id(m) || (m.primary == pn && m.file == fnm)) {
                return Ok(Some(SavedMap {
                    method: m.method,
                    seconds: m.seconds,
                    channel: m.channel,
                    in_target: m.in_target,
                    plugin: m.plugin,
                    params: m.params,
                    locked: m.locked,
                    knots: m.knots.iter().map(|k| [k[0].to_string(), k[1].to_string()]).collect(),
                    pairs: m.pairs,
                }));
            }
        }
        Ok(None)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// What Export data… writes: the open file's samples in a time span, as the CLI's `convert` writes them.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct ExportRequest {
    file: u32,
    /// `csv`, `parquet`, `arrow`, `hdf5` or `mat`.
    format: String,
    /// The file to write (its channel list goes beside it as `<name>.channels.csv`).
    out: String,
    /// Channel numbers in the file, in order.
    channels: Vec<u32>,
    /// The span as decimal nanosecond strings; none: from the first / to the last sample.
    from: Option<String>,
    until: Option<String>,
    /// `wide` or `long`.
    layout: String,
    /// `auto`, `seconds`, `iso` or `ns`.
    time: String,
    raw: bool,
    resample_hz: Option<f64>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Exported {
    path: String,
    channels_file: String,
    rows: u64,
    bytes: u64,
}

/// Export data…: writes samples of an open file to `out`, chunk by chunk (flat memory). Masks and filters are views:
/// an export reads the full data.
#[tauri::command]
async fn export_data(req: ExportRequest, files: State<'_, Files>) -> Result<Exported, String> {
    use tlmbench_export::{Format, Layout, Options, TimeFormat};
    let o = files.get(req.file)?;
    spawn_blocking(move || {
        let format = match req.format.as_str() {
            "csv" => Format::Csv,
            "parquet" => Format::Parquet,
            "arrow" => Format::Arrow,
            "hdf5" => Format::Hdf5,
            "mat" => Format::Mat,
            other => return Err(format!("{other:?} isn't an export format")),
        };
        let rec = o.recording();
        let t0 = req.from.as_deref().map(parse_time).transpose()?;
        let t1 = req.until.as_deref().map(parse_time).transpose()?;
        let n = rec.info().samples;
        let (start, end) = (t0.map_or(0, |t| rec.lower_bound(t)), t1.map_or(n, |t| rec.lower_bound(t)));
        let mut opts = Options::new(format, req.channels.iter().map(|&c| c as usize).collect(), start, end);
        opts.layout = if req.layout == "long" { Layout::Long } else { Layout::Wide };
        opts.time = match req.time.as_str() {
            "seconds" => TimeFormat::Seconds,
            "iso" => TimeFormat::Iso,
            "ns" => TimeFormat::Ns,
            _ => TimeFormat::Auto,
        };
        opts.resample_hz = req.resample_hz.filter(|h| *h > 0.0);
        opts.raw = req.raw;
        opts.rate_hz = match rec.info().time {
            tlmbench_core::TimeSource::Rate { hz } => Some(hz),
            _ => o.median_interval_ns().filter(|&m| m > 0).map(|m| 1e9 / m as f64),
        };
        let w = tlmbench_export::export(rec, &opts, Path::new(&req.out)).map_err(|e| e.to_string())?;
        Ok(Exported {
            path: w.path.display().to_string(),
            channels_file: w.manifest.display().to_string(),
            rows: w.rows,
            bytes: w.bytes,
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// What Export to HTML… asks for: the open file with the layout in front, as the CLI's `export html` takes it.
#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct HtmlRequest {
    file: u32,
    /// The folder to write (created).
    out: String,
    /// The layout in front as a shared view (`schema`, `name`, `panes`, `view`), or none.
    layout: Option<serde_json::Value>,
    /// Channels of the file to export, in order; those that keep raw samples in Light.
    channels: Vec<u32>,
    raw: Vec<u32>,
    /// `auto`, `full` or `light`.
    mode: String,
    /// Bytes; none: the default (250 MB).
    budget: Option<u64>,
    from: Option<String>,
    until: Option<String>,
    /// Check sets to run on the file and include.
    sets: Vec<String>,
    /// Light's raw windows (`30s`, `3x,30s,10min`, `0` for none); none: the default.
    detail: Option<String>,
    /// Gaps are connected, dashed, in the viewer (the app's setting); else the line breaks.
    #[serde(default)]
    connect_gaps: bool,
    /// The widgets of your own the layout can use (the settings' list): SVG goes in made safe, code as a value card.
    #[serde(default)]
    widgets: Vec<serde_json::Value>,
    /// The exported channels' looks (alias, colour, decimals, unit, line), limits and value labels by name, as the app
    /// shows them: the viewer draws with them.
    #[serde(default)]
    channel_looks: serde_json::Map<String, serde_json::Value>,
    #[serde(default)]
    limits: serde_json::Map<String, serde_json::Value>,
    #[serde(default)]
    labels: serde_json::Map<String, serde_json::Value>,
    /// One file (`out` names the HTML file) instead of a folder; its size limit in bytes (none: 25 MB).
    #[serde(default)]
    single: bool,
    single_limit: Option<u64>,
}

#[derive(Serialize)]
struct HtmlExported {
    out: String,
    report: tlmbench_export::html::Report,
    /// The viewer is in the folder (else it holds the data only: this build has none).
    viewer: bool,
    /// The size of what was written: the file of a one-file export, else the folder's data.
    bytes: u64,
}

/// What Export to HTML… would write, without writing it: the size of Full and of Light and what each holds, for the
/// dialog to show before you choose.
#[derive(Serialize)]
struct HtmlSizes {
    full: u64,
    light: u64,
    budget: u64,
    /// What a one-file export takes before any data: its page and the core (0: this build has no one-file viewer).
    overhead: u64,
}

/// Export to HTML…: the same folder as `tlmbench export html` (the writer is shared), from the file in front.
#[tauri::command]
async fn export_html<R: tauri::Runtime>(
    req: HtmlRequest,
    files: State<'_, Files>,
    app: AppHandle<R>,
) -> Result<HtmlExported, String> {
    use tlmbench_export::html::{self, Mode};
    let o = files.get(req.file)?;
    let base = files.base(req.file)?;
    let store = files.store.clone();
    // a tab of several files exports all of them: each with its channels (numbered slot after slot) and its map
    let members: Vec<(Arc<StoreOpened>, TimeMap)> =
        files.group(req.file).map_or_else(|| vec![(o.clone(), TimeMap::identity())], |g| g.files());
    spawn_blocking(move || {
        let rec = o.recording();
        let info = rec.info();
        if members.len() > 1 && (req.from.is_some() || req.until.is_some()) {
            return Err("A time range isn't available for a tab of several files yet: export the whole recordings".to_string());
        }
        let name = info.path.file_name().map_or_else(|| "recording".into(), |n| n.to_string_lossy().into_owned());
        let events = {
            let mine = tlmbench_store::events::list(store.root(), base.identity()).map_err(|e| e.to_string())?;
            with_shared(mine, &info.path.to_string_lossy(), base.identity())
        };
        let library = tlmbench_store::checks::Sets::new(store.root());
        let recipes = tlmbench_store::Library::new(store.root()).list();
        let mut checks = Vec::new();
        for set in req.sets.iter().filter_map(|n| library.get(n)).filter(|s| s.is_for(&info.path)) {
            let res = store.run_checks(&base, &set, &recipes).map_err(|e| e.to_string())?;
            let marked = tlmbench_store::checks::events_of(&set, &res);
            checks.push(serde_json::json!({
                "file": 0, "set": set, "result": res, "events": marked,
                "t_first": base.recording().info().t_first.unwrap_or(0).to_string(),
            }));
        }
        let config = serde_json::json!({
            "layout": req.layout, "checks": req.sets, "detail": req.detail, "mode": req.mode, "budget": req.budget,
            "channels": req.channels, "raw": req.raw, "span": [req.from, req.until],
        });
        let command = vec!["tlmbench-app".to_owned(), "Export to HTML…".to_owned()];
        let provenance = html::provenance(&command, &config, &[info.path.as_path()]).map_err(|e| e.to_string())?;
        let extra = serde_json::json!({
            "layout": req.layout,
            "events": [{ "file": 0, "events": events }],
            "checks": checks,
            "provenance": provenance,
            "widgets": tlmbench_export::widgets::export_widgets(&req.widgets),
            "display": {
                "gap_lines": if req.connect_gaps { "connect" } else { "break" },
                "limits": req.limits, "channels": req.channel_looks, "labels": req.labels,
            },
            "tool": { "name": "tlmbench-app", "version": env!("CARGO_PKG_VERSION") },
        });
        let opts = html::Options {
            mode: match req.mode.as_str() {
                "full" => Mode::Full,
                "light" => Mode::Light,
                _ => Mode::Auto,
            },
            budget: req.budget.unwrap_or(html::DEFAULT_BUDGET),
            from: req.from.as_deref().map(parse_time).transpose()?,
            until: req.until.as_deref().map(parse_time).transpose()?,
        };
        let out = Path::new(&req.out);
        let window = html::Window::parse(req.detail.as_deref().unwrap_or("3x,30s,10min"))?;
        // raw windows around every event and every violation the sets marked; a set's own `detail` is the default for
        // its violations when the export dialog sent none
        let windows: Vec<(i64, i64)> = if let Some(w) = window {
            let pair = |e: &serde_json::Value| -> Option<(i64, i64)> {
                Some((e["start"].as_str()?.parse().ok()?, e["duration"].as_str()?.parse().ok()?))
            };
            let evs: Vec<(i64, i64)> =
                extra["events"][0]["events"].as_array().into_iter().flatten().filter_map(pair).collect();
            let sets: Vec<html::SetSpans<'_>> = extra["checks"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|c| (c["set"]["detail"].as_str(), c["events"].as_array().into_iter().flatten().filter_map(pair).collect()))
                .collect();
            html::window_spans(w, req.detail.is_some(), &evs, &sets)?
        } else {
            Vec::new()
        };
        let mut first = 0usize;
        let mut exported = Vec::new();
        for (m, map) in &members {
            let r = m.recording();
            let count = r.info().channels.len();
            let mine = |v: &[u32]| -> Vec<usize> {
                v.iter().map(|&c| c as usize).filter(|&c| c >= first && c < first + count).map(|c| c - first).collect()
            };
            let fname = r.info().path.file_name().map_or_else(|| "recording".into(), |n| n.to_string_lossy().into_owned());
            // the windows are in the shared clock: each file reads them in its own
            let own: Vec<(i64, i64)> = windows.iter().map(|&(a, b): &(i64, i64)| (map.inverse(a), map.inverse(b))).collect();
            exported.push(html::File { name: if exported.is_empty() { name.clone() } else { fname }, rec: r, channels: mine(&req.channels), raw: mine(&req.raw), windows: own });
            first += count;
        }
        let mut extra = extra;
        if members.len() > 1 {
            let slots: Vec<serde_json::Value> = members
                .iter()
                .enumerate()
                .skip(1)
                .map(|(k, (_, map))| {
                    serde_json::json!({ "file": k, "method": "manual", "seconds": 0, "channel": "", "plugin": "", "params": "", "locked": true,
                        "knots": map.knots.iter().map(|(a, b)| [a.to_string(), b.to_string()]).collect::<Vec<_>>(), "pairs": [] })
                })
                .collect();
            extra["group"] = serde_json::json!({ "slots": slots });
        }
        // the top bar's progress (sheet F1): one step per file read and per channel written
        let mut progress = |done: usize, total: usize| {
            let _ = app.emit("html-export-progress", serde_json::json!({ "done": done, "total": total }));
        };
        if req.single {
            let viewer = html::embedded_single_viewer();
            if viewer.is_empty() {
                return Err("This build has no one-file viewer: run `just viewer` and build again".to_string());
            }
            let limit = req.single_limit.unwrap_or(html::SINGLE_FILE_LIMIT);
            let (report, bytes) = html::export_single(out, &exported, extra, &opts, limit, &viewer, &mut progress)
                .map_err(|e| e.to_string())?;
            return Ok(HtmlExported { out: req.out, report, viewer: true, bytes });
        }
        let report = html::export_with(out, &exported, extra, &opts, &mut progress).map_err(|e| e.to_string())?;
        let built_in = html::embedded_viewer();
        let viewer = !built_in.is_empty();
        let report_bytes = report.bytes;
        if viewer {
            html::write_viewer(out, &built_in).map_err(|e| e.to_string())?;
        }
        Ok(HtmlExported { out: req.out, report, viewer, bytes: report_bytes })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// The sizes Export to HTML… shows for Full and Light, from the file's own sizes (nothing is written).
#[tauri::command]
async fn export_html_sizes(
    file: u32,
    channels: Vec<u32>,
    raw: Vec<u32>,
    files: State<'_, Files>,
) -> Result<HtmlSizes, String> {
    let o = files.get(file)?;
    spawn_blocking(move || {
        let info = o.recording().info();
        let n = info.channels.len();
        let samples = info.samples as u64;
        let times = if matches!(info.time, tlmbench_core::TimeSource::Rate { .. } | tlmbench_core::TimeSource::Index) {
            0
        } else {
            samples * 8
        };
        // 88-byte summaries every 256 samples, and the coarser levels add a third
        let pyr = samples.div_ceil(256) * 88 * 4 / 3;
        let chans = channels.iter().filter(|&&c| (c as usize) < n).count() as u64;
        let raws = raw.iter().filter(|&&c| (c as usize) < n).count() as u64;
        Ok(HtmlSizes {
            full: times + chans * (samples * 8 + pyr),
            light: times + chans * pyr + raws * samples * 8,
            budget: tlmbench_export::html::DEFAULT_BUDGET,
            overhead: tlmbench_export::html::single_overhead(&tlmbench_export::html::embedded_single_viewer()),
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Save the view as an image…: writes the bytes the page made (a PNG or SVG) to the file the person chose.
#[tauri::command]
async fn save_file(path: String, bytes: Vec<u8>) -> Result<(), String> {
    spawn_blocking(move || {
        tlmbench_decode::whole::write(Path::new(&path), bytes).map_err(|e| format!("can't write {path}: {e}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Export file…: writes a view to a `.json` file the person chose in the save dialog.
#[tauri::command]
async fn export_view(path: String, view: serde_json::Value) -> Result<(), String> {
    if !path.ends_with(".json") {
        return Err(format!("{path} isn't a .json file"));
    }
    spawn_blocking(move || {
        let text = serde_json::to_string_pretty(&view).map_err(|e| e.to_string())? + "\n";
        tlmbench_decode::whole::write(Path::new(&path), text).map_err(|e| format!("can't write {path}: {e}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A file or folder in a listed folder.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FolderEntry {
    path: String,
    name: String,
    dir: bool,
    bytes: u64,
    /// Files: whether the app can open it (a recording format); the others are listed so Explorer can offer to show them.
    openable: bool,
    /// A likely binary file no descriptor names, not opened by the listing: `folder_sniff` says later whether it is
    /// binary (it needs a descriptor) or text (the app can't open it).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    sniff: bool,
    /// Folders: what they hold, recordings and the folders that lead to some.
    children: Vec<FolderEntry>,
}

/// Extensions of files that are likely a logger's binary format (a file without one counts too): these are looked
/// into, and offered the descriptor form when nothing claims them.
fn binary_ext(ext: Option<&str>) -> bool {
    matches!(ext, None | Some("bin" | "dat" | "raw" | "pkt" | "log" | "tlmbin" | "frames"))
}

/// The watcher on Explorer's folder: one at a time, replaced when another folder opens (process-wide, so the window app
/// and the daemon both have it).
static FOLDER_WATCH: Mutex<Option<notify::RecommendedWatcher>> = Mutex::new(None);

/// Watches Explorer's folder (and the folders in it) for files that appear, go or are renamed, and tells the UI with
/// `folder-changed` (at most twice a second), which lists the folder again. A file growing (a live recording) is not a
/// change of the list. Only reads; `None` stops watching. A network share may send nothing: Explorer's Refresh lists it
/// again by hand (design UI, D-ui-02; sheet "Ideas").
#[tauri::command]
fn watch_folder<R: tauri::Runtime>(path: Option<String>, app: AppHandle<R>) -> Result<(), String> {
    use notify::{EventKind, RecursiveMode, Watcher};
    let mut slot = FOLDER_WATCH.lock().map_err(|e| e.to_string())?;
    *slot = None;
    let Some(path) = path.filter(|p| !p.is_empty()) else { return Ok(()) };
    let last = Arc::new(Mutex::new(std::time::Instant::now() - std::time::Duration::from_secs(1)));
    let pending = Arc::new(AtomicBool::new(false));
    let folder = path.clone();
    let root = std::path::PathBuf::from(&path);
    // the watcher may report resolved paths (macOS gives /private/var/... for /var/...): strip either form
    let resolved = std::fs::canonicalize(&root).unwrap_or_else(|_| root.clone());
    let mut w = notify::recommended_watcher(move |ev: notify::Result<notify::Event>| {
        let Ok(ev) = ev else { return };
        use notify::event::ModifyKind;
        if std::env::var_os("TLMBENCH_DEBUG_WATCH").is_some() {
            eprintln!("watch: {:?} {:?}", ev.kind, ev.paths);
        }
        // a file read or growing (a live recording) doesn't change the list; anything else may (FSEvents reports a new
        // file with several flags at once, not always as Create)
        let listed =
            !matches!(ev.kind, EventKind::Access(_) | EventKind::Modify(ModifyKind::Data(_) | ModifyKind::Metadata(_)));
        // the app's own files in .tlmbench/ and hidden files aren't listed
        let shown = ev.paths.iter().any(|p| {
            let rel = p.strip_prefix(&root).or_else(|_| p.strip_prefix(&resolved)).unwrap_or(p);
            !rel.components().any(|c| c.as_os_str().to_string_lossy().starts_with('.'))
        });
        if !listed || !shown || pending.swap(true, Ordering::AcqRel) {
            return;
        }
        // a burst (a copy of many files) is one change: wait out the rest of the half second
        let wait =
            std::time::Duration::from_millis(500).saturating_sub(last.lock().map(|t| t.elapsed()).unwrap_or_default());
        let (app, folder, last, pending) = (app.clone(), folder.clone(), last.clone(), pending.clone());
        std::thread::spawn(move || {
            std::thread::sleep(wait.max(std::time::Duration::from_millis(150)));
            if let Ok(mut t) = last.lock() {
                *t = std::time::Instant::now();
            }
            pending.store(false, Ordering::Release);
            let _ = app.emit("folder-changed", serde_json::json!({ "path": folder }));
        });
    })
    .map_err(|e| e.to_string())?;
    w.watch(Path::new(&path), RecursiveMode::Recursive).map_err(|e| e.to_string())?;
    *slot = Some(w);
    Ok(())
}

/// Which of `paths` are folders (a Finder drop of a folder opens it in Explorer, as Open folder… does; sheet A4).
#[tauri::command]
fn paths_are_folders(paths: Vec<String>) -> Vec<bool> {
    paths.iter().map(|p| Path::new(p).is_dir()).collect()
}

/// The live sessions recorded in `dir` (Settings › Record live sessions to; empty: the app's Recordings folder), newest
/// first, for the start page (D-live-05).
#[tauri::command]
async fn recordings_list(dir: Option<String>) -> Result<Vec<tlmbench_live::SessionInfo>, String> {
    let root = recordings_root(dir);
    spawn_blocking(move || tlmbench_live::list_sessions(&root)).await.map_err(|e| e.to_string())
}

/// Deletes a recorded session from the start page: only a finished session folder directly in the recordings folder.
#[tauri::command]
async fn recording_delete(path: String, dir: Option<String>) -> Result<(), String> {
    let root = recordings_root(dir);
    spawn_blocking(move || tlmbench_live::delete_session(&root, Path::new(&path)).map_err(|e| e.to_string()))
        .await
        .map_err(|e| e.to_string())?
}

fn recordings_root(dir: Option<String>) -> std::path::PathBuf {
    dir.filter(|d| !d.trim().is_empty()).map_or_else(tlmbench_live::recordings_dir, std::path::PathBuf::from)
}

/// The files under `path`, in their folders, sorted by name (recordings are `openable`: CSV, TSV, TXT, .tlm and
/// Parquet, and files a descriptor's `files` patterns name; a likely binary file nothing claims is `sniff`, and Explorer
/// marks it `needsDescriptor` once `folder_sniff` has looked);
/// folders without any file, and hidden ones, are left out. Only reads the folder (Explorer's Open folder).
/// A folder's descriptors are read once for all its files (they were read again for each one: a folder of many
/// files listed slowly, Windows test plan 2.1), and `folder-listing` says how many files it has found while it works.
/// No file is opened (see `list_tree`).
#[tauri::command]
async fn list_folder<R: tauri::Runtime>(
    app: AppHandle<R>,
    path: String,
    files: State<'_, Files>,
) -> Result<FolderEntry, String> {
    let root = files.store.root().to_owned();
    spawn_blocking(move || {
        let mut said = Instant::now();
        let mut progress = |n: u64| {
            if said.elapsed() >= Duration::from_millis(100) {
                said = Instant::now();
                let _ = app.emit("folder-listing", serde_json::json!({ "path": path, "files": n }));
            }
        };
        let entry = list_tree(Path::new(&path), &root, &mut progress);
        let _ = app.emit("folder-listing", serde_json::json!({ "path": path, "done": true }));
        entry.ok_or_else(|| format!("{path} isn't a folder that can be read"))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// `list_folder`'s walk: `progress` hears the count of files found so far, after each file.
///
/// It reads directory listings and nothing else: each file's size comes with its directory entry (on Windows from the
/// listing itself, as File Explorer shows it; `std::fs::metadata` opened every file, and each open is slow there:
/// Defender looks at it, Windows test plan 2.1 and the owner's Dec 3 report). No file is opened: a binary file no
/// descriptor names is listed as `sniff`, and the UI asks `folder_sniff` about the ones in view, in the background.
/// The descriptors' `files` patterns are read once per `decoders/` folder.
fn list_tree(top: &Path, root: &Path, progress: &mut dyn FnMut(u64)) -> Option<FolderEntry> {
    use std::path::PathBuf;
    use std::rc::Rc;
    use tlmbench_decode::descriptor::{file_patterns, name_matches, shared_dirs};
    struct Walk<'a> {
        /// The patterns of each `decoders/` folder read so far (the app cache's among them).
        patterns: HashMap<PathBuf, Rc<Vec<String>>>,
        cache: PathBuf,
        files: u64,
        progress: &'a mut dyn FnMut(u64),
    }
    impl Walk<'_> {
        fn patterns(&mut self, dirs: &[PathBuf]) -> Vec<Rc<Vec<String>>> {
            dirs.iter()
                .chain(std::iter::once(&self.cache))
                .map(|d| self.patterns.entry(d.clone()).or_insert_with(|| Rc::new(file_patterns(d))).clone())
                .collect()
        }
    }
    fn file(w: &mut Walk, p: &Path, name: String, bytes: u64, claims: &[Rc<Vec<String>>]) -> FolderEntry {
        w.files += 1;
        (w.progress)(w.files);
        let ext = p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
        let own = matches!(
            ext.as_deref(),
            Some("csv" | "tsv" | "txt" | "tlm" | "parquet" | "h5" | "hdf5" | "hdf" | "he5" | "mat")
        );
        let claimed = !own && claims.iter().any(|ps| ps.iter().any(|g| name_matches(g, &name)));
        // a likely binary file nothing names: what it holds is read later (the descriptor form, or a text file hidden)
        let sniff = !own && !claimed && binary_ext(ext.as_deref());
        FolderEntry {
            path: p.display().to_string(),
            name,
            dir: false,
            bytes,
            openable: own || claimed || sniff,
            sniff,
            children: Vec::new(),
        }
    }
    /// A folder's entry; `shared` is the decoders folders its files are looked up in (its own `.tlmbench/` replaces
    /// what it inherits).
    fn dir(w: &mut Walk, p: &Path, name: String, depth: u32, shared: &[PathBuf]) -> Option<FolderEntry> {
        let mut children = Vec::new();
        if depth < 8 {
            let entries: Vec<std::fs::DirEntry> = std::fs::read_dir(p).ok()?.flatten().collect();
            let own = entries.iter().any(|e| e.file_name() == ".tlmbench" && e.file_type().is_ok_and(|t| t.is_dir()));
            let shared = if own { shared_dirs(p) } else { shared.to_vec() };
            let mut claims: Option<Vec<Rc<Vec<String>>>> = None;
            for e in entries {
                let name = e.file_name().to_string_lossy().into_owned();
                if name.starts_with('.') {
                    continue;
                }
                let path = e.path();
                // the entry's type and size come with the listing; a link is followed (one stat, for links only)
                let Ok(mut kind) = e.file_type() else { continue };
                let mut bytes = None;
                if kind.is_symlink() {
                    let Ok(m) = std::fs::metadata(&path) else { continue };
                    kind = m.file_type();
                    bytes = Some(m.len());
                }
                if kind.is_dir() {
                    children.extend(dir(w, &path, name, depth + 1, &shared));
                } else {
                    let bytes = bytes.or_else(|| e.metadata().ok().map(|m| m.len())).unwrap_or(0);
                    let claims = claims.get_or_insert_with(|| w.patterns(&shared));
                    children.push(file(w, &path, name, bytes, claims));
                }
            }
        }
        children.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        (depth == 0 || !children.is_empty()).then(|| FolderEntry {
            path: p.display().to_string(),
            name,
            dir: true,
            bytes: 0,
            openable: false,
            sniff: false,
            children,
        })
    }
    let name = top.file_name().map_or_else(|| top.display().to_string(), |n| n.to_string_lossy().into_owned());
    let mut w = Walk { patterns: HashMap::new(), cache: root.join("decoders"), files: 0, progress };
    let meta = std::fs::metadata(top).ok()?;
    if !meta.is_dir() {
        let claims = w.patterns(&shared_dirs(top.parent().unwrap_or(top)));
        return Some(file(&mut w, top, name, meta.len(), &claims));
    }
    dir(&mut w, top, name, 0, &shared_dirs(top))
}

/// What the first bytes of each file say, for Explorer's files listed as `sniff` (a binary file no descriptor names,
/// or a text one): `true` binary (the descriptor form opens for it), `false` text (hidden like other files the app
/// can't open), `None` unreadable. Explorer asks for the ones in its open folders, a few dozen at a time, after the
/// list shows; nothing else in a listing opens a file.
#[tauri::command]
async fn folder_sniff(paths: Vec<String>) -> Result<Vec<Option<bool>>, String> {
    spawn_blocking(move || {
        paths
            .iter()
            .map(|p| {
                let head = tlmbench_decode::read_head(Path::new(p), 512).ok()?;
                Some(!head.is_empty() && tlmbench_decode::preview::looks_binary(&head))
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

// ---------- format descriptors: the form on a binary file nothing claims ----------

/// Whether `path` is a binary file no descriptor claims (the form is offered for it).
#[tauri::command]
async fn needs_descriptor(path: String, files: State<'_, Files>) -> Result<bool, String> {
    let root = files.store.root().to_owned();
    spawn_blocking(move || tlmbench_decode::needs_descriptor(Path::new(&path), &root)).await.map_err(|e| e.to_string())
}

/// A descriptor that could decode a file, and whether its `files` patterns name this one.
#[derive(Serialize)]
struct Listed {
    #[serde(flatten)]
    known: tlmbench_decode::descriptor::Known,
    claims: bool,
}

/// The descriptors that could decode a file: its folder's `.tlmbench/decoders/` and the app cache's `decoders/`.
#[tauri::command]
async fn descriptor_list(path: String, files: State<'_, Files>) -> Result<Vec<Listed>, String> {
    let root = files.store.root().to_owned();
    spawn_blocking(move || {
        let p = Path::new(&path);
        let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let known = p.parent().map(|d| tlmbench_decode::descriptor::known(d, &root)).unwrap_or_default();
        known
            .into_iter()
            .map(|k| {
                let claims = k.descriptor.files.iter().any(|g| tlmbench_decode::descriptor::name_matches(g, &name));
                Listed { known: k, claims }
            })
            .collect()
    })
    .await
    .map_err(|e| e.to_string())
}

/// A descriptor as the form edits it (the JSON of `Descriptor`).
fn parse_descriptor(d: serde_json::Value) -> Result<tlmbench_decode::descriptor::Descriptor, String> {
    serde_json::from_value(d).map_err(|e| e.to_string())
}

/// The first records of `path` decoded through `descriptor`, the TOML it makes, and the problems it has.
#[tauri::command]
async fn descriptor_preview(
    path: String,
    descriptor: serde_json::Value,
) -> Result<tlmbench_decode::preview::Preview, String> {
    spawn_blocking(move || {
        let head = tlmbench_decode::read_head(Path::new(&path), tlmbench_decode::preview::HEAD_BYTES)
            .map_err(|e| e.to_string())?;
        Ok(match parse_descriptor(descriptor) {
            Ok(d) => tlmbench_decode::preview::preview(&head, &d),
            Err(e) => tlmbench_decode::preview::Preview { problem: Some(e), ..Default::default() },
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// A sync word and frame length that repeat in the first bytes of `path` (Find frames).
#[tauri::command]
async fn descriptor_find_frames(path: String) -> Result<Option<tlmbench_decode::descriptor::Frames>, String> {
    spawn_blocking(move || {
        let head = tlmbench_decode::read_head(Path::new(&path), tlmbench_decode::preview::HEAD_BYTES)
            .map_err(|e| e.to_string())?;
        Ok(tlmbench_decode::descriptor::find_frames(&head))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Save: writes a descriptor to the app cache's `decoders/` (`replace` is the id of the one being edited). `shadow` is
/// the file of the folder's shared descriptor being edited: the copy is saved under its id, so it is yours and opens the
/// files from then on, the folder's left as it is until Share (owner, Dec 3: an edit to a folder's descriptor didn't
/// stick, the folder's kept opening the file and filled the form again).
#[tauri::command]
async fn descriptor_save(
    descriptor: serde_json::Value,
    replace: Option<String>,
    shadow: Option<String>,
    files: State<'_, Files>,
) -> Result<tlmbench_decode::descriptor::Known, String> {
    let (root, d) = (files.store.root().to_owned(), parse_descriptor(descriptor)?);
    spawn_blocking(move || {
        match shadow.filter(|s| !s.is_empty()) {
            Some(over) => tlmbench_decode::descriptor::save_as(&d, Path::new(&over), &root),
            None => tlmbench_decode::descriptor::save(&d, replace.as_deref(), &root),
        }
        .map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Share…: writes a descriptor to `<the file's folder>/.tlmbench/decoders/`, a write beside the data, only when the
/// person asks. `over` is the folder's descriptor file being edited, if any: it is written over (in whichever
/// `.tlmbench/` it is), and your copy of it, now the same, goes.
#[tauri::command]
async fn descriptor_share(
    path: String,
    descriptor: serde_json::Value,
    over: Option<String>,
    files: State<'_, Files>,
) -> Result<String, String> {
    let (root, d) = (files.store.root().to_owned(), parse_descriptor(descriptor)?);
    spawn_blocking(move || share_descriptor(&path, &d, over.as_deref(), &root)).await.map_err(|e| e.to_string())?
}

/// `descriptor_share`'s work: `root` is the app cache.
fn share_descriptor(
    path: &str,
    d: &tlmbench_decode::descriptor::Descriptor,
    over: Option<&str>,
    root: &Path,
) -> Result<String, String> {
    {
        // only a descriptor file in a `.tlmbench/decoders/` folder is written over
        let over = over.map(Path::new).filter(|o| {
            let dirs = o.parent().map(|d| (d.file_name(), d.parent().and_then(|t| t.file_name())));
            o.extension().is_some_and(|x| x == "toml")
                && dirs.is_some_and(|(d, t)| d == Some("decoders".as_ref()) && t == Some(".tlmbench".as_ref()))
        });
        let (folder, id) = match over {
            Some(o) => (
                o.parent().and_then(Path::parent).and_then(Path::parent).ok_or("that descriptor has no folder")?,
                o.file_stem().and_then(|s| s.to_str()),
            ),
            None => (Path::new(path).parent().ok_or("that file has no folder")?, None),
        };
        let out = tlmbench_decode::descriptor::share_as(d, folder, id, Some(root)).map_err(|e| e.to_string())?;
        Ok(out.display().to_string())
    }
}

/// What the status bar shows about the core: its memory, the chunk cache's share of it and budget, and the CPU time
/// it has used (the UI turns two readings into a load).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Usage {
    memory: Option<u64>,
    chunks: u64,
    chunk_budget: u64,
    cpu_seconds: Option<f64>,
}

#[tauri::command]
fn usage(files: State<'_, Files>) -> Usage {
    let cache = files.store.chunk_cache();
    Usage {
        memory: tlmbench_store::sys::resident(),
        chunks: cache.bytes(),
        chunk_budget: cache.budget(),
        cpu_seconds: tlmbench_store::sys::cpu_seconds(),
    }
}

/// The cache folder (in the app's cache, never next to the data), what it holds and its cap, for Settings.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct CacheInfo {
    path: String,
    bytes: u64,
    cap: u64,
}

#[tauri::command]
async fn cache_info(files: State<'_, Files>) -> Result<CacheInfo, String> {
    let store = &files.store;
    let bytes = store.entries().map_err(|e| e.to_string())?.iter().map(|e| e.bytes).sum();
    Ok(CacheInfo { path: store.root().display().to_string(), bytes, cap: store.limits().cap })
}

/// Settings › Cache: the size limit (GB) and whether the newest file's cache stays over it. Written to the cache
/// root's `limits.json`, which the CLI and Python read too; with `trim`, trims the cache to them at once.
#[tauri::command]
async fn cache_limits(cap_gb: f64, keep_newest: bool, trim: bool, files: State<'_, Files>) -> Result<(), String> {
    let store = files.store.clone();
    spawn_blocking(move || {
        let cap = (cap_gb.max(tlmbench_store::Limits::MIN_GB) * (1u64 << 30) as f64) as u64;
        let limits = tlmbench_store::Limits { cap, keep_newest, ..store.limits() };
        if limits != store.limits() || !store.root().join(tlmbench_store::Limits::FILE).exists() {
            store.save_limits(limits).map_err(|e| e.to_string())?;
        }
        if trim {
            store.evict().map_err(|e| e.to_string())?;
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// What Clear cache removed, and how many open files kept theirs.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Cleared {
    entries: usize,
    bytes: u64,
    kept_files: usize,
}

/// Settings → Clear cache: removes every entry not in use, whatever keep-newest says (the open files keep theirs:
/// they are mapped, and Windows can't delete them).
#[tauri::command]
async fn cache_clear(files: State<'_, Files>) -> Result<Cleared, String> {
    let store = files.store.clone();
    spawn_blocking(move || {
        let size = |es: &[tlmbench_store::Entry]| es.iter().map(|e| e.bytes).sum::<u64>();
        let before = size(&store.entries().map_err(|e| e.to_string())?);
        let entries = store.clear().map_err(|e| e.to_string())?.len();
        let left = store.entries().map_err(|e| e.to_string())?;
        let files: std::collections::HashSet<_> =
            left.iter().map(|e| e.fingerprint.clone().unwrap_or_else(|| e.path.display().to_string())).collect();
        Ok(Cleared { entries, bytes: before.saturating_sub(size(&left)), kept_files: files.len() })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Settings › Reset app…: removes what you chose from the app cache: import profiles, recipes, check sets (and their
/// results), the events you added and the alignments between files. Settings, layouts and widgets are the UI's to
/// reset; nothing beside the data is touched (the cache is the app's own folder). Returns what it removed.
#[tauri::command]
async fn reset_app(kinds: Vec<String>, files: State<'_, Files>) -> Result<Vec<String>, String> {
    let root = files.store.root().to_path_buf();
    spawn_blocking(move || {
        let mut removed = Vec::new();
        for kind in &kinds {
            let dirs: &[&str] = match kind.as_str() {
                "profiles" => &["profiles"],
                "recipes" => &["recipes"],
                "checks" => &["checks", "checks-results"],
                "events" => &["events"],
                "alignments" => &["timemaps"],
                _ => return Err(format!("nothing to reset called {kind}")),
            };
            for d in dirs {
                let p = root.join(d);
                if p.exists() {
                    std::fs::remove_dir_all(&p).map_err(|e| format!("{}: {e}", p.display()))?;
                    removed.push((*d).to_owned());
                }
            }
        }
        Ok(removed)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Show in Finder after an export: the OS file manager shows `path` selected (reveal only; the app runs no program).
#[tauri::command]
async fn reveal_path(path: String) -> Result<(), String> {
    tauri_plugin_opener::reveal_item_in_dir(path).map_err(|e| e.to_string())
}

/// Explorer's file menu › Open with its default app: the OS opens the file with the app it uses for that type (the app
/// asks the OS to open a document, as Help opens the manual; it runs no program of its own).
#[tauri::command]
async fn open_with_system(path: String) -> Result<(), String> {
    tauri_plugin_opener::open_path(path, None::<&str>).map_err(|e| e.to_string())
}

/// The manual's web copy (decision 7; the UI's `MANUAL_URL` says the same).
const MANUAL_URL: &str = "https://rafyarvelo.github.io/tlmbench/manual/";

/// Help › User manual: the PDF bundled with the app, opened by the OS's viewer (decision 6; the app runs no program of
/// its own). Help › Online manual (`online`): the web copy in the browser.
#[tauri::command]
async fn manual_open<R: tauri::Runtime>(app: AppHandle<R>, online: bool) -> Result<(), String> {
    if online {
        return tauri_plugin_opener::open_url(MANUAL_URL, None::<&str>).map_err(|e| e.to_string());
    }
    let pdf = app
        .path()
        .resource_dir()
        .map(|d| d.join("manual").join("TelemetryBench-manual.pdf"))
        .ok()
        .filter(|p| p.is_file())
        .ok_or("This build has no manual beside the app (a development build): use Online manual.")?;
    tauri_plugin_opener::open_path(pdf, None::<&str>).map_err(|e| e.to_string())
}

/// Help › Third-party licences: THIRD_PARTY_LICENSES.md, bundled with the app, in the system's viewer; with no app for
/// Markdown, the file manager shows it. The licences of the HDF5 library and the others need to reach the person.
#[tauri::command]
async fn notices_open<R: tauri::Runtime>(app: AppHandle<R>) -> Result<(), String> {
    let file = app
        .path()
        .resource_dir()
        .map(|d| d.join("THIRD_PARTY_LICENSES.md"))
        .ok()
        .filter(|p| p.is_file())
        .ok_or("This build has no notices beside the app (a development build): see THIRD_PARTY_LICENSES.md in the source.")?;
    tauri_plugin_opener::open_path(&file, None::<&str>)
        .or_else(|_| tauri_plugin_opener::reveal_item_in_dir(&file))
        .map_err(|e| e.to_string())
}

/// Settings → Cache → Open folder: the OS file manager shows the cache folder (reveal only; the app runs no program).
#[tauri::command]
async fn cache_reveal(files: State<'_, Files>) -> Result<(), String> {
    let root = files.store.root().to_path_buf();
    std::fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    tauri_plugin_opener::reveal_item_in_dir(root).map_err(|e| e.to_string())
}

/// Settings › Plugins: what the plugins folders hold, as of the last scan.
#[tauri::command]
fn plugins_list(files: State<'_, Files>) -> Vec<tlmbench_plugin::Found> {
    files.plugins.list()
}

/// Reads the plugins folders again. `native_on` says which native plugins are turned on (by file name; the UI keeps it
/// in settings) and `trusted` which folders' shared plugins may load; none keeps the last answer.
#[tauri::command]
async fn plugins_scan<R: tauri::Runtime>(
    native_on: Option<Vec<String>>,
    trusted: Option<Vec<String>>,
    app: AppHandle<R>,
) -> Result<Vec<tlmbench_plugin::Found>, String> {
    spawn_blocking(move || {
        let files = app.state::<Files>();
        if let Some(on) = native_on {
            files.plugins.set_native_on(on);
        }
        if let Some(t) = trusted {
            files.plugins.set_trusted(t);
        }
        files.plugins.scan(plugins::own_dir(&app))
    })
    .await
    .map_err(|e| e.to_string())
}

/// Settings › Plugins: keeps what was chosen for a plugin's files and settings (`key`, its `choice_key`) in your
/// plugins folder and reads the plugins again. Files opened from then on use it, and the other windows hear of it
/// (`plugin-choices`), so what they change next starts from it.
#[tauri::command]
async fn plugin_choose<R: tauri::Runtime>(
    key: String,
    choice: tlmbench_decode::companion::Choice,
    window: tauri::Window<R>,
    app: AppHandle<R>,
) -> Result<Vec<tlmbench_plugin::Found>, String> {
    spawn_blocking(move || {
        let files = app.state::<Files>();
        let own = plugins::own_dir(&app).ok_or("The app has no data folder")?;
        let found = files.plugins.list();
        let p = found.iter().find(|f| !f.needs.is_empty() && f.choice_key == key).ok_or("That plugin isn't loaded")?;
        for (k, v) in &choice.settings {
            let f = p.needs.settings.iter().find(|f| &f.key == k).ok_or("The plugin has no such setting")?;
            f.kind.check(v)?;
        }
        let list = files.plugins.choose(own, &key, choice)?;
        let _ = app.emit("plugin-choices", serde_json::json!({ "from": window.label() }));
        Ok(list)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Settings › Plugins › Open folder: the file manager shows your plugins folder (made if it isn't there).
#[tauri::command]
async fn plugins_reveal<R: tauri::Runtime>(app: AppHandle<R>) -> Result<(), String> {
    let dir = plugins::own_dir(&app).ok_or("The app has no data folder")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    tauri_plugin_opener::reveal_item_in_dir(dir).map_err(|e| e.to_string())
}

/// `bytes` zero bytes: the IPC transfer cost alone, for the gate report.
#[tauri::command]
fn echo(bytes: u32) -> Response {
    Response::new(vec![0; bytes.min(64 << 20) as usize])
}

#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct Launch {
    file: Option<String>,
    /// "perf" (the release-app measurements), "1" (Phase 1), "2" (Phase 2), "3" (Phase 3: `file` is the source's endpoint), "4" (Phase 4: `file` is the
    /// format matrix's manifest), "self" (the self-test: `file` is the recording it opens), or None.
    gate: Option<&'static str>,
    /// Gate 2: "reopen" (the pyramid is cached) or "first" (a first-ever open). Gate 3: the frames' descriptor.
    gate_mode: Option<String>,
    /// Gate 3: how long to follow the stream, in seconds.
    gate_seconds: Option<f64>,
    /// Gate 3: a JSON file the sender writes when it starts (`tlmbench-gen --start-stamp`), for the display latency.
    gate_stamp: Option<String>,
}

#[tauri::command]
fn launch() -> Launch {
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    if let Some(endpoint) = env("TLMBENCH_GATE3") {
        let seconds = env("TLMBENCH_GATE3_SECONDS").and_then(|s| s.parse().ok());
        return Launch {
            file: Some(endpoint),
            gate: Some("3"),
            gate_mode: env("TLMBENCH_GATE3_DESCRIPTOR"),
            gate_seconds: seconds,
            gate_stamp: env("TLMBENCH_GATE3_STAMP"),
        };
    }
    // the release-app measurements: `TLMBENCH_GATEPERF=<file>`, `TLMBENCH_GATEPERF_MODE=table|gauges` (ci/perf_app.py)
    if let Some(file) = env("TLMBENCH_GATEPERF") {
        return Launch {
            file: Some(file),
            gate: Some("perf"),
            gate_mode: env("TLMBENCH_GATEPERF_MODE"),
            ..Default::default()
        };
    }
    // the app's self-test in its real window (D-test-05; app/ui/src/selftest.ts)
    if let Some(file) = env("TLMBENCH_SELFTEST") {
        return Launch { file: Some(file), gate: Some("self"), gate_mode: None, gate_seconds: None, gate_stamp: None };
    }
    if let Some(manifest) = env("TLMBENCH_GATE4") {
        return Launch { file: Some(manifest), gate: Some("4"), gate_mode: None, gate_seconds: None, gate_stamp: None };
    }
    if let Some(file) = env("TLMBENCH_GATE2") {
        return Launch {
            file: Some(file),
            gate: Some("2"),
            gate_mode: env("TLMBENCH_GATE2_MODE"),
            gate_seconds: None,
            gate_stamp: None,
        };
    }
    match env("TLMBENCH_GATE") {
        Some(file) => {
            Launch { file: Some(file), gate: Some("1"), gate_mode: None, gate_seconds: None, gate_stamp: None }
        }
        None => Launch {
            // the first file named on the command line (a relative one from the working folder)
            file: install::file_args(std::env::args(), &std::env::current_dir().unwrap_or_default()).into_iter().next(),
            gate: None,
            gate_mode: None,
            gate_seconds: None,
            gate_stamp: None,
        },
    }
}

/// Gate 4's manifest: the files to open and what each must read as (written by `ci/gate4.py`).
#[tauri::command]
fn gate_manifest(path: String) -> Result<serde_json::Value, String> {
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{path}: {e}"))?;
    serde_json::from_str(&text).map_err(|e| format!("{path}: {e}"))
}

/// Prints the gate report and quits: exit code 0 when it passed, 1 when not.
#[tauri::command]
fn gate_report<R: tauri::Runtime>(report: serde_json::Value, app: AppHandle<R>) {
    println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
    let pass = report.get("pass").and_then(serde_json::Value::as_bool).unwrap_or(false);
    app.exit(if pass { 0 } else { 1 });
}

/// The page code widgets run in, served as `tlmwidget://localhost/host.html` (`http://tlmwidget.localhost/host.html` on
/// Windows). It has a policy of its own: the app's (`default-src 'self'`) would stop a widget's inline script and
/// `new Function`. The pane embeds it with `sandbox="allow-scripts"`: no same-origin access, and `default-src 'none'`
/// leaves it no network, frames or images; values arrive by postMessage.
const WIDGET_HOST: &str = include_str!("widget-host.html");

fn widget_host(
    _: tauri::UriSchemeContext<'_, tauri::Wry>,
    _: tauri::http::Request<Vec<u8>>,
) -> tauri::http::Response<Vec<u8>> {
    tauri::http::Response::builder()
        .header("Content-Type", "text/html; charset=utf-8")
        .header(
            "Content-Security-Policy",
            "default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline' 'unsafe-eval'",
        )
        .header("Cache-Control", "no-store")
        .body(WIDGET_HOST.as_bytes().to_vec())
        .expect("a fixed response")
}

/// Every command the UI calls, for the app's runtime and the daemon's.
macro_rules! commands {
    () => {
        tauri::generate_handler![
            open,
            config_use,
            config_scan,
            config_mirror,
            config_share,
            config_pull,
            config_export,
            config_gitignore,
            timemap_save,
            timemap_find,
            group_set,
            group_map,
            group_state,
            align_estimate,
            derive_apply,
            recipes_list,
            recipe_save,
            recipe_delete,
            recipes_import,
            recipes_export,
            derive_check,
            set_expr_env,
            adjust_apply,
            missing_between,
            check_sets_list,
            check_set_save,
            check_set_delete,
            checks_run,
            checks_run_path,
            file_stats,
            file_stats_stop,
            stand_out,
            save_check_report,
            write_text_file,
            check_preview,
            events_list,
            event_save,
            event_delete,
            spectrum,
            spectrogram,
            packet_parts,
            import_inspect,
            profile_save,
            shared_renames,
            file_events,
            shared_renames_apply,
            usage,
            cache_info,
            cache_limits,
            cache_clear,
            cache_reveal,
            reveal_path,
            reset_app,
            profile_list,
            profile_delete,
            close,
            hold,
            holders,
            window_new,
            window_take,
            window_frame,
            window_place,
            link_send,
            window_at,
            tab_send,
            settings_get,
            settings_save,
            view,
            values_at,
            widgets_frame,
            xy_points,
            stats,
            rows,
            table_query,
            table_summary,
            table_cancel,
            table_hit,
            table_marks,
            table_mask,
            table_unmask,
            filter_check,
            list_folder,
            folder_sniff,
            recordings_list,
            recording_delete,
            paths_are_folders,
            watch_folder,
            needs_descriptor,
            descriptor_list,
            open_with_system,
            manual_open,
            notices_open,
            descriptor_preview,
            descriptor_find_frames,
            descriptor_save,
            descriptor_share,
            shared_views,
            share_view,
            export_view,
            export_data,
            export_html,
            export_html_sizes,
            save_file,
            live_connect,
            live_state,
            live_stop,
            live_pause,
            live_trigger,
            live_preview,
            echo,
            launch,
            gate_report,
            gate_manifest,
            plugins_list,
            plugins_scan,
            plugin_choose,
            plugins_reveal,
            daemon::browser_access,
            menu::menu_set,
            menu::menu_state,
            install::opened_take,
            install::cli_install
        ]
    };
}

fn new_files() -> Files {
    let store = Store::new(None);
    // live folders that an app which crashed or was killed left in the cache (D-store-11); a running one holds its lock
    let sweep = store.clone();
    std::thread::spawn(move || drop(sweep.sweep_orphans()));
    Files {
        store,
        next: AtomicU32::new(0),
        holds: Holds::default(),
        handoffs: Mutex::default(),
        next_window: AtomicU32::new(2),
        open: Mutex::default(),
        bases: Mutex::default(),
        live: Mutex::default(),
        groups: Mutex::default(),
        queries: Mutex::default(),
        cancels: Mutex::default(),
        plugins: Default::default(),
        live_checks: Default::default(),
    }
}

mod daemon;
mod install;
mod menu;
mod plugins;

fn main() {
    // before anything else: this may be the process that reads an HDF5 file for the app
    tlmbench_decode::reader::start();
    if let Some(args) = daemon::Args::from_env() {
        return daemon::run(args);
    }
    let clients = Arc::new(daemon::Clients::default());
    let builder = tauri::Builder::default();
    // Windows and Linux: a second launch (a file double-clicked while the app runs) hands its files to this one and
    // quits; macOS sends them as the Opened event below
    #[cfg(not(target_os = "macos"))]
    let builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
        install::deliver(app, install::file_args(argv, Path::new(&cwd)));
    }));
    builder
        .register_uri_scheme_protocol("tlmwidget", widget_host)
        .plugin(tauri_plugin_dialog::init())
        .on_window_event(|w, ev| {
            if let tauri::WindowEvent::Destroyed = ev
                && let Some(files) = w.try_state::<Files>()
            {
                release_window(w.label(), &files);
            }
        })
        .manage(new_files())
        .manage(install::Opening::default())
        .manage(menu::MenuState::default())
        .on_menu_event(|app, ev| menu::clicked(app, ev.id().as_ref()))
        .manage(daemon::Browser::new(clients.clone()))
        .setup(|app| {
            let files = app.state::<Files>();
            let saved = settings_path(app.handle()).ok().and_then(|p| std::fs::read_to_string(p).ok());
            plugins::start(app.handle(), saved, files.plugins.clone());
            // `--browser`: browser access from the start, its address printed
            if std::env::args().any(|a| a == "--browser") {
                let url = daemon::browser_access(Some(true), app.handle().clone(), app.state::<daemon::Browser>());
                println!("{}", url.ok().flatten().unwrap_or_default());
            }
            Ok(())
        })
        .channel_interceptor(daemon::interceptor(clients))
        .invoke_handler(commands!())
        .build(tauri::generate_context!())
        .expect("TelemetryBench failed to start")
        .run(|_app, _ev| {
            // macOS: files double-clicked or dropped on the Dock icon, at launch or while the app runs
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = _ev {
                let paths =
                    urls.into_iter().filter_map(|u| u.to_file_path().ok()).map(|p| p.to_string_lossy().into_owned());
                install::deliver(_app, paths.collect());
            }
        });
}

#[cfg(test)]
mod settings_tests {
    use super::merge_settings;
    use serde_json::{Value, json};

    fn parsed(t: &str) -> Value {
        serde_json::from_str(t).unwrap()
    }

    #[test]
    fn a_save_writes_its_changes_over_the_file_and_keeps_the_rest() {
        let old = json!({ "theme": "light", "zoomSpeed": "fast" }).to_string();
        let out = merge_settings(Some(&old), &json!({ "theme": "dark", "evChartsFollow": false }).to_string()).unwrap();
        assert_eq!(parsed(&out), json!({ "theme": "dark", "zoomSpeed": "fast", "evChartsFollow": false }));
    }

    #[test]
    fn no_file_or_an_unreadable_one_starts_from_the_changes() {
        let changes = json!({ "theme": "dark" }).to_string();
        assert_eq!(parsed(&merge_settings(None, &changes).unwrap()), json!({ "theme": "dark" }));
        assert_eq!(parsed(&merge_settings(Some("[1, 2"), &changes).unwrap()), json!({ "theme": "dark" }));
        assert_eq!(parsed(&merge_settings(Some("[1, 2]"), &changes).unwrap()), json!({ "theme": "dark" }));
    }

    #[test]
    fn changes_that_are_not_an_object_are_refused() {
        let e = merge_settings(None, "[1]").unwrap_err();
        assert!(e.starts_with("the settings to save aren't a JSON object"), "{e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_menu_table_reads_and_a_menu_the_bar_lacks_is_refused() {
        // (muda builds menus on the main thread only, so the bar itself is checked in the release app and t_menubar)
        let entries: Vec<menu::Entry> = serde_json::from_str(
            r#"[{"id":"open","menu":"File","label":"Open recording…","accel":"CmdOrCtrl+O","sep":false,"check":false},
                {"id":"events","menu":"View","label":"Event markers (E)","accel":null,"sep":true,"check":true},
                {"id":"x","menu":"Tools","label":"X","accel":null}]"#,
        )
        .unwrap();
        assert_eq!(menu::unknown_menus(&entries), ["Tools"]);
        assert!(menu::unknown_menus(&entries[..2]).is_empty());
        let u: Vec<menu::Update> = serde_json::from_str(r#"[{"id":"events","enabled":true,"checked":false}]"#).unwrap();
        assert_eq!(u.len(), 1);
    }

    #[test]
    fn a_files_preview_gives_its_first_sample_not_its_last() {
        // 1.1.0's on-screen check: File playback's "First values" were the recording's last ones
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("run.csv");
        let rows: String = (0..50).map(|k| format!("{},{},{}\n", k, 100 + k, 7 - k)).collect();
        std::fs::write(&file, format!("t,rpm,temp\n{rows}")).unwrap();
        let named = |v: &[(&str, f64)]| v.iter().map(|(c, x)| (c.to_string(), *x)).collect::<Vec<_>>();
        assert_eq!(preview_file(&file).unwrap().values, named(&[("t", 0.0), ("rpm", 100.0), ("temp", 7.0)]));

        // a stream's preview reads its newest sample; past the end there is nothing to read
        let rec = tlmbench_decode::open(&file, &tlmbench_decode::OpenOptions::default()).unwrap();
        assert_eq!(sample_values(rec.as_ref(), 49), named(&[("t", 49.0), ("rpm", 149.0), ("temp", -42.0)]));
        assert!(sample_values(rec.as_ref(), 50).is_empty());

        // a channel with no value in the first row is left out, not given a later one
        std::fs::write(&file, "t,rpm,temp\n0,,7\n1,101,6\n").unwrap();
        assert_eq!(preview_file(&file).unwrap().values, named(&[("t", 0.0), ("temp", 7.0)]));
    }

    #[test]
    fn a_folder_lists_with_its_descriptors_read_once_and_says_how_many_files_it_found() {
        // Windows test plan 2.1: a folder of many files listed slowly (each file read the folder's descriptors again)
        let dir = tempfile::tempdir().unwrap();
        let (data, cache) = (dir.path().join("rec"), dir.path().join("cache"));
        std::fs::create_dir_all(data.join(".tlmbench/decoders")).unwrap();
        std::fs::create_dir_all(data.join("sub")).unwrap();
        std::fs::write(
            data.join(".tlmbench/decoders/bench.toml"),
            "schema = 1\nname = \"Bench\"\nfiles = [\"run_*.bin\"]\nendian = \"little\"\nrecord_size = 16\n\
             [time]\nsource = \"field\"\nfield = \"t\"\nunit = \"us\"\n\
             [[fields]]\nname = \"t\"\ntype = \"u64\"\noffset = 0\n\
             [[fields]]\nname = \"battery_v\"\ntype = \"i16\"\noffset = 8\n",
        )
        .unwrap();
        for k in 0..300 {
            std::fs::write(data.join(format!("run_{k:03}.bin")), [1u8; 64]).unwrap();
        }
        std::fs::write(data.join("notes.json"), "{}").unwrap();
        std::fs::write(data.join("sub/a.csv"), "t,x\n0,1\n").unwrap();
        let mut heard = Vec::new();
        let top = list_tree(&data, &cache, &mut |n| heard.push(n)).unwrap();
        let runs: Vec<_> = top.children.iter().filter(|c| c.name.starts_with("run_")).collect();
        assert_eq!(runs.len(), 300);
        assert!(runs.iter().all(|c| c.openable && !c.sniff), "the descriptor claims every run");
        assert!(!top.children.iter().any(|c| c.name == "notes.json" && c.openable));
        assert_eq!(top.children[0].name, "sub", "folders first");
        assert!(top.children[0].children[0].openable);
        assert_eq!(heard, (1..=302).collect::<Vec<u64>>(), "every file counted, once");
    }

    #[test]
    fn a_listing_reads_names_and_sizes_and_opens_no_file() {
        // Windows, owner Dec 3: a big folder listed far slower than File Explorer. The listing takes each file's size
        // from its directory entry and opens none; what a file holds is asked later (folder_sniff). The files here
        // can't be read (on Unix, unless the tests run as root): they list all the same, and the listing says it
        // hasn't looked inside the binary ones nothing names.
        let dir = tempfile::tempdir().unwrap();
        let (data, cache) = (dir.path().join("rec"), dir.path().join("cache"));
        let deep = data.join("a/b/c/d/e");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::create_dir_all(data.join("a/.tlmbench/decoders")).unwrap();
        std::fs::write(data.join("a/.tlmbench/decoders/esc.toml"), "schema = 1\nfiles = [\"esc_*.bin\"]\n").unwrap();
        let mut files = Vec::new();
        for k in 0..40 {
            for (name, bytes) in
                [(format!("f{k:02}.csv"), 10), (format!("esc_{k:02}.bin"), 24), (format!("raw{k:02}.dat"), 7)]
            {
                let p = deep.join(name);
                std::fs::write(&p, vec![0u8; bytes]).unwrap();
                files.push(p);
            }
        }
        std::fs::write(data.join("notes.json"), "{}").unwrap();
        #[cfg(unix)]
        for p in &files {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o000)).unwrap();
        }
        let top = list_tree(&data, &cache, &mut |_| ()).unwrap();
        let mut at = &top;
        for name in ["a", "b", "c", "d", "e"] {
            at = at.children.iter().find(|c| c.dir && c.name == name).expect("the deep folder is listed");
        }
        assert_eq!(at.children.len(), 120, "every file, from the listing alone");
        let of = |n: &str| at.children.iter().find(|c| c.name == n).unwrap();
        assert!(of("f07.csv").openable && of("f07.csv").bytes == 10 && !of("f07.csv").sniff);
        // the nearest .tlmbench above the files (a/) names esc_*.bin, even though it says nothing else
        assert!(of("esc_07.bin").openable && of("esc_07.bin").bytes == 24 && !of("esc_07.bin").sniff);
        assert!(of("raw07.dat").openable && of("raw07.dat").sniff, "not looked into: asked later");
        assert!(!top.children.iter().any(|c| c.name == "notes.json" && c.openable));
        #[cfg(unix)]
        for p in &files {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o644)).unwrap();
        }
        // what folder_sniff reads: binary, text, or unreadable
        let txt = deep.join("notes.log");
        std::fs::write(&txt, "a log line\n").unwrap();
        let paths = [deep.join("raw07.dat"), txt, deep.join("gone.bin")].map(|p| p.display().to_string());
        let got = tauri::async_runtime::block_on(folder_sniff(paths.to_vec())).unwrap();
        assert_eq!(got, [Some(true), Some(false), None]);
    }

    #[test]
    fn a_report_of_files_by_path_and_of_an_open_one_runs_their_sets_and_writes_the_pdf() {
        use tlmbench_export::check_report::{Charts, Format, Options, Paper};
        let dir = tempfile::tempdir().unwrap();
        let (data, cache) = (dir.path().join("flights"), dir.path().join("cache"));
        std::fs::create_dir_all(&data).unwrap();
        let mut t = String::from("time,battery_v\n");
        for i in 0..200 {
            t += &format!("{:.1},{}\n", i as f64 / 10.0, if (50..100).contains(&i) { 11.0 } else { 13.0 });
        }
        let path = |n: &str| data.join(n).display().to_string();
        std::fs::write(path("bad.csv"), &t).unwrap();
        std::fs::write(path("good.csv"), t.replace(",11\n", ",13\n")).unwrap();
        std::fs::write(path("notes.csv"), "a,b\n1,2\n").unwrap();
        let store = Store::new(Some(&cache));
        let set = tlmbench_store::checks::from_toml(
            "schema = 1\nname = \"Limits\"\nfiles = [\"bad.csv\", \"good.csv\", \"gone.csv\"]\n\n[[check]]\nname = \"Battery\"\ngroup = \"Power\"\nexpect = \"battery_v > 12\"\n",
        )
        .unwrap();
        tlmbench_store::checks::Sets::new(store.root()).save(&set, None).unwrap();
        let opts = Options {
            format: Format::Pdf,
            paper: Paper::Letter,
            charts: Charts::Failing,
            made: 0,
            by: "test".into(),
            root: None,
            unreached: 0,
            gone: Vec::new(),
        };
        let entry = |n: &str| ReportFile { path: path(n), file: None, sets: vec!["Limits".into()] };
        let seen = Mutex::new(Vec::new());
        let progress = |done, total| seen.lock().unwrap().push((done, total));

        // a folder's: one fails and is charted, one isn't there, one isn't for the set
        let out = dir.path().join("folder.pdf");
        let entries = ["bad.csv", "good.csv", "gone.csv", "notes.csv"].map(entry);
        let w = write_check_report(&store, &entries, &[None, None, None, None], &[], &opts, &out, &progress).unwrap();
        assert_eq!(w.charts, 1);
        assert!(std::fs::read(&out).unwrap().starts_with(b"%PDF-1.7"));
        let seen = seen.into_inner().unwrap();
        assert!(seen.first() == Some(&(0, 8)) && seen.last() == Some(&(8, 8)) && seen.is_sorted(), "{seen:?}");

        // an open file is read as it is open: here with the voltage doubled, so nothing fails
        let doubled = tlmbench_store::Adjust { scale: 2.0, ..Default::default() };
        let o = store.clone().with_adjust(vec![("battery_v".into(), doubled)]).open(Path::new(&path("bad.csv")), None);
        let open = [Some(Arc::new(o.unwrap()))];
        let w = write_check_report(&store, &[entry("bad.csv")], &open, &[], &opts, &out, &|_, _| ()).unwrap();
        assert_eq!((w.charts, w.pages), (0, 1));

        // a file whose results can't be kept (here their folder is a file) is listed with the reason, not left out
        let store = Store::new(Some(&dir.path().join("cache-2")));
        tlmbench_store::checks::Sets::new(store.root()).save(&set, None).unwrap();
        std::fs::write(store.root().join("checks-results"), "").unwrap();
        let w = write_check_report(&store, &[entry("bad.csv")], &[None], &[], &opts, &out, &|_, _| ()).unwrap();
        assert_eq!((w.charts, w.pages), (0, 1));
    }

    #[test]
    fn a_listing_reads_only_the_names_a_descriptor_gives() {
        // the listing reads each descriptor's `files` patterns and nothing else: a file a descriptor names is listed
        // whatever else the descriptor says (opening it says what is wrong), and a likely binary file nothing names is
        // listed, its bytes looked at later.
        let dir = tempfile::tempdir().unwrap();
        let (data, cache) = (dir.path().join("rec"), dir.path().join("cache"));
        std::fs::create_dir_all(data.join(".tlmbench/decoders")).unwrap();
        std::fs::create_dir_all(cache.join("decoders")).unwrap();
        std::fs::write(data.join("run.tlog"), "t=1 v=2\n").unwrap();
        std::fs::write(data.join("bench.bin"), "a text header first\n").unwrap();
        let listed = |name: &str| {
            let top = list_tree(&data, &cache, &mut |_| ()).unwrap();
            top.children.iter().find(|c| c.name == name).map(|c| (c.openable, c.sniff))
        };
        // a descriptor that names the file but can't read anything (record_size 0): the file stays openable
        std::fs::write(
            data.join(".tlmbench/decoders/log.toml"),
            "schema = 1\nname = \"Log\"\nfiles = [\"*.tlog\", \"bench.bin\"]\nrecord_size = 0\n",
        )
        .unwrap();
        assert!(tlmbench_decode::descriptor::known(&data, &cache).is_empty(), "the descriptor doesn't parse");
        assert_eq!(listed("run.tlog"), Some((true, false)));
        assert_eq!(listed("bench.bin"), Some((true, false)));
        // saved to the app cache with other names: bench.bin is a .bin nothing names, listed and looked into later
        std::fs::remove_file(data.join(".tlmbench/decoders/log.toml")).unwrap();
        std::fs::write(cache.join("decoders/log.toml"), "schema = 1\nfiles = [\"*.tlog\"]\n").unwrap();
        assert_eq!(listed("run.tlog"), Some((true, false)));
        assert_eq!(listed("bench.bin"), Some((true, true)));
    }

    #[test]
    fn a_file_closes_with_its_last_window() {
        let h = Holds::default();
        h.add(1, "a");
        h.add(1, "b");
        assert_eq!(h.others(1, "a"), vec!["b".to_string()]);
        assert!(!h.release(1, "a"), "b still holds it");
        assert!(h.release(1, "b"), "the last hold closes it");
        assert!(h.release(9, "a"), "an id nobody holds closes at once");
        h.add(2, "a");
        h.add(3, "a");
        h.add(3, "b");
        let mut of = h.of("a");
        of.sort();
        assert_eq!(of, vec![2, 3]);
    }

    #[test]
    fn query_rows_follow_the_sorted_list() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("q.csv");
        let body: String = (0..10).map(|i| format!("{i},{},{}\n", i * 10, (i * 7 % 10) as f64)).collect();
        std::fs::write(&path, format!("time,a,b\n{body}")).unwrap();
        let opts = tlmbench_decode::OpenOptions { cache_dir: Some(dir.path().join("cache")), ..Default::default() };
        let rec = tlmbench_decode::open(&path, &opts).unwrap();
        // rows 2..8 of the file, ids as offsets from 2: (b descending) then the ones 3, 4, 5 are consecutive
        let q = RowQuery::new(2, vec![5, 0, 1, 2, 3], Vec::new());
        let out = encode_query_rows(rec.as_ref(), None, &[2], &q, 1, 10); // channel 0 is the time column
        let u32_at = |o: usize| u32::from_le_bytes(out[o..o + 4].try_into().unwrap());
        let u64_at = |o: usize| u64::from_le_bytes(out[o..o + 8].try_into().unwrap());
        assert_eq!((u64_at(16), u32_at(24), u32_at(28)), (5, 4, 1), "total, rows returned, indexed");
        let index: Vec<u64> = (0..4).map(|k| u64_at(32 + 32 + 8 * k)).collect();
        assert_eq!(index, vec![2, 3, 4, 5]);
        let times: Vec<i64> = (0..4).map(|k| u64_at(32 + 8 * k) as i64).collect();
        assert_eq!(times, (2..6).map(|i| rec.time_at(i)).collect::<Vec<_>>());
        let b: Vec<f64> = (0..4).map(|k| f64::from_bits(u64_at(32 + 64 + 8 * k))).collect();
        assert_eq!(b, vec![4.0, 1.0, 8.0, 5.0], "b = i * 7 % 10 at rows 2..6");
    }

    #[test]
    fn marks_join_runs_under_a_pixel_and_stay_capped() {
        let runs = [(0, 10), (12, 20), (100, 110), (300, 310)];
        assert_eq!(runs_in(&runs, 0, 1000, 5, 10), [(0, 20), (100, 110), (300, 310)]);
        assert_eq!(runs_in(&runs, 50, 200, 0, 10), [(100, 110)], "only what touches the span");
        assert_eq!(runs_in(&runs, 20, 21, 0, 10), [(12, 20)], "a run ending at the span's start touches it");
        assert_eq!(runs_in(&runs, 0, 1000, 0, 2).len(), 2, "joined further to fit the cap");
    }

    #[test]
    fn rows_window() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("r.csv");
        let body: String = (0..10).map(|i| format!("{i},{},{}\n", i * 10, i as f64 / 2.0)).collect();
        std::fs::write(&path, format!("time,a,b\n{body}")).unwrap();
        let opts = tlmbench_decode::OpenOptions { cache_dir: Some(dir.path().join("cache")), ..Default::default() };
        let rec = tlmbench_decode::open(&path, &opts).unwrap();
        let t = |i: usize| rec.time_at(i);
        // samples 2..8 are in view; rows 1..4 of them, channel 9 doesn't exist
        let out = encode_rows(rec.as_ref(), None, &[2, 9], t(2), t(8), 1, 3);
        let u32_at = |o: usize| u32::from_le_bytes(out[o..o + 4].try_into().unwrap());
        let u64_at = |o: usize| u64::from_le_bytes(out[o..o + 8].try_into().unwrap());
        assert_eq!(&out[..4], b"TLMR");
        assert_eq!((u32_at(4), u64_at(8), u64_at(16), u32_at(24)), (1, 3, 6, 3));
        let times: Vec<i64> = (0..3).map(|k| u64_at(32 + 8 * k) as i64).collect();
        assert_eq!(times, vec![t(3), t(4), t(5)]);
        let b: Vec<f64> = (0..3).map(|k| f64::from_bits(u64_at(56 + 8 * k))).collect();
        assert_eq!(b, vec![1.5, 2.0, 2.5]);
        // past the end: no rows, the count still given
        let out = encode_rows(rec.as_ref(), None, &[0], t(2), t(8), 100, 10);
        assert_eq!((u64::from_le_bytes(out[16..24].try_into().unwrap()), out.len()), (6, 32));
    }
}

#[cfg(test)]
mod derive_tests {
    use super::*;

    fn recipe(name: &str, expr: &str, automatic: bool) -> tlmbench_expr::Recipe {
        tlmbench_expr::Recipe {
            name: name.into(),
            expr: expr.into(),
            unit: Some("W".into()),
            category: None,
            decimals: None,
            automatic,
        }
    }

    /// Automatic recipes join a file's channels, attached ones too, and one that can't apply is reported only when asked for.
    #[test]
    fn a_file_shows_its_automatic_and_attached_recipes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("p.csv");
        let body: String = (0..50).map(|i| format!("{i},{},{}\n", 10 + i % 3, 1 + i % 4)).collect();
        std::fs::write(&path, format!("time,v,i\n{body}")).unwrap();
        let store = Store::new(Some(&dir.path().join("cache")));
        let lib = tlmbench_store::Library::new(store.root());
        lib.save(&recipe("Power", "v * i", true), None).unwrap();
        lib.save(&recipe("Needs gps", "gps + 1", true), None).unwrap(); // automatic, cannot apply: silent
        lib.save(&recipe("Half", "v / 2", false), None).unwrap(); // only when attached
        lib.save(&recipe("Bad", "nope + 1", false), None).unwrap();
        let base = Arc::new(store.open(&path, None).unwrap());

        let (shown, derived, skipped) = with_derived(&store, &base, &[], &[], &[]).unwrap();
        let names: Vec<&str> = shown.recording().info().channels.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["time", "v", "i", "Power"]);
        assert_eq!(
            (derived.len(), derived[0].channel, derived[0].expr.as_str(), derived[0].automatic),
            (1, 3, "v * i", true)
        );
        assert!(skipped.is_empty());

        let (shown, derived, skipped) =
            with_derived(&store, &base, &["Half".into(), "Bad".into(), "Gone".into()], &[], &[]).unwrap();
        assert_eq!(shown.recording().info().channels.len(), 5);
        assert_eq!(
            derived.iter().map(|d| (d.name.as_str(), d.channel)).collect::<Vec<_>>(),
            [("Half", 3), ("Power", 4)]
        );
        let mut s: Vec<(String, String)> = skipped.into_iter().map(|s| (s.name, s.why)).collect();
        s.sort();
        assert_eq!(
            s,
            [
                ("Bad".into(), "There's no channel called nope".into()),
                ("Gone".into(), "There is no recipe with that name".into())
            ]
        );
        // the derived channel's values are in the joined recording
        assert_eq!(shown.recording().value_at(4, 1, &Default::default()), 22.0);

        // an automatic recipe can be left out of one file
        let (shown, derived, _) = with_derived(&store, &base, &[], &["Power".into()], &[]).unwrap();
        assert!(derived.is_empty() && Arc::ptr_eq(&shown, &base));

        // with no recipes the file is just the recording
        for r in ["Power", "Needs gps", "Half", "Bad"] {
            lib.delete(r).unwrap();
        }
        let (plain, derived, _) = with_derived(&store, &base, &[], &[], &[]).unwrap();
        assert!(Arc::ptr_eq(&plain, &base) && derived.is_empty());
    }
}

#[cfg(test)]
mod group_tests {
    use super::*;

    fn csv(dir: &Path, name: &str, f: impl Fn(usize) -> f64) -> std::path::PathBuf {
        let path = dir.join(name);
        let body: String = (0..2000).map(|i| format!("{},{}\n", i as f64 / 100.0, f(i))).collect();
        std::fs::write(&path, format!("time,v\n{body}")).unwrap();
        path
    }

    /// In a tab of two files, a recipe of the primary names the other file's channels by slot (`v·2`) and by the
    /// file's short name (`gps v`), and a spectrum of the other file's channel is that file's own, over the span in its
    /// clock (S5.6-07, S5.6-12).
    #[test]
    fn the_other_files_channels_by_prefix_and_their_spectrum() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::new(Some(&dir.path().join("cache")));
        let a = Arc::new(store.open(&csv(dir.path(), "flight.csv", |i| (i % 7) as f64), None).unwrap());
        let b = Arc::new(store.open(&csv(dir.path(), "gps.csv", |i| (i as f64 * 0.9).sin()), None).unwrap());
        for o in [&a, &b] {
            o.build(&mut |_, _| {}).unwrap();
        }
        // file 2 is 5 s later on the tab's timeline
        let g =
            Group::new(vec![(a.clone(), TimeMap::identity()), (b.clone(), TimeMap::offset(5_000_000_000))], vec![1, 2]);
        let names: Vec<String> =
            foreign_named(&g, Some(&["flight".into(), "gps".into()])).into_iter().map(|f| f.name).collect();
        assert_eq!(names, ["time·2", "v·2", "gps time", "gps v"]);
        assert_eq!(foreign_named(&g, None).len(), 2);
        assert!(
            tlmbench_store::check_cross(
                a.recording(),
                "v - \"gps v\"",
                &foreign_named(&g, Some(&["".into(), "gps".into()]))
            )
            .is_ok()
        );
        assert!(tlmbench_store::check_cross(a.recording(), "v - \"gps v\"", &g.foreign()).is_err());

        // channel 3 is file 2's v (2 is its time column): its spectrum over shared 5..15 s is its own over 0..10 s
        let (t0, t1) = (5_000_000_000, 15_000_000_000);
        let got = channel_spectrum(&a, Some(&g), 3, t0, t1).unwrap();
        let own = b.spectrum(1, 0, 10_000_000_000, tlmbench_expr::fft::MAX_POINTS).unwrap();
        assert_eq!((got.n, got.peak_hz), (own.n, own.peak_hz));
        // and channel 1 is still the primary's
        let prim = channel_spectrum(&a, Some(&g), 1, t0, t1).unwrap();
        assert_eq!(prim.peak_hz, a.spectrum(1, t0, t1, tlmbench_expr::fft::MAX_POINTS).unwrap().peak_hz);
        assert!(channel_spectrum(&a, Some(&g), 4, t0, t1).is_none());
    }
}

#[cfg(test)]
mod file_stats_tests {
    use super::*;

    /// A row is the file as the app opens it: its adjustments, its profile's names and recipes, the ones attached to it
    /// and the automatic ones, but not one turned off for it.
    #[test]
    fn a_row_reads_the_file_as_open_does() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.csv");
        let body: String = (0..200).map(|i| format!("{},{}\n", i as f64 / 10.0, i % 10)).collect();
        std::fs::write(&path, format!("time,v\n{body}")).unwrap();
        let root = dir.path().join("cache");
        let double = tlmbench_store::Adjust { scale: 2.0, ..Default::default() };
        let store = Store::new(Some(&root)).with_adjust(vec![("volts".into(), double)]);
        let lib = tlmbench_store::Library::new(store.root());
        for (name, automatic) in [("auto", true), ("attached", false), ("picked", false), ("other", false)] {
            let expr = "volts + 1".to_string();
            let r = tlmbench_expr::Recipe {
                name: name.into(),
                expr,
                unit: None,
                category: None,
                decimals: None,
                automatic,
            };
            lib.save(&r, None).unwrap();
        }
        let header = ["time".to_string(), "v".to_string()];
        let profile: ImportProfile = serde_json::from_value(serde_json::json!({
            "columns": [{ "source": "v", "name": "volts" }],
            "recipes": ["picked"],
        }))
        .unwrap();
        tlmbench_decode::profile::save(store.root(), &header, &profile).unwrap();

        let want: Vec<String> = ["volts", "auto"].map(String::from).to_vec();
        let row = |exclude: &[String]| {
            stats_of(&store, &path, &want, vec!["attached".into()], exclude, &|| false).unwrap().unwrap().remove(0)
        };
        let r = row(&[]);
        let derived: Vec<_> = r.channels.iter().filter(|c| c.derived).map(|c| c.name.as_str()).collect();
        assert_eq!(derived, ["attached", "picked", "auto"]);
        assert_eq!(
            r.stats.iter().map(|s| (s.channel.as_str(), s.max)).collect::<Vec<_>>(),
            [("volts", Some(18.0)), ("auto", Some(19.0))]
        );
        let r = row(&["auto".into(), "picked".into()]);
        let derived: Vec<_> = r.channels.iter().filter(|c| c.derived).map(|c| c.name.as_str()).collect();
        assert_eq!(derived, ["attached"]);
        assert_eq!(r.stats.len(), 1);
        assert!(stats_of(&store, &dir.path().join("gone.csv"), &want, vec![], &[], &|| false).is_err());
    }

    /// The command itself: rows for a file no tab has open, an error for one that isn't there, and
    /// nothing left open or in the list of what can be stopped.
    #[test]
    fn the_command_reads_a_file_no_tab_has_open() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.csv");
        std::fs::write(&path, "time,v\n0,1\n1,5\n2,3\n").unwrap();
        let app = tauri::test::mock_app();
        app.manage(Files { store: Store::new(Some(&dir.path().join("cache"))), ..new_files() });
        let ask = |path: &Path| {
            let (path, channels) = (path.display().to_string(), vec!["v".to_string()]);
            tauri::async_runtime::block_on(file_stats(path, channels, None, None, None, 9, app.state::<Files>()))
        };
        let rows = ask(&path).unwrap().unwrap();
        assert_eq!((rows[0].stats[0].min, rows[0].stats[0].max, rows[0].samples), (Some(1.0), Some(5.0), 3));
        assert!(ask(&dir.path().join("gone.csv")).is_err());
        // a stop that gets there before the read has begun counts, and only for that read
        file_stats_stop(9, app.state::<Files>());
        assert!(ask(&path).unwrap().is_none());
        assert!(ask(&path).unwrap().is_some());
        assert!(app.state::<Files>().cancels.lock().unwrap().is_empty());
        assert!(app.state::<Files>().open.lock().unwrap().is_empty(), "no tab holds it");
    }

    #[test]
    fn each_column_is_judged_on_its_own() {
        let far = vec![Some(1.0), Some(1.1), Some(0.9), Some(1.0), Some(40.0), None];
        let flat = vec![Some(1.0); 6];
        let got = stand_out(vec![far, flat]);
        assert!(got[0][4] > 6.0 && got[0][..4].iter().all(|s| *s == 0.0) && got[0][5] == 0.0, "{got:?}");
        assert_eq!(got[1], [0.0; 6]);
    }
}

#[cfg(test)]
mod view_tests {
    use super::*;
    use tauri::async_runtime::block_on as rt;

    #[test]
    fn share_then_list() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().display().to_string();
        assert!(rt(shared_views(folder.clone())).unwrap().is_empty());
        let view = serde_json::json!({ "schema": 1, "name": "Review", "panes": [] });
        let path = rt(share_view(folder.clone(), "review.tlmview.json".into(), view)).unwrap();
        assert!(path.ends_with("review.tlmview.json"));
        std::fs::write(views_dir(&folder).join("bad.tlmview.json"), "{").unwrap();
        let got = rt(shared_views(folder.clone())).unwrap();
        assert_eq!(
            got.iter().map(|v| v.file.as_str()).collect::<Vec<_>>(),
            ["bad.tlmview.json", "review.tlmview.json"]
        );
        assert!(got[0].view.is_none() && got[0].error.is_some());
        assert_eq!(got[1].view.as_ref().unwrap()["name"], "Review");
        // only bare view names
        for bad in ["../x.tlmview.json", "x.json", "a/b.tlmview.json"] {
            assert!(rt(share_view(folder.clone(), bad.into(), serde_json::json!({}))).is_err(), "{bad}");
        }
    }

    /// The form's descriptor is the JSON of `Descriptor`: the preview decodes through it, a half-edited one reports
    /// its problem, and Share… writes only on its own.
    #[test]
    fn the_descriptor_form_commands() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("log.bin");
        // 12 frames: sync A55A, a u16 counter, 20 bytes
        let frames: Vec<u8> =
            (0..12u8).flat_map(|k| [0xA5, 0x5A, k, 0, 9, 8, 7, 6, 5, 4, 3, 2, 1, 0, 1, 2, 3, 4, 5, 6, 7, k]).collect();
        std::fs::write(&path, &frames).unwrap();
        let p = path.display().to_string();
        let f = rt(descriptor_find_frames(p.clone())).unwrap().unwrap();
        assert_eq!((f.sync.as_str(), f.stride, f.start), ("A55A", 22, 0));
        let d = serde_json::json!({
            "schema": 1, "name": "Log", "files": ["log*.bin"], "endian": "little", "record_size": 20,
            "time": { "source": "rate", "rate_hz": 100.0 },
            "fields": [ { "name": "n", "type": "u16", "offset": 2 }, { "name": "tail", "type": "u8", "offset": 21, "bits": { "shift": 0, "width": 4 } } ],
            "packets": { "sync": "A55A", "header_size": 2 },
        });
        let pv = rt(descriptor_preview(p.clone(), d.clone())).unwrap();
        assert!(pv.problem.is_none(), "{:?}", pv.problem);
        assert_eq!((pv.rows.len(), pv.stride), (8, 22));
        assert_eq!(pv.rows[3].values, [Some(3.0), Some(3.0)]);
        let mut half = d.clone();
        half["fields"][0]["offset"] = serde_json::json!(40);
        assert!(rt(descriptor_preview(p.clone(), half)).unwrap().problem.unwrap().contains("runs past"));
        let junk = serde_json::json!({ "schema": 1, "endian": "sideways" });
        assert!(rt(descriptor_preview(p.clone(), junk)).unwrap().problem.is_some());
        // Share… is the one write beside the data
        assert!(!dir.path().join(".tlmbench").exists());
        let cache = dir.path().join("cache");
        let d = parse_descriptor(d).unwrap();
        let out = share_descriptor(&p, &d, None, &cache).unwrap();
        assert!(Path::new(&out).ends_with(Path::new(".tlmbench").join("decoders").join("log.toml")), "{out}");
        // Share of an edit to the folder's descriptor writes over that file, in whichever .tlmbench/ it is
        let sub = dir.path().join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        let inner = sub.join("log2.bin").display().to_string();
        let mut edited = d.clone();
        edited.name = Some("Another name".into());
        assert_eq!(share_descriptor(&inner, &edited, Some(&out), &cache).unwrap(), out);
        assert!(!sub.join(".tlmbench").exists());
        assert_eq!(std::fs::read_dir(Path::new(&out).parent().unwrap()).unwrap().count(), 1);
        // a path that isn't a folder's descriptor file is not written over: the file's own folder gets one
        let stray = dir.path().join("x.toml").display().to_string();
        let got = share_descriptor(&inner, &edited, Some(&stray), &cache).unwrap();
        assert!(
            Path::new(&got).ends_with(Path::new("sub").join(".tlmbench").join("decoders").join("another-name.toml"))
        );
    }
}
