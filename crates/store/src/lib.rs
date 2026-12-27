//! TelemetryBench store: recordings opened with their cache entries, which live only under the cache root, never
//! beside the data. The CLI and the app share one root (`--cache`, else `$TLMBENCH_CACHE`, else the OS cache dir).
//!
//! Each recording gets a min/max pyramid ([`tlmbench_core::pyramid`]) and a gap index, built once in the
//! background and kept in `pyr/v3/<key>/`: `manifest.json`, `levels.pyr` (each channel's stored levels back to back,
//! level 4 first, as 88-byte summaries, one channel after another), `gaps.bin` and, for a time column, `times.bin`
//! (the time of every 64k-th sample, so a search for a time reads one chunk of the column). The key hashes the source's fingerprint with how it is
//! decoded, so a changed file or descriptor never reads stale summaries.
//!
//! A build reads the file once, in order, in blocks of 4^10 samples, writing each block's levels 4–10 in place in
//! preallocated files and recording its progress after each block (`progress.json`), so an interrupted build
//! resumes. Views meanwhile come from the finished blocks (exact; the rest is read raw). The coarser levels and the
//! gap index are made at the end, and `manifest.json`, written last, marks the entry complete. A lock file keeps two
//! processes from building the same key; the second follows the first.
//!
//! The cache is capped: when it passes its limit (20 GB by default, Settings › Cache, kept in `limits.json`), or free
//! disk drops below 10 GB, the least recently opened entries go first. Entries in use by any process are kept.
//!
//! Channels not stored as contiguous arrays (fields of interleaved records, big-endian ones) are read through
//! decoded chunks kept in memory ([`ChunkCache`], 25% of RAM): raw reductions fill the chunks they read for every
//! channel of the request at once; views from the pyramid use the chunks already there and read the rest in place.

mod adjust;

/// Without threads, `par_iter` is `iter`: the one place the store's queries fan out over channels.
#[cfg(not(feature = "native"))]
mod seq {
    pub trait ParIter<T> {
        fn par_iter(&self) -> std::slice::Iter<'_, T>;
    }
    impl<T> ParIter<T> for Vec<T> {
        fn par_iter(&self) -> std::slice::Iter<'_, T> {
            self.iter()
        }
    }
}
pub mod align;
mod align_core;
pub mod checks;
mod checks_core;
mod chunks;
#[cfg(feature = "native")]
pub mod config;
mod config_core;
mod derived;
#[cfg(all(test, target_os = "linux"))]
#[path = "../../decode/tests/disk/mod.rs"]
mod disk;
mod error;
pub mod events;
mod events_core;
#[cfg(feature = "native")]
pub mod filestats;
pub mod group;
mod joined;
#[cfg(feature = "native")]
mod live;
mod pyr;
mod recipes;
#[cfg(feature = "native")]
pub mod sys;
pub mod trigger;
pub mod widgets;
pub mod xy;

#[cfg(feature = "native")]
use std::fs::{self, File};
use std::path::{Path, PathBuf};

// `config_core.rs` is also a source file of `crates/web`, where this module is the crate's own
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;
#[cfg(feature = "native")]
use std::time::SystemTime;
pub(crate) use tlmbench_decode::plugin_settings;

pub use chunks::ChunkCache;
pub use error::{Error, Result};
#[cfg(feature = "native")]
pub use live::{Live, LiveDerived, LiveDerivedOpened};
#[cfg(feature = "native")]
use rayon::prelude::*;
#[cfg(not(feature = "native"))]
use seq::ParIter;
use serde::Serialize;
use tlmbench_core::chunks::{CHUNK_SAMPLES, Held, chunk_of};
use tlmbench_core::gaps::{DEFAULT_FACTOR, GapIndex, MIN_FACTOR};
use tlmbench_core::mask::Mask;
use tlmbench_core::pyramid::{MIN_BUCKET_SAMPLES, Pyramid, Stats};
use tlmbench_core::summary::{self, ColumnSummary};
use tlmbench_core::table::{self, Col, Filter, Query, Rows, SortKey};
use tlmbench_core::{ChannelInfo, Recording, Timestamp, Trace, TraceKind, Viewport};
#[cfg(feature = "native")]
use tlmbench_decode::OpenOptions;
#[cfg(feature = "native")]
use tlmbench_decode::profile::ImportProfile;

pub use crate::adjust::Adjust;

/// Columns a query reads from outside the file (another file of its tab): `(column, the rows' own times)` to the
/// values at those rows, held between that file's samples.
pub type HeldCols<'a> = &'a (dyn Fn(usize, &[Timestamp]) -> Vec<f64> + Sync);
pub use crate::derived::{Derived, ExprEnv, Foreign, RecEnv};
use crate::pyr::Loaded;
pub use crate::recipes::{Library, PREVIEW_SAMPLES, Preview, check, check_cross};

/// The cache's size limits. The app writes them to [`Limits::FILE`] in the cache root (Settings › Cache) and every
/// store that opens that root reads them, so the CLI and the Python bindings trim the shared cache by the same rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// Total size of the cache, in bytes.
    pub cap: u64,
    /// Free space to keep on the cache's disk, in bytes.
    pub min_free: u64,
    /// Trimming never removes the cache of the file opened last, even when it alone is over the cap (owner, Dec 1: a
    /// plugin file that decodes to more than the cap was decoded again on every open).
    pub keep_newest: bool,
}

impl Default for Limits {
    fn default() -> Self {
        Self { cap: Self::DEFAULT_GB << 30, min_free: 10 << 30, keep_newest: true }
    }
}

/// [`Limits::FILE`] as it is written: the cap in GB (at least [`Limits::MIN_GB`]) and whether to keep the newest.
#[derive(serde::Deserialize, Serialize)]
struct LimitsFile {
    cap_gb: f64,
    keep_newest: bool,
}

impl Limits {
    /// The file in the cache root that holds the limits the person chose.
    pub const FILE: &'static str = "limits.json";
    /// The default cap, in GB.
    pub const DEFAULT_GB: u64 = 20;
    /// The smallest cap the file can set, in GB.
    pub const MIN_GB: f64 = 1.0;

    /// The limits in `root`'s [`Limits::FILE`]; the defaults when it is missing or can't be read.
    pub fn read(root: &Path) -> Self {
        let read =
            std::fs::read(root.join(Self::FILE)).ok().and_then(|b| serde_json::from_slice::<LimitsFile>(&b).ok());
        match read {
            Some(f) if f.cap_gb.is_finite() => Self {
                cap: (f.cap_gb.max(Self::MIN_GB) * (1u64 << 30) as f64) as u64,
                keep_newest: f.keep_newest,
                ..Self::default()
            },
            _ => Self::default(),
        }
    }

    /// Writes the cap and keep-newest to `root`'s [`Limits::FILE`] (the free-disk minimum isn't a setting).
    pub fn write(&self, root: &Path) -> std::io::Result<()> {
        let f = LimitsFile { cap_gb: self.cap as f64 / (1u64 << 30) as f64, keep_newest: self.keep_newest };
        std::fs::create_dir_all(root)?;
        let tmp = root.join(format!("{}.tmp", Self::FILE));
        std::fs::write(&tmp, serde_json::to_vec_pretty(&f).map_err(std::io::Error::other)?)?;
        std::fs::rename(&tmp, root.join(Self::FILE))
    }
}

