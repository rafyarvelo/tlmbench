//! Derived channels: recipes evaluated over an opened recording, chunk by chunk, into a cache entry of their own
//! (`derived/<key>`, keyed by the recording and the recipes), which opens like any recording and gets its own pyramid.
//! Nothing is written beside the source.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

#[cfg(feature = "native")]
use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

#[cfg(feature = "native")]
use rayon::prelude::*;
use tlmbench_core::chunks::{Held, chunk_of};
use tlmbench_core::gaps;
use tlmbench_core::mask::Mask;
use tlmbench_core::timemap::TimeMap;
use tlmbench_core::{Recording, TimeSource, nanos_between};
#[cfg(feature = "native")]
use tlmbench_decode::cache::{DerivedChannel, DerivedSpec, DerivedTime};
#[cfg(feature = "native")]
use tlmbench_expr::CHUNK;
#[cfg(feature = "native")]
use tlmbench_expr::recipe::{self, Recipe, Resolved};
use tlmbench_expr::{Env, ExprError, Grid, Series};

use crate::Opened;
#[cfg(feature = "native")]
use crate::Result;
#[cfg(feature = "native")]
use crate::Store;
#[cfg(feature = "native")]
use crate::joined::Joined;

/// What opening derived channels produced.
#[derive(Debug)]
pub struct Derived {
    /// The computed channels, as a recording of their own (`None` when no recipe applied). Its channels are in the
    /// order of `names`, and it has the same sample times as the recording they came from.
    pub opened: Option<Opened>,
    /// The recipes that were computed, in channel order.
    pub names: Vec<String>,
    /// The recipes that don't apply to this recording, and why (a channel they need is missing, a mistake in them).
    pub skipped: Vec<(String, ExprError)>,
}

/// What expressions can name besides channels: value labels (channel, text → stored number) and warn and alarm limits
/// (channel, alarm? → low, high).
#[derive(Clone, Debug, Default)]
pub struct ExprEnv {
    pub labels: HashMap<(String, String), f64>,
    pub limits: HashMap<(String, bool), (Option<f64>, Option<f64>)>,
}

impl ExprEnv {
    /// A digest of everything in it, in a fixed order (it goes into the cache key of recipes that read it).
    pub(crate) fn digest(&self) -> Vec<u8> {
        let mut l: Vec<_> = self.labels.iter().map(|((c, t), v)| format!("L{c}\0{t}\0{v}")).collect();
        let mut m: Vec<_> = self.limits.iter().map(|((c, a), (lo, hi))| format!("M{c}\0{a}\0{lo:?}\0{hi:?}")).collect();
        l.sort();
        m.sort();
        l.into_iter().chain(m).collect::<Vec<_>>().join("\n").into_bytes()
    }
}

/// A recording's channels as an expression environment.
#[derive(Debug)]
pub struct RecEnv<'a> {
    rec: &'a dyn Recording,
    idx: HashMap<&'a str, usize>,
    t_first: i64,
    labels: HashMap<(String, String), f64>,
    limits: HashMap<(String, bool), (Option<f64>, Option<f64>)>,
    /// Channels of other files in the tab, by the name the tab gives them (`Close·2`).
    foreign: HashMap<&'a str, &'a Foreign>,
    /// The samples last fetched into memory ahead of a read (see [`RecEnv::fetch`]).
    fetched: std::sync::Mutex<Range<usize>>,
    /// Blocks decoded for every channel read so far (see [`RecEnv::held`]).
    blocks: std::sync::Mutex<Blocks>,
    /// The recording as it was opened, which may hold its gap index already.
    opened: Option<&'a Opened>,
    /// See [`Env::step`]: every row of a check set asks.
    step: std::sync::OnceLock<f64>,
}

/// The last few blocks of chunks decoded, each for the channels read by then, and those channels.
#[derive(Debug, Default)]
struct Blocks {
    seen: Vec<usize>,
    /// Oldest first: the chunks each spans, its channels and their chunks (`held[i]` of `channels[i]`).
    kept: std::collections::VecDeque<(Range<usize>, Vec<usize>, Vec<Held>)>,
}

