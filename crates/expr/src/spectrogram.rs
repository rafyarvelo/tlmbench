//! The Spectrogram view: how a channel's frequencies change over the time view. The view is cut into columns, each the
//! amplitude spectrum of the samples around its time, so a tone that comes, goes or moves shows when it did.

use std::f64::consts::TAU;

use serde::Deserialize;
use tlmbench_core::Timestamp;
use tlmbench_core::time::nanos_between;

use crate::fft::{MAX_POINTS, MIN_POINTS, Spectrum, fft, hann, points, spectrum};

/// The most columns and rows of a reply, whatever is asked for.
pub const MAX_COLS: usize = 1024;
pub const MAX_ROWS: usize = 1024;
/// The longest window chosen for a view when none is asked for.
pub const AUTO_MAX: usize = 4096;
/// About how many samples one reply transforms: a longer view reads evenly spread windows and says how much that is.
pub const MAX_READ: usize = 1 << 22;
/// A window finds no sample further than this many sample intervals from one: a gap in time isn't drawn over.
const GAP: f64 = 4.0;
/// A stretch this many times denser than the rate the view is read at isn't even read.
const DENSE: usize = 4;
/// Windows longer than this are made shorter, when none is asked for, before a view gets too few columns.
const AUTO_COLS: usize = 256;
/// A window is left blank when it takes under this much of its samples, or finds a new sample for under this much of its
/// places: what it would show is the thinning out, or the repeats, of a stretch sampled at another rate.
const ENOUGH: f64 = 0.7;
/// An amplitude under this part of the largest value in its window is the arithmetic's rounding, not the signal's: 0.
const ROUNDING: f64 = 1e-13;

/// A recording's samples of one channel, as whoever holds them reads them.
pub trait Source {
    /// Index of the first sample at or after `t`.
    fn lower_bound(&self, t: Timestamp) -> usize;
    /// Times of samples `a..b`.
    fn times(&self, a: usize, b: usize) -> Vec<Timestamp>;
    /// Shown values of samples `a..b` (NaN is missing); `None` when they aren't all held (an export's raw windows).
    fn values(&self, a: usize, b: usize) -> Option<Vec<f64>>;
}

/// What a page asks of a spectrogram beside its channel and time view.
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Ask {
    /// The plot's size in pixels: no more columns and rows are made than it can show.
    pub cols: usize,
    pub rows: usize,
    /// Samples in each window (a power of two; the largest in it is used). Automatic when left out.
    #[serde(default)]
    pub window: Option<usize>,
    /// The frequencies to show, in Hz; all of them when left out.
    #[serde(default)]
    pub hz: Option<(f64, f64)>,
}

/// Amplitudes over time and frequency.
#[derive(Clone, Debug, PartialEq)]
pub struct Spectrogram {
    /// Equal parts of the time view.
    pub cols: usize,
    /// Equal parts of `hz`.
    pub rows: usize,
    /// Samples in each window.
    pub window: usize,
    /// Samples a second the windows are read at.
    pub rate: f64,
    /// The lowest row's lower edge and the highest one's upper edge. A row's frequencies are the ones of its bins, each
    /// `rate / window` wide and centred on its frequency, so the first edge is a little under zero.
    pub hz: (f64, f64),
    /// How much of the view the windows read: 1 is every sample.
    pub read: f64,
    /// Time, frequency and amplitude of the strongest cell above DC; none where nothing changes.
    pub peak: Option<(Timestamp, f64, f64)>,
    /// How much of the view is blank because its samples come at another rate than the rest, or at none.
    pub uneven: f64,
    /// Whether some of it is blank because its samples aren't held (an export with the raw samples left out).
    pub absent: bool,
    /// Column after column, lowest frequency first: the strongest amplitude in each cell (a sine of amplitude A shows
    /// as about A), NaN where there are no samples to say.
    pub amp: Vec<f32>,
}

/// Samples in a window when none is asked for: longer views get longer windows, so that both directions stay readable.
fn auto_window(total: usize) -> usize {
    (4.0 * (total as f64).sqrt()).clamp(MIN_POINTS as f64, AUTO_MAX as f64) as usize
}