/// The cache root and what lives in it, and the chunks in memory (shared by every recording opened through it).
#[derive(Clone, Debug)]
pub struct Store {
    root: PathBuf,
    /// Shared by the store's clones (every recording opened through it), so a change applies to the next trim.
    limits: Arc<RwLock<Limits>>,
    chunks: Arc<ChunkCache>,
    /// Applied to every CSV file this store opens.
    #[cfg(feature = "native")]
    profile: Option<Arc<ImportProfile>>,
    /// Scale, offset and missing values by channel name, applied to every recording this store opens.
    adjust: Arc<Vec<(String, Adjust)>>,
    /// Value labels and limits the expressions of derived channels read (set by the app from its settings).
    expr_env: Arc<std::sync::RwLock<ExprEnv>>,
}

impl Store {
    /// The store at `root`, else `$TLMBENCH_CACHE`, else the OS cache dir's `tlmbench`.
    #[cfg(feature = "native")]
    pub fn new(root: Option<&Path>) -> Self {
        let root = tlmbench_decode::cache::cache_root(root);
        Self {
            limits: Arc::new(RwLock::new(Limits::read(&root))),
            root,
            chunks: Arc::new(ChunkCache::new(ChunkCache::default_budget())),
            profile: None,
            adjust: Arc::default(),
            expr_env: Arc::default(),
        }
    }

    /// A store with no folder behind it: recordings are handed to it in memory ([`Opened::in_memory`]), nothing is read
    /// or written, and the chunk cache is `chunk_budget` bytes. This is what the viewer in the browser builds.
    pub fn in_memory(chunk_budget: u64) -> Self {
        Self {
            root: PathBuf::new(),
            limits: Arc::default(),
            chunks: Arc::new(ChunkCache::new(chunk_budget)),
            #[cfg(feature = "native")]
            profile: None,
            adjust: Arc::default(),
            expr_env: Arc::default(),
        }
    }

    /// Sets the value labels and limits derived channels' expressions see (`state == 'flight'`, `past_warn(x)`).
    pub fn set_expr_env(&self, env: ExprEnv) {
        *self.expr_env.write().unwrap() = env;
    }

    /// The same store, applying `profile` to every CSV, HDF5 and MAT file it opens (each profile has its own column
    /// cache and pyramid; other formats ignore it).
    #[cfg(feature = "native")]
    pub fn with_profile(mut self, profile: Option<ImportProfile>) -> Self {
        self.profile = profile.filter(|p| !p.is_default()).map(Arc::new);
        self
    }

    /// The same store, applying `adjust` (by channel name) to every recording it opens: a scale and offset on top of
    /// the format's, and which samples are missing. Each distinct set has its own pyramid.
    pub fn with_adjust(mut self, adjust: Vec<(String, Adjust)>) -> Self {
        self.adjust = Arc::new(adjust.into_iter().filter(|(_, a)| *a != Adjust::default()).collect());
        self
    }

    /// The same store with a chunk cache of `bytes` (0: channels are always read in place).
    pub fn with_chunk_budget(mut self, bytes: u64) -> Self {
        self.chunks = Arc::new(ChunkCache::new(bytes));
        self
    }

    /// The limits the next trim keeps to.
    pub fn limits(&self) -> Limits {
        *self.limits.read().unwrap_or_else(|e| e.into_inner())
    }

    /// Sets the limits for this store and its clones (not saved: [`Store::save_limits`] also writes them).
    pub fn set_limits(&self, limits: Limits) {
        *self.limits.write().unwrap_or_else(|e| e.into_inner()) = limits;
    }