/// A channel of another file of a tab, read through the file's time map onto this recording's timeline.
#[derive(Debug)]
pub struct Foreign {
    /// What the tab calls it: `Close·2`.
    pub name: String,
    pub opened: Arc<Opened>,
    /// The channel's number in its own file.
    pub channel: usize,
    /// The file's clock to the tab's timeline.
    pub map: TimeMap,
}

impl<'a> RecEnv<'a> {
    pub fn new(rec: &'a dyn Recording) -> Self {
        let info = rec.info();
        let idx = info.channels.iter().enumerate().map(|(i, c)| (c.name.as_str(), i)).collect();
        // a text channel's own labels: `mode == 'Mission'` (D-ingest-12)
        let labels = info
            .channels
            .iter()
            .flat_map(|c| c.labels.iter().enumerate().map(|(k, l)| ((c.name.clone(), l.clone()), k as f64)))
            .collect();
        Self {
            rec,
            idx,
            t_first: info.t_first.unwrap_or(0),
            labels,
            limits: HashMap::new(),
            foreign: HashMap::new(),
            fetched: Default::default(),
            blocks: Default::default(),
            opened: None,
            step: Default::default(),
        }
    }

    /// The environment of an opened recording: its gap index is used if it has one, rather than made again.
    pub fn of(opened: &'a Opened) -> Self {
        Self { opened: Some(opened), ..Self::new(opened.recording()) }
    }

    /// Channels of the tab's other files, to be named in expressions. Each is held at its last sample (or
    /// interpolated by `interp`) onto the samples of this recording.
    pub fn with_foreign(mut self, foreign: &'a [Foreign]) -> Self {
        self.foreign = foreign.iter().map(|f| (f.name.as_str(), f)).collect();
        self
    }

    /// Another file's channel over the shared times of samples `a..b` of this recording: from the last sample at or
    /// before the first, to one past the last (for interpolation).
    /// The times of this recording's samples `a..b`, in seconds from its first.
    fn own_grid(&self, a: usize, b: usize) -> Grid {
        match &self.rec.info().time {
            TimeSource::Rate { hz } => Grid::Rate { hz: *hz, t0: 0.0, start: a },
            TimeSource::Index => Grid::Rate { hz: 1.0, t0: 0.0, start: a },
            TimeSource::Column { .. } => {
                let t = self.rec.read_times(a, b);
                Grid::Stamps(t.iter().map(|&t| (t - self.t_first) as f64 / 1e9).collect::<Vec<_>>().into())
            }
        }
    }

    /// Brings samples `a..b` into memory with the decoder's parallel reads before a channel of them is read: a cold
    /// file's pages would otherwise fault in one by one (D-perf-03). Each stretch is fetched once for all channels.
    /// Channel `c`'s chunks over samples `a..b`, decoded with those of every other channel read so far: the records
    /// of a block are read once for all of them, where reading each channel from the map read the block again for each
    /// (D-cli-04). The last [`KEPT`] blocks are kept for the rows that run together (each a few blocks from the others).
    /// None for a short read or a channel read in place (not chunked).
    fn held(&self, c: usize, a: usize, b: usize) -> Option<Held> {
        /// Blocks kept: the rows run within four reads of one another.
        const KEPT: usize = 6;
        if b - a < 1 << 16 || !self.rec.chunked(c) {
            return None;
        }
        let ks = chunk_of(a)..chunk_of(b - 1) + 1;
        let mut g = self.blocks.lock().unwrap();
        let found = |g: &Blocks| {
            g.kept.iter().find_map(|(k, chans, held)| {
                (k.start <= ks.start && ks.end <= k.end)
                    .then(|| chans.iter().position(|&x| x == c).map(|i| held[i].clone()))
                    .flatten()
            })
        };
        if let Some(h) = found(&g) {
            return Some(h);
        }
        if !g.seen.contains(&c) {
            g.seen.push(c);
        }
        let chans = g.seen.clone();
        // decode without the lock: while it waits on the pool, rayon can run another of this thread's jobs here, and
        // that job may read too (a lock held across the wait deadlocked the derived channels' build)
        drop(g);
        // two reads at a time: more compete for the disk (a cold 10 GB check, one rule: 12 to 14 s with two, 14 with
        // one, 17 with eight; Dec 13, M1 internal SSD)
        static READS: std::sync::OnceLock<Option<rayon::ThreadPool>> = std::sync::OnceLock::new();
        let pool = READS.get_or_init(|| rayon::ThreadPoolBuilder::new().num_threads(2).build().ok());
        let decode = || self.rec.decode_chunks(&chans, ks.clone());
        let held: Vec<Held> = pool
            .as_ref()
            .map_or_else(decode, |p| p.install(decode))
            .into_iter()
            .map(|cs| Held { first: ks.start, chunks: cs.into_iter().map(|k| Some(Arc::new(k))).collect() })
            .collect();
        let mine = held[chans.iter().position(|&x| x == c).expect("just added")].clone();
        let mut g = self.blocks.lock().unwrap();
        g.kept.push_back((ks, chans, held));
        if g.kept.len() > KEPT {
            g.kept.pop_front();
        }
        Some(mine)
    }