/// How a channel's values come in a stretch of its recording.
struct Pace {
    /// Nanoseconds from one value to the next.
    step: f64,
    /// Samples to a value: over 1 for a channel logged less often than the recording's others.
    each: f64,
}

/// The pace samples `a..b` come at for most of their time, from a few places through them: gaps, lost samples and a stretch
/// at another rate don't change it, and samples stamped many at a time count one by one. `None` without enough values to
/// say.
fn pace(src: &impl Source, a: usize, b: usize) -> Option<Pace> {
    const PLACES: usize = 64;
    let (first, last) = (src.times(a, a + 1)[0], src.times(b - 1, b)[0]);
    // by time, so that a short burst with most of the samples is no more than that; places in one gap are one
    let span = i128::from(last) - i128::from(first);
    let mut from: Vec<usize> = (0..PLACES)
        .map(|k| src.lower_bound((i128::from(first) + span * k as i128 / PLACES as i128) as Timestamp).max(a))
        .collect();
    from.dedup();
    // a place is long enough for a few values of a channel that has one in many samples, or a few stamps
    let mut long = 64;
    let mut places: Vec<(usize, Vec<Timestamp>)>;
    loop {
        places = from
            .iter()
            .map(|&x| (x, (x + long + 1).min(b)))
            .map(|(x, y)| (y - x, read_values(src, x, y).unwrap_or_else(|| src.times(x, y))))
            .collect();
        let told = |t: &[Timestamp]| t.iter().zip(t.iter().skip(1)).filter(|(a, b)| a < b).count() >= 3;
        if long >= 1 << 12 || long >= b - a || 2 * places.iter().filter(|(_, t)| told(t)).count() > places.len() {
            break;
        }
        long *= 8;
    }
    let steps: Vec<f64> =
        places.iter().flat_map(|(_, t)| t.windows(2)).map(|w| nanos_between(w[0], w[1])).filter(|d| *d > 0.0).collect();
    let usual = middle(steps.clone())?;
    let near: Vec<f64> = steps.into_iter().filter(|d| (0.5..=1.5).contains(&(d / usual))).collect();
    let near_step = near.iter().sum::<f64>() / near.len() as f64;
    // the mean of each place from a stamp's first value to another's first: right for values that share stamps
    let means: Vec<f64> = places
        .iter()
        .filter_map(|(_, t)| {
            let last = t.partition_point(|x| Some(x) < t.last());
            (last > 0).then(|| nanos_between(t[0], t[last]) / last as f64)
        })
        .collect();
    let local = middle(means.clone())?;
    let alike: Vec<f64> = means.into_iter().filter(|m| (m / local - 1.0).abs() < 0.05).collect();
    let local = alike.iter().sum::<f64>() / alike.len() as f64;
    let shared = local < 0.95 * near_step;
    let step = if shared { local } else { near_step };
    let each = middle(places.iter().filter(|(_, t)| !t.is_empty()).map(|(n, t)| *n as f64 / t.len() as f64).collect())?;
    // the mean of them all knows it to the last digit, unless a gap moved it; only stamps that are exact say it better
    let mean = nanos_between(first, last) / (src.lower_bound(last) - src.lower_bound(first)) as f64;
    let rough = shared || near.iter().any(|d| (d / step - 1.0).abs() > 0.01);
    let close = (mean / step - 1.0).abs() < if shared { 0.05 } else { 0.005 };
    Some(Pace { step: if rough && close { mean } else { step }, each })
}

/// The median, the lower of two.
fn middle(mut v: Vec<f64>) -> Option<f64> {
    let mid = v.len().saturating_sub(1) / 2;
    (!v.is_empty()).then(|| *v.select_nth_unstable_by(mid, f64::total_cmp).1)
}

/// Times of the samples `a..b` that have a value; `None` when they aren't all held.
fn read_values(src: &impl Source, a: usize, b: usize) -> Option<Vec<Timestamp>> {
    let v = src.values(a, b)?;
    Some(src.times(a, b).into_iter().zip(v).filter(|(_, v)| v.is_finite()).map(|(t, _)| t).collect())
}

