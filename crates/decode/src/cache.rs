//! The columnar cache for formats that can't be read in place: CSV, and Parquet (see [`crate::parquet`]).
//!
//! The first open parses the source in parallel into one file per column under the cache root: `t.i64` (sample
//! times, absent with index time) and `c<k>.<type>` (`f64` for CSV, the column's own type for Parquet), plain
//! little-endian arrays, plus `manifest.json`. Later opens
//! memory-map those files, so reopening costs the fingerprint only. The cache lives in the app cache dir, never
//! beside the source, and can be deleted at any time: it is rebuilt on the next open.
//!
//! The key is a fingerprint of the source: its size and modification time, and a BLAKE3 hash of its first and
//! last MiB and 64 blocks spread through it. Hashing whole multi-GB files would cost about a second on each open.
//!
//! The source is read with positioned reads, each worker reading its own 8 MB chunk. Parallel page faults on one
//! memory map serialize on macOS (about 330 MB/s on an M1 for a 2.4 GB CSV); separate reads run at disk speed.

use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use tlmbench_core::chunks::CHUNK_SAMPLES;
use tlmbench_core::{
    ChannelInfo, ChannelOp, Channels, Indexed, RateTimes, RecordingInfo, TimeIndex, TimeSource, Times, TimesOp,
    nanos_between,
};

use crate::bytes::{self, Bytes, read_exact_at};
use crate::csv::{self, TimeColumn};
use crate::descriptor::DType;
use crate::error::{Result, format_err, io_err};
use crate::profile::{ImportProfile, RateChoice};

/// 2: CSV text columns open as labelled channels (D-ingest-12). 3: the time column is a channel too (owner, Dec 3).
/// 4: time that goes backwards is shifted to follow, not held (Dec 20, `backwards.rs`).
pub(crate) const MANIFEST_VERSION: u32 = 4;

/// The cache root: `override`, else `$TLMBENCH_CACHE`, else the OS cache dir's `tlmbench` folder (the desktop app
/// and the CLI share it).
pub fn cache_root(over: Option<&Path>) -> PathBuf {
    if let Some(p) = over {
        return p.to_owned();
    }
    if let Some(p) = std::env::var_os("TLMBENCH_CACHE").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("tlmbench")
}

/// The cache key of a source file: its size and modification time, and a BLAKE3 hash of its first and last MiB
/// and 63 blocks spread through it (32 hex digits).
pub fn fingerprint(path: &Path) -> Result<String> {
    Source::open(path)?.fingerprint()
}

/// [`fingerprint`] with an import profile: the file's own key, joined with the profile's when it changes anything,
/// so a different profile has its own cache entry and pyramid.
pub fn fingerprint_with(path: &Path, profile: Option<&ImportProfile>) -> Result<String> {
    Ok(profiled_key(fingerprint(path)?, profile))
}

/// Marks the cache entry `dir`, made from the source with fingerprint `fp`, as just opened: the cache evicts the least
/// recently opened entries first (the store's convention), and keeps an entry whose source is open in any process
/// (the store reads `fp` back from the marker).
pub(crate) fn mark_opened(dir: &Path, fp: &str) {
    let _ = fs::write(dir.join("opened"), fp.as_bytes());
}

pub(crate) fn profiled_key(fp: String, profile: Option<&ImportProfile>) -> String {
    match profile.filter(|p| !p.is_default()) {
        Some(p) => blake3::hash(format!("{fp}\n{}", p.key()).as_bytes()).to_hex()[..32].to_owned(),
        None => fp,
    }
}

/// Bytes read for the schema: the header and the sample rows.
const HEAD_BYTES: usize = 16 << 20;

/// The source file, read with positioned reads.
#[derive(Debug)]
pub(crate) struct Source {
    pub(crate) path: PathBuf,
    file: File,
    pub(crate) len: u64,
    mtime_ns: u128,
}

impl Source {
    pub(crate) fn open(path: &Path) -> Result<Self> {
        let file = File::open(path).map_err(io_err(path))?;
        let meta = file.metadata().map_err(io_err(path))?;
        Ok(Self { path: path.to_owned(), file, len: meta.len(), mtime_ns: modified_ns(&meta) })
    }

    /// Up to `len` bytes from `at` (fewer at the end of the file).
    fn read(&self, at: u64, len: usize) -> Result<Vec<u8>> {
        let len = len.min(self.len.saturating_sub(at) as usize);
        let mut buf = vec![0; len];
        read_exact_at(&self.file, &mut buf, at).map_err(io_err(&self.path))?;
        Ok(buf)
    }

    pub(crate) fn fingerprint(&self) -> Result<String> {
        const EDGE: usize = 1 << 20;
        const BLOCK: usize = 4096;
        let mut h = blake3::Hasher::new();
        h.update(&self.len.to_le_bytes());
        h.update(&self.mtime_ns.to_le_bytes());
        h.update(&self.read(0, EDGE)?);
        h.update(&self.read(self.len.saturating_sub(EDGE as u64), EDGE)?);
        for k in 1..64 {
            h.update(&self.read(self.len / 64 * k, BLOCK)?);
        }
        Ok(h.finalize().to_hex()[..32].to_owned())
    }

    /// Ranges of about `target` bytes from `start` to the end, each ending at a line end.
    fn split(&self, start: u64, target: u64) -> Result<Vec<Range<u64>>> {
        const WINDOW: usize = 64 << 10;
        let mut out = Vec::new();
        let mut a = start;
        while a < self.len {
            let mut probe = a + target;
            let b = loop {
                if probe >= self.len {
                    break self.len;
                }
                let w = self.read(probe, WINDOW)?;
                match memchr::memchr(b'\n', &w) {
                    Some(i) => break probe + i as u64 + 1,
                    None => probe += w.len() as u64,
                }
            };
            out.push(a..b);
            a = b;
        }
        Ok(out)
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Manifest {
    pub(crate) version: u32,
    pub(crate) source_size: u64,
    pub(crate) rows: usize,
    pub(crate) skipped_rows: usize,
    /// None: index time (row numbers).
    pub(crate) time: Option<String>,
    pub(crate) channels: Vec<ManifestChannel>,
    pub(crate) skipped_columns: Vec<String>,
    pub(crate) t_first: Option<i64>,
    pub(crate) t_last: Option<i64>,
    /// An even rate from `t0` instead of a time column or the row number (a profile's assumed or resampled rate).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) rate: Option<ManifestRate>,
    /// Where the file's time went backwards (see [`Backwards`]).
    #[serde(default, skip_serializing_if = "Backwards::is_empty")]
    pub(crate) backwards: Backwards,
    /// Why columns were left out, for those that say (a text column with too many different texts).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) notes: Vec<String>,
    /// The other files it was made from (HDF5). None: an entry of 1.0.1, which didn't look (or another format's).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) outside: Option<Outside>,
    /// Another one each time an entry that can be replaced is made (see [`open_with_outside`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) mark: Option<String>,
}

/// The other files that an entry's values came from: every place looked in for one, and what was there. The entry's name
/// says what the recording itself held, not these, so it is made again when one of them is another now.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Outside {
    /// The recording's folder: a copy of the recording beside other files has the same name in the cache.
    folder: String,
    /// The size and the modification time (ns since 1970) of each; none where there was no file.
    files: std::collections::BTreeMap<String, Option<(u64, u64)>>,
}

impl Outside {
    pub(crate) fn of(recording: &Path) -> Self {
        let whole = whole(recording).unwrap_or_else(|| recording.to_owned());
        let folder = whole.parent().unwrap_or(&whole);
        let folder = folder.canonicalize().unwrap_or_else(|_| folder.to_owned());
        Self { folder: folder.to_string_lossy().into_owned(), files: Default::default() }
    }

