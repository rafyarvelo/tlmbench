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