    #[cfg(feature = "native")]
    /// Sets the limits and writes them to the cache root's [`Limits::FILE`], for every process that opens it.
    pub fn save_limits(&self, limits: Limits) -> Result<()> {
        limits.write(&self.root).map_err(Error::io(&self.root.join(Limits::FILE)))?;
        self.set_limits(limits);
        Ok(())
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn chunk_cache(&self) -> &ChunkCache {
        &self.chunks
    }

    #[cfg(feature = "native")]
    /// Opens a recording (CSV and Parquet build their column cache first). Its pyramid is loaded if built, but not built:
    /// call [`Opened::build`] (on a background thread in the app). A packet file with several packet types needs
    /// [`Store::open_part`] or [`Store::open_all`].
    pub fn open(&self, path: &Path, descriptor: Option<&Path>) -> Result<Opened> {
        self.open_part(path, descriptor, None)
    }

    #[cfg(feature = "native")]
    /// Opens the packet type `part` of a file with `[[packet_types]]` (any other file: `None`).
    pub fn open_part(&self, path: &Path, descriptor: Option<&Path>, part: Option<&str>) -> Result<Opened> {
        let opts = self.options(descriptor, part);
        let opts = self.adjusted(path, opts, |o| tlmbench_decode::open(path, o).map(|r| vec![r]))?;
        self.wrap(path, tlmbench_decode::open(path, &opts)?)
    }

    #[cfg(feature = "native")]
    /// Opens every recording a file holds: one, or one per packet type, in the descriptor's order.
    pub fn open_all(&self, path: &Path, descriptor: Option<&Path>) -> Result<Vec<Opened>> {
        let opts = self.options(descriptor, None);
        let opts = self.adjusted(path, opts, |o| tlmbench_decode::open_all(path, o))?;
        tlmbench_decode::open_all(path, &opts)?.into_iter().map(|rec| self.wrap(path, rec)).collect()
    }

    #[cfg(feature = "native")]
    /// `opts` with this store's adjustments: the conditions in them are evaluated against the file opened plain.
    fn adjusted(
        &self,
        _path: &Path,
        mut opts: OpenOptions,
        open: impl Fn(&OpenOptions) -> tlmbench_decode::Result<Vec<Box<dyn Recording>>>,
    ) -> Result<OpenOptions> {
        if self.adjust.is_empty() {
            return Ok(opts);
        }
        let plain = if self.adjust.iter().any(|(_, a)| a.when.is_some()) { open(&opts)? } else { Vec::new() };
        let refs: Vec<&dyn Recording> = plain.iter().map(|r| r.as_ref()).collect();
        opts.adjust = crate::adjust::resolve(&self.adjust, &refs)?;
        Ok(opts)
    }

    #[cfg(feature = "native")]
    fn options(&self, descriptor: Option<&Path>, part: Option<&str>) -> OpenOptions {
        OpenOptions {
            descriptor: descriptor.map(Path::to_owned),
            part: part.map(str::to_owned),
            profile: self.profile.as_deref().cloned(),
            cache_dir: Some(self.root.clone()),
            adjust: Vec::new(),
        }
    }

    #[cfg(feature = "native")]
    fn wrap(&self, path: &Path, rec: Box<dyn Recording>) -> Result<Opened> {
        // the formats an import profile applies to: their pyramids are their settings' own (a MAT file reopened with
        // other settings took the old settings' pyramid; owner, rc.7 14.17)
        let profile = self.profile.as_deref().filter(|_| matches!(rec.info().format.as_str(), "CSV" | "HDF5" | "MAT"));
        let fingerprint = tlmbench_decode::cache::fingerprint_with(path, profile)?;
        self.wrap_keyed(rec, fingerprint)
    }

    #[cfg(feature = "native")]
    /// `rec` with its cache entries named by `fingerprint` (a source file's, or a derived entry's key).
    fn wrap_keyed(&self, rec: Box<dyn Recording>, fingerprint: String) -> Result<Opened> {
        let key = pyr::key(&fingerprint, &rec.layout_id());
        let dir = self.root.join("pyr").join(pyr::VERSION);
        fs::create_dir_all(&dir).map_err(Error::io(&dir))?;
        let in_use = hold(&self.root, &fingerprint)?;
        for kind in COLUMN_CACHES {
            touch_opened(&self.root.join(kind).join(&fingerprint));
        }
        let loaded = Loaded::open_built(&dir.join(&key), rec.as_ref())?;
        if loaded.is_some() {
            touch_opened(&dir.join(&key));
        }
        Ok(Opened {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            live: false,
            filling: Mutex::new(()),
            rec,
            joined: None,
            store: self.clone(),
            fingerprint,
            key,
            dir,
            loaded: RwLock::new(loaded),
            cancel: AtomicBool::new(false),
            _in_use: Some(in_use),
            building: Mutex::new(()),
            masks: Mutex::default(),
            mask: RwLock::default(),
            runs: Mutex::default(),
        })
    }

    #[cfg(feature = "native")]
    /// Every cache entry, most recently opened first.
    pub fn entries(&self) -> Result<Vec<Entry>> {
        let mut out = Vec::new();
        // pyramids of every layout version: older ones are no longer read, and age out like any entry
        let versions = fs::read_dir(self.root.join("pyr")).into_iter().flatten().flatten().map(|e| e.path());
        let columns = COLUMN_CACHES.iter().map(|&k| (k, self.root.join(k)));
        let packets = std::iter::once(("packets", self.root.join("packets")));
        // plugin decodes and live folders: no fingerprint; a live one is in use while its process holds its lock
        let more = ["plugin", "payload", "live", "live-sessions"].map(|k| (k, self.root.join(k)));
        let dirs = columns.chain(packets).chain(more).chain(versions.map(|d| ("pyramid", d)));
        for (kind, dir) in dirs {
            let Ok(rd) = fs::read_dir(&dir) else { continue };
            for e in rd.flatten() {
                let path = e.path();
                let name = e.file_name().to_string_lossy().into_owned();
                if !path.is_dir() || name.starts_with('.') {
                    continue;
                }
                let building = kind == "pyramid" && !path.join("manifest.json").exists();
                let fingerprint = match kind {
                    "pyramid" => pyr::fingerprint_of(&path),
                    // a packet index or a plugin's decode names its source in its `opened` marker: it stays while
                    // that file is open, or the next open would decode the whole file again
                    "packets" | "plugin" | "payload" => source_of(&path),
                    "live" | "live-sessions" => None,
                    _ => Some(name.clone()),
                };
                out.push(Entry {
                    kind,
                    path: path.clone(),
                    bytes: dir_size(&path),
                    opened: opened_at(&path),
                    building,
                    fingerprint,
                });
            }
        }
        out.sort_by_key(|e| std::cmp::Reverse(e.opened));
        Ok(out)
    }

    #[cfg(feature = "native")]
    /// Removes the least recently opened entries until the cache is within its limits; entries in use by any
    /// process stay, and with [`Limits::keep_newest`] so does the cache of the file opened last (its every entry: a
    /// plugin's decode and its pyramid). Returns what was removed.
    pub fn evict(&self) -> Result<Vec<PathBuf>> {
        let limits = self.limits();
        let mut entries = self.entries()?;
        let mut total: u64 = entries.iter().map(|e| e.bytes).sum();
        let mut removed = Vec::new();
        let over = |total: u64| total > limits.cap || sys::free_disk(&self.root).is_some_and(|f| f < limits.min_free);
        // entries come newest first
        let newest = entries.first().filter(|_| limits.keep_newest).map(|e| (e.path.clone(), e.fingerprint.clone()));
        let kept = |e: &Entry| {
            newest.as_ref().is_some_and(|(path, fp)| e.path == *path || (fp.is_some() && e.fingerprint == *fp))
        };
        while over(total) {
            let Some(pos) = entries.iter().rposition(|e| !kept(e) && !self.busy(e)) else {
                break;
            };
            let e = entries.remove(pos);
            if fs::remove_dir_all(&e.path).is_ok() {
                total -= e.bytes;
                removed.push(e.path);
            }
        }
        Ok(removed)
    }

    #[cfg(feature = "native")]
    /// Whether an entry is in use: its source's file by any process, or a live folder whose process still runs.
    fn busy(&self, e: &Entry) -> bool {
        match e.kind {
            "live" | "live-sessions" => held(&e.path),
            _ => e.fingerprint.as_deref().is_some_and(|f| in_use(&self.root, f)),
        }
    }

    #[cfg(feature = "native")]
    /// Removes the live folders that processes which have ended left behind (a crash, a kill): the app calls this as
    /// it starts. Returns what was removed.
    pub fn sweep_orphans(&self) -> Vec<PathBuf> {
        let mut removed = Vec::new();
        for kind in ["live", "live-sessions"] {
            for e in fs::read_dir(self.root.join(kind)).into_iter().flatten().flatten() {
                let path = e.path();
                if path.is_dir() && !held(&path) && fs::remove_dir_all(&path).is_ok() {
                    removed.push(path);
                }
            }
        }
        removed
    }

    #[cfg(feature = "native")]
    /// Removes every entry not in use; returns what was removed.
    pub fn clear(&self) -> Result<Vec<PathBuf>> {
        let mut removed = Vec::new();
        for e in self.entries()? {
            if !self.busy(&e) && fs::remove_dir_all(&e.path).is_ok() {
                removed.push(e.path);
            }
        }
        Ok(removed)
    }
}

#[cfg(feature = "native")]
/// Folders under the cache root holding column caches, named by the format they decode.
const COLUMN_CACHES: [&str; 5] = ["csv", "parquet", "hdf5", "mat", "derived"];

#[cfg(feature = "native")]
/// One cache entry.
#[derive(Clone, Debug, Serialize)]
pub struct Entry {
    /// "csv", "parquet", "hdf5", "mat" or "derived" (a column cache), "packets" (a packet index), "plugin" or "payload" (what a plugin
    /// decoded), "live" (a live source's growing pyramid), "live-sessions" (a session not kept) or "pyramid".
    pub kind: &'static str,
    pub path: PathBuf,
    pub bytes: u64,
    /// When a recording last opened it.
    #[serde(serialize_with = "unix_seconds")]
    pub opened: SystemTime,
    /// A pyramid build that hasn't finished (it resumes on the next open).
    pub building: bool,
    /// The source's fingerprint, when known.
    pub fingerprint: Option<String>,
}

#[cfg(feature = "native")]
fn unix_seconds<S: serde::Serializer>(t: &SystemTime, s: S) -> std::result::Result<S::Ok, S::Error> {
    s.serialize_u64(t.duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs()))
}

/// Where a recording's pyramid stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub enum Status {
    /// Not built, and no build under way here.
    Missing,
    /// Samples `0..done` are summarized.
    Building {
        done: u64,
        total: u64,
    },
    Built,
}

/// Numbers opened recordings, for chunk cache keys.
static NEXT_ID: AtomicU64 = AtomicU64::new(1);

