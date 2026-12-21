//! Pyramid and gap files: their layout, loading, and the resumable build.

use std::path::PathBuf;
#[cfg(feature = "native")]
use std::{
    fs::{self, File, TryLockError},
    io,
    path::Path,
    sync::atomic::Ordering,
};

use tlmbench_core::gaps::GapIndex;
use tlmbench_core::pyramid::{Pyramid, Summary};
#[cfg(feature = "native")]
use {
    serde::{Deserialize, Serialize},
    tlmbench_core::chunks::CHUNK_SAMPLES,
    tlmbench_core::gaps::Jump,
    tlmbench_core::pyramid::{MIN_LEVEL, coarser, level_lengths, span},
    tlmbench_core::{ChannelInfo, Recording, TimeIndex, TimeSource},
};

#[cfg(feature = "native")]
use crate::{Error, FOLLOW_EVERY, Opened, Result};

/// Summaries or raw bytes a pyramid reads: a mapped file (the app) or memory (the viewer, which is given an export's
/// pyramid files, or builds the pyramid from the samples it holds).
#[derive(Debug, Clone)]
pub(crate) enum Bytes {
    #[cfg(feature = "native")]
    Map(std::sync::Arc<memmap2::Mmap>),
    /// Bytes `start..end` of a mapped file: one channel's levels in a recording's pyramid file.
    #[cfg(feature = "native")]
    Part(std::sync::Arc<memmap2::Mmap>, usize, usize),
    Mem(std::sync::Arc<[u8]>),
}

impl std::ops::Deref for Bytes {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            #[cfg(feature = "native")]
            Bytes::Map(m) => m,
            #[cfg(feature = "native")]
            Bytes::Part(m, a, b) => &m[*a..*b],
            Bytes::Mem(m) => m,
        }
    }
}

#[cfg(feature = "native")]
impl From<memmap2::Mmap> for Bytes {
    fn from(m: memmap2::Mmap) -> Self {
        Bytes::Map(std::sync::Arc::new(m))
    }
}

#[cfg(feature = "native")]
/// The layout version: the folder under `pyr/`. A layout change bumps it, and old folders age out of the cache. v3 (Dec 1):
/// every channel's levels in one file, `levels.pyr`, so a build creates, flushes and maps one file however many channels
/// the recording has (v2 had a file per channel: a 773-channel file spent 3 s of a 3.3 s build flushing them).
pub(crate) const VERSION: &str = "v3";
#[cfg(feature = "native")]
/// The pyramid file of a recording's cache entry: channel `c`'s levels at `c × total × 88` bytes, level 4 first.
pub(crate) const LEVELS: &str = "levels.pyr";
#[cfg(feature = "native")]
const FORMAT: u32 = 2;
#[cfg(feature = "native")]
/// A build works in blocks of 4^k samples, levels 4 to k of a block written as soon as it is read: k is 10 (a million
/// samples) unless a block's records would pass [`BLOCK_BYTES`].
const BLOCK_LEVEL: u32 = 10;
#[cfg(feature = "native")]
/// The most bytes a build's block reads at once. A block of a million samples of a wide file was most of it (6.5 GB of
/// a 10 GB file of 773 f64 channels): on an 8 GB Mac the first block took minutes, nothing was drawn meanwhile, and the
/// views waited behind it (Dec 2).
const BLOCK_BYTES: usize = 256 << 20;

#[cfg(feature = "native")]
/// The level of a build's blocks for `rec`: the coarsest up to [`BLOCK_LEVEL`] whose block of every channel's samples
/// fits [`BLOCK_BYTES`] (level 5 at the finest).
pub(crate) fn block_level(channels: &[ChannelInfo]) -> u32 {
    let width: usize =
        channels.iter().map(|c| c.dtype[1..].parse::<usize>().map_or(8, |b| (b / 8).max(1))).sum::<usize>();
    (MIN_LEVEL + 1..=BLOCK_LEVEL).rev().find(|&k| span(k) * width.max(1) <= BLOCK_BYTES).unwrap_or(MIN_LEVEL + 1)
}
#[cfg(feature = "native")]
const SUMMARY: usize = size_of::<Summary>();

