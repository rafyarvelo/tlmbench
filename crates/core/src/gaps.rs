//! The gap index: time jumps between consecutive samples, so lines break across dropouts instead of drawing
//! straight through them.
//!
//! A jump is a gap when it exceeds N × the median sample interval, where N is a per-channel setting (default 4,
//! at least [`MIN_FACTOR`]). The index keeps every jump over [`MIN_FACTOR`] × the median, so changing N needs no
//! rebuild: [`GapIndex::breaks`] filters it. Channels of one recording share their times, so one index serves
//! them all. Fixed-rate times have no jumps.

use bytemuck::{Pod, Zeroable};
use rayon::prelude::*;

use crate::Times;

/// The smallest gap factor N a channel can use.
pub const MIN_FACTOR: f64 = 2.0;
/// The default gap factor N.
pub const DEFAULT_FACTOR: f64 = 4.0;
/// The median is taken over at most this many intervals, spread evenly through the file.
const MEDIAN_SAMPLE: usize = 1 << 20;
/// A growing recording keeps its median once it had this many samples to take it from.
const MEDIAN_MIN: usize = 1024;

/// A jump over this many times the median is a long gap: [`GapIndex::step_without_gaps`] leaves it out.
const LONG_FACTOR: f64 = 10.0;
/// Where more than one interval in this many is long, that is how the file is sampled (in bursts), not its gaps.
const RARE: usize = 10;
/// How much the long gaps must stretch the mean spacing for it to be taken without them.
const STRETCH: f64 = 1.1;

/// The intervals between the samples at a few places through a file of `n`, in order of time: at most 64 at each of 64
/// places, read with `read` (the times of samples `a..b`). Cheap however long the file is.
fn a_few_steps(n: usize, mut read: impl FnMut(usize, usize) -> Vec<i64>) -> Vec<i64> {
    /// Places looked at, and the intervals read at each.
    const PLACES: usize = 64;
    const EACH: usize = 64;
    let last = n.saturating_sub(1);
    let mut steps: Vec<i64> = Vec::new();
    let mut from = 0;
    for k in 0..PLACES {
        let a = ((k as u128 * last as u128 / PLACES as u128) as usize).max(from);
        let b = (a + EACH).min(last);
        if a < b {
            steps.extend(read(a, b + 1).windows(2).map(|w| w[1].saturating_sub(w[0])));
            from = b;
        }
    }
    steps
}

/// The median of the intervals over 0.
fn middle(steps: &[i64]) -> Option<f64> {
    let mut over: Vec<i64> = steps.iter().copied().filter(|&d| d > 0).collect();
    let mid = over.len() / 2;
    (!over.is_empty()).then(|| *over.select_nth_unstable(mid).1 as f64)
}

/// Whether long gaps may stretch the mean spacing of `n` samples over `span_ns`: it is well over the median of a few
/// thousand intervals read through the file with `read` (the times of samples `a..b`). Cheap, so a file with even times
/// is not scanned for its gaps.
pub fn may_stretch(n: usize, span_ns: i64, read: impl FnMut(usize, usize) -> Vec<i64>) -> bool {
    n >= 3 && middle(&a_few_steps(n, read)).is_some_and(|m| span_ns as f64 / (n - 1) as f64 > m * STRETCH)
}

/// The spacing in seconds of `n` samples over `span_ns` that come at an even rate but for gaps of any length, from a few
/// thousand intervals (`read` gives the times of samples `a..b`): what puts each sample on a grid of its own, where the mean
/// would drift from it by a sample for every one the gaps lost. None when the samples don't come evenly.
pub fn even_step(n: usize, span_ns: i64, read: impl FnMut(usize, usize) -> Vec<i64>) -> Option<f64> {
    let steps = a_few_steps(n, read);
    let middle = middle(&steps)?;
    let near: Vec<f64> = steps.iter().map(|&d| d as f64).filter(|d| (0.5..=1.5).contains(&(d / middle))).collect();
    if (steps.len() - near.len()) * RARE > steps.len() {
        return None;
    }
    let step = near.iter().sum::<f64>() / near.len() as f64;
    // stamps that are rounded or jitter say it less well than the mean does, where no gap moved that
    let mean = span_ns as f64 / (n - 1) as f64;
    let jitter = near.iter().any(|d| (d / step - 1.0).abs() > 0.01);
    Some(if jitter && (mean / step - 1.0).abs() < 0.005 { mean } else { step } / 1e9)
}