    /// Notes what is at `place` now: to be called before it is read, so that a change meanwhile counts as one.
    pub(crate) fn look(&mut self, place: &Path) {
        let whole = whole(place).unwrap_or_else(|| place.to_owned());
        self.files.entry(whole.to_string_lossy().into_owned()).or_insert_with(|| at(&whole));
    }

    /// Whether every place still has what it had, for the recording at `path`.
    fn holds(&self, path: &Path) -> bool {
        self.files.is_empty()
            || (self.folder == Self::of(path).folder && self.files.iter().all(|(p, was)| at(Path::new(p)) == *was))
    }

    /// Only whole paths, as [`Outside::look`] writes them.
    pub(crate) fn is_whole(&self) -> bool {
        self.files.keys().all(|p| Path::new(p).is_absolute())
    }
}

/// The current folder, once [`keep_here`] has noted it.
static HERE: std::sync::OnceLock<Option<PathBuf>> = std::sync::OnceLock::new();

/// Notes the current folder for [`whole`]. For the reader, before it is confined: macOS 15 doesn't tell a process its
/// current folder when the sandbox keeps it from reading there.
pub(crate) fn keep_here() {
    let _ = HERE.set(std::env::current_dir().ok());
}

/// `p` from the root. None for one from the current folder when that can't be told (it was deleted, for one).
pub(crate) fn whole(p: &Path) -> Option<PathBuf> {
    match HERE.get().and_then(Option::as_ref) {
        Some(here) => std::path::absolute(here.join(p)).ok(),
        None => std::path::absolute(p).ok(),
    }
}

/// The size and the modification time of the file at `p`, if there is one.
fn at(p: &Path) -> Option<(u64, u64)> {
    let m = fs::metadata(p).ok()?;
    Some((m.len(), modified_ns(&m) as u64))
}

fn modified_ns(m: &fs::Metadata) -> u128 {
    m.modified().ok().and_then(|m| m.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_nanos())
}

pub(crate) use crate::backwards::{Backwards, clamp_backwards};

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct ManifestRate {
    pub(crate) t0: i64,
    pub(crate) hz: f64,
}

#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct ManifestChannel {
    pub(crate) name: String,
    pub(crate) unit: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) category: Option<String>,
    pub(crate) file: String,
    #[serde(default = "f64_type")]
    pub(crate) dtype: DType,
    /// A text column's texts: value `k` shows as `labels[k]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) labels: Vec<String>,
}

fn f64_type() -> DType {
    DType::F64
}

/// A file read through its cache entry (CSV or Parquet).
#[derive(Debug)]
pub struct CachedRecording {
    info: RecordingInfo,
    rows: usize,
    t: Option<Bytes>,
    columns: Vec<(Bytes, DType)>,
    /// Rows left out because their time didn't parse.
    pub skipped_rows: usize,
    /// The chunk index of the time column, once the store has it.
    time_index: std::sync::OnceLock<TimeIndex>,
    /// An even rate from the first time, for a recording with no time column.
    rate: Option<ManifestRate>,
    /// A plugin's decode: its cache entry's key, which holds everything the values depend on besides the file (the
    /// plugin and its version, the descriptor, the companion file). Empty for the other formats.
    entry: String,
    /// Stands for the other files the values came from, if any, in the keys of what is made from them.
    outside: Vec<u8>,
}

impl CachedRecording {
    /// Makes the entry's key (`dir`'s name) part of [`Channels::layout_id`], so the pyramid and all else computed from
    /// the values are kept per decode: a plugin's new version gave its first one's pyramid back (Dec 23).
    pub(crate) fn keyed_by(mut self, dir: &Path) -> Self {
        self.entry = dir.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self
    }

    /// What it says about itself (a payload plugin's packet type names its part).
    pub(crate) fn info_mut(&mut self) -> &mut RecordingInfo {
        &mut self.info
    }
}

/// Opens a CSV through the cache under `root`, building the cache entry first if needed.
pub fn open_csv(path: &Path, root: &Path) -> Result<CachedRecording> {
    open_csv_with(path, root, None)
}

/// [`open_csv`] with an import profile (names, units, types, the time column and the rate).
pub fn open_csv_with(path: &Path, root: &Path, profile: Option<&ImportProfile>) -> Result<CachedRecording> {
    let source = Source::open(path)?;
    let dir = root.join("csv").join(profiled_key(source.fingerprint()?, profile));
    let manifest = match read_manifest(&dir) {
        Some(m) => m,
        None => build_entry(&dir, |tmp| build(&source, tmp, profile))?,
    };
    load(path, &dir, manifest, "CSV")
}

/// Rows left out because their time is missing or doesn't parse (stress `damaged`, Dec 20: counted but never shown).
fn skipped_note(rows: usize) -> Option<String> {
    (rows > 0).then(|| {
        format!(
            "{rows} {} left out: {} time is missing or doesn't parse.",
            if rows == 1 { "row was" } else { "rows were" },
            if rows == 1 { "its" } else { "their" }
        )
    })
}

pub(crate) fn read_manifest(dir: &Path) -> Option<Manifest> {
    let m: Manifest = serde_json::from_slice(&fs::read(dir.join("manifest.json")).ok()?).ok()?;
    (m.version == MANIFEST_VERSION).then_some(m)
}