/// The spectrogram of `src` over the time view `t0..t1`, read at the pace its values come there (`usual` seconds apart
/// where the view has too few to say). `own` says what a time of the view is on the recording's clock. `None` for a view
/// under [`MIN_POINTS`] values.
pub fn spectrogram(
    src: &impl Source,
    usual: f64,
    (t0, t1): (Timestamp, Timestamp),
    own: impl Fn(Timestamp) -> Timestamp,
    ask: &Ask,
) -> Option<Spectrogram> {
    let (a, b) = (src.lower_bound(own(t0)), src.lower_bound(own(t1)));
    let told = if b.saturating_sub(a) >= MIN_POINTS { pace(src, a, b) } else { None };
    let Pace { step: step_ns, each: samples } = told.unwrap_or(Pace { step: usual * 1e9, each: 1.0 });
    let total = nanos_between(own(t0), own(t1)) / step_ns;
    if !total.is_finite() || total <= 0.0 {
        return None;
    }
    let total = total as usize;
    // what a window may read, so that the whole stays within reason
    let fit = |n: usize| (MAX_READ as f64 / (n as f64 * samples.max(4.0) / 4.0)) as usize;
    let mut n = points(total, ask.window.unwrap_or_else(|| auto_window(total)).clamp(MIN_POINTS, MAX_POINTS))?;
    while ask.window.is_none() && n > 64 && fit(n) < AUTO_COLS {
        n /= 2;
    }
    // columns closer than an eighth of a window show nothing more
    let cols = ask.cols.clamp(1, MAX_COLS).min(total.div_ceil(n / 8)).min(fit(n)).max(1);
    let a_col = total as f64 / cols as f64;
    // windows half over each other miss nothing; a view too long for that reads fewer
    let want = (a_col / (n / 2) as f64).ceil().max(1.0) as usize;
    let each = want.min((fit(n) / cols).max(1));
    let read = if each == want { 1.0 } else { ((each * n) as f64 / a_col).min(1.0) };

    let rate = 1e9 / step_ns;
    let df = rate / n as f64;
    let bin = |hz: f64| ((hz / df).round().max(0.0) as usize).min(n / 2);
    let (b0, b1) = match ask.hz {
        Some((lo, hi)) if hi > lo => (bin(lo), bin(hi)),
        _ => (0, n / 2),
    };
    let bins = b1 - b0 + 1;
    let a_row = bins.div_ceil(ask.rows.clamp(1, MAX_ROWS));
    let rows = bins.div_ceil(a_row);

    let weights = hann(n);
    let whole: f64 = weights.iter().sum();
    let (mut re, mut im) = (vec![0.0; n], vec![0.0; n]);
    let mut amp = vec![f32::NAN; cols * rows];
    let mut peak: Option<(Timestamp, f64, f64)> = None;
    let span = i128::from(t1) - i128::from(t0);
    let (mut uneven, mut absent) = (0usize, false);
    for j in 0..cols {
        let mut left = false;
        let out = &mut amp[j * rows..(j + 1) * rows];
        for m in 0..each {
            let parts = (2 * cols * each) as i128;
            let at = (i128::from(t0) + span * (2 * (j * each + m) + 1) as i128 / parts) as Timestamp;
            match fill(src, own(at), step_ns, samples, &mut re) {
                Filled::Yes => {}
                Filled::Uneven => {
                    left = true;
                    continue;
                }
                Filled::Absent => {
                    absent = true;
                    continue;
                }
            }
            // what is there, and how much of the window's weight it has
            let (mut held, mut sum, mut largest) = (0.0, 0.0, 0.0f64);
            for (x, w) in re.iter().zip(&weights) {
                if x.is_finite() {
                    held += w;
                    sum += w * x;
                    largest = largest.max(x.abs());
                }
            }
            if held < whole * 0.5 {
                continue;
            }
            let mean = sum / held;
            for (x, w) in re.iter_mut().zip(&weights) {
                *x = if x.is_finite() { (*x - mean) * w } else { 0.0 };
            }
            im.fill(0.0);
            fft(&mut re, &mut im);
            for (r, cell) in out.iter_mut().enumerate() {
                let from = b0 + r * a_row;
                for k in from..(from + a_row).min(b1 + 1) {
                    // the other half of the spectrum is this one's mirror, but for the two ends
                    let a = re[k].hypot(im[k]) * if k > 0 && k < n / 2 { 2.0 } else { 1.0 } / held;
                    let a = if a > largest * ROUNDING { a } else { 0.0 };
                    // (`max` takes the other when one is NaN, as a cell is before its first)
                    *cell = cell.max(a as f32);
                    if k > 0 && a > peak.map_or(0.0, |p| p.2) {
                        peak = Some((at, k as f64 * df, a));
                    }
                }
            }
        }
        uneven += usize::from(left && amp[j * rows].is_nan());
    }
    let uneven = uneven as f64 / cols as f64;
    let hz = ((b0 as f64 - 0.5) * df, ((b0 + rows * a_row) as f64 - 0.5) * df);
    Some(Spectrogram { cols, rows, window: n, rate, hz, read, peak, uneven, absent, amp })
}