#[cfg(feature = "native")]
/// The cache key: the source's fingerprint and how it is decoded.
pub(crate) fn key(fingerprint: &str, layout_id: &[u8]) -> String {
    let mut h = blake3::Hasher::new();
    h.update(fingerprint.as_bytes());
    h.update(&[0]);
    h.update(layout_id);
    h.finalize().to_hex()[..32].to_owned()
}

#[cfg(feature = "native")]
#[derive(Debug, Serialize, Deserialize)]
struct Manifest {
    format: u32,
    fingerprint: String,
    samples: usize,
    channels: usize,
    /// Summaries per level, level 4 first.
    levels: Vec<usize>,
    median_ns: i64,
    jumps: usize,
    /// Entries in `times.bin`: the time of every 64k-th sample (none for fixed-rate times).
    time_chunks: usize,
}

#[cfg(feature = "native")]
#[derive(Debug, Serialize, Deserialize)]
struct Progress {
    format: u32,
    fingerprint: String,
    samples: usize,
    channels: usize,
    blocks_done: usize,
}

#[cfg(feature = "native")]
fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

#[cfg(feature = "native")]
/// Writes JSON through a temporary file and a rename, so a reader never sees half of it.
fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(value).expect("serializes")).map_err(Error::io(&tmp))?;
    fs::rename(&tmp, path).map_err(Error::io(path))
}

#[cfg(feature = "native")]
/// The fingerprint a pyramid folder (built or building) was made from.
pub(crate) fn fingerprint_of(dir: &Path) -> Option<String> {
    read_json::<Manifest>(&dir.join("manifest.json"))
        .map(|m| m.fingerprint)
        .or_else(|| read_json::<Progress>(&dir.join("progress.json")).map(|p| p.fingerprint))
}

/// A recording's pyramid files, mapped.
#[derive(Debug)]
pub(crate) struct Loaded {
    /// One per channel: every level back to back.
    maps: Vec<Bytes>,
    /// Per channel, the file its levels are in and where they start in it (bytes).
    paths: Vec<(PathBuf, u64)>,
    /// Summaries per level, and where each level starts (in summaries).
    lens: Vec<usize>,
    offsets: Vec<usize>,
    /// Levels usable now (all once complete; up to level 10 while building).
    usable: usize,
    /// Samples `0..done` are summarized.
    pub done: usize,
    pub complete: bool,
    pub gaps: GapIndex,
    /// A recording that grows (see `live`): each channel's levels in files of their own, level 4 first, used up to
    /// `lens`. Empty for a recording's cache entry, whose levels share one file.
    pub growing: Vec<std::sync::Arc<Vec<Bytes>>>,
}

impl Loaded {
    /// Channel `channel`'s pyramid, if any of it is built.
    pub fn pyramid(&self, channel: usize) -> Option<Pyramid<'_>> {
        if self.done == 0 {
            return None;
        }
        if let Some(maps) = self.growing.get(channel) {
            let levels =
                maps.iter().zip(&self.lens).map(|(m, &n)| &bytemuck::cast_slice::<u8, Summary>(m)[..n]).collect();
            // the samples past the summaries (the newest) are read raw
            let mut p = Pyramid::new(self.done, levels);
            p.raw_past = true;
            return Some(p);
        }
        let all: &[Summary] = bytemuck::cast_slice(&self.maps[channel]);
        let levels = (0..self.usable).map(|j| &all[self.offsets[j]..self.offsets[j] + self.lens[j]]).collect();
        Some(Pyramid::new(self.done, levels))
    }

    /// A pyramid held in memory: `levels[channel]` is every level back to back (level 4 first), `lens` the summaries
    /// per level, as in a cache file. `done` samples are summarized.
    pub fn from_memory(levels: Vec<Bytes>, lens: Vec<usize>, done: usize, gaps: GapIndex) -> Loaded {
        let offsets = offsets(&lens);
        let usable = lens.len();
        Loaded {
            maps: levels,
            paths: Vec::new(),
            lens,
            offsets,
            usable,
            done,
            complete: true,
            gaps,
            growing: Vec::new(),
        }
    }
}