    fn fetch(&self, a: usize, b: usize) {
        const MIN: usize = 1 << 16;
        if b - a < MIN {
            return;
        }
        let mut done = self.fetched.lock().unwrap();
        if done.start <= a && b <= done.end {
            return;
        }
        let step = (b - a).div_ceil(16).max(MIN);
        let parts: Vec<Range<usize>> = (a..b).step_by(step).map(|x| x..(x + step).min(b)).collect();
        self.rec.prefetch(&parts);
        *done = a..b;
    }

    fn read_foreign(&self, f: &Foreign, a: usize, b: usize) -> Series {
        let rec = f.opened.recording();
        let n = rec.info().samples;
        if a >= b || n == 0 {
            return Series::new(Vec::new(), Grid::Stamps(Vec::new().into()));
        }
        let (ta, tb) = (self.rec.time_at(a), self.rec.time_at(b - 1));
        let lo = rec.lower_bound(f.map.inverse(ta).saturating_add(1)).saturating_sub(1);
        let hi = (rec.lower_bound(f.map.inverse(tb).saturating_add(1)) + 1).min(n).max(lo + 1);
        let (scale, offset) = rec.scale_offset(f.channel);
        let v = rec.read(f.channel, lo, hi).to_f64(scale, offset);
        let t: Vec<f64> =
            rec.read_times(lo, hi).iter().map(|&t| (f.map.apply(t) - self.t_first) as f64 / 1e9).collect();
        let mut s = Series::new(v, Grid::Stamps(t.into()));
        s.ch = Some(f.name.clone());
        s
    }

    /// Value labels (`channel`, `text`) → stored number, for `state == 'flight'`.
    /// Value labels by (channel, text): the person's value maps, over the file's own text labels.
    pub fn with_labels(mut self, labels: HashMap<(String, String), f64>) -> Self {
        self.labels.extend(labels);
        self
    }

    /// Warn and alarm limits by (channel, alarm?), for `past_warn` and `past_alarm`.
    pub fn with_limits(mut self, limits: HashMap<(String, bool), (Option<f64>, Option<f64>)>) -> Self {
        self.limits = limits;
        self
    }
}