/// A jump in time: sample `index` comes `dt_ns` after sample `index - 1`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Pod, Zeroable)]
pub struct Jump {
    pub index: u64,
    pub dt_ns: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct GapIndex {
    /// The median interval between samples (of the positive ones, when most are repeats).
    pub median_ns: i64,
    /// Every jump over [`MIN_FACTOR`] × the median, by index.
    pub jumps: Vec<Jump>,
}

impl GapIndex {
    /// Scans `times` (on several threads).
    pub fn build<T: Times + ?Sized>(times: &T) -> Self {
        let n = times.len();
        if n < 3 {
            return Self::default();
        }
        const CHUNK: usize = 1 << 16;
        let starts: Vec<usize> = (1..n).step_by(CHUNK).collect();
        // the intervals before samples 1 + k (n - 1) / picks, read a chunk of times at a time (`Times::fill`)
        let picks = (n - 1).min(MEDIAN_SAMPLE);
        let pick = |k: usize| 1 + (k as u128 * (n - 1) as u128 / picks as u128) as usize;
        let mut sample: Vec<i64> = starts
            .par_iter()
            .flat_map_iter(|&a| {
                let b = (a + CHUNK).min(n);
                let mut k = ((a - 1) as u128 * picks as u128 / (n - 1) as u128) as usize;
                while k < picks && pick(k) < a {
                    k += 1;
                }
                let ks: Vec<usize> = (k..picks).map(pick).take_while(|&i| i < b).collect();
                let mut t = Vec::new();
                if !ks.is_empty() {
                    times.fill(a - 1, b, &mut t);
                }
                ks.into_iter().map(move |i| t[i - a + 1] - t[i - a])
            })
            .collect();
        let mid = sample.len() / 2;
        let mut median = *sample.select_nth_unstable(mid).1;
        if median == 0 {
            sample.retain(|&d| d > 0);
            if sample.is_empty() {
                return Self::default();
            }
            let mid = sample.len() / 2;
            median = *sample.select_nth_unstable(mid).1;
        }
        let threshold = (median as f64 * MIN_FACTOR) as i64;
        let jumps = starts
            .into_par_iter()
            .flat_map_iter(|a| {
                // the chunk's times read at once (one sample before it too), not one `at` each
                let mut t = Vec::with_capacity(CHUNK + 1);
                times.fill(a - 1, (a + CHUNK).min(n), &mut t);
                let jumps: Vec<Jump> = t
                    .windows(2)
                    .enumerate()
                    .filter_map(|(k, w)| {
                        let d = w[1] - w[0];
                        (d > threshold).then_some(Jump { index: (a + k) as u64, dt_ns: d })
                    })
                    .collect();
                jumps
            })
            .collect();
        Self { median_ns: median, jumps }
    }

    /// Adds the jumps among the samples from `from` on, for a recording that grew (`from` is its length before).
    /// The median stays the one taken from what was indexed already, unless that had too few intervals to take
    /// one from: then the index is built again.
    pub fn extend<T: Times + ?Sized>(&mut self, times: &T, from: usize) {
        let n = times.len();
        if from < MEDIAN_MIN || self.median_ns == 0 {
            *self = Self::build(times);
            return;
        }
        let threshold = (self.median_ns as f64 * MIN_FACTOR) as i64;
        let mut t = Vec::with_capacity(n - from + 1);
        times.fill(from - 1, n, &mut t);
        self.jumps.extend(t.windows(2).enumerate().filter_map(|(k, w)| {
            let d = w[1] - w[0];
            (d > threshold).then_some(Jump { index: (from + k) as u64, dt_ns: d })
        }));
    }

    /// The mean spacing, in seconds, of the index's `n` samples over `span_ns`, its long gaps left out: an hour with no
    /// data in a file of 100 samples a second doesn't make each sample count for longer. None when the plain mean
    /// says it: no gap over ten times the median, so many that they are how the file is sampled, or they stretch the mean
    /// by less than a tenth.
    pub fn step_without_gaps(&self, n: usize, span_ns: i64) -> Option<f64> {
        let median = self.median_ns as f64;
        let long = self.jumps.iter().filter(|j| j.dt_ns as f64 > median * LONG_FACTOR);
        let (gaps, lost) = long.fold((0usize, 0i64), |(k, sum), j| (k + 1, sum + j.dt_ns));
        let steps = n.saturating_sub(1);
        if gaps == 0 || gaps >= steps || (gaps > 1 && gaps * RARE > steps) {
            return None;
        }
        let mean = span_ns as f64 / steps as f64;
        let step = (span_ns - lost) as f64 / (steps - gaps) as f64;
        (step > 0.0 && mean > step.max(median) * STRETCH).then_some(step / 1e9)
    }