/// A recording opened through the store.
#[derive(Debug)]
pub struct Opened {
    id: u64,
    /// A snapshot of a [`Live`] recording: it shares its chunks with the next snapshots.
    live: bool,
    /// One decode at a time, so two queries don't decode the same chunks.
    filling: Mutex<()>,
    rec: Box<dyn Recording>,
    /// For a recording joined with its derived channels: the two parts (see [`Store::join`]).
    joined: Option<(Arc<Opened>, Arc<Opened>)>,
    store: Store,
    fingerprint: String,
    key: String,
    /// `pyr/v3`
    dir: PathBuf,
    loaded: RwLock<Option<Loaded>>,
    cancel: AtomicBool,
    _in_use: Option<std::fs::File>,
    building: Mutex<()>,
    /// What each table with Apply to charts leaves out, by its tab's scope and the table (see [`Opened::set_mask`]), and
    /// what each scope's tables leave out together.
    masks: Mutex<std::collections::HashMap<(String, u32), Mask>>,
    mask: RwLock<std::collections::HashMap<String, Arc<Mask>>>,
    /// Where each state channel's runs of equal values begin (see [`widgets`]).
    runs: Mutex<std::collections::HashMap<usize, Option<Arc<Vec<usize>>>>>,
}

/// How a view is answered.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Precision {
    /// From the pyramid alone, reading no raw samples: fast on a cold file (see `pyramid::m4_coarse`).
    Coarse,
    /// The same pixels as every raw sample would draw.
    Exact,
}

/// One entry of a view batch: channels (each with its gap factor) reduced for a viewport.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub channels: Vec<usize>,
    /// A time jump over this many median intervals breaks the line, per channel (missing: [`DEFAULT_FACTOR`]; at
    /// least [`MIN_FACTOR`]).
    pub gap_factors: Vec<f64>,
    pub vp: Viewport,
    /// Connect the line across its gaps (time jumps, missing values, excluded rows) instead of breaking it; the
    /// connected stretches come back in [`View::dashed`].
    pub connect_gaps: bool,
}

/// How [`Opened::view_batch`] answers one request.
#[derive(Clone, Copy, Debug)]
struct Plan {
    /// Samples `lo..hi` are in view.
    lo: usize,
    hi: usize,
    /// Pixels of at least [`MIN_BUCKET_SAMPLES`]: summaries answer them (else they are reduced raw).
    coarse_pays: bool,
    /// A coarse view whose pixels are too narrow for summaries to pay, over enough samples that reading them raw
    /// would be slow (every record of an interleaved file): drawn from the summaries alone, reading no sample.
    summaries: bool,
    /// Read level 4 through before an exact view of a cold file.
    warm: bool,
}

impl Plan {
    /// The chunks a raw reduction of the view reads, with the whole pixels at its edges.
    fn chunks(&self, n: usize) -> Vec<usize> {
        let (a, b) = (self.lo.saturating_sub(MIN_BUCKET_SAMPLES), (self.hi + MIN_BUCKET_SAMPLES).min(n));
        if a < b { (chunk_of(a)..=chunk_of(b - 1)).collect() } else { Vec::new() }
    }
}

/// A trace, and how it was made.
#[derive(Clone, Debug)]
pub struct View {
    pub channel: usize,
    pub trace: Trace,
    /// With `connect_gaps`: the index of each point that ends a connected stretch (the segment from the point
    /// before it is drawn dashed).
    pub dashed: Vec<u32>,
    /// Answered (at least partly) from the pyramid.
    pub from_pyramid: bool,
    /// Coarse: summaries counted whole at pixel edges (it moves at most a quarter pixel); show it labelled.
    pub coarse: bool,
    /// Samples up to this time are summarized (None: all of them, or no pyramid yet).
    pub built_until: Option<Timestamp>,
}

/// A pyramid handed over in memory (see [`Opened::in_memory`]).
#[derive(Debug)]
pub struct MemoryPyramid {
    /// Per channel, every level back to back, level 4 first: the bytes of `Summary` values, as in a cache file.
    pub channels: Vec<Vec<u8>>,
    /// Summaries per level (`tlmbench_core::pyramid::level_lengths`).
    pub lens: Vec<usize>,
    /// Samples `0..done` are summarized.
    pub done: usize,
    pub gaps: tlmbench_core::gaps::GapIndex,
}

impl Opened {
    /// A recording the caller holds in memory, with its pyramid if it has one (without, every view reads raw samples).
    /// Nothing is read from or written to disk, so this is what builds for WASM.
    pub fn in_memory(store: &Store, rec: Box<dyn Recording>, pyramid: Option<MemoryPyramid>) -> Opened {
        let loaded = pyramid.map(|p| {
            Loaded::from_memory(
                p.channels.into_iter().map(|c| pyr::Bytes::Mem(c.into())).collect(),
                p.lens,
                p.done,
                p.gaps,
            )
        });
        Opened {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            live: false,
            filling: Mutex::new(()),
            rec,
            joined: None,
            store: store.clone(),
            fingerprint: String::new(),
            key: String::new(),
            dir: PathBuf::new(),
            loaded: RwLock::new(loaded),
            cancel: AtomicBool::new(false),
            _in_use: None,
            building: Mutex::new(()),
            masks: Mutex::default(),
            mask: RwLock::default(),
            runs: Mutex::default(),
        }
    }

    /// The store this was opened through (with its profile and adjustments).
    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn recording(&self) -> &dyn Recording {
        self.rec.as_ref()
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn fingerprint(&self) -> &str {
        &self.fingerprint
    }

    pub fn status(&self) -> Status {
        let g = self.loaded.read().unwrap();
        match &*g {
            Some(l) if l.complete => Status::Built,
            Some(l) => Status::Building { done: l.done as u64, total: self.rec.info().samples as u64 },
            None => Status::Missing,
        }
    }

    /// Builds the pyramid and gap index if they aren't built, calling `progress(done, total)` after each block.
    /// Resumes an interrupted build; waits for (and follows) one under way in another process. Returns early,
    /// leaving progress to resume from, when [`Opened::cancel`] is called.
    pub fn build(&self, progress: &mut dyn FnMut(u64, u64)) -> Result<()> {
        let _one = self.building.lock().unwrap();
        if self.status() == Status::Built {
            // built while this waited for the lock (another thread's build): the caller still hears that it is done, or a
            // tab waiting on it keeps the last percentage it was told (rc.4, found with the stuck "Reading 0%")
            let n = self.rec.info().samples as u64;
            progress(n, n);
            return Ok(());
        }
        if let Some((base, derived)) = &self.joined {
            // each part builds its own pyramid (the recording's is usually there already); the joined one is the two
            let n = self.rec.info().samples as u64;
            base.build(&mut |d, t| progress(d.min(t) * n / t.max(1) / 2, n))?;
            derived.build(&mut |d, t| progress(n / 2 + d.min(t) * n / t.max(1) / 2, n))?;
            self.compose();
            return Ok(());
        }
        #[cfg(feature = "native")]
        {
            let done = pyr::build(self, progress)?;
            if done {
                touch_opened(&self.dir.join(&self.key));
                let _ = self.store.evict();
            }
        }
        #[cfg(not(feature = "native"))]
        let _ = progress; // an in-memory recording's pyramid is handed over whole (`Opened::in_memory`)
        Ok(())
    }

    /// Stops a build at the next block; it resumes on the next [`Opened::build`].
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
        if let Some((base, derived)) = &self.joined {
            base.cancel();
            derived.cancel();
        }
    }

    /// A joined recording's pyramid, once both parts have theirs.
    fn compose(&self) {
        let Some((base, derived)) = &self.joined else { return };
        let (b, d) = (base.loaded.read().unwrap(), derived.loaded.read().unwrap());
        #[cfg(feature = "native")]
        if let (Some(b), Some(d)) = (b.as_ref(), d.as_ref())
            && let Ok(Some(l)) = Loaded::concat(b, d)
        {
            *self.loaded.write().unwrap() = Some(l);
        }
        #[cfg(not(feature = "native"))]
        let _ = (b, d);
    }