impl Env for RecEnv<'_> {
    fn series(&self, name: &str) -> Option<Series> {
        self.read(name, 0..self.rec.info().samples)
    }

    fn read(&self, name: &str, r: Range<usize>) -> Option<Series> {
        let info = self.rec.info();
        let (a, b) = (r.start.min(info.samples), r.end.min(info.samples));
        if let Some(f) = self.foreign.get(name) {
            return Some(self.read_foreign(f, a, b));
        }
        let c = *self.idx.get(name)?;
        let (scale, offset) = self.rec.scale_offset(c);
        let v = match self.held(c, a, b) {
            Some(held) => self.rec.read_held(c, a, b, &held),
            None => {
                self.fetch(a, b);
                self.rec.read(c, a, b)
            }
        }
        .to_f64(scale, offset);
        Some(Series::new(v, self.own_grid(a, b)))
    }

    /// With another file's channels about (on that file's times), what the recipe computes is on this recording's
    /// samples: a channel of a faster or later-starting file no longer sets the length (R6c.3, Nov 26).
    fn grid(&self, r: Range<usize>) -> Option<Grid> {
        if self.foreign.is_empty() {
            return None;
        }
        let n = self.rec.info().samples;
        Some(self.own_grid(r.start.min(n), r.end.min(n)))
    }

    fn samples(&self) -> Option<usize> {
        Some(self.rec.info().samples)
    }

    fn hz(&self) -> Option<f64> {
        let info = self.rec.info();
        Some(match (&info.time, info.t_first, info.t_last) {
            (TimeSource::Rate { hz }, ..) => *hz,
            (TimeSource::Column { .. }, Some(a), Some(b)) if b > a && info.samples > 1 => {
                (info.samples - 1) as f64 / (nanos_between(a, b) / 1e9)
            }
            _ => 1.0,
        })
    }

    fn step(&self) -> Option<f64> {
        Some(*self.step.get_or_init(|| {
            let info = self.rec.info();
            let without = match (&info.time, info.t_first, info.t_last) {
                (TimeSource::Column { .. }, Some(a), Some(b))
                    if gaps::may_stretch(info.samples, b.saturating_sub(a), |x, y| self.rec.read_times(x, y)) =>
                {
                    let of = |g: &gaps::GapIndex| g.step_without_gaps(info.samples, b.saturating_sub(a));
                    let known = self.opened.and_then(|o| o.with_gaps(of));
                    known.unwrap_or_else(|| of(&self.rec.gap_index()))
                }
                _ => None,
            };
            without.unwrap_or_else(|| 1.0 / self.hz().filter(|h| *h > 0.0).unwrap_or(1.0))
        }))
    }

    fn label(&self, channel: &str, text: &str) -> Option<f64> {
        self.labels.get(&(channel.to_string(), text.to_string())).copied()
    }

    fn limits(&self, channel: &str, alarm: bool) -> Option<(Option<f64>, Option<f64>)> {
        self.limits.get(&(channel.to_string(), alarm)).copied()
    }
}

#[cfg(feature = "native")]
fn write_f64(w: &mut (impl Write + ?Sized), v: &[f64]) -> std::io::Result<()> {
    w.write_all(bytemuck::cast_slice(v))
}

#[cfg(feature = "native")]
impl Store {
    /// Computes `recipes` over `base` (those whose channels it has) into a recording of their own. The result is cached
    /// by the recording and the recipes, so reopening costs nothing; change a recipe and only its entry is rebuilt.
    pub fn open_derived(&self, base: &Opened, recipes: &[Recipe]) -> Result<Derived> {
        self.open_derived_with(base, recipes, |e| e, &[])
    }

    /// [`Store::open_derived`] where the recipes may also read channels of the tab's other files (`foreign`).
    pub fn open_derived_cross(&self, base: &Opened, recipes: &[Recipe], foreign: &[Foreign]) -> Result<Derived> {
        self.open_derived_with(base, recipes, |e| e.with_foreign(foreign), foreign)
    }