    /// Indexes of the samples that start after a gap, for gap factor `factor` (at least [`MIN_FACTOR`]), in order.
    pub fn breaks(&self, factor: f64) -> Vec<usize> {
        let limit = self.median_ns as f64 * factor.max(MIN_FACTOR);
        self.jumps.iter().filter(|j| j.dt_ns as f64 > limit).map(|j| j.index as usize).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// Times whose `at` is costly (a packet file decompresses a packet for it): the scan reads them by the chunk with
    /// `fill`, not one `at` a sample (stress `long`, Dec 20: 50M packet records took 48 s).
    #[test]
    fn the_scan_reads_times_by_the_chunk() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        struct Costly(Vec<i64>, AtomicUsize);
        impl Times for Costly {
            fn len(&self) -> usize {
                self.0.len()
            }
            fn at(&self, i: usize) -> i64 {
                self.1.fetch_add(1, Ordering::Relaxed);
                self.0[i]
            }
            fn lower_bound(&self, t: i64) -> usize {
                self.0.partition_point(|&x| x < t)
            }
            fn fill(&self, start: usize, end: usize, out: &mut Vec<i64>) {
                out.extend_from_slice(&self.0[start..end]);
            }
        }
        let times: Vec<i64> = (0..300_000).map(|i| i * 10 + if i >= 200_000 { 5000 } else { 0 }).collect();
        let costly = Costly(times.clone(), AtomicUsize::new(0));
        let g = GapIndex::build(&costly);
        assert_eq!(costly.1.load(Ordering::Relaxed), 0, "no time read one at a time");
        assert_eq!(g, GapIndex::build(&times), "the same as from a slice");
        assert_eq!((g.median_ns, g.breaks(4.0)), (10, vec![200_000]));
        let mut grown = GapIndex::build(&times[..100_000]);
        grown.extend(&costly, 100_000);
        assert_eq!(grown.breaks(4.0), vec![200_000]);
        assert_eq!(costly.1.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn extends_over_new_samples() {
        let times: Vec<i64> =
            (0..5000).map(|i| i * 10 + if i >= 3000 { 500 } else { 0 } + if i >= 4500 { 70 } else { 0 }).collect();
        let mut g = GapIndex::build(&times[..2000]);
        g.extend(&times[..4000], 2000);
        g.extend(&times, 4000);
        assert_eq!((g.median_ns, g.breaks(4.0)), (10, vec![3000, 4500]));
        let mut small = GapIndex::build(&times[..10]);
        small.extend(&times, 10);
        assert_eq!(small, GapIndex::build(&times));
    }

    proptest! {
        #[test]
        fn finds_every_jump_over_the_threshold(
            steps in proptest::collection::vec(prop_oneof![30 => Just(10i64), 3 => 8i64..13, 1 => Just(0), 1 => 15i64..400], 2..3000),
            factor in 2.0f64..10.0,
        ) {
            let times: Vec<i64> = steps.iter().scan(0i64, |t, s| { *t += s; Some(*t) }).collect();
            let g = GapIndex::build(&times);
            let mut d: Vec<i64> = times.windows(2).map(|w| w[1] - w[0]).collect();
            if d.len() >= 2 {
                d.sort();
                let mut median = d[d.len() / 2];
                if median == 0 {
                    let pos: Vec<i64> = d.iter().copied().filter(|&x| x > 0).collect();
                    median = pos.get(pos.len() / 2).copied().unwrap_or(0);
                }
                prop_assert_eq!(g.median_ns, median);
                let want: Vec<usize> =
                    (1..times.len()).filter(|&i| (times[i] - times[i - 1]) as f64 > median as f64 * factor).collect();
                prop_assert_eq!(g.breaks(factor), want);
            }
        }
    }

    fn mean(t: &[i64]) -> f64 {
        (t[t.len() - 1] - t[0]) as f64 / (t.len() - 1) as f64 / 1e9
    }

    /// What a store does: the scan only when the look at a few places says it may matter.
    fn step(t: &[i64]) -> Option<f64> {
        let (n, span) = (t.len(), t[t.len() - 1] - t[0]);
        let read = std::cell::Cell::new(0);
        let look = may_stretch(n, span, |a, b| {
            read.set(read.get() + b - a);
            t[a..b].to_vec()
        });
        assert!(read.get() <= 64 * 65, "a few places of a long file, not all of it");
        let step = GapIndex::build(t).step_without_gaps(n, span);
        assert!(look || step.is_none(), "a gap that matters is always looked for");
        step
    }

    #[test]
    fn an_even_rate_is_found_whatever_the_gaps() {
        let even = |t: &[i64]| even_step(t.len(), t[t.len() - 1] - t[0], |a, b| t[a..b].to_vec());
        // 2 kHz: whole, without 2 s of its minute, and with every 50th sample lost
        let t: Vec<i64> = (0..120_000).map(|i| i * 500_000).collect();
        assert_eq!(even(&t), Some(0.0005));
        let gap: Vec<i64> = t.iter().copied().filter(|t| !(40_000_000_000..42_000_000_000).contains(t)).collect();
        assert!(mean(&gap) > 0.000517);
        assert_eq!(even(&gap), Some(0.0005));
        let lost: Vec<i64> = t.iter().copied().enumerate().filter(|(i, _)| i % 50 != 7).map(|(_, t)| t).collect();
        assert_eq!(even(&lost), Some(0.0005));
        // 600 Hz stamped in whole milliseconds: the mean knows it to the last digit
        let round: Vec<i64> = (0..60_000i64).map(|i| i * 10 / 6 * 1_000_000).collect();
        assert_eq!(even(&round), Some(mean(&round)));
        // three at a time, and too few to say
        let burst: Vec<i64> = (0..3000).map(|i| i / 3 * 3_000_000).collect();
        assert_eq!((even(&burst), even(&[0]), even(&[5, 5, 5])), (None, None, None));
    }

    #[test]
    fn long_gaps_are_left_out_of_the_step() {
        let times = |n: i64, of: &dyn Fn(i64) -> i64| -> Vec<i64> { (0..n).map(|i| i * 10_000_000 + of(i)).collect() };
        // no gap, a short one, and a long one that hardly changes the mean: the mean stands
        assert_eq!(step(&times(1000, &|_| 0)), None);
        assert_eq!(step(&times(1000, &|i| i / 500 * 80_000_000)), None);
        assert_eq!(step(&times(100_000, &|i| i / 50_000 * 1_000_000_000)), None);
        // an hour in a short file and in a long one, a gap every 50 samples, and stamps that come three at a time
        for n in [200, 100_000] {
            let t = times(n, &|i| i64::from(i >= n / 2 + 7) * 3_600_000_000_000);
            assert_eq!(step(&t), Some(0.01), "{n} samples, mean {}", mean(&t));
        }
        assert_eq!(step(&times(10_000, &|i| i / 50 * 500_000_000)), Some(0.01));
        let t: Vec<i64> = (0..3000).map(|i| i / 3 * 10_000_000 + i / 1500 * 3_600_000_000_000).collect();
        assert!((step(&t).unwrap() - 0.01 / 3.0).abs() < 1e-5);
        // three samples a millisecond apart, once a second: that is how it is sampled, and the mean stands
        let t: Vec<i64> = (0..3000).map(|i| i / 3 * 1_000_000_000 + i % 3 * 1_000_000).collect();
        assert_eq!(step(&t), None);
        // too few samples to say what is usual
        for t in [&[0][..], &[0, 5], &[7, 7, 7], &[0, 0, 0, 9_000_000_000]] {
            assert_eq!(step(t), None, "{t:?}");
        }
    }

    #[test]
    fn regular_times_have_no_gaps() {
        let times = crate::RateTimes::from_rate(0, 1000.0, 100_000);
        let g = GapIndex::build(&times);
        assert_eq!((g.median_ns, g.jumps.len()), (1_000_000, 0));
    }

    #[test]
    fn a_run_of_repeated_times_does_not_hide_the_real_spacing() {
        // most steps are 0 (repeated stamps): the median is taken over the steps that moved
        let mut times = Vec::new();
        let mut t = 0i64;
        for i in 0..300 {
            times.push(t);
            if i % 3 == 2 {
                t += 10;
            }
        }
        times.push(t + 1_000);
        let g = GapIndex::build(&times);
        assert_eq!(g.median_ns, 10);
        assert_eq!(g.breaks(4.0), vec![times.len() - 1]);
    }

    #[test]
    fn times_that_never_move_have_no_gaps() {
        let g = GapIndex::build(&[5i64; 50][..]);
        assert_eq!(g, GapIndex::default());
        assert!(g.breaks(4.0).is_empty());
        assert_eq!(GapIndex::build(&[1i64, 2][..]), GapIndex::default(), "under three samples");
        assert_eq!(GapIndex::build(&[] as &[i64]), GapIndex::default());
    }
}