/// A suffix for a temporary folder that no other build, in this process or another, uses at the same moment (files with
/// the same contents share a cache entry and may be opened at once).
pub fn unique_suffix() -> String {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    format!("{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

/// Builds a cache entry: `write` fills a temporary folder beside `dir` and returns the manifest, which is written
/// last; the folder is then renamed into place, so a failed or interrupted build leaves nothing.
pub(crate) fn build_entry(dir: &Path, write: impl FnOnce(&Path) -> Result<Manifest>) -> Result<Manifest> {
    replace_entry(dir, |_| true, write)
}

/// How often to begin again when others keep replacing the same entry. Once is rare: it takes two copies of a recording
/// beside different files, opened at the same moment.
const TRIES: usize = 20;

/// Opens the recording at `path` through its entry `dir`, whose values may come from other files too: made again when
/// one of them has changed, and when it is one that 1.0.1 made, which could hold zeros for a file it couldn't read.
pub(crate) fn open_with_outside(
    path: &Path,
    dir: &Path,
    format: &str,
    write: impl Fn(&Path) -> Result<Manifest>,
) -> Result<CachedRecording> {
    let good = |m: &Manifest| m.mark.is_some() && m.outside.as_ref().is_some_and(|o| o.holds(path));
    for _ in 0..TRIES {
        let manifest = match read_manifest(dir).filter(good) {
            Some(m) => m,
            None => replace_entry(dir, good, |tmp| Ok(Manifest { mark: Some(new_mark()), ..write(tmp)? }))?,
        };
        let mark = manifest.mark.clone();
        let opened = load(path, dir, manifest, format);
        // the files just opened are this manifest's only if the entry is still the one it was read from
        if read_manifest(dir).is_some_and(|now| now.mark == mark) {
            return opened;
        }
    }
    Err(format_err(path, "its cache entry kept changing while it was being opened. Open the file again."))
}

/// A mark that no other entry has.
fn new_mark() -> String {
    let now = std::time::SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_nanos());
    format!("{now:x}-{}", unique_suffix())
}

/// [`build_entry`], in place of an entry that isn't `good` any more. A program that has the old one open keeps it.
fn replace_entry(
    dir: &Path,
    good: impl Fn(&Manifest) -> bool,
    write: impl FnOnce(&Path) -> Result<Manifest>,
) -> Result<Manifest> {
    let parent = dir.parent().expect("cache dirs have a parent");
    fs::create_dir_all(parent).map_err(io_err(parent))?;
    let tmp =
        parent.join(format!(".{}.tmp-{}", dir.file_name().unwrap().to_string_lossy(), crate::cache::unique_suffix()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).map_err(io_err(&tmp))?;
    let written = write(&tmp).and_then(|m| {
        let json = serde_json::to_vec_pretty(&m).expect("manifests serialize");
        fs::write(tmp.join("manifest.json"), json).map_err(io_err(&tmp))?;
        Ok(m)
    });
    let manifest = match written {
        Ok(m) => m,
        Err(e) => {
            let _ = fs::remove_dir_all(&tmp);
            return Err(e);
        }
    };
    for _ in 0..TRIES {
        if fs::rename(&tmp, dir).is_ok() {
            return Ok(manifest);
        }
        // another process built it first: use theirs
        if let Some(theirs) = read_manifest(dir).filter(&good) {
            let _ = fs::remove_dir_all(&tmp);
            return Ok(theirs);
        }
        // out of date: moved aside in one step, so that nobody finds half of it
        let old = tmp.with_extension(format!("old-{}", unique_suffix()));
        if fs::rename(dir, &old).is_ok() {
            let _ = fs::remove_dir_all(&old);
        }
    }
    let _ = fs::remove_dir_all(&tmp);
    // Windows moves no folder with an open file in it
    let why = "this cache entry is out of date and in use. Close the recording where it is open, and open it again.";
    Err(format_err(dir, why))
}

fn build(source: &Source, tmp: &Path, profile: Option<&ImportProfile>) -> Result<Manifest> {
    let path = source.path.as_path();
    let mut head = source.read(0, HEAD_BYTES)?;
    if (head.len() as u64) < source.len
        && let Some(end) = memchr::memrchr(b'\n', &head)
    {
        head.truncate(end + 1); // whole rows only
    }
    let schema = csv::scan_with(&head, profile).map_err(|e| format_err(path, e.to_string()))?;
    drop(head);
    let mut schema = schema;
    let mut result = if schema.quoted { write_quoted(source, &schema, tmp) } else { write_fast(source, &schema, tmp) };
    if let Ok(None) = result {
        // a chunk met a quote: read the whole file with the general CSV reader instead
        schema.quoted = true;
        let _ = fs::remove_dir_all(tmp);
        fs::create_dir_all(tmp).map_err(io_err(tmp))?;
        result = write_quoted(source, &schema, tmp);
    }
    let manifest = result.map(|m| m.expect("the general reader never asks to start over"))?;
    match profile.map(|p| p.rate) {
        Some(RateChoice::Resample { hz }) => resample(manifest, hz, tmp, path),
        _ => Ok(manifest),
    }
}

/// Rewrites the columns on an even grid at `hz` from the first time, by linear interpolation (a gap, a missing
/// value on either side of a point, or a point outside the data is missing), and drops the time column.
pub(crate) fn resample(mut m: Manifest, hz: f64, dir: &Path, path: &Path) -> Result<Manifest> {
    let (Some(t0), Some(t1)) = (m.t_first, m.t_last) else {
        return Err(format_err(path, "can't resample: the file has no time column"));
    };
    if m.time.is_none() {
        return Err(format_err(path, "can't resample: the file has no time column"));
    }
    let n = (nanos_between(t0, t1) * hz / 1e9).floor() as usize + 1;
    if n > (1usize << 34) {
        return Err(format_err(path, format!("resampling at {hz} Hz would make {n} rows")));
    }
    let grid = RateTimes::from_rate(t0, hz, n);
    let tmap = bytes::map(&dir.join("t.i64"))?;
    let t: &[i64] = bytemuck::cast_slice(&tmap);
    for ch in &mut m.channels {
        let src = bytes::map(&dir.join(&ch.file))?;
        let y: &[f64] = bytemuck::cast_slice(&src);
        let out = dir.join(format!("{}.rs", ch.file));
        let mut w = BufWriter::with_capacity(1 << 20, File::create(&out).map_err(io_err(&out))?);
        let mut j = 0usize; // t[j] <= grid time < t[j + 1]
        let mut buf = Vec::with_capacity(1 << 16);
        for k in 0..n {
            let tk = grid.at(k);
            while j + 1 < t.len() && t[j + 1] <= tk {
                j += 1;
            }
            let v = if t[j] == tk {
                y[j]
            } else if j + 1 < t.len() && t[j] < tk {
                let f = nanos_between(t[j], tk) / nanos_between(t[j], t[j + 1]);
                y[j] + (y[j + 1] - y[j]) * f // NaN on either side stays NaN
            } else {
                f64::NAN
            };
            buf.push(v);
            if buf.len() == buf.capacity() {
                w.write_all(bytemuck::cast_slice(&buf)).map_err(io_err(&out))?;
                buf.clear();
            }
        }
        w.write_all(bytemuck::cast_slice(&buf)).map_err(io_err(&out))?;
        w.flush().map_err(io_err(&out))?;
        drop(src);
        fs::rename(&out, dir.join(&ch.file)).map_err(io_err(&out))?;
    }
    drop(tmap);
    fs::remove_file(dir.join("t.i64")).map_err(io_err(dir))?;
    m.rows = n;
    m.time = None;
    m.rate = Some(ManifestRate { t0, hz });
    m.t_first = Some(t0);
    m.t_last = Some(grid.at(n - 1));
    Ok(m)
}

/// Unquoted data: 8 MB chunks, each read and parsed by its own worker.
fn write_fast(source: &Source, schema: &csv::Schema, dir: &Path) -> Result<Option<Manifest>> {
    let chunks = source.split(schema.data_start as u64, csv::CHUNK_BYTES as u64)?;
    write_columns(source, &chunks, schema, dir, &|r: &Range<u64>| {
        let b = source.read(r.start, (r.end - r.start) as usize)?;
        Ok(csv::parse(&b, 0..b.len(), schema))
    })
}

/// Quoted data: the whole file in one piece through the general CSV reader, from a memory map.
fn write_quoted(source: &Source, schema: &csv::Schema, dir: &Path) -> Result<Option<Manifest>> {
    let map = bytes::map(&source.path)?;
    map.advise_sequential();
    let whole = schema.data_start as u64..map.len() as u64;
    let chunks = std::slice::from_ref(&whole);
    write_columns(source, chunks, schema, dir, &|r: &Range<u64>| {
        Ok(csv::parse(&map, r.start as usize..r.end as usize, schema))
    })
}

/// What the writer thread reports: rows, skipped rows, the first and last time, and where time went backwards.
type Written = (usize, usize, Option<i64>, Option<i64>, Backwards);

type ParseChunk<'a> = dyn Fn(&Range<u64>) -> Result<csv::Rows> + Sync + 'a;

/// Parses the chunks and writes every column; `Ok(None)` when the fast path met a quote and the file must be read
/// again.
fn write_columns(
    source: &Source,
    chunks: &[Range<u64>],
    schema: &csv::Schema,
    dir: &Path,
    parse_chunk: &ParseChunk,
) -> Result<Option<Manifest>> {
    let create = |name: &str| {
        let p = dir.join(name);
        File::create(&p).map(|f| BufWriter::with_capacity(1 << 20, f)).map_err(io_err(p))
    };
    let has_time = schema.time != TimeColumn::Index;
    let mut t_out = if has_time { Some(create("t.i64")?) } else { None };
    let numeric: Vec<_> = schema.numeric_columns().map(|(_, c)| c.clone()).collect();
    let mut outs = (0..numeric.len()).map(|k| create(&format!("c{k}.f64"))).collect::<Result<Vec<_>>>()?;
    // text columns: codes into each column's labels, in file order (D-ingest-12)
    let texts: Vec<_> = schema.text_columns().map(|(_, c)| c.clone()).collect();
    let mut text_outs = (0..texts.len()).map(|k| create(&format!("x{k}.f64"))).collect::<Result<Vec<_>>>()?;
    let labels = std::sync::Mutex::new(vec![csv::Labels::default(); texts.len()]);
    let labels_ref = &labels;

    // Batches parse in parallel while a writer thread writes the previous batch in order.
    let batch = rayon::current_num_threads() * 2;
    let (tx, rx) = std::sync::mpsc::sync_channel::<Vec<csv::Rows>>(1);
    let written = std::thread::scope(|s| {
        let writer = s.spawn(move || -> Result<Written> {
            let (mut rows, mut skipped) = (0usize, 0usize);
            let (mut t_first, mut t_last) = (None, None::<i64>);
            let mut backwards = Backwards::default();
            for parsed in rx {
                for mut p in parsed {
                    if let Some(w) = &mut t_out {
                        // data row 1 is the line after the header: `rows + 1` is this chunk's first
                        clamp_backwards(&mut p.t, &mut t_last, rows + 1, &mut backwards);
                        t_first = t_first.or(p.t.first().copied());
                        w.write_all(bytemuck::cast_slice(&p.t)).map_err(io_err(dir))?;
                    }
                    for (w, col) in outs.iter_mut().zip(&p.columns) {
                        w.write_all(bytemuck::cast_slice(col)).map_err(io_err(dir))?;
                    }
                    let mut labels = labels_ref.lock().unwrap();
                    for ((w, l), t) in text_outs.iter_mut().zip(labels.iter_mut()).zip(&p.texts) {
                        let codes = l.absorb(t);
                        if !l.over {
                            w.write_all(bytemuck::cast_slice(&codes)).map_err(io_err(dir))?;
                        }
                    }
                    rows += p.rows;
                    skipped += p.skipped;
                }
            }
            for mut w in t_out.into_iter().chain(outs).chain(text_outs) {
                w.flush().map_err(io_err(dir))?;
            }
            Ok((rows, skipped, t_first, t_last, backwards))
        });
        let (mut quotes, mut read_error) = (false, None);
        for group in chunks.chunks(batch) {
            let parsed = match group.par_iter().map(parse_chunk).collect::<Result<Vec<csv::Rows>>>() {
                Ok(p) => p,
                Err(e) => {
                    read_error = Some(e);
                    break;
                }
            };
            if parsed.iter().any(|r| r.quotes) {
                quotes = true;
                break;
            }
            if tx.send(parsed).is_err() {
                break; // the writer stopped with an error
            }
        }
        drop(tx);
        let written = writer.join().expect("the cache writer doesn't panic");
        match read_error {
            Some(e) => Err(e),
            None => written.map(|w| (w, quotes)),
        }
    });
    let ((rows, skipped, t_first, t_last, backwards), quotes) = written?;
    if quotes {
        return Ok(None);
    }
    let time = match schema.time {
        TimeColumn::Numeric { index, .. } | TimeColumn::Iso { index } => Some(schema.columns[index].name.clone()),
        TimeColumn::Index => None,
    };
    // the channels in the file's column order: numbers, and the text columns with at most MAX_LABELS texts
    let labels = labels.into_inner().unwrap();
    let (mut channels, mut skipped_columns) = (Vec::new(), Vec::new());
    let mut notes: Vec<String> = schema.not_numbers.iter().map(|n| n.note(&schema.columns[n.column].name)).collect();
    let (mut n, mut x) = (0, 0);
    for c in &schema.columns {
        match c.kind {
            k @ (csv::Kind::Number | csv::Kind::Time) if schema.is_numeric(k) => {
                channels.push(ManifestChannel {
                    name: c.name.clone(),
                    unit: c.unit.clone(),
                    category: c.category.clone(),
                    file: format!("c{n}.f64"),
                    dtype: DType::F64,
                    labels: Vec::new(),
                });
                n += 1;
            }
            csv::Kind::Text => {
                let l = &labels[x];
                if l.over {
                    let _ = fs::remove_file(dir.join(format!("x{x}.f64")));
                    skipped_columns.push(c.name.clone());
                    notes.push(format!(
                        "Column \"{}\" left out: more than {} different texts",
                        c.name,
                        csv::MAX_LABELS
                    ));
                } else {
                    channels.push(ManifestChannel {
                        name: c.name.clone(),
                        unit: c.unit.clone(),
                        category: c.category.clone(),
                        file: format!("x{x}.f64"),
                        dtype: DType::F64,
                        labels: l.labels.clone(),
                    });
                }
                x += 1;
            }
            csv::Kind::Skip => skipped_columns.push(c.name.clone()),
            csv::Kind::Time | csv::Kind::Number => {}
        }
    }
    Ok(Some(Manifest {
        version: MANIFEST_VERSION,
        source_size: source.len,
        rows,
        skipped_rows: skipped,
        time,
        channels,
        skipped_columns,
        t_first,
        t_last,
        rate: schema.index_rate.map(|hz| ManifestRate { t0: 0, hz }),
        backwards,
        notes,
        outside: None,
        mark: None,
    }))
}

pub(crate) fn load(path: &Path, dir: &Path, m: Manifest, format: &str) -> Result<CachedRecording> {
    let map_checked = |name: &str, elem: usize| -> Result<Bytes> {
        let b = bytes::map(&dir.join(name))?;
        if b.len() != m.rows * elem {
            return Err(format_err(dir.join(name), "cache file has the wrong size (delete the cache to rebuild)"));
        }
        Ok(b)
    };
    let t = m.time.as_ref().map(|_| map_checked("t.i64", 8)).transpose()?;
    let columns = m
        .channels
        .iter()
        .map(|c| Ok((map_checked(&c.file, c.dtype.size() as usize)?, c.dtype)))
        .collect::<Result<Vec<_>>>()?;
    let outside = m.outside.as_ref().filter(|o| !o.files.is_empty()).map_or_else(Vec::new, |o| {
        blake3::hash(&serde_json::to_vec(o).expect("strings and numbers serialize")).as_bytes().to_vec()
    });
    let (t_first, t_last) = match (&m.time, m.rate) {
        (Some(_), _) => (m.t_first, m.t_last),
        (None, Some(r)) if m.rows > 0 => (Some(r.t0), Some(RateTimes::from_rate(r.t0, r.hz, m.rows).at(m.rows - 1))),
        (None, _) => (if m.rows > 0 { Some(0) } else { None }, m.rows.checked_sub(1).map(|r| r as i64 * 1_000_000_000)),
    };
    let info = RecordingInfo {
        path: path.to_owned(),
        format: format.into(),
        part: None,
        samples: m.rows,
        time: match (&m.time, m.rate) {
            (Some(name), _) => TimeSource::Column { name: name.clone() },
            (None, Some(r)) => TimeSource::Rate { hz: r.hz },
            (None, None) => TimeSource::Index,
        },
        t_first,
        t_last,
        channels: m
            .channels
            .iter()
            .map(|c| ChannelInfo {
                name: c.name.clone(),
                unit: c.unit.clone(),
                dtype: c.dtype.name(),
                category: c.category.clone(),
                labels: c.labels.clone(),
            })
            .collect(),
        skipped: m.skipped_columns,
        notes: m.backwards.note().into_iter().chain(skipped_note(m.skipped_rows)).chain(m.notes).collect(),
    };
    Ok(CachedRecording {
        info,
        rows: m.rows,
        t,
        columns,
        skipped_rows: m.skipped_rows,
        time_index: Default::default(),
        rate: m.rate,
        entry: String::new(),
        outside,
    })
}

impl Channels for CachedRecording {
    fn describe(&self) -> &RecordingInfo {
        &self.info
    }

    fn dispatch<O: ChannelOp>(&self, channel: usize, op: O) -> O::Out {
        struct WithTimes<'a, O>(O, &'a [u8], DType);
        impl<O: ChannelOp> TimesOp for WithTimes<'_, O> {
            type Out = O::Out;
            fn run<T: tlmbench_core::Times + ?Sized>(self, times: &T) -> O::Out {
                let WithTimes(op, b, dtype) = self;
                match dtype {
                    DType::I8 => op.run(times, bytemuck::cast_slice::<u8, i8>(b)),
                    DType::I16 => op.run(times, bytemuck::cast_slice::<u8, i16>(b)),
                    DType::I32 => op.run(times, bytemuck::cast_slice::<u8, i32>(b)),
                    DType::I64 => op.run(times, bytemuck::cast_slice::<u8, i64>(b)),
                    DType::U8 => op.run(times, bytemuck::cast_slice::<u8, u8>(b)),
                    DType::U16 => op.run(times, bytemuck::cast_slice::<u8, u16>(b)),
                    DType::U32 => op.run(times, bytemuck::cast_slice::<u8, u32>(b)),
                    DType::U64 => op.run(times, bytemuck::cast_slice::<u8, u64>(b)),
                    DType::F32 => op.run(times, bytemuck::cast_slice::<u8, f32>(b)),
                    DType::F64 => op.run(times, bytemuck::cast_slice::<u8, f64>(b)),
                }
            }
        }
        let (bytes, dtype) = &self.columns[channel];
        self.dispatch_times(WithTimes(op, bytes, *dtype))
    }

    fn dispatch_times<O: TimesOp>(&self, op: O) -> O::Out {
        match (&self.t, self.time_index.get()) {
            (Some(t), Some(index)) => op.run(&Indexed { times: bytemuck::cast_slice::<u8, i64>(t), index }),
            (Some(t), None) => op.run(bytemuck::cast_slice::<u8, i64>(t)),
            (None, _) => match self.rate {
                Some(r) => op.run(&RateTimes::from_rate(r.t0, r.hz, self.rows)),
                None => op.run(&RateTimes::from_rate(0, 1.0, self.rows)),
            },
        }
    }

    fn set_time_index(&self, index: TimeIndex) {
        if self.t.is_some() && index.0.len() == self.rows.div_ceil(CHUNK_SAMPLES) {
            let _ = self.time_index.set(index);
        }
    }

    fn layout_id(&self) -> Vec<u8> {
        // both: what a plugin's decode depends on besides the file, and the other files that HDF5 values came from
        let entry = format!("{}\n{MANIFEST_VERSION}\n{}", self.info.format.to_lowercase(), self.entry);
        [entry.as_bytes(), &self.outside].concat()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tlmbench_core::{Recording, Viewport};

    /// Two processes that open the same file at once both build its entry: the second to finish uses the first's, unless
    /// that one is out of date, which it replaces.
    #[test]
    fn an_entry_built_meanwhile_is_used_if_it_is_good() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("csv/key");
        let made = |rows: usize| -> Manifest {
            serde_json::from_value(serde_json::json!({
                "version": MANIFEST_VERSION, "source_size": 0, "rows": rows, "skipped_rows": 0, "channels": [],
                "skipped_columns": [],
            }))
            .unwrap()
        };
        let race = |good: fn(&Manifest) -> bool| {
            let m = replace_entry(&dir, good, |_| {
                build_entry(&dir, |_| Ok(made(1)))?;
                Ok(made(2))
            });
            (m.unwrap().rows, read_manifest(&dir).unwrap().rows, fs::read_dir(tmp.path().join("csv")).unwrap().count())
        };
        assert_eq!(race(|_| true), (1, 1, 1));
        assert_eq!(race(|m| m.rows > 1), (2, 2, 1));
    }

    #[test]
    fn builds_once_then_reuses() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("data.csv");
        let mut text = String::from("time,v,label\n");
        for i in 0..20_000 {
            text.push_str(&format!("{}.{:04},{},x\n", i / 10_000, i % 10_000, i % 7));
        }
        fs::write(&src, &text).unwrap();
        let root = tmp.path().join("cache");

        let r = open_csv(&src, &root).unwrap();
        assert_eq!(r.info().samples, 20_000);
        // a text column with one text opens as a labelled channel (D-ingest-12)
        assert!(r.info().skipped.is_empty());
        // the time column is channel 0, then v, then the label
        assert_eq!(r.info().channels[2].labels, ["x"]);
        assert_eq!(r.info().t_last, Some(1_999_900_000));
        let tr = r.trace(1, Viewport { t0: 0, t1: 2_000_000_000, width_px: 100, raw_max: 0 });
        assert_eq!(tr.kind, tlmbench_core::TraceKind::M4);
        assert!(tr.y.iter().all(|&y| (0.0..=6.0).contains(&y)));

        let entries: Vec<_> = fs::read_dir(root.join("csv")).unwrap().collect();
        assert_eq!(entries.len(), 1);
        let manifest = entries[0].as_ref().unwrap().path().join("manifest.json");
        let before = fs::metadata(&manifest).unwrap().modified().unwrap();
        let again = open_csv(&src, &root).unwrap();
        assert_eq!(again.info(), r.info());
        assert_eq!(fs::metadata(&manifest).unwrap().modified().unwrap(), before);
        // nothing beside the source
        assert_eq!(fs::read_dir(tmp.path()).unwrap().count(), 2);
    }

    #[test]
    fn quotes_found_late_restart_with_the_general_reader() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("late_quotes.csv");
        let mut text = String::from("time,v,note\n");
        for i in 0..400_000 {
            text.push_str(&format!("{i},{i},x\n"));
        }
        text.push_str("400000,1,\"two\nlines\"\n400001,2,y\n");
        fs::write(&src, &text).unwrap();
        let r = open_csv(&src, &tmp.path().join("cache")).unwrap();
        assert_eq!(r.info().samples, 400_002);
        assert_eq!(r.info().t_last, Some(400_001_000_000_000));
    }

    /// One file of 17 MB takes every chunk-boundary path of the build (coverage, R6c.3): the first 16 MB are the schema's
    /// sample, cut at a row end; a row of 200 KB sits across the first chunk boundary, where the splitter's 64 KB window
    /// finds no line end three times; and the first quote comes after the sample, so the fast reader meets it mid-build
    /// and the file is read again with the general one.
    #[test]
    fn a_big_file_with_a_long_row_on_a_chunk_boundary_and_a_quote_after_the_sample() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("big.csv");
        let header = "t,v,note\n";
        let long = "y".repeat(200_000);
        let mut text = String::from(header);
        let (mut rows, mut sum) = (0usize, 0u64);
        fn push(text: &mut String, rows: &mut usize, sum: &mut u64, note: &str) {
            text.push_str(&format!("{rows},{},{note}\n", *rows % 1000));
            *sum += (*rows % 1000) as u64;
            *rows += 1;
        }
        while text.len() < header.len() + csv::CHUNK_BYTES - 1000 {
            push(&mut text, &mut rows, &mut sum, "x");
        }
        let long_row = rows;
        push(&mut text, &mut rows, &mut sum, &long);
        while text.len() < 17 << 20 {
            push(&mut text, &mut rows, &mut sum, "x");
        }
        push(&mut text, &mut rows, &mut sum, "\"two, three\"");
        push(&mut text, &mut rows, &mut sum, "x");
        fs::write(&src, &text).unwrap();
        let root = tmp.path().join("cache");
        let r = open_csv(&src, &root).unwrap();
        assert_eq!(r.info().samples, rows);
        assert_eq!(r.info().t_last, Some((rows as i64 - 1) * 1_000_000_000));
        let ch = &r.info().channels;
        assert_eq!(ch.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["t", "v", "note"]);
        assert_eq!(ch[2].labels, ["x", long.as_str(), "two, three"]);
        let v = r.read(1, 0, rows).to_f64(1.0, 0.0);
        assert_eq!(v.iter().sum::<f64>() as u64, sum, "every row read once, none lost at a boundary");
        let note = |i: usize| r.read(2, i, i + 1).to_f64(1.0, 0.0)[0];
        assert_eq!((note(long_row - 1), note(long_row), note(long_row + 1)), (0.0, 1.0, 0.0));
        assert_eq!((note(rows - 2), note(rows - 1)), (2.0, 0.0));
        // from the cache the second time
        assert_eq!(open_csv(&src, &root).unwrap().info(), r.info());
    }

    #[test]
    fn backwards_time_is_flagged_not_reordered() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("bad.csv");
        fs::write(&src, "t,v\n0,1\n2,2\n1,3\n4,4\n3,5\n").unwrap();
        let r = open_csv(&src, &tmp.path().join("cache")).unwrap();
        // rows stay in file order; a row that reads earlier follows the latest time, one usual interval (2 s) on
        assert_eq!(r.info().samples, 5);
        assert_eq!(r.read_times(0, 5), vec![0, 2_000_000_000, 4_000_000_000, 4_000_000_000, 6_000_000_000]);
        assert_eq!(r.read(1, 0, 5).to_f64(1.0, 0.0), vec![1.0, 2.0, 3.0, 4.0, 5.0]);
        // the time channel holds the numbers as written, not the placed times
        assert_eq!(r.read(0, 0, 5).to_f64(1.0, 0.0), vec![0.0, 2.0, 1.0, 4.0, 3.0]);
        // the note names how many and the first
        let note = r.info().notes.first().expect("a note").clone();
        assert!(
            note.contains("2 rows") && note.contains("data row 3") && note.contains("it says 1 s, after 2 s"),
            "{note}"
        );
        // and it is the same on the next open, from the cache
        let again = open_csv(&src, &tmp.path().join("cache")).unwrap();
        assert_eq!(again.info().notes, r.info().notes);
        // a file whose time never goes backwards has no note
        let ok = tmp.path().join("ok.csv");
        fs::write(&ok, "t,v\n0,1\n1,2\n1,3\n").unwrap();
        assert!(open_csv(&ok, &tmp.path().join("cache")).unwrap().info().notes.is_empty());
    }

    #[test]
    fn text_columns_open_as_labelled_channels_up_to_256_texts() {
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("modes.csv");
        let mut text = String::from("t,mode,v,id\n");
        for i in 0..1000 {
            let mode = ["Idle", "Mission", "", "Return"][(i / 100) % 4];
            text.push_str(&format!("{i},{mode},{i},id{i}\n"));
        }
        fs::write(&src, text).unwrap();
        let r = open_csv(&src, &tmp.path().join("cache")).unwrap();
        let ch = &r.info().channels;
        // in the file's column order; the codes follow the order the file first has each text
        assert_eq!(ch.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["t", "mode", "v"]);
        assert_eq!(ch[1].labels, ["Idle", "Mission", "Return"]);
        let v = r.read(1, 0, 1000).to_f64(1.0, 0.0);
        assert_eq!((v[0], v[150], v[350]), (0.0, 1.0, 2.0));
        assert!(v[250].is_nan(), "an empty cell is missing");
        // 1000 different ids: left out, and the note says why
        assert_eq!(r.info().skipped, ["id"]);
        assert!(
            r.info().notes.iter().any(|n| n.contains("\"id\" left out: more than 256 different texts")),
            "{:?}",
            r.info().notes
        );
        // the same from the cache
        let again = open_csv(&src, &tmp.path().join("cache")).unwrap();
        assert_eq!(again.info().channels[1].labels, ch[1].labels);
    }

    fn sample_csv(dir: &Path) -> PathBuf {
        let src = dir.join("p.csv");
        fs::write(&src, "time_ms,Speed [m/s],gps,note\n0,1,10,a\n100,2,20,b\n200,3,30,c\n400,5,50,d\n").unwrap();
        src
    }

    #[test]
    fn profile_renames_retypes_and_skips() {
        use crate::profile::*;
        let tmp = tempfile::tempdir().unwrap();
        let src = sample_csv(tmp.path());
        let root = tmp.path().join("cache");
        let plain = open_csv(&src, &root).unwrap();
        assert_eq!(plain.info().channels.len(), 4); // time_ms (also the time), Speed, gps and note (a text channel)
        let p = ImportProfile {
            columns: vec![
                ColumnChoice {
                    source: "Speed".into(),
                    name: Some("v".into()),
                    unit: Some("km/h".into()),
                    category: Some("nav".into()),
                    ..Default::default()
                },
                ColumnChoice { source: "gps".into(), kind: Some(ColumnKind::Skip), ..Default::default() },
            ],
            ..Default::default()
        };
        let r = open_csv_with(&src, &root, Some(&p)).unwrap();
        let ch = &r.info().channels;
        assert_eq!(ch.len(), 3); // time_ms, v, and note as a text channel
        assert_eq!(
            (ch[1].name.as_str(), ch[1].unit.as_deref(), ch[1].category.as_deref()),
            ("v", Some("km/h"), Some("nav"))
        );
        assert_eq!(r.info().skipped, ["gps"]);
        // its own entry; the plain one is untouched
        assert_eq!(fs::read_dir(root.join("csv")).unwrap().count(), 2);
        assert_eq!(fingerprint_with(&src, Some(&p)).unwrap(), fingerprint_with(&src, Some(&p.clone())).unwrap());
        assert_eq!(fingerprint_with(&src, Some(&ImportProfile::default())).unwrap(), fingerprint(&src).unwrap());
    }

    #[test]
    fn profile_picks_the_time_column_and_unit() {
        use crate::profile::*;
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("t.csv");
        fs::write(&src, "a,b,c\n1,0,5\n2,1000,6\n3,2000,7\n").unwrap();
        let p = ImportProfile {
            time: TimeChoice::Column { name: "b".into(), unit: Some("ms".into()) },
            ..Default::default()
        };
        let r = open_csv_with(&src, &tmp.path().join("c"), Some(&p)).unwrap();
        assert_eq!(r.info().t_last, Some(2_000_000_000));
        assert_eq!(r.info().channels.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
        // the time column keeps its numbers as written and, with no unit in the file, takes the unit chosen
        assert_eq!(r.read(1, 0, 3).to_f64(1.0, 0.0), [0.0, 1000.0, 2000.0]);
        assert_eq!(r.info().channels[1].unit.as_deref(), Some("ms"));
        let bad = ImportProfile { time: TimeChoice::Column { name: "zz".into(), unit: None }, ..Default::default() };
        assert!(open_csv_with(&src, &tmp.path().join("c2"), Some(&bad)).is_err());
    }

    /// Coverage (Nov 24): a resample longer than its write buffer interpolates throughout; one that would make an
    /// absurd number of rows is refused; a cache file of the wrong size is refused with how to fix it.
    #[test]
    fn long_resamples_absurd_ones_and_a_damaged_cache() {
        use crate::profile::*;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("cache");
        let src = tmp.path().join("slow.csv");
        fs::write(&src, "time,v\n0,0\n1,10\n2,20\n").unwrap();
        let at = |hz| ImportProfile { rate: RateChoice::Resample { hz }, ..Default::default() };
        let r = open_csv_with(&src, &root, Some(&at(100_000.0))).unwrap();
        assert_eq!(r.info().samples, 200_001, "more rows than the 64k write buffer");
        let (scale, offset) = r.scale_offset(1);
        assert_eq!(r.read(1, 150_000, 150_001).to_f64(scale, offset), [15.0]);
        assert_eq!(r.read(1, 200_000, 200_001).to_f64(scale, offset), [20.0]);
        let wide = tmp.path().join("wide.csv");
        fs::write(&wide, "time,v\n0,0\n1000000,1\n").unwrap();
        let err = open_csv_with(&wide, &root, Some(&at(1e9))).unwrap_err().to_string();
        assert!(err.contains("would make"), "{err}");

        // damage a column file of a cached entry: reopening says so, rather than reading past its end
        let plain = tmp.path().join("plain.csv");
        fs::write(&plain, "time,v\n0,1\n1,2\n2,3\n").unwrap();
        drop(open_csv(&plain, &root).unwrap());
        let mut damaged = 0;
        for e in fs::read_dir(root.join("csv")).unwrap().flatten() {
            for f in fs::read_dir(e.path()).unwrap().flatten() {
                let name = f.file_name().to_string_lossy().into_owned();
                if name.ends_with(".f64") && fs::read(f.path()).unwrap().len() == 24 {
                    fs::write(f.path(), [0u8; 8]).unwrap();
                    damaged += 1;
                }
            }
        }
        assert!(damaged > 0, "a 3-row f64 column to damage");
        let err = open_csv(&plain, &root).unwrap_err().to_string();
        assert!(err.contains("wrong size (delete the cache to rebuild)"), "{err}");
    }

    /// Times over 292 years apart (a damaged file) don't fit in 64 bits as a difference: the grid still spans them, and
    /// a value between two of them is still linear.
    #[test]
    fn a_resample_of_times_too_far_apart_to_subtract() {
        use crate::profile::*;
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("wide.csv");
        fs::write(&src, "time,v\n-9000000000,0\n9000000000,18\n").unwrap();
        let p = ImportProfile { rate: RateChoice::Resample { hz: 1e-6 }, ..Default::default() };
        let r = open_csv_with(&src, &tmp.path().join("cache"), Some(&p)).unwrap();
        assert_eq!(r.info().samples, 18_001);
        assert_eq!(r.info().t_last, Some(9_000_000_000_000_000_000));
        let (scale, offset) = r.scale_offset(1);
        assert_eq!(r.read(1, 9_000, 9_001).to_f64(scale, offset), [9.0]);
    }

    #[test]
    fn profile_rates() {
        use crate::profile::*;
        let tmp = tempfile::tempdir().unwrap();
        let src = sample_csv(tmp.path());
        let root = tmp.path().join("cache");
        let with = |rate| open_csv_with(&src, &root, Some(&ImportProfile { rate, ..Default::default() })).unwrap();

        // assumed rate: the time column is ignored and becomes an ordinary channel
        let a = with(RateChoice::Assume { hz: 10.0 });
        assert_eq!(a.info().time, TimeSource::Rate { hz: 10.0 });
        assert_eq!(a.info().t_last, Some(300_000_000));
        assert_eq!(a.info().channels.len(), 4); // time_ms, Speed, gps and note (a text channel)
        // sample numbers
        let s = with(RateChoice::Samples);
        assert_eq!(s.info().time, TimeSource::Index);
        assert_eq!(s.info().samples, 4);
        // resample: 10 Hz from 0 to 0.4 s: five rows, linear between the recorded samples
        let r = with(RateChoice::Resample { hz: 10.0 });
        assert_eq!(r.info().samples, 5);
        assert_eq!(r.info().time, TimeSource::Rate { hz: 10.0 });
        assert_eq!(r.info().t_last, Some(400_000_000));
        let tr = r.trace(1, Viewport { t0: 0, t1: 500_000_000, width_px: 100, raw_max: 100 });
        assert_eq!(tr.y, [1.0, 2.0, 3.0, 4.0, 5.0]); // 0.3 s was never recorded: 4 is interpolated
        // a file with no time column can't be resampled
        let no_time = tmp.path().join("n.csv");
        fs::write(&no_time, "x,y\n1,2\n3,4\n").unwrap();
        let p = ImportProfile { rate: RateChoice::Resample { hz: 5.0 }, ..Default::default() };
        assert!(open_csv_with(&no_time, &root, Some(&p)).is_err());
        let bad = ImportProfile { rate: RateChoice::Assume { hz: 0.0 }, ..Default::default() };
        assert!(open_csv_with(&src, &root, Some(&bad)).is_err());
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Derived channels: columns computed from another recording, stored in the same layout so they reopen the same way.

/// How a derived entry's sample times are stored.
#[derive(Clone, Debug)]
pub enum DerivedTime {
    /// `t.i64` holds a time per sample (the `fill` function writes it).
    Column(String),
    /// An even rate from `t0` (nanoseconds).
    Rate { t0: i64, hz: f64 },
    /// The sample number.
    Index,
}

/// A computed channel of a derived entry: `c<k>.f64` holds its values.
#[derive(Clone, Debug)]
pub struct DerivedChannel {
    pub name: String,
    pub unit: Option<String>,
    pub category: Option<String>,
}

/// What a derived entry holds besides its columns.
#[derive(Clone, Debug)]
pub struct DerivedSpec {
    pub rows: usize,
    pub time: DerivedTime,
    pub t_first: Option<i64>,
    pub t_last: Option<i64>,
    pub channels: Vec<DerivedChannel>,
}

/// Opens the derived entry `key` under `root` (`derived/<key>`), building it first if needed: `fill` writes `t.i64`
/// (for a time column) and `c<k>.f64` for each channel into the folder it is given, or says why it can't. `path` is
/// the source file, for the recording's info.
pub fn open_derived(
    path: &Path,
    root: &Path,
    key: &str,
    spec: &DerivedSpec,
    fill: impl FnOnce(&Path) -> std::result::Result<(), String>,
) -> Result<CachedRecording> {
    let dir = root.join("derived").join(key);
    let manifest = match read_manifest(&dir) {
        Some(m) => m,
        None => build_entry(&dir, |tmp| {
            fill(tmp).map_err(|msg| format_err(path, msg))?;
            Ok(Manifest {
                version: MANIFEST_VERSION,
                source_size: 0,
                rows: spec.rows,
                skipped_rows: 0,
                time: match &spec.time {
                    DerivedTime::Column(n) => Some(n.clone()),
                    _ => None,
                },
                channels: spec
                    .channels
                    .iter()
                    .enumerate()
                    .map(|(k, c)| ManifestChannel {
                        name: c.name.clone(),
                        unit: c.unit.clone(),
                        category: c.category.clone(),
                        file: format!("c{k}.f64"),
                        dtype: DType::F64,
                        labels: Vec::new(),
                    })
                    .collect(),
                skipped_columns: Vec::new(),
                t_first: spec.t_first,
                t_last: spec.t_last,
                rate: match spec.time {
                    DerivedTime::Rate { t0, hz } => Some(ManifestRate { t0, hz }),
                    _ => None,
                },
                backwards: Default::default(),
                notes: Vec::new(),
                outside: None,
                mark: None,
            })
        })?,
    };
    load(path, &dir, manifest, "Derived")
}