/// Memory has no cold pages to read through first.
#[cfg(not(feature = "native"))]
impl Loaded {
    pub fn warm(&self, _channel: usize, _a: usize, _b: usize) {}

    pub fn cold(&self, _channel: usize, _a: usize, _b: usize) -> Option<bool> {
        None
    }
}

#[cfg(feature = "native")]
impl Loaded {
    /// Reads channel `channel`'s level-4 summaries of samples `a..b` with large sequential reads. An exact view of
    /// much of a cold file touches nearly every page of level 4 (its pixel edges), and page faults one by one are
    /// several times slower than reading the range through.
    pub fn warm(&self, channel: usize, a: usize, b: usize) {
        if !self.growing.is_empty() {
            return; // written moments ago: in memory
        }
        let w = span(MIN_LEVEL);
        let (s0, s1) = (a / w, b.div_ceil(w).min(self.lens[0]));
        let (path, base) = &self.paths[channel];
        let Ok(f) = File::open(path) else { return };
        let mut buf = vec![0u8; 8 << 20];
        let (mut at, end) =
            (base + ((self.offsets[0] + s0) * SUMMARY) as u64, base + ((self.offsets[0] + s1) * SUMMARY) as u64);
        while at < end {
            let n = buf.len().min((end - at) as usize);
            if read_at(&f, &mut buf[..n], at).is_err() {
                return;
            }
            at += n as u64;
        }
    }

    /// Whether most of channel `channel`'s level 4 for samples `a..b` is out of memory (None: can't tell).
    pub fn cold(&self, channel: usize, a: usize, b: usize) -> Option<bool> {
        if !self.growing.is_empty() {
            return None;
        }
        let w = span(MIN_LEVEL);
        let (s0, s1) = (a / w, b.div_ceil(w).min(self.lens[0]));
        if s0 >= s1 {
            return None;
        }
        let bytes = &self.maps[channel][(self.offsets[0] + s0) * SUMMARY..(self.offsets[0] + s1) * SUMMARY];
        crate::sys::resident_share(bytes).map(|r| r < 0.5)
    }

    fn paths(dir: &Path, channels: usize, total: usize) -> Vec<(PathBuf, u64)> {
        let p = dir.join(LEVELS);
        (0..channels).map(|c| (p.clone(), (c * total * SUMMARY) as u64)).collect()
    }

    /// The pyramid file mapped once, and each channel's part of it.
    fn map(dir: &Path, channels: usize, total: usize) -> Result<Vec<Bytes>> {
        let p = dir.join(LEVELS);
        let f = File::open(&p).map_err(Error::io(&p))?;
        let len = f.metadata().map_err(Error::io(&p))?.len();
        let per = total * SUMMARY;
        if len != (channels * per) as u64 {
            return Err(Error::Damaged { path: p, why: format!("{len} bytes, expected {}", channels * per) });
        }
        if per == 0 {
            return Ok(vec![Bytes::Mem(std::sync::Arc::from(Vec::new())); channels]);
        }
        // SAFETY: cache files are only written by a build holding the key's lock, in regions past what readers use
        // (`done`), before the manifest marks them complete.
        let m = std::sync::Arc::new(unsafe { memmap2::Mmap::map(&f) }.map_err(Error::io(&p))?);
        Ok((0..channels).map(|c| Bytes::Part(m.clone(), c * per, (c + 1) * per)).collect())
    }