/// The Spectrum view: the frequency content of `src` over the time view `t0..t1` (on the recording's clock), from a window
/// of up to `max_points` samples (a power of two) in its middle, read as a spectrogram's are, at the pace the values come
/// there. `None` when the view holds fewer than [`MIN_POINTS`] or the window is mostly missing.
pub fn spectrum_of(
    src: &impl Source,
    usual: f64,
    (t0, t1): (Timestamp, Timestamp),
    max_points: usize,
) -> Option<Spectrum> {
    let span = nanos_between(t0, t1);
    let mid = ((i128::from(t0) + i128::from(t1)) / 2) as Timestamp;
    let (mut from, mut to, mut step_ns, mut each, mut n) = (t0, t1, usual * 1e9, 1.0, 0);
    // the pace of the view says how long the window is, then the window's own is what counts
    for _ in 0..2 {
        let (a, b) = (src.lower_bound(from), src.lower_bound(to));
        if let Some(p) = (b.saturating_sub(a) >= MIN_POINTS).then(|| pace(src, a, b)).flatten() {
            (step_ns, each) = (p.step, p.each);
        }
        let held = span / step_ns;
        n = points(if held.is_finite() && held > 0.0 { held as usize } else { 0 }, max_points)?;
        let half = (n as f64 * step_ns / 2.0) as Timestamp;
        (from, to) = (mid.saturating_sub(half), mid.saturating_add(half));
    }
    let mut x = vec![0.0; n];
    match fill(src, mid, step_ns, each, &mut x) {
        Filled::Absent => None,
        // (one that isn't even is shown for what it is: there is only this one)
        Filled::Yes | Filled::Uneven => spectrum(&x, 1e9 / step_ns),
    }
}

/// What became of a window.
enum Filled {
    Yes,
    /// Its samples don't come at the pace it is read at.
    Uneven,
    /// They aren't held.
    Absent,
}