    /// Whether this is a recording joined with derived channels.
    pub fn is_joined(&self) -> bool {
        self.joined.is_some()
    }

    /// Channel `channel` reduced for `vp`, with lines broken at gaps over `gap_factor` × the median interval.
    /// From the pyramid where it is built (exact: the same result as raw samples, faster).
    pub fn view(&self, channel: usize, vp: Viewport, gap_factor: f64, precision: Precision) -> View {
        self.views(&[channel], vp, &[gap_factor], precision).pop().expect("one channel")
    }

    /// [`Opened::view`] of several channels, in parallel (cold reads of different files overlap), each with its
    /// gap factor (`gap_factors[i]` for `channels[i]`; missing ones are [`DEFAULT_FACTOR`]).
    pub fn views(&self, channels: &[usize], vp: Viewport, gap_factors: &[f64], precision: Precision) -> Vec<View> {
        let req = Request { channels: channels.to_vec(), gap_factors: gap_factors.to_vec(), vp, connect_gaps: false };
        self.view_batch(std::slice::from_ref(&req), precision).pop().expect("one request")
    }

    /// Every request of a batch (the panes of a tab and the overview, each with its own viewport and width), with
    /// the chunks that raw reductions read decoded once for all of them.
    pub fn view_batch(&self, requests: &[Request], precision: Precision) -> Vec<Vec<View>> {
        self.view_batch_masked(requests, precision, &Mask::default())
    }

    /// [`Opened::view_batch`] with `mask`'s samples missing (a tab's Apply to charts; see [`Opened::mask`]).
    pub fn view_batch_masked(&self, requests: &[Request], precision: Precision, mask: &Mask) -> Vec<Vec<View>> {
        let g = self.loaded.read().unwrap();
        let l = g.as_ref();
        let n = self.rec.info().samples;
        let plans: Vec<Plan> = requests.iter().map(|r| self.plan(r, l, precision, mask)).collect();
        // raw reductions read every sample in view: their chunks are decoded for all their channels at once
        let mut chans: Vec<usize> = Vec::new();
        let mut ks: Vec<usize> = Vec::new();
        for (r, p) in requests.iter().zip(&plans).filter(|(_, p)| !p.coarse_pays && !p.summaries) {
            chans.extend(&r.channels);
            ks.extend(p.chunks(n));
        }
        chans.sort_unstable();
        chans.dedup();
        ks.sort_unstable();
        ks.dedup();
        let decoded: Vec<Held> = self.hold(&chans, &ks, true);
        // views from the pyramid read a few samples at each pixel edge: through the chunks already decoded, else
        // in place
        requests
            .iter()
            .zip(&plans)
            .map(|(r, p)| {
                let held: Vec<Held> = if p.summaries {
                    r.channels.iter().map(|_| Held::default()).collect()
                } else if !p.coarse_pays {
                    r.channels.iter().map(|c| decoded[chans.binary_search(c).expect("listed")].clone()).collect()
                } else {
                    let ks = p.chunks(n);
                    if ks.len() <= LOOKUP_CHUNKS_MAX {
                        self.hold(&r.channels, &ks, false)
                    } else {
                        r.channels.iter().map(|_| Held::default()).collect()
                    }
                };
                self.views_planned(r, p, l, precision, &held, mask)
            })
            .collect()
    }

    /// How a request is answered: its samples, whether summaries pay, whether to read level 4 through first.
    fn plan(&self, r: &Request, l: Option<&Loaded>, precision: Precision, mask: &Mask) -> Plan {
        let vp = r.vp;
        let (lo, hi) = (self.rec.lower_bound(vp.t0), self.rec.lower_bound(vp.t1));
        let in_view = hi.saturating_sub(lo);
        // a mask can't be answered from summaries: every sample in view is read
        let unmasked = mask.is_empty();
        let coarse_pays = unmasked && in_view / vp.width_px.max(1) as usize >= MIN_BUCKET_SAMPLES;
        // a first view of many narrow pixels: the summaries alone, where they are built through the view
        let summaries = precision == Precision::Coarse
            && unmasked
            && !coarse_pays
            && in_view >= SUMMARIES_FROM
            && l.is_some_and(|l| l.complete || hi < l.done);
        // An exact view reads level 4 at every pixel edge. A cold page fault costs about as much as reading 128 KB
        // in sequence, so when edges are closer than about 1024 summaries (88 KB) the range is read through first.
        // Only when cold: from memory, reading through costs more than it saves.
        let warm = precision == Precision::Exact
            && coarse_pays
            && in_view / vp.width_px.max(1) as usize <= 1024 * 256
            && l.zip(r.channels.first()).and_then(|(l, &c)| l.cold(c, lo, hi.min(l.done))) == Some(true);
        Plan { lo, hi, coarse_pays, summaries, warm }
    }

    fn views_planned(
        &self,
        r: &Request,
        p: &Plan,
        l: Option<&Loaded>,
        precision: Precision,
        held: &[Held],
        masked: &Mask,
    ) -> Vec<View> {
        let (vp, lo, hi) = (r.vp, p.lo, p.hi);
        let built_until =
            l.filter(|l| !l.complete).map(|l| if l.done == 0 { i64::MIN } else { self.rec.time_at(l.done - 1) });
        // one break list per distinct factor
        let factor = |i: usize| r.gap_factors.get(i).copied().unwrap_or(DEFAULT_FACTOR).max(MIN_FACTOR);
        let mut breaks: Vec<(f64, Vec<usize>)> = Vec::new();
        for i in 0..r.channels.len() {
            if !breaks.iter().any(|(f, _)| *f == factor(i)) {
                breaks.push((factor(i), l.map(|l| l.gaps.breaks(factor(i))).unwrap_or_default()));
            }
        }
        let breaks_of = |i: usize| &breaks.iter().find(|(f, _)| *f == factor(i)).expect("listed").1;
        if p.warm {
            // every pixel edge reads raw samples next to it: fetch them for all channels at once
            let bw = vp.bucket_ns();
            let (b0, b1) = (vp.t0.div_euclid(bw), (vp.t1 - 1).div_euclid(bw) + 1);
            let edges: Vec<_> = (b0..=b1)
                .map(|b| self.rec.lower_bound(b.saturating_mul(bw)))
                .map(|i| i.saturating_sub(256)..i + 256)
                .collect();
            self.rec.prefetch(&edges);
        }
        r.channels
            .par_iter()
            .enumerate()
            .zip(held)
            .map(|((i, &channel), held)| {
                if p.warm
                    && let Some(l) = l
                {
                    l.warm(channel, lo, hi.min(l.done));
                }
                let mut pyr = l.and_then(|l| l.pyramid(channel));
                // while building, a large unread part of the view stays empty (hatched) rather than read raw
                // alongside the build; a view zoomed into it is read raw
                let unread = l.filter(|l| !l.complete).map_or(0, |l| hi.saturating_sub(lo.max(l.done)));
                // in bytes read: an interleaved channel's samples bring their whole records with them
                let width = |c: &ChannelInfo| c.dtype[1..].parse::<usize>().map_or(8, |b| (b / 8).max(1));
                let info = self.rec.info();
                let per_sample = if self.rec.chunked(channel) {
                    info.channels.iter().map(width).sum::<usize>()
                } else {
                    width(&info.channels[channel])
                };
                let skip_unread = unread.saturating_mul(per_sample) > UNREAD_RAW_MAX_BYTES;
                if let Some(p) = &mut pyr {
                    p.raw_past = !skip_unread;
                }
                if !masked.is_empty() {
                    pyr = None;
                }
                let coarse = precision == Precision::Coarse && (p.coarse_pays || p.summaries) && pyr.is_some();
                let breaks = breaks_of(i);
                let trace = match &pyr {
                    Some(py) if coarse && p.summaries => self.rec.view_summaries(channel, vp, py, breaks),
                    Some(py) if coarse => self.rec.view_coarse(channel, vp, py, breaks, held),
                    None if skip_unread => {
                        Trace { kind: TraceKind::Raw, bucket_ns: vp.bucket_ns(), t: vec![], y: vec![] }
                    }
                    _ if !masked.is_empty() => self.rec.view_masked(channel, vp, masked, breaks, held),
                    _ => self.rec.view(channel, vp, pyr.as_ref(), breaks, held),
                };
                let (trace, dashed) =
                    if r.connect_gaps { tlmbench_core::connect_gaps(&trace) } else { (trace, Vec::new()) };
                View { channel, trace, dashed, from_pyramid: pyr.is_some(), coarse, built_until }
            })
            .collect()
    }