    /// A finished pyramid in `dir`, if there is one that matches `rec`.
    pub fn open_built(dir: &Path, rec: &dyn Recording) -> Result<Option<Loaded>> {
        let Some(m) = read_json::<Manifest>(&dir.join("manifest.json")) else { return Ok(None) };
        let info = rec.info();
        let lens = level_lengths(info.samples);
        if m.format != FORMAT || m.samples != info.samples || m.channels != info.channels.len() || m.levels != lens {
            return Err(Error::Damaged {
                path: dir.to_owned(),
                why: "the manifest doesn't match the recording".into(),
            });
        }
        let offsets = offsets(&lens);
        let maps = Self::map(dir, m.channels, offsets[lens.len()])?;
        let gp = dir.join("gaps.bin");
        let bytes = fs::read(&gp).map_err(Error::io(&gp))?;
        if bytes.len() != m.jumps * size_of::<Jump>() {
            return Err(Error::Damaged { path: gp, why: "wrong size".into() });
        }
        let jumps: Vec<Jump> =
            bytes.as_chunks::<{ size_of::<Jump>() }>().0.iter().map(|b| bytemuck::pod_read_unaligned(b)).collect();
        let tp = dir.join("times.bin");
        let times = if m.time_chunks == 0 {
            TimeIndex::default()
        } else {
            let bytes = fs::read(&tp).map_err(Error::io(&tp))?;
            if bytes.len() != m.time_chunks * 8 || m.time_chunks != info.samples.div_ceil(CHUNK_SAMPLES) {
                return Err(Error::Damaged { path: tp, why: "wrong size".into() });
            }
            TimeIndex(bytes.as_chunks::<8>().0.iter().map(|b| i64::from_le_bytes(*b)).collect())
        };
        rec.set_time_index(times);
        let usable = lens.len();
        Ok(Some(Loaded {
            maps,
            paths: Self::paths(dir, m.channels, offsets[lens.len()]),
            lens,
            offsets,
            usable,
            done: m.samples,
            complete: true,
            gaps: GapIndex { median_ns: m.median_ns, jumps },
            growing: Vec::new(),
        }))
    }

    /// Two finished pyramids of recordings with the same samples, side by side: `a`'s channels, then `b`'s. `None` when
    /// either isn't finished.
    pub fn concat(a: &Loaded, b: &Loaded) -> Result<Option<Loaded>> {
        // two growing recordings with the same samples: their levels side by side
        if a.offsets.is_empty() || b.offsets.is_empty() {
            if !(a.offsets.is_empty() && b.offsets.is_empty()) {
                return Ok(None);
            }
            if a.lens != b.lens || a.done != b.done {
                return Ok(None);
            }
            return Ok(Some(Loaded::growing(
                a.growing.iter().chain(&b.growing).cloned().collect(),
                a.lens.clone(),
                a.done,
                a.gaps.clone(),
            )));
        }
        if !(a.complete && b.complete) || !a.growing.is_empty() || !b.growing.is_empty() || a.lens != b.lens {
            return Ok(None);
        }
        // a finished pyramid's files are never written again: both maps are shared as they are
        let paths: Vec<(PathBuf, u64)> = a.paths.iter().chain(&b.paths).cloned().collect();
        let maps: Vec<Bytes> = a.maps.iter().chain(&b.maps).cloned().collect();
        Ok(Some(Loaded {
            maps,
            paths,
            lens: a.lens.clone(),
            offsets: a.offsets.clone(),
            usable: a.usable,
            done: a.done.min(b.done),
            complete: true,
            gaps: a.gaps.clone(),
            growing: Vec::new(),
        }))
    }

    /// A growing recording's pyramid: `maps[channel][level]` holds at least `lens[level]` summaries, and `done`
    /// samples are summarized (the rest are read raw). Complete in the sense that every sample can be answered.
    pub fn growing(maps: Vec<std::sync::Arc<Vec<Bytes>>>, lens: Vec<usize>, done: usize, gaps: GapIndex) -> Loaded {
        let usable = lens.len();
        Loaded {
            maps: Vec::new(),
            paths: Vec::new(),
            offsets: Vec::new(),
            lens,
            usable,
            done,
            complete: true,
            gaps,
            growing: maps,
        }
    }

    /// A build under way in `dir` (this process's or another's), at its last recorded progress.
    fn open_building(dir: &Path, rec: &dyn Recording, p: &Progress) -> Result<Loaded> {
        let lens = level_lengths(rec.info().samples);
        let offsets = offsets(&lens);
        let maps = Self::map(dir, p.channels, offsets[lens.len()])?;
        let k = block_level(&rec.info().channels);
        let usable = lens.len().min((k - MIN_LEVEL) as usize + 1);
        let done = (p.blocks_done * span(k)).min(p.samples);
        let paths = Self::paths(dir, p.channels, offsets[lens.len()]);
        Ok(Loaded {
            maps,
            paths,
            lens,
            offsets,
            usable,
            done,
            complete: false,
            gaps: GapIndex::default(),
            growing: Vec::new(),
        })
    }
}