    /// [`Store::open_derived`] with the environment adjusted (value labels and limits for the recipes that use them).
    pub fn open_derived_with<'a>(
        &self,
        base: &'a Opened,
        recipes: &[Recipe],
        env: impl FnOnce(RecEnv<'a>) -> RecEnv<'a>,
        foreign: &[Foreign],
    ) -> Result<Derived> {
        let rec = base.recording();
        let info = rec.info();
        let has: std::collections::HashSet<&str> =
            info.channels.iter().map(|c| c.name.as_str()).chain(foreign.iter().map(|f| f.name.as_str())).collect();
        let (ok, skipped) = recipe::resolve(recipes, &|n| has.contains(n));
        if ok.is_empty() {
            return Ok(Derived { opened: None, names: Vec::new(), skipped });
        }
        let shared = self.expr_env.read().unwrap().clone();
        let digest = shared.digest();
        let env = env(RecEnv::new(rec).with_labels(shared.labels).with_limits(shared.limits));
        let mut h = blake3::Hasher::new();
        h.update(base.fingerprint().as_bytes());
        h.update(&rec.layout_id());
        // other files' channels and where they sit on this timeline are part of what is computed
        for f in foreign {
            h.update(f.name.as_bytes());
            h.update(f.opened.fingerprint().as_bytes());
            h.update(&f.opened.recording().layout_id());
            h.update(&(f.channel as u64).to_le_bytes());
            for &(a, b) in &f.map.knots {
                h.update(&a.to_le_bytes());
                h.update(&b.to_le_bytes());
            }
        }
        for r in &ok {
            h.update(r.key().as_bytes());
            // one that reads a label or a limit, itself or in a recipe it uses, depends on them too
            if r.expr.reads_labels_or_limits() {
                h.update(&digest);
            }
        }
        let key = h.finalize().to_hex()[..32].to_owned();
        let spec = DerivedSpec {
            rows: info.samples,
            time: match &info.time {
                TimeSource::Column { name } => DerivedTime::Column(name.clone()),
                TimeSource::Rate { hz } => DerivedTime::Rate { t0: info.t_first.unwrap_or(0), hz: *hz },
                TimeSource::Index => DerivedTime::Index,
            },
            t_first: info.t_first,
            t_last: info.t_last,
            channels: ok
                .iter()
                .map(|r| DerivedChannel {
                    name: r.recipe.name.clone(),
                    unit: r.recipe.unit.clone(),
                    category: r.recipe.category.clone(),
                })
                .collect(),
        };
        let rows = info.samples;
        let time_column = matches!(spec.time, DerivedTime::Column(_));
        let cached = tlmbench_decode::cache::open_derived(&info.path, self.root(), &key, &spec, |tmp| {
            if time_column {
                write_times(rec, tmp).map_err(|e| e.to_string())?;
            }
            ok.par_iter()
                .enumerate()
                .try_for_each(|(k, r)| write_channel(&env, r, rows, &tmp.join(format!("c{k}.f64"))))
        })?;
        let opened = self.wrap_keyed(Box::new(cached), key)?;
        Ok(Derived { opened: Some(opened), names: ok.iter().map(|r| r.recipe.name.clone()).collect(), skipped })
    }
}

#[cfg(feature = "native")]
fn write_times(rec: &dyn Recording, dir: &Path) -> std::io::Result<()> {
    let mut w = BufWriter::new(File::create(dir.join("t.i64"))?);
    let n = rec.info().samples;
    for a in (0..n).step_by(CHUNK) {
        w.write_all(bytemuck::cast_slice(&rec.read_times(a, (a + CHUNK).min(n))))?;
    }
    w.flush()
}

#[cfg(feature = "native")]
/// Writes `bytes` at `offset`.
fn write_at(f: &File, bytes: &[u8], offset: u64) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::FileExt::write_all_at(f, bytes, offset)
    }
    #[cfg(windows)]
    {
        let (mut done, mut at) = (0, offset);
        while done < bytes.len() {
            let n = std::os::windows::fs::FileExt::seek_write(f, &bytes[done..], at)?;
            done += n;
            at += n as u64;
        }
        Ok(())
    }
}