    /// Exact statistics of each channel's samples in `[t0, t1)`; None until the pyramid is built (exact answers wait
    /// for it).
    pub fn stats(&self, channels: &[usize], t0: Timestamp, t1: Timestamp) -> Option<Vec<Stats>> {
        self.stats_masked(channels, t0, t1, &Mask::default())
    }

    /// [`Opened::stats`] without `mask`'s samples.
    pub fn stats_masked(&self, channels: &[usize], t0: Timestamp, t1: Timestamp, mask: &Mask) -> Option<Vec<Stats>> {
        let g = self.loaded.read().unwrap();
        let l = g.as_ref().filter(|l| l.complete)?;
        let (a, b) = (self.rec.lower_bound(t0), self.rec.lower_bound(t1));
        if a >= b {
            return Some(
                channels
                    .iter()
                    .map(|_| Stats { count: 0, min: None, max: None, mean: f64::NAN, std: f64::NAN })
                    .collect(),
            );
        }
        // the ragged edges are read raw
        let mut ks = vec![chunk_of(a), chunk_of(b - 1)];
        ks.dedup();
        let held = self.hold(channels, &ks, true);
        let stats = |c: usize, py: &Pyramid, held: &Held| {
            if mask.is_empty() {
                self.rec.stats(c, py, a, b, held)
            } else {
                self.rec.stats_masked(c, py, a, b, mask, held)
            }
        };
        channels.iter().zip(&held).map(|(&c, held)| Some(stats(c, &l.pyramid(c)?, held))).collect()
    }

    /// Each channel's sample nearest `t` (the earlier one on ties), as (index, time, shown value). Channels share
    /// their times, so it is the same sample for all of them.
    pub fn values_at(&self, channels: &[usize], t: Timestamp) -> Option<(usize, Timestamp, Vec<f64>)> {
        self.values_at_masked(channels, t, &Mask::default())
    }

    /// [`Opened::values_at`] with `mask`'s samples missing (NaN).
    pub fn values_at_masked(
        &self,
        channels: &[usize],
        t: Timestamp,
        mask: &Mask,
    ) -> Option<(usize, Timestamp, Vec<f64>)> {
        let n = self.rec.info().samples;
        if n == 0 {
            return None;
        }
        let i = self.rec.lower_bound(t);
        let pick = match (i.checked_sub(1), (i < n).then_some(i)) {
            (Some(a), Some(b)) => {
                if t - self.rec.time_at(a) <= self.rec.time_at(b) - t {
                    a
                } else {
                    b
                }
            }
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (None, None) => return None,
        };
        let held = self.hold(channels, &[chunk_of(pick)], true);
        let hidden = mask.hides(pick);
        let values = channels
            .iter()
            .zip(&held)
            .map(|(&c, held)| if hidden { f64::NAN } else { self.rec.value_at(c, pick, held) })
            .collect();
        Some((pick, self.rec.time_at(pick), values))
    }

    /// The rows with times in `[t0, t1)` that pass `filters` (every one) in `sort` order (see
    /// [`tlmbench_core::table::select`]): the index of the span's first sample, and the row ids as offsets from it.
    /// `progress(done)` goes 0..=1 and returns false to cancel (the result is then `None`).
    pub fn select_rows(
        &self,
        span: (Timestamp, Timestamp),
        filters: Vec<(Col, Filter)>,
        sort: Vec<SortKey>,
        progress: &(dyn Fn(f64) -> bool + Sync),
    ) -> Option<(usize, Rows)> {
        self.select_rows_with(span, filters, sort, None, progress)
    }

    /// [`Opened::select_rows`] with columns past the file's own read by `held` (another file's, at the rows' times).
    pub fn select_rows_with(
        &self,
        (t0, t1): (Timestamp, Timestamp),
        filters: Vec<(Col, Filter)>,
        sort: Vec<SortKey>,
        held: Option<HeldCols>,
        progress: &(dyn Fn(f64) -> bool + Sync),
    ) -> Option<(usize, Rows)> {
        let first = self.rec.lower_bound(t0);
        let count = self.rec.lower_bound(t1).max(first) - first;
        let own = self.rec.info().channels.len();
        // the Time column filters and sorts in seconds from the file's first sample, as typed ("> 60"; the prototype's),
        // or in sample numbers where it shows them: raw nanoseconds made "> 60" pass every row (owner, Windows and Mac
        // test plans 3.5, Nov 30)
        let base = self.rec.info().t_first.unwrap_or(0);
        let read = |col: Col, r: std::ops::Range<usize>| match col {
            Col::Time => self.rec.read_times(r.start, r.end).into_iter().map(|t| (t - base) as f64 / 1e9).collect(),
            Col::Sample => r.map(|i| i as f64).collect(),
            Col::Channel(c) if c >= own => match held {
                Some(h) => h(c, &self.rec.read_times(r.start, r.end)),
                None => vec![f64::NAN; r.len()],
            },
            Col::Channel(c) => {
                let (scale, offset) = self.rec.scale_offset(c);
                self.rec.read(c, r.start, r.end).to_f64(scale, offset)
            }
        };
        let q = Query { first, count, filters, sort };
        table::select(&q, &read, progress).map(|rows| (first, rows))
    }

    /// Channel `channel` over `rows` of a table: its statistics and the percentiles `wanted` (as fractions), read from the
    /// samples (see [`tlmbench_core::summary::summarize`]). A column past the file's own is read by `held`. `progress` as
    /// in [`Opened::select_rows`].
    pub fn column_summary(
        &self,
        channel: usize,
        rows: summary::Rows,
        wanted: &[f64],
        held: Option<HeldCols>,
        progress: &(dyn Fn(f64) -> bool + Sync),
    ) -> Option<ColumnSummary> {
        let own = channel < self.rec.info().channels.len();
        let read = |r: std::ops::Range<usize>| match held {
            _ if own => {
                let (scale, offset) = self.rec.scale_offset(channel);
                self.rec.read(channel, r.start, r.end).to_f64(scale, offset)
            }
            Some(h) => h(channel, &self.rec.read_times(r.start, r.end)),
            None => vec![f64::NAN; r.len()],
        };
        summary::summarize(rows, wanted, &read, progress)
    }