/// Where each level starts, in summaries; the last entry is the total.
fn offsets(lens: &[usize]) -> Vec<usize> {
    let mut out = vec![0];
    for l in lens {
        out.push(out.last().unwrap() + l);
    }
    out
}

#[cfg(feature = "native")]
#[cfg(unix)]
fn read_at(f: &File, buf: &mut [u8], at: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::read_exact_at(f, buf, at)
}

#[cfg(feature = "native")]
#[cfg(windows)]
fn read_at(f: &File, buf: &mut [u8], at: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    let mut done = 0;
    while done < buf.len() {
        match f.seek_read(&mut buf[done..], at + done as u64) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => done += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(feature = "native")]
#[cfg(unix)]
fn write_at(f: &File, buf: &[u8], at: u64) -> io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(f, buf, at)
}

#[cfg(feature = "native")]
#[cfg(windows)]
fn write_at(f: &File, mut buf: &[u8], mut at: u64) -> io::Result<()> {
    use std::os::windows::fs::FileExt;
    while !buf.is_empty() {
        match f.seek_write(buf, at) {
            Ok(0) => return Err(io::ErrorKind::WriteZero.into()),
            Ok(n) => {
                buf = &buf[n..];
                at += n as u64;
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

#[cfg(feature = "native")]
/// Builds `op`'s pyramid (see the crate docs). Returns false when cancelled before the end.
pub(crate) fn build(op: &Opened, progress: &mut dyn FnMut(u64, u64)) -> Result<bool> {
    let rec = op.rec.as_ref();
    let (n, channels) = (rec.info().samples, rec.info().channels.len());
    if n == 0 || channels == 0 {
        return Ok(true);
    }
    let final_dir = op.dir.join(&op.key);
    // built in place: complete once manifest.json is written, last (a folder of mapped files can't be renamed on
    // Windows, so there is no rename into place)
    let building = final_dir.clone();
    let lock_path = op.dir.join(format!("{}.lock", op.key));
    let lock =
        File::options().create(true).truncate(false).write(true).open(&lock_path).map_err(Error::io(&lock_path))?;
    let set = |l: Loaded| *op.loaded.write().unwrap() = Some(l);

    // Another process may be building it: follow its progress until it finishes or this one can take over.
    loop {
        match lock.try_lock() {
            Ok(()) => break,
            Err(TryLockError::WouldBlock) => {
                if let Ok(Some(l)) = Loaded::open_built(&final_dir, rec) {
                    // the other process finished it: the caller hears that it is done
                    set(l);
                    progress(n as u64, n as u64);
                    return Ok(true);
                }
                if let Some(p) = read_json::<Progress>(&building.join("progress.json"))
                    && let Ok(l) = Loaded::open_building(&building, rec, &p)
                {
                    progress(l.done as u64, n as u64);
                    set(l);
                }
                if op.cancel.load(Ordering::Relaxed) {
                    return Ok(false);
                }
                std::thread::sleep(FOLLOW_EVERY);
            }
            Err(TryLockError::Error(e)) => return Err(Error::io(&lock_path)(e)),
        }
    }

    match Loaded::open_built(&final_dir, rec) {
        Ok(Some(l)) => {
            // built by another process before the lock was ours
            set(l);
            progress(n as u64, n as u64);
            return Ok(true);
        }
        Ok(None) => {}
        Err(_) => fs::remove_dir_all(&final_dir).map_err(Error::io(&final_dir))?, // damaged: rebuild it
    }

    let lens = level_lengths(n);
    let offs = offsets(&lens);
    let k = block_level(&rec.info().channels);
    let block = span(k);
    let per_block = lens.len().min((k - MIN_LEVEL) as usize + 1);
    let progress_path = building.join("progress.json");
    let resumable = read_json::<Progress>(&progress_path)
        .filter(|p| p.format == FORMAT && p.fingerprint == op.fingerprint && p.samples == n && p.channels == channels);
    let start = match resumable {
        Some(p) if Loaded::open_building(&building, rec, &p).is_ok() => p.blocks_done,
        _ => {
            let _ = fs::remove_dir_all(&building);
            fs::create_dir_all(&building).map_err(Error::io(&building))?;
            let p = building.join(LEVELS);
            File::create(&p)
                .and_then(|f| f.set_len((channels * offs[lens.len()] * SUMMARY) as u64))
                .map_err(Error::io(&p))?;
            0
        }
    };
    let record = |blocks_done: usize| {
        write_json(
            &progress_path,
            &Progress { format: FORMAT, fingerprint: op.fingerprint.clone(), samples: n, channels, blocks_done },
        )
    };
    record(start)?;
    let levels_path = building.join(LEVELS);
    let file = File::options().write(true).open(&levels_path).map_err(Error::io(&levels_path))?;
    let per_channel = offs[lens.len()];
    let write_level = |c: usize, j: usize, first: usize, level: &[Summary]| {
        let at = ((c * per_channel + offs[j] + first) * SUMMARY) as u64;
        write_at(&file, bytemuck::cast_slice(level), at).map_err(Error::io(&building))
    };
    let p0 = Progress { format: FORMAT, fingerprint: op.fingerprint.clone(), samples: n, channels, blocks_done: start };
    set(Loaded::open_building(&building, rec, &p0)?);
    progress((start * block).min(n) as u64, n as u64);

    // the time of every 64k-th sample, read from each block while its pages are in memory (and, on a resumed
    // build, the blocks done before)
    let column = matches!(rec.info().time, TimeSource::Column { .. });
    let mut time_chunks: Vec<i64> = if column {
        (0..(start * block).min(n)).step_by(CHUNK_SAMPLES).map(|i| rec.time_at(i)).collect()
    } else {
        Vec::new()
    };
    // `TLMBENCH_SLOW_BUILD=<ms>` waits that long after each block (about a million samples), so a build that takes a second
    // can be watched for ten: the hatching, the chart filling in (owner test sheet B4). Unset, nothing waits.
    let slow = std::env::var("TLMBENCH_SLOW_BUILD")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&ms| ms > 0)
        .map(std::time::Duration::from_millis);
    for b in start..n.div_ceil(block) {
        if op.cancel.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let (s, e) = (b * block, ((b + 1) * block).min(n));
        if column {
            // the chunk starts inside this block: a block can be shorter than a chunk (a row over 4 KB makes it
            // 16k samples), so stepping from its own start would add one a block (stress `wide`, Dec 20)
            time_chunks.extend((s.next_multiple_of(CHUNK_SAMPLES)..e).step_by(CHUNK_SAMPLES).map(|i| rec.time_at(i)));
        }
        for (c, mut level) in rec.summarize_all(s, e).into_iter().enumerate() {
            for j in 0..per_block {
                if j > 0 {
                    level = coarser(&level);
                }
                write_level(c, j, s >> (2 * (MIN_LEVEL as usize + j)), &level)?;
            }
        }
        record(b + 1)?;
        if let Some(l) = op.loaded.write().unwrap().as_mut() {
            l.done = e;
        }
        progress(e as u64, n as u64);
        if let Some(d) = slow {
            std::thread::sleep(d);
        }
    }

    // the levels above a block, from the last per-block level
    if lens.len() > per_block {
        for c in 0..channels {
            let mut level: Vec<Summary> = {
                let g = op.loaded.read().unwrap();
                let l = g.as_ref().expect("set above");
                let all: &[Summary] = bytemuck::cast_slice(&l.maps[c]);
                all[offs[per_block - 1]..offs[per_block - 1] + lens[per_block - 1]].to_vec()
            };
            for j in per_block..lens.len() {
                level = coarser(&level);
                write_level(c, j, 0, &level)?;
            }
        }
    }
    // one flush for every channel: the manifest, written next, says the levels are whole
    file.sync_data().map_err(Error::io(&building))?;
    let gaps = rec.gap_index();
    let gp = building.join("gaps.bin");
    fs::write(&gp, bytemuck::cast_slice::<Jump, u8>(&gaps.jumps)).map_err(Error::io(&gp))?;
    let tp = building.join("times.bin");
    if column {
        let bytes: Vec<u8> = time_chunks.iter().flat_map(|t| t.to_le_bytes()).collect();
        fs::write(&tp, bytes).map_err(Error::io(&tp))?;
    }
    write_json(
        &building.join("manifest.json"),
        &Manifest {
            format: FORMAT,
            fingerprint: op.fingerprint.clone(),
            samples: n,
            channels,
            levels: lens,
            median_ns: gaps.median_ns,
            jumps: gaps.jumps.len(),
            time_chunks: time_chunks.len(),
        },
    )?;
    let _ = fs::remove_file(&progress_path);
    drop(file);
    let built = Loaded::open_built(&final_dir, rec)?.expect("just written");
    set(built);
    let _ = fs::remove_file(&lock_path);
    Ok(true)
}

#[cfg(all(test, feature = "native"))]
mod tests {
    //! The parts of a pyramid's files and levels that only the crate can reach (coverage, R6c.3): reading a level
    //! through before a view, a pyramid not started, and putting two pyramids side by side.

    use super::*;
    use crate::Store;

    /// A build's block stays within its byte budget however wide the file (Dec 2: a block of a million samples of a
    /// 10 GB file of 773 f64 channels was 6.5 GB; on an 8 GB Mac the first block took minutes and the window showed
    /// "Drawing" all the while). A narrow file keeps blocks of a million samples.
    #[test]
    fn a_wide_files_build_blocks_stay_within_their_budget() {
        let ch = |dtype: &'static str| ChannelInfo {
            name: String::new(),
            unit: None,
            dtype,
            category: None,
            labels: Vec::new(),
        };
        let wide = vec![ch("f64"); 773];
        let k = block_level(&wide);
        assert!(span(k) * 773 * 8 <= BLOCK_BYTES, "a block of {} samples is {} bytes", span(k), span(k) * 773 * 8);
        assert!(span(k) >= 4096, "blocks of {} samples are too small to pay", span(k));
        assert_eq!(block_level(&vec![ch("f64"); 3]), BLOCK_LEVEL);
        assert_eq!(block_level(&vec![ch("f32"); 20]), BLOCK_LEVEL);
        // the widest still has blocks above the finest stored level
        assert_eq!(block_level(&vec![ch("f64"); 1_000_000]), MIN_LEVEL + 1);
    }

    fn built(dir: &Path, name: &str, rows: usize) -> crate::Opened {
        let mut t = String::from("t,a,b\n");
        for i in 0..rows {
            t.push_str(&format!("{},{},{}\n", i, i % 17, (i * 3) % 11));
        }
        let src = dir.join(name);
        fs::write(&src, t).unwrap();
        let o = Store::new(Some(&dir.join("cache"))).open(&src, None).unwrap();
        o.build(&mut |_, _| {}).unwrap();
        o
    }

    fn loaded(o: &crate::Opened) -> std::sync::RwLockReadGuard<'_, Option<Loaded>> {
        o.loaded.read().unwrap()
    }

    /// Nothing is summarized before the first block, a growing pyramid keeps its levels in memory, and reading the
    /// level through is for the files of a finished build only.
    #[test]
    fn a_pyramid_not_started_has_no_levels_and_a_growing_one_is_in_memory() {
        let d = tempfile::tempdir().unwrap();
        let o = built(d.path(), "a.csv", 5000);
        let g = loaded(&o);
        let l = g.as_ref().unwrap();
        assert!(l.pyramid(0).is_some());
        let none = Loaded::from_memory(Vec::new(), vec![4], 0, GapIndex::default());
        assert!(none.pyramid(0).is_none(), "no samples summarized yet");
        let level4 = l.maps[0].clone();
        let grow = Loaded::growing(vec![std::sync::Arc::new(vec![level4])], vec![l.lens[0]], 5000, GapIndex::default());
        assert_eq!(grow.pyramid(0).map(|p| p.raw_past), Some(true), "the newest samples are read raw");
        // a growing pyramid has no files to read through and nothing cold to find
        grow.warm(0, 0, 5000);
        assert_eq!(grow.cold(0, 0, 5000), None);
        // an empty range has no summaries either
        assert_eq!(l.cold(0, 6000, 7000), None, "past the last summary");
        assert_eq!(l.cold(0, 5000, 4000), None);
    }

    /// Reading a channel's level 4 through changes nothing but what is in memory: the answers are the same before and
    /// after, a file that was deleted or cut short is given up on quietly, and the share of it in memory is a share.
    #[test]
    fn reading_a_level_through_changes_no_answer_and_gives_up_on_a_file_that_went() {
        let d = tempfile::tempdir().unwrap();
        let o = built(d.path(), "w.csv", 50_000);
        let g = loaded(&o);
        let l = g.as_ref().unwrap();
        let level4 = |l: &Loaded| l.pyramid(0).unwrap().levels[0].to_vec();
        let before = level4(l);
        l.warm(0, 0, 50_000);
        l.warm(0, 20_000, 30_000);
        assert_eq!(level4(l), before);
        // just written files are mostly in memory (Windows can't tell: no mincore)
        assert_eq!(l.cold(0, 0, 50_000), if cfg!(unix) { Some(false) } else { None });
        // a file cut short, in another entry (cutting this one would zero what is mapped): the read fails and warm
        // stops without a sound. Windows refuses to cut or remove a mapped file, so this is for Unix.
        #[cfg(unix)]
        {
            let d2 = tempfile::tempdir().unwrap();
            let o2 = built(d2.path(), "w.csv", 50_000);
            let g2 = loaded(&o2);
            let l2 = g2.as_ref().unwrap();
            let p = l2.paths[0].0.clone();
            fs::OpenOptions::new().write(true).open(&p).unwrap().set_len(SUMMARY as u64).unwrap();
            l2.warm(0, 0, 50_000);
            // a file that was removed: warm returns without a sound
            fs::remove_file(&p).unwrap();
            l2.warm(0, 0, 50_000);
        }
        assert_eq!(level4(l), before);
    }

    /// Two pyramids side by side: only when both are finished, with the same levels; growing ones only with growing ones
    /// that agree.
    #[test]
    fn two_pyramids_join_only_when_they_agree() {
        let d = tempfile::tempdir().unwrap();
        let a = built(d.path(), "a.csv", 5000);
        let (ga, gb) = (loaded(&a), loaded(&a));
        let (la, lb) = (ga.as_ref().unwrap(), gb.as_ref().unwrap());
        let both = Loaded::concat(la, lb).unwrap().unwrap();
        assert_eq!((both.maps.len(), both.done, both.complete), (6, 5000, true)); // t, a, b twice
        assert_eq!(both.pyramid(5).unwrap().levels[0], la.pyramid(2).unwrap().levels[0]);
        // not finished, or other levels
        let mut building = Loaded::from_memory(Vec::new(), la.lens.clone(), la.done, GapIndex::default());
        building.offsets = la.offsets.clone();
        building.complete = false;
        assert!(Loaded::concat(la, &building).unwrap().is_none());
        let mut other = Loaded::from_memory(Vec::new(), vec![1, 1], la.done, GapIndex::default());
        other.complete = true;
        other.offsets = offsets(&other.lens);
        assert!(Loaded::concat(la, &other).unwrap().is_none());
        // growing with growing: the levels agree or they don't
        let one = |lens: Vec<usize>, done: usize| {
            Loaded::growing(vec![std::sync::Arc::new(Vec::new())], lens, done, GapIndex::default())
        };
        let joined = Loaded::concat(&one(vec![0], 8), &one(vec![0], 8)).unwrap().unwrap();
        assert_eq!((joined.growing.len(), joined.done), (2, 8));
        assert!(Loaded::concat(&one(vec![0], 8), &one(vec![0], 9)).unwrap().is_none());
        assert!(Loaded::concat(&one(vec![0], 8), &one(vec![1], 8)).unwrap().is_none());
        // one growing and one not
        assert!(Loaded::concat(&one(vec![0], 8), la).unwrap().is_none());
        assert!(Loaded::concat(la, &one(vec![0], 8)).unwrap().is_none());
        // finished pyramids share their maps: nothing is read again, and each channel keeps its place in its file
        assert_eq!(both.paths[5], la.paths[2]);
    }
}
