//! The Spectrogram view: how a channel's frequencies change over the time view. The view is cut into columns, each the
//! amplitude spectrum of the samples around its time, so a tone that comes, goes or moves shows when it did.

use serde::Deserialize;
use tlmbench_core::Timestamp;
use tlmbench_core::time::nanos_between;

use crate::fft::{MAX_POINTS, MIN_POINTS, fft, hann, points};

/// The most columns and rows of a reply, whatever is asked for.
pub const MAX_COLS: usize = 1024;
pub const MAX_ROWS: usize = 1024;
/// The longest window chosen for a view when none is asked for.
pub const AUTO_MAX: usize = 4096;
/// About how many samples one reply transforms: a longer view reads evenly spread windows and says how much that is.
pub const MAX_READ: usize = 1 << 22;
/// A window finds no sample further than this many sample intervals from one: a gap in time isn't drawn over.
const GAP: f64 = 4.0;
/// A stretch sampled this many times faster than the recording as a whole is left blank rather than thinned out.
const DENSE: usize = 64;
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
    /// Column after column, lowest frequency first: the strongest amplitude in each cell (a sine of amplitude A shows
    /// as about A), NaN where there are no samples to say.
    pub amp: Vec<f32>,
}

/// Samples in a window when none is asked for: longer views get longer windows, so that both directions stay readable.
fn auto_window(total: usize) -> usize {
    (4.0 * (total as f64).sqrt()).clamp(MIN_POINTS as f64, AUTO_MAX as f64) as usize
}

/// The spectrogram of `src`, whose samples come `step` seconds apart, over the time view `t0..t1`. `own` says what a time
/// of the view is on the recording's clock. `None` for a view under [`MIN_POINTS`] samples.
pub fn spectrogram(
    src: &impl Source,
    step: f64,
    (t0, t1): (Timestamp, Timestamp),
    own: impl Fn(Timestamp) -> Timestamp,
    ask: &Ask,
) -> Option<Spectrogram> {
    let step_ns = step * 1e9;
    let total = nanos_between(own(t0), own(t1)) / step_ns;
    if !total.is_finite() || total <= 0.0 {
        return None;
    }
    let total = total as usize;
    let n = points(total, ask.window.unwrap_or_else(|| auto_window(total)).clamp(MIN_POINTS, MAX_POINTS))?;
    // columns closer than an eighth of a window show nothing more
    let cols = ask.cols.clamp(1, MAX_COLS).min(total.div_ceil(n / 8)).max(1);
    let a_col = total as f64 / cols as f64;
    // windows half over each other miss nothing; a view too long for that reads fewer
    let want = (a_col / (n / 2) as f64).ceil().max(1.0) as usize;
    let each = want.min((MAX_READ / (cols * n)).max(1));
    let read = if each == want { 1.0 } else { ((each * n) as f64 / a_col).min(1.0) };

    let rate = 1.0 / step;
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
    for j in 0..cols {
        let out = &mut amp[j * rows..(j + 1) * rows];
        for m in 0..each {
            let parts = (2 * cols * each) as i128;
            let at = (i128::from(t0) + span * (2 * (j * each + m) + 1) as i128 / parts) as Timestamp;
            if !fill(src, own(at), step_ns, &mut re) {
                continue;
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
    }
    let hz = ((b0 as f64 - 0.5) * df, ((b0 + rows * a_row) as f64 - 0.5) * df);
    Some(Spectrogram { cols, rows, window: n, rate, hz, read, peak, amp })
}

/// Fills `x` with the samples around `mid`, one every `step_ns`: the nearest to each time, NaN where none is near. False
/// when the window can't be read: samples that aren't held, or far too many of them.
fn fill(src: &impl Source, mid: Timestamp, step_ns: f64, x: &mut [f64]) -> bool {
    x.fill(f64::NAN);
    let long = (x.len() as f64 * step_ns).round() as Timestamp;
    let start = mid.saturating_sub(long / 2);
    let margin = (GAP * step_ns) as Timestamp;
    let lo = src.lower_bound(start.saturating_sub(margin));
    let hi = src.lower_bound(start.saturating_add(long).saturating_add(margin));
    if lo >= hi {
        return true;
    }
    if hi - lo > DENSE * x.len() {
        return false;
    }
    let (t, Some(v)) = (src.times(lo, hi), src.values(lo, hi)) else { return false };
    // the places asked for are moved onto the samples' own, by half a step at most: halfway between two samples, a
    // rounding would take one twice and leave the next out
    let near = t.partition_point(|&t| t < mid).min(t.len() - 1);
    let off = nanos_between(start, t[near]) / step_ns;
    let shift = (off - off.round()) * step_ns;
    let away = |k: usize, at: f64| (nanos_between(start, t[k]) - shift - at).abs();
    let mut k = 0;
    for (i, x) in x.iter_mut().enumerate() {
        let at = i as f64 * step_ns;
        while k + 1 < t.len() && away(k + 1, at) <= away(k, at) {
            k += 1;
        }
        if away(k, at) <= GAP * step_ns {
            *x = v[k];
        }
    }
    true
}

/// A reply's header in bytes (see [`encode`]).
pub const HEADER: usize = 104;

/// The reply a page reads: `TLMG`, then little-endian columns, rows, window and whether there is a peak (u32 each), 4
/// bytes of nothing, the view's two times (i64), the rate, the two frequencies and how much was read (f64), the peak's
/// time (i64), frequency and amplitude (f64), 8 bytes of nothing, and the amplitudes (f32). A view too short for one has
/// no columns.
pub fn encode(s: Option<&Spectrogram>, (t0, t1): (Timestamp, Timestamp)) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + s.map_or(0, |s| 4 * s.amp.len()));
    out.extend(b"TLMG");
    let (cols, rows, window) = s.map_or((0, 0, 0), |s| (s.cols, s.rows, s.window));
    let peak = s.and_then(|s| s.peak);
    for v in [cols, rows, window, usize::from(peak.is_some()), 0] {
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
    for v in [hz, a, 0.0] {
        out.extend(v.to_le_bytes());
    }
    for a in s.map_or(&[][..], |s| &s.amp) {
        out.extend(a.to_le_bytes());
    }
    out
}
