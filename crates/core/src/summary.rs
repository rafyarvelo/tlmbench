//! What a table's summary shows of a column over the rows it lists: count, min, max, mean, standard deviation and exact
//! percentiles, from the values themselves (the pyramid answers the first five for a whole span at once; it can't for
//! the rows a filter keeps, or for a percentile). Pure: the column comes in through a reader, as [`crate::table`]'s do.

use std::ops::Range;

use rayon::prelude::*;

use crate::pyramid::Stats;
use crate::quantile::{KEPT, Quantiles};

/// Rows a filter keeps, a bit each: as cheap for half of a hundred million rows as for ten.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept(Vec<u64>);

impl Kept {
    /// Rows `ids` (offsets under `count`, in any order).
    pub fn new(count: usize, ids: &[u32]) -> Self {
        let mut bits = vec![0u64; count.div_ceil(64)];
        ids.iter().for_each(|&i| bits[i as usize / 64] |= 1 << (i % 64));
        Self(bits)
    }
    pub fn has(&self, i: usize) -> bool {
        self.0.get(i / 64).is_some_and(|w| w >> (i % 64) & 1 == 1)
    }
}

/// The rows a summary covers: `count` samples from `first`, or those of them `kept` holds (by their offset from `first`).
#[derive(Clone, Copy, Debug)]
pub struct Rows<'a> {
    pub first: usize,
    pub count: usize,
    pub kept: Option<&'a Kept>,
}

/// A column over those rows. `stats`' indexes are the recording's samples; `percentiles` are in the order asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct ColumnSummary {
    pub stats: Stats,
    pub percentiles: Vec<f64>,
}

/// Rows read at a time, and how many such reads run together.
const BLOCK: usize = 1 << 16;
const TOGETHER: usize = 16;

/// Count, sum and spread as they add up (Welford's method, and Chan's to join two parts), with the extremes.
#[derive(Clone, Copy)]
struct Part {
    n: u64,
    /// The mean shown comes from the sum, as the pyramid's does; the running one serves the spread.
    sum: f64,
    mean: f64,
    m2: f64,
    min: (f64, usize),
    max: (f64, usize),
}

impl Part {
    const NONE: Part =
        Part { n: 0, sum: 0.0, mean: 0.0, m2: 0.0, min: (f64::INFINITY, 0), max: (f64::NEG_INFINITY, 0) };

    fn add(&mut self, x: f64, i: usize) {
        self.n += 1;
        self.sum += x;
        let d = x - self.mean;
        self.mean += d / self.n as f64;
        self.m2 += d * (x - self.mean);
        // the first of equals; the first value of all, an infinite one too
        if x < self.min.0 || self.n == 1 {
            self.min = (x, i);
        }
        if x > self.max.0 || self.n == 1 {
            self.max = (x, i);
        }
    }

    /// With `b`, whose rows come later.
    fn join(self, b: Part) -> Part {
        if self.n == 0 || b.n == 0 {
            return if self.n == 0 { b } else { self };
        }
        let (na, nb) = (self.n as f64, b.n as f64);
        let d = b.mean - self.mean;
        Part {
            n: self.n + b.n,
            sum: self.sum + b.sum,
            mean: self.mean + d * nb / (na + nb),
            m2: self.m2 + b.m2 + d * d * na * nb / (na + nb),
            min: if b.min.0 < self.min.0 { b.min } else { self.min },
            max: if b.max.0 > self.max.0 { b.max } else { self.max },
        }
    }

    /// As Measure and the Stats pane give them (the population's standard deviation).
    fn stats(self) -> Stats {
        let some = self.n > 0;
        Stats {
            count: self.n,
            min: some.then_some(self.min),
            max: some.then_some(self.max),
            mean: if some { self.sum / self.n as f64 } else { f64::NAN },
            std: if some { (self.m2 / self.n as f64).max(0.0).sqrt() } else { f64::NAN },
        }
    }
}