#[cfg(feature = "native")]
fn write_channel(env: &RecEnv, r: &Resolved, rows: usize, path: &Path) -> std::result::Result<(), String> {
    let name = &r.recipe.name;
    let io = |e: std::io::Error| format!("{name}: {e}");
    let fail = |e: tlmbench_expr::ExprError| format!("{name}: {}", e.msg);
    let flat = |w: &mut dyn Write, x: f64| -> std::result::Result<(), String> {
        let block = vec![x; CHUNK.min(rows.max(1))];
        let mut left = rows;
        while left > 0 {
            let n = left.min(block.len());
            write_f64(w, &block[..n]).map_err(io)?;
            left -= n;
        }
        w.flush().map_err(io)
    };
    if tlmbench_expr::is_stateless(&r.expr) && rows > 0 {
        // every chunk on its own, in parallel, each written where it belongs
        let first = tlmbench_expr::eval_range(&r.expr, env, 0..CHUNK.min(rows)).map_err(fail)?;
        if let Some(x) = first.number() {
            return flat(&mut BufWriter::new(File::create(path).map_err(io)?), x);
        }
        let file = File::create(path).map_err(io)?;
        file.set_len(rows as u64 * 8).map_err(io)?;
        let starts: Vec<usize> = (0..rows).step_by(CHUNK).collect();
        return starts.par_iter().try_for_each(|&a| {
            let v = if a == 0 {
                first.clone()
            } else {
                tlmbench_expr::eval_range(&r.expr, env, a..(a + CHUNK).min(rows)).map_err(fail)?
            };
            let s = v.series().ok_or_else(|| format!("{name}: computed a number where samples were expected"))?;
            if s.len() != (a + CHUNK).min(rows) - a {
                return Err(format!("{name}: computed {} samples for {}", s.len(), (a + CHUNK).min(rows) - a));
            }
            write_at(&file, bytemuck::cast_slice(&s.v), a as u64 * 8).map_err(io)
        });
    }
    if let Some(warm) = tlmbench_expr::warm_rows(&r.expr).filter(|_| rows > CHUNK) {
        // only windows of samples carry over: every chunk on its own from a replay of the samples before it, in
        // parallel; a chunk whose window reaches back past the replay (gaps) sends the whole recipe the sequential way
        let file = File::create(path).map_err(io)?;
        file.set_len(rows as u64 * 8).map_err(io)?;
        let starts: Vec<usize> = (0..rows).step_by(CHUNK).collect();
        let done = starts.par_iter().try_fold(
            || true,
            |ok, &a| -> std::result::Result<bool, String> {
                let end = (a + CHUNK).min(rows);
                let Some(v) = tlmbench_expr::eval_warm(&r.expr, env, a..end, warm).map_err(fail)? else {
                    return Ok(false);
                };
                let s = v.series().ok_or_else(|| format!("{name}: computed a number where samples were expected"))?;
                if s.len() != end - a {
                    return Err(format!("{name}: computed {} samples for {}", s.len(), end - a));
                }
                write_at(&file, bytemuck::cast_slice(&s.v), a as u64 * 8).map_err(io)?;
                Ok(ok)
            },
        );
        let ok = done.try_reduce(|| true, |x, y| Ok(x && y))?;
        if ok {
            return Ok(());
        }
    }
    let mut w = BufWriter::new(File::create(path).map_err(io)?);
    let mut wrote = 0usize;
    let mut failed = None;
    let number = tlmbench_expr::run(&r.expr, env, CHUNK, &mut |_, s| {
        if failed.is_none() {
            failed = write_f64(&mut w, &s.v).err();
            wrote += s.len();
        }
    })
    .map_err(fail)?;
    if let Some(e) = failed {
        return Err(io(e));
    }
    // a one-number recipe is a flat line
    if let Some(x) = number {
        flat(&mut w, x)
    } else if wrote != rows {
        Err(format!("{name}: computed {wrote} samples for {rows}"))
    } else {
        w.flush().map_err(io)
    }
}

#[cfg(feature = "native")]
impl Store {
    /// `base` and its derived channels (from [`Store::open_derived`]) as one recording: the recording's channels, then
    /// the derived ones. Each part keeps its own pyramid, so nothing is rebuilt; build the joined one with
    /// [`Opened::build`] (it builds whichever part isn't built).
    pub fn join(&self, base: Arc<Opened>, derived: Arc<Opened>) -> Result<Opened> {
        let (b, d) = (base.recording().info(), derived.recording().info());
        if b.samples != d.samples {
            return Err(crate::Error::Invalid(format!(
                "{} has {} samples but its derived channels {}",
                b.path.display(),
                b.samples,
                d.samples
            )));
        }
        let fingerprint = derived.fingerprint().to_owned();
        let rec = Box::new(Joined::new(base.clone(), derived.clone()));
        let mut joined = self.wrap_keyed(rec, fingerprint)?;
        joined.joined = Some((base, derived));
        joined.compose();
        Ok(joined)
    }
}