    /// The samples with times in `[t0, t1)`, as a summary's rows.
    pub fn rows_in(&self, (t0, t1): (Timestamp, Timestamp)) -> summary::Rows<'static> {
        let first = self.rec.lower_bound(t0);
        summary::Rows { first, count: self.rec.lower_bound(t1).max(first) - first, kept: None }
    }

    /// Sets what table `owner` of the tab `scope` leaves out (Apply to charts); `None` takes it back. A tab's views,
    /// statistics and values pass [`Opened::mask`] of its scope, so two tabs on the file mask it each their own way.
    pub fn set_mask(&self, scope: &str, owner: u32, mask: Option<Mask>) {
        let mut masks = self.masks.lock().unwrap();
        let key = (scope.to_owned(), owner);
        match mask {
            Some(m) if !m.is_empty() => masks.insert(key, m),
            _ => masks.remove(&key),
        };
        let all = masks.iter().filter(|((s, _), _)| s == scope).fold(Mask::default(), |acc, (_, m)| acc.union(m));
        let mut by = self.mask.write().unwrap();
        if all.is_empty() {
            by.remove(scope);
        } else {
            by.insert(scope.to_owned(), Arc::new(all));
        }
    }

    /// Drops the masks of every scope `drop` names (a closed tab's, or every tab's of a closed window).
    pub fn drop_masks(&self, drop: impl Fn(&str) -> bool) {
        self.masks.lock().unwrap().retain(|(s, _), _| !drop(s));
        self.mask.write().unwrap().retain(|s, _| !drop(s));
    }

    /// What the tables of tab `scope` leave out together (empty for a tab with none).
    pub fn mask(&self, scope: &str) -> Arc<Mask> {
        self.mask.read().unwrap().get(scope).cloned().unwrap_or_default()
    }

    /// The rows with times in `[t0, t1)` that pass `filters`, as a mask of the others in the file (for Apply to
    /// charts); `None` when cancelled. Rows outside the span stay. Columns past the file's own are read by `held`.
    pub fn filter_mask(
        &self,
        (t0, t1): (Timestamp, Timestamp),
        filters: Vec<(Col, Filter)>,
        held: Option<HeldCols>,
        progress: &(dyn Fn(f64) -> bool + Sync),
    ) -> Option<Mask> {
        let (first, rows) = self.select_rows_with((t0, t1), filters, Vec::new(), held, progress)?;
        let count = self.rec.lower_bound(t1).max(first) - first;
        Some(Mask::from_kept(first, count, &rows.ids))
    }

    /// The sample nearest `t` (see [`Opened::values_at`]), as (index, time, shown value).
    pub fn nearest(&self, channel: usize, t: Timestamp) -> Option<(usize, Timestamp, f64)> {
        self.values_at(&[channel], t).map(|(i, t, v)| (i, t, v[0]))
    }

    /// Chunks `ks` (sorted) of each of `channels`, held for a query; empty for channels the decoder stores
    /// contiguously. Missing chunks are decoded when `fill` (each block of records read once for every channel
    /// missing it) unless they wouldn't fit the cache's budget; otherwise they are read in place.
    fn hold(&self, channels: &[usize], ks: &[usize], fill: bool) -> Vec<Held> {
        let mut out: Vec<Held> = channels.iter().map(|_| Held::default()).collect();
        let (Some(&first), Some(&last)) = (ks.first(), ks.last()) else { return out };
        let chunked: Vec<usize> = (0..channels.len()).filter(|&i| self.rec.chunked(channels[i])).collect();
        if chunked.is_empty() {
            return out;
        }
        let cache = &self.store.chunks;
        let bytes: u64 = chunked
            .iter()
            .map(|&i| self.rec.info().channels[channels[i]].dtype[1..].parse::<u64>().map_or(8, |b| b / 8))
            .sum::<u64>()
            * (ks.len() * CHUNK_SAMPLES) as u64;
        let fill = fill && bytes <= cache.budget() / 2;
        let _one = fill.then(|| self.filling.lock().unwrap());
        for &i in &chunked {
            out[i] = Held { first, chunks: vec![None; last - first + 1] };
            for &k in ks {
                out[i].chunks[k - first] = cache.get((self.id, channels[i], k));
            }
        }
        if !fill {
            return out;
        }
        // runs of chunks some channel is missing, and the channels missing any of each run
        let missing: Vec<usize> =
            ks.iter().copied().filter(|&k| chunked.iter().any(|&i| out[i].chunks[k - first].is_none())).collect();
        for run in missing.chunk_by(|a, b| b == &(a + 1)) {
            let (r0, r1) = (run[0], run[run.len() - 1] + 1);
            let want: Vec<usize> =
                chunked.iter().copied().filter(|&i| (r0..r1).any(|k| out[i].chunks[k - first].is_none())).collect();
            let chans: Vec<usize> = want.iter().map(|&i| channels[i]).collect();
            for (&i, decoded) in want.iter().zip(self.rec.decode_chunks(&chans, r0..r1)) {
                for (k, chunk) in (r0..r1).zip(decoded) {
                    let slot = &mut out[i].chunks[k - first];
                    if slot.is_none() {
                        *slot = Some(cache.insert((self.id, channels[i], k), chunk));
                    }
                }
            }
        }
        out
    }

    /// Indexes of the samples that start after a gap, for `gap_factor` (empty until the gap index is built).
    pub fn breaks(&self, gap_factor: f64) -> Vec<usize> {
        self.with_gaps(|g| g.breaks(gap_factor)).unwrap_or_default()
    }

    /// The median sample interval from the gap index, once built.
    pub fn median_interval_ns(&self) -> Option<i64> {
        self.with_gaps(|g| g.median_ns)
    }

    /// Runs `f` with the gap index, once built.
    pub(crate) fn with_gaps<R>(&self, f: impl FnOnce(&GapIndex) -> R) -> Option<R> {
        self.loaded.read().unwrap().as_ref().filter(|l| l.complete).map(|l| f(&l.gaps))
    }

    /// Runs `f` with channel `channel`'s pyramid, if any of it is built.
    pub fn with_pyramid<R>(&self, channel: usize, f: impl FnOnce(Option<&Pyramid>) -> R) -> R {
        let g = self.loaded.read().unwrap();
        f(g.as_ref().and_then(|l| l.pyramid(channel)).as_ref())
    }
}

impl Drop for Opened {
    fn drop(&mut self) {
        self.cancel();
        if !self.live {
            self.store.chunks.forget(self.id);
        }
    }
}

#[cfg(feature = "native")]
/// Marks the source with fingerprint `fp` as in use for as long as the returned file is open (a shared lock).
fn hold(root: &Path, fp: &str) -> Result<File> {
    let dir = root.join("use");
    fs::create_dir_all(&dir).map_err(Error::io(&dir))?;
    let path = dir.join(fp);
    let f = File::options().create(true).truncate(false).write(true).open(&path).map_err(Error::io(&path))?;
    f.lock_shared().map_err(Error::io(&path))?;
    Ok(f)
}

#[cfg(feature = "native")]
/// Whether any process holds the source with fingerprint `fp` open.
fn in_use(root: &Path, fp: &str) -> bool {
    let path = root.join("use").join(fp);
    match File::options().write(true).open(&path) {
        Ok(f) => f.try_lock().is_err(),
        Err(_) => false,
    }
}

#[cfg(feature = "native")]
/// The name of the lock file a live folder's process holds while it runs.
pub const HELD: &str = ".held";

#[cfg(feature = "native")]
/// Takes the lock that marks folder `dir` in use for as long as the returned file is kept.
pub(crate) fn hold_dir(dir: &Path) -> Result<File> {
    let path = dir.join(HELD);
    let f = File::options().create(true).truncate(false).write(true).open(&path).map_err(Error::io(&path))?;
    f.try_lock().map_err(|e| Error::io(&path)(std::io::Error::other(e.to_string())))?;
    Ok(f)
}