/// Fills `x` with the values around `mid`, one every `step_ns` (`each` samples to a value): the nearest to each time, NaN
/// where none is near.
fn fill(src: &impl Source, mid: Timestamp, step_ns: f64, each: f64, x: &mut [f64]) -> Filled {
    x.fill(f64::NAN);
    let long = (x.len() as f64 * step_ns).round() as Timestamp;
    let start = mid.saturating_sub(long / 2);
    let margin = (GAP * step_ns) as Timestamp;
    let mut lo = src.lower_bound(start.saturating_sub(margin));
    let hi = src.lower_bound(start.saturating_add(long).saturating_add(margin));
    let most = (DENSE as f64 * (x.len() + 2 * GAP as usize) as f64 * each) as usize;
    // samples stamped many at a time are spread from each stamp on: the stamp before has some that are due in the window
    if let [a, b] = src.times(lo.saturating_sub(2), lo)[..]
        && a == b
    {
        lo = src.lower_bound(a);
    }
    if lo >= hi {
        return Filled::Yes;
    }
    if hi - lo > most {
        return Filled::Uneven;
    }
    let t = src.times(lo, hi);
    let Some(v) = src.values(lo, hi) else { return Filled::Absent };
    let (t, v): (Vec<Timestamp>, Vec<f64>) = t.into_iter().zip(v).filter(|(_, v)| v.is_finite()).unzip();
    if t.is_empty() {
        return Filled::Yes;
    }
    let t = spread(&t, start, step_ns);
    // the places asked for are moved onto the samples' own, by half a step at most: halfway between two samples, a
    // rounding would take one twice and leave the next out. It is where the samples about the middle are between two
    // places, on the circle that a step is
    let near = t.partition_point(|t| *t < nanos_between(start, mid));
    let (sin, cos) = t[near.saturating_sub(32)..(near + 32).min(t.len())]
        .iter()
        .map(|t| (TAU * (t / step_ns).fract()).sin_cos())
        .fold((0.0, 0.0), |a, b| (a.0 + b.0, a.1 + b.1));
    let shift = f64::atan2(sin, cos) / TAU * step_ns;
    let away = |k: usize, at: f64| (t[k] - shift - at).abs();
    let (mut k, mut last) = (0, None);
    let (mut places, mut taken) = (0usize, 0usize);
    for (i, x) in x.iter_mut().enumerate() {
        let at = i as f64 * step_ns;
        while k + 1 < t.len() && away(k + 1, at) <= away(k, at) {
            k += 1;
        }
        if away(k, at) <= GAP * step_ns {
            *x = v[k];
            places += 1;
            taken += usize::from(last != Some(k));
            last = Some(k);
        }
    }
    let end = long as f64 - step_ns / 2.0;
    let there = t.iter().filter(|t| (-step_ns / 2.0..end).contains(&(**t - shift))).count();
    // (one that is mostly in a gap is blank for that)
    let thin = (taken as f64) < ENOUGH * there.max(places) as f64;
    if thin && 2 * places >= x.len() { Filled::Uneven } else { Filled::Yes }
}

/// The times `t` in nanoseconds after `start`, those that share a stamp spread evenly from it on, `step_ns` apart or closer
/// where the next stamp comes sooner.
fn spread(t: &[Timestamp], start: Timestamp, step_ns: f64) -> Vec<f64> {
    let mut out = Vec::with_capacity(t.len());
    for run in t.chunk_by(|a, b| a == b) {
        let at = nanos_between(start, run[0]);
        let next = t.get(out.len() + run.len()).map_or(f64::INFINITY, |n| nanos_between(run[0], *n));
        let apart = step_ns.min(next / (run.len() as f64 - 0.5));
        out.extend((0..run.len()).map(|k| at + k as f64 * apart));
    }
    out
}

/// A reply's header in bytes (see [`encode`]).
pub const HEADER: usize = 104;

/// The reply a page reads: `TLMG`, then little-endian columns, rows, window, whether there is a peak and whether
/// samples that aren't held left some blank (u32 each), the view's two times (i64), the rate, the two frequencies and how much was read (f64), the peak's
/// time (i64), frequency and amplitude (f64), how much is blank as unevenly sampled (f64), and the amplitudes (f32). A view too short for one has
/// no columns.
pub fn encode(s: Option<&Spectrogram>, (t0, t1): (Timestamp, Timestamp)) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + s.map_or(0, |s| 4 * s.amp.len()));
    out.extend(b"TLMG");
    let (cols, rows, window) = s.map_or((0, 0, 0), |s| (s.cols, s.rows, s.window));
    let peak = s.and_then(|s| s.peak);
    for v in [cols, rows, window, usize::from(peak.is_some()), usize::from(s.is_some_and(|s| s.absent))] {
        out.extend((v as u32).to_le_bytes());
    }
    for t in [t0, t1] {
        out.extend(t.to_le_bytes());
    }
    for v in s.map_or([0.0; 4], |s| [s.rate, s.hz.0, s.hz.1, s.read]) {
        out.extend(v.to_le_bytes());
    }
    let (t, hz, a) = peak.unwrap_or_default();
    out.extend(t.to_le_bytes());
    for v in [hz, a, s.map_or(0.0, |s| s.uneven)] {
        out.extend(v.to_le_bytes());
    }
    for a in s.map_or(&[][..], |s| &s.amp) {
        out.extend(a.to_le_bytes());
    }
    out
}