impl Opened {
    /// The frequency content of `channel` over `t0..t1` (the Spectrum view): a window of up to `max_points` samples
    /// (a power of two) centred in the span, taken at the recording's sample rate, holding the last sample where
    /// times are irregular. `None` when the span holds fewer than 16 samples or the window is mostly missing.
    pub fn spectrum(
        &self,
        channel: usize,
        t0: tlmbench_core::Timestamp,
        t1: tlmbench_core::Timestamp,
        max_points: usize,
    ) -> Option<tlmbench_expr::Spectrum> {
        let rec = self.recording();
        let info = rec.info();
        let (first, last) = (info.t_first?, info.t_last?);
        let rate = RecEnv::new(rec).hz()?;
        let span = nanos_between(t0, t1);
        let available = (span / 1e9 * rate).floor();
        let n = tlmbench_expr::fft::points(
            if available.is_finite() && available > 0.0 { available as usize } else { 0 },
            max_points,
        )?;
        let start = t0 as f64 + (span - n as f64 / rate * 1e9) / 2.0;
        let idx: Vec<Option<usize>> = (0..n)
            .map(|i| {
                let t = (start + i as f64 / rate * 1e9).round() as tlmbench_core::Timestamp;
                (first..=last).contains(&t).then(|| rec.lower_bound(t.saturating_add(1)).clamp(1, info.samples) - 1)
            })
            .collect();
        let (lo, hi) = idx.iter().flatten().fold((usize::MAX, 0), |(l, h), &i| (l.min(i), h.max(i)));
        if lo > hi {
            return None;
        }
        let (scale, offset) = rec.scale_offset(channel);
        let v = rec.read(channel, lo, hi + 1).to_f64(scale, offset);
        let x: Vec<f64> = idx.iter().map(|i| i.map_or(f64::NAN, |i| v[i - lo])).collect();
        tlmbench_expr::spectrum(&x, rate)
    }

    /// How the frequencies of `channel` change over the time view `span` (the Spectrogram view; see
    /// [`spectrogram`](tlmbench_expr::spectrogram::spectrogram)), at the recording's sample rate without its long gaps.
    /// `own` says what a time of the view is on this recording's clock; the samples `mask` leaves out are missing.
    pub fn spectrogram(
        &self,
        channel: usize,
        span: (tlmbench_core::Timestamp, tlmbench_core::Timestamp),
        own: impl Fn(tlmbench_core::Timestamp) -> tlmbench_core::Timestamp,
        ask: &tlmbench_expr::spectrogram::Ask,
        mask: &Mask,
    ) -> Option<tlmbench_expr::spectrogram::Spectrogram> {
        let rec = self.recording();
        let info = rec.info();
        if channel >= info.channels.len() {
            return None;
        }
        // a recording whose gaps aren't known yet isn't scanned for them at each ask: a few places of it tell
        let step = match self.with_gaps(|_| ()) {
            Some(()) => RecEnv::of(self).step()?,
            None => {
                let few = match (&info.time, info.t_first, info.t_last) {
                    (TimeSource::Column { .. }, Some(a), Some(b))
                        if gaps::may_stretch(info.samples, b.saturating_sub(a), |x, y| rec.read_times(x, y)) =>
                    {
                        gaps::step_from_a_few(info.samples, |x, y| rec.read_times(x, y))
                    }
                    _ => None,
                };
                few.unwrap_or_else(|| 1.0 / RecEnv::of(self).hz().filter(|h| *h > 0.0).unwrap_or(1.0))
            }
        };
        tlmbench_expr::spectrogram::spectrogram(&ChannelOf(rec, channel, mask), step, span, own, ask)
    }
}

/// One channel of a recording without the samples a mask leaves out, as a spectrogram reads it.
struct ChannelOf<'a>(&'a dyn Recording, usize, &'a Mask);

impl tlmbench_expr::spectrogram::Source for ChannelOf<'_> {
    fn lower_bound(&self, t: tlmbench_core::Timestamp) -> usize {
        self.0.lower_bound(t)
    }
    fn times(&self, a: usize, b: usize) -> Vec<tlmbench_core::Timestamp> {
        self.0.read_times(a, b)
    }
    fn values(&self, a: usize, b: usize) -> Option<Vec<f64>> {
        let (scale, offset) = self.0.scale_offset(self.1);
        let mut v = self.0.read(self.1, a, b).to_f64(scale, offset);
        if !self.2.is_empty() {
            (a..b).zip(&mut v).filter(|(i, _)| self.2.hides(*i)).for_each(|(_, v)| *v = f64::NAN);
        }
        Some(v)
    }
}