#[cfg(feature = "native")]
/// Whether a live folder's lock is held (its process still runs). A folder without one is not.
fn held(dir: &Path) -> bool {
    match File::options().write(true).open(dir.join(HELD)) {
        Ok(f) => f.try_lock().is_err(),
        Err(_) => false,
    }
}

#[cfg(feature = "native")]
fn touch_opened(dir: &Path) {
    if dir.is_dir() {
        let _ = fs::write(dir.join("opened"), b"");
    }
}

#[cfg(feature = "native")]
/// The fingerprint of the source a decoded entry was made from, as `tlmbench_decode` writes it into `opened`.
fn source_of(dir: &Path) -> Option<String> {
    let fp = fs::read_to_string(dir.join("opened")).ok()?;
    let fp = fp.trim();
    (!fp.is_empty() && fp.bytes().all(|b| b.is_ascii_hexdigit())).then(|| fp.to_owned())
}

#[cfg(feature = "native")]
fn opened_at(dir: &Path) -> SystemTime {
    let m = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok();
    m(&dir.join("opened")).or_else(|| m(dir)).unwrap_or(SystemTime::UNIX_EPOCH)
}

#[cfg(feature = "native")]
fn dir_size(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| match e.metadata() {
                    Ok(m) if m.is_dir() => dir_size(&e.path()),
                    Ok(m) => m.len(),
                    Err(_) => 0,
                })
                .sum()
        })
        .unwrap_or(0)
}

/// A view from the pyramid looks for decoded chunks only when it spans at most this many (beyond, few of its edge
/// samples would be in them).
const LOOKUP_CHUNKS_MAX: usize = 256;

/// A coarse view of at least this many samples, too few a pixel for [`m4_coarse`](tlmbench_core::pyramid::m4_coarse) to
/// pay, comes from the summaries alone ([`Opened::view_batch`]): 16 level-4 summaries. Its raw samples are 25 MB of a
/// file of 773 f64 channels, a second from a slow USB disk.
const SUMMARIES_FROM: usize = 4096;

/// The most bytes a view of a file being built reads raw from its unread part (4M f64 samples of one channel): past this
/// the unread part stays empty. Counted in samples, a 10 GB file of 773 f64 channels (1.6M samples) read its whole
/// unread part again for every view while it built, and swapped (Dec 2).
const UNREAD_RAW_MAX_BYTES: usize = 32 << 20;

/// How long a process waits between looks at another process's build.
const FOLLOW_EVERY: Duration = Duration::from_millis(200);

#[cfg(all(test, feature = "native"))]
mod tests {
    //! The one path of a view that depends on how much of a file is in memory (coverage, R6c.3, Nov 26): reading a
    //! level through before an exact view of a cold file. Which pages are cold is the operating system's to say, so the
    //! plan is made by hand.

    use super::*;

    #[test]
    fn an_exact_view_planned_to_read_its_level_through_gives_the_view_it_would_have_given() {
        let d = tempfile::tempdir().unwrap();
        let src = d.path().join("w.csv");
        let mut t = String::from("t,a,b\n");
        for i in 0..60_000 {
            t.push_str(&format!("{},{},{}\n", i, (i % 97) as f64, ((i * 7) % 31) as f64));
        }
        fs::write(&src, t).unwrap();
        let o = Store::new(Some(&d.path().join("cache"))).open(&src, None).unwrap();
        o.build(&mut |_, _| {}).unwrap();
        let info = o.rec.info();
        let vp = Viewport { t0: info.t_first.unwrap(), t1: info.t_last.unwrap(), width_px: 40, raw_max: 0 };
        let req = Request { channels: vec![0, 1], gap_factors: vec![], vp, connect_gaps: false };
        let g = o.loaded.read().unwrap();
        let l = g.as_ref();
        let plan = |warm: bool| {
            let mut p = o.plan(&req, l, Precision::Exact, &Mask::default());
            p.warm = warm;
            p
        };
        assert!(plan(false).coarse_pays);
        let held: Vec<Held> = req.channels.iter().map(|_| Held::default()).collect();
        let cold = o.views_planned(&req, &plan(true), l, Precision::Exact, &held, &Mask::default());
        let warm = o.views_planned(&req, &plan(false), l, Precision::Exact, &held, &Mask::default());
        assert_eq!(cold.len(), 2);
        for (a, b) in cold.iter().zip(&warm) {
            assert_eq!((a.channel, a.from_pyramid), (b.channel, b.from_pyramid));
            assert_eq!((&a.trace.t, &a.trace.y), (&b.trace.t, &b.trace.y));
        }
        assert!(cold[0].from_pyramid && !cold[0].trace.y.is_empty());
    }

    /// While a wide interleaved file builds, a view leaves its unread part empty once reading it raw would read too
    /// many bytes: each sample of a channel brings its whole record. Counted in samples (4M), a 10 GB file of 773 f64
    /// channels (1.6M samples) read its unread part raw for every view while it built, swapping an 8 GB Mac (Dec 2).
    #[test]
    fn a_view_of_a_wide_file_being_built_leaves_a_large_unread_part_empty() {
        use tlmbench_decode::descriptor::{DType, Descriptor, Endian, Field, SCHEMA, TimeSpec};
        let (channels, n) = (1600usize, 4096usize);
        let field = |c: usize| Field {
            name: format!("c{c}"),
            dtype: DType::F64,
            offset: c as u64 * 8,
            unit: None,
            scale: 1.0,
            value_offset: 0.0,
            category: None,
            bits: None,
            plugin: None,
            size: 0,
            params: None,
        };
        let d = Descriptor {
            sequence: None,
            files: Vec::new(),
            packet_types: Vec::new(),
            events: Vec::new(),
            companion: None,
            packets: None,
            schema: SCHEMA,
            name: None,
            endian: Endian::Little,
            header_size: 0,
            record_size: channels as u64 * 8,
            time: TimeSpec::Rate { rate_hz: 1000.0, t0_ns: 0 },
            fields: (0..channels).map(field).collect(),
        };
        let dir = tempfile::tempdir().unwrap();
        let (path, desc) = (dir.path().join("wide.bin"), dir.path().join("wide.bin.toml"));
        fs::write(&desc, d.to_toml()).unwrap();
        let mut bytes = Vec::with_capacity(n * channels * 8);
        for i in 0..n {
            for c in 0..channels {
                bytes.extend((((i + c) % 50) as f64).to_le_bytes());
            }
        }
        fs::write(&path, bytes).unwrap();
        let o = Store::new(Some(&dir.path().join("cache"))).open(&path, Some(&desc)).unwrap();
        assert!(o.rec.chunked(0), "fixed-width records are interleaved");
        o.build(&mut |_, _| {}).unwrap();
        // as if the build had read only its first 1,280 samples: 2,816 unread samples are 36 MB of records
        let done = 1280;
        {
            let mut g = o.loaded.write().unwrap();
            let l = g.as_mut().unwrap();
            (l.complete, l.done) = (false, done);
        }
        let vp = Viewport { t0: 0, t1: n as i64 * 1_000_000, width_px: 2, raw_max: 0 };
        let v = o.view(0, vp, 3.0, Precision::Exact);
        let edge = o.rec.time_at(done);
        assert!(v.from_pyramid);
        assert!(v.trace.t.iter().zip(&v.trace.y).all(|(&t, y)| t < edge || y.is_nan()), "the unread part was read raw");
    }
}