/// Summarizes `rows` of the column `read` gives (shown values of a range of samples, NaN where missing), with the
/// percentiles `wanted` (as fractions). `progress(done)` is called with 0..1 as the reads go and returns false to cancel
/// (the result is then `None`). Few rows are read once, more of them about twice (see [`crate::quantile`]).
pub fn summarize(
    rows: Rows,
    wanted: &[f64],
    read: &(dyn Fn(Range<usize>) -> Vec<f64> + Sync),
    progress: &(dyn Fn(f64) -> bool + Sync),
) -> Option<ColumnSummary> {
    let mut quantiles = Quantiles::new(wanted.to_vec());
    let mut all = Part::NONE;
    let blocks: Vec<Range<usize>> = (0..rows.count)
        .step_by(BLOCK)
        .map(|a| rows.first + a..rows.first + (a + BLOCK).min(rows.count))
        // a block with no row kept isn't read
        .filter(|r| rows.kept.is_none_or(|k| r.clone().any(|i| k.has(i - rows.first))))
        .collect();
    let passes = if wanted.is_empty() || rows.count <= KEPT { 1.0 } else { 2.0 };
    for pass in 0.. {
        for (i, group) in blocks.chunks(TOGETHER).enumerate() {
            let got: Vec<(Part, Vec<f64>)> = group
                .par_iter()
                .map(|r| {
                    let mut v = read(r.clone());
                    let mut part = Part::NONE;
                    for (x, i) in v.iter_mut().zip(r.clone()) {
                        if rows.kept.is_some_and(|k| !k.has(i - rows.first)) {
                            *x = f64::NAN;
                        } else if pass == 0 && !x.is_nan() {
                            part.add(*x, i);
                        }
                    }
                    (part, v)
                })
                .collect();
            for (part, v) in got {
                all = all.join(part);
                quantiles.push(&v);
            }
            let done = ((i + 1) * TOGETHER).min(blocks.len()) as f64 / blocks.len() as f64;
            // short of the end: a rare third or fourth pass may follow
            if !progress(((pass as f64 + done) / passes).min(0.99)) {
                return None;
            }
        }
        if !quantiles.end_pass() {
            break;
        }
    }
    Some(ColumnSummary { stats: all.stats(), percentiles: quantiles.values() })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    fn col(v: &[f64]) -> impl Fn(Range<usize>) -> Vec<f64> + Sync + '_ {
        move |r| v[r].to_vec()
    }
    fn all(count: usize) -> Rows<'static> {
        Rows { first: 0, count, kept: None }
    }
    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-9 * (1.0 + b.abs())
    }

    #[test]
    fn a_span_and_the_rows_kept_of_it() {
        let nan = f64::NAN;
        let v = [9.0, 1.0, nan, 3.0, 3.0, 2.0, -7.0];
        let s = summarize(Rows { first: 1, count: 5, kept: None }, &[0.5], &col(&v), &|_| true).unwrap();
        // 1, 3, 3, 2: the missing one isn't counted; a tie goes to the first
        assert_eq!((s.stats.count, s.stats.min, s.stats.max), (4, Some((1.0, 1)), Some((3.0, 3))));
        assert!(close(s.stats.mean, 2.25) && close(s.stats.std, (2.75f64 / 4.0).sqrt()), "{s:?}");
        assert_eq!(s.percentiles, [2.5]);
        // of those five rows the filter keeps the first and the last two, given in the table's sorted order
        let kept = Kept::new(5, &[4, 0, 3]);
        let s = summarize(Rows { first: 1, count: 5, kept: Some(&kept) }, &[0.5, 1.0], &col(&v), &|_| true).unwrap();
        assert_eq!((s.stats.count, s.stats.min, s.stats.max), (3, Some((1.0, 1)), Some((3.0, 4))));
        assert_eq!(s.percentiles, [2.0, 3.0]);
        assert!(kept.has(0) && !kept.has(1) && !kept.has(64));
    }

    #[test]
    fn no_rows_or_no_values_have_no_numbers() {
        for (rows, v) in [(all(0), vec![]), (all(3), vec![f64::NAN; 3])] {
            let s = summarize(rows, &[0.95], &col(&v), &|_| true).unwrap();
            assert_eq!((s.stats.count, s.stats.min, s.stats.max), (0, None, None));
            assert!(s.stats.mean.is_nan() && s.stats.std.is_nan() && s.percentiles[0].is_nan());
        }
        let v = [f64::INFINITY, f64::INFINITY];
        let s = summarize(all(2), &[], &col(&v), &|_| true).unwrap();
        assert_eq!((s.stats.min, s.percentiles.len()), (Some((f64::INFINITY, 0)), 0));
    }

    /// Several groups of blocks, in one pass and (more rows than are kept) in two: the same numbers as over a plain
    /// list; progress only grows; blocks with no row kept are never read; a cancel stops it.
    #[test]
    fn many_blocks_agree_with_a_plain_list_and_can_be_cancelled() {
        let n = KEPT + 3 * BLOCK + 17;
        let at = |i: usize| ((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) as f64 / 1e3 - 4000.0;
        let read = |r: Range<usize>| r.map(at).collect::<Vec<f64>>();
        for count in [2 * BLOCK + 5, n] {
            let mut sorted: Vec<f64> = (0..count).map(at).collect();
            let mean = sorted.iter().sum::<f64>() / count as f64;
            let std = (sorted.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / count as f64).sqrt();
            sorted.sort_by(f64::total_cmp);
            let seen = Mutex::new(Vec::new());
            let s = summarize(all(count), &[0.5, 0.0, 1.0], &read, &|d| {
                seen.lock().unwrap().push(d);
                true
            })
            .unwrap();
            assert_eq!(s.stats.count, count as u64);
            assert!(close(s.stats.mean, mean) && close(s.stats.std, std), "{s:?} {mean} {std}");
            let mid = (sorted[(count - 1) / 2] + sorted[count / 2]) / 2.0;
            assert_eq!(s.percentiles, [mid, sorted[0], sorted[count - 1]]);
            assert_eq!((s.stats.min.unwrap().0, s.stats.max.unwrap().0), (sorted[0], sorted[count - 1]));
            let seen = seen.into_inner().unwrap();
            assert!(seen.windows(2).all(|w| w[0] <= w[1]) && *seen.last().unwrap() == 0.99, "{seen:?}");
        }
        assert!(summarize(all(n), &[0.5], &read, &|_| false).is_none(), "cancelled");
        let kept = Kept::new(3 * BLOCK, &[BLOCK as u32 + 3]);
        let only = |r: Range<usize>| {
            assert_eq!(r, BLOCK..2 * BLOCK, "only the block with the row");
            read(r)
        };
        let s = summarize(Rows { first: 0, count: 3 * BLOCK, kept: Some(&kept) }, &[0.5], &only, &|_| true).unwrap();
        assert_eq!((s.stats.count, s.percentiles[0]), (1, at(BLOCK + 3)));
    }

    /// The percentiles of 100M rows. `cargo test --release -p tlmbench-core -- --ignored --nocapture summary::`
    #[test]
    #[ignore = "timing: run in release"]
    fn timing_of_100m_rows() {
        let n = 100_000_000usize;
        let noise = |i: usize| ((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 40) as f32 / 1.7e7;
        let wide: Vec<f32> = (0..n).map(|i| noise(i) * 2000.0 - 1000.0).collect();
        let narrow: Vec<f32> = (0..n).map(|i| 20.0 + noise(i) * 0.01).collect();
        let flag: Vec<f32> = (0..n).map(|i| (noise(i) > 0.3) as u8 as f32).collect();
        for (name, v) in [("spread out", &wide), ("within 0.05%", &narrow), ("a flag", &flag)] {
            let t = std::time::Instant::now();
            let read = |r: Range<usize>| v[r].iter().map(|&x| f64::from(x)).collect();
            let s = summarize(all(n), &[0.5, 0.95, 0.99], &read, &|_| true).unwrap();
            println!("{name}: {:?} in {:?}", s.percentiles, t.elapsed());
        }
    }
}
