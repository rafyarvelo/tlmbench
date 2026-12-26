//! Exact percentiles of more values than fit in memory: the values are gone over once when few, else about twice, and
//! at most [`KEPT`] of them (plus one table of counts) are held at a time.
//!
//! The percentile is the linear one (NumPy's and Excel's default, "type 7"): of `n` sorted values, `p` is at place
//! `(n - 1) × p`, between two values in proportion. At one half that is the usual median: the middle value, or the mean
//! of the two in the middle.
//!
//! How: every value has a whole number that sorts as it does ([`key`]). The first pass keeps the values; past [`KEPT`] it
//! counts them by the first 20 bits of that number instead, which says where each wanted value lies. The next pass looks
//! only at that part, keeps its values or counts them finer, and so on: 64 bits are settled after four passes at the
//! most, and nearly always after two.

/// Values held at most (32 MB).
pub const KEPT: usize = 1 << 22;
/// Counts in a table: 2^20 of them (8 MB).
const TABLE_BITS: u32 = 20;

/// A number that sorts as the values do (not for NaN).
fn key(x: f64) -> u64 {
    // -0 and 0 are one value
    let b = (x + 0.0).to_bits();
    if b >> 63 == 1 { !b } else { b | 1 << 63 }
}

fn value(k: u64) -> f64 {
    f64::from_bits(if k >> 63 == 1 { k & !(1 << 63) } else { !k })
}

/// The keys `lo..lo + 2^bits`, where some wanted values lie.
#[derive(Clone, Debug)]
struct Part {
    lo: u64,
    bits: u32,
    /// Values before this part.
    below: u64,
    /// The places wanted in it (from 0, over all the values), ascending. The first pass has none: it doesn't know how
    /// many values there are.
    places: Vec<u64>,
    kept: Vec<u64>,
    /// Counts by the next [`TABLE_BITS`] bits, once there are too many values to keep.
    counts: Vec<u64>,
    n: u64,
    min: u64,
    max: u64,
}

impl Part {
    fn new(lo: u64, bits: u32, below: u64, places: Vec<u64>) -> Self {
        Self { lo, bits, below, places, kept: Vec::new(), counts: Vec::new(), n: 0, min: u64::MAX, max: 0 }
    }
    fn shift(&self) -> u32 {
        self.bits.saturating_sub(TABLE_BITS)
    }
    fn has(&self, k: u64) -> bool {
        self.bits == 64 || (k ^ self.lo) >> self.bits == 0
    }
    fn push(&mut self, values: &[f64], room: usize) {
        let mut at = 0;
        if self.counts.is_empty() {
            for (i, &x) in values.iter().enumerate() {
                let k = key(x);
                if x.is_nan() || !self.has(k) {
                    continue;
                }
                if self.kept.len() == room {
                    // too many to keep: count them, this one and those after it too
                    let shift = self.shift();
                    self.counts = vec![0; 1 << (self.bits - shift)];
                    for k in std::mem::take(&mut self.kept) {
                        self.counts[((k - self.lo) >> shift) as usize] += 1;
                    }
                    at = i;
                    break;
                }
                self.kept.push(k);
                (self.n, self.min, self.max) = (self.n + 1, self.min.min(k), self.max.max(k));
                at = i + 1;
            }
        }
        if self.counts.is_empty() {
            return;
        }
        let shift = self.shift();
        for &x in &values[at..] {
            let k = key(x);
            if x.is_nan() || !self.has(k) {
                continue;
            }
            self.counts[((k - self.lo) >> shift) as usize] += 1;
            (self.n, self.min, self.max) = (self.n + 1, self.min.min(k), self.max.max(k));
        }
    }

    /// The wanted values it settles go to `found`; the parts still to be looked into come back.
    fn settle(mut self, found: &mut Vec<(u64, f64)>) -> Vec<Part> {
        if self.min == self.max {
            found.extend(self.places.iter().map(|&p| (p, value(self.min))));
            return Vec::new();
        }
        if self.counts.is_empty() {
            let mut from = 0;
            for &p in &self.places {
                let i = (p - self.below) as usize;
                let (_, k, _) = self.kept[from..].select_nth_unstable(i - from);
                found.push((p, value(*k)));
                from = i;
            }
            return Vec::new();
        }
        let shift = self.shift();
        let mut out: Vec<Part> = Vec::new();
        let (mut below, mut b) = (self.below, 0);
        for &p in &self.places {
            while below + self.counts[b] <= p {
                below += self.counts[b];
                b += 1;
            }
            let lo = self.lo + ((b as u64) << shift);
            match out.last_mut() {
                _ if shift == 0 => found.push((p, value(lo))),
                Some(part) if part.lo == lo => part.places.push(p),
                _ => out.push(Part::new(lo, shift, below, vec![p])),
            }
        }
        out
    }
}

/// Percentiles of the values given to it, pass after pass: [`Quantiles::push`] every value (NaN is no value), then
/// [`Quantiles::end_pass`], which says whether they are all needed again.
#[derive(Clone, Debug)]
pub struct Quantiles {
    /// As fractions: 0.95 for the 95th percentile.
    wanted: Vec<f64>,
    room: usize,
    n: u64,
    passes: u32,
    parts: Vec<Part>,
    found: Vec<(u64, f64)>,
}

/// The places among `n` sorted values that a percentile lies between, and how far from the first to the second.
fn places(n: u64, p: f64) -> (u64, u64, f64) {
    let h = (n - 1) as f64 * p.clamp(0.0, 1.0);
    let lo = h.floor();
    (lo as u64, (h.ceil() as u64).min(n - 1), h - lo)
}

impl Quantiles {
    pub fn new(wanted: Vec<f64>) -> Self {
        Self::with_room(wanted, KEPT)
    }

    /// Holding `room` values at most.
    pub fn with_room(wanted: Vec<f64>, room: usize) -> Self {
        let parts = if wanted.is_empty() { Vec::new() } else { vec![Part::new(0, 64, 0, Vec::new())] };
        Self { wanted, room: room.max(1), n: 0, passes: 0, parts, found: Vec::new() }
    }

    pub fn push(&mut self, values: &[f64]) {
        let room = (self.room / self.parts.len().max(1)).max(1);
        self.parts.iter_mut().for_each(|p| p.push(values, room));
    }

    /// Ends a pass over all the values; true when another is needed.
    pub fn end_pass(&mut self) -> bool {
        let mut parts = std::mem::take(&mut self.parts);
        if self.passes == 0
            && let Some(p) = parts.first_mut()
        {
            self.n = p.n;
            if self.n == 0 {
                return false;
            }
            p.places = self.wanted.iter().flat_map(|&p| [places(self.n, p).0, places(self.n, p).1]).collect();
            p.places.sort_unstable();
            p.places.dedup();
        }
        self.passes += 1;
        self.parts = parts.into_iter().flat_map(|p| p.settle(&mut self.found)).collect();
        !self.parts.is_empty()
    }

    /// Values seen.
    pub fn count(&self) -> u64 {
        self.n
    }

    /// The percentiles, in the order asked for (NaN when there was no value), once [`Quantiles::end_pass`] said no more
    /// is needed.
    pub fn values(&self) -> Vec<f64> {
        let at = |place: u64| self.found.iter().find(|(p, _)| *p == place).map_or(f64::NAN, |f| f.1);
        self.wanted
            .iter()
            .map(|&p| {
                if self.n == 0 {
                    return f64::NAN;
                }
                let (lo, hi, part) = places(self.n, p);
                let (a, b) = (at(lo), at(hi));
                if a == b || part == 0.0 {
                    a
                } else if part == 0.5 {
                    // as the rolling median takes it
                    (a + b) / 2.0
                } else if a.is_infinite() {
                    a
                } else {
                    a + (b - a) * part
                }
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    /// The definition, over sorted values.
    fn plain(v: &[f64], p: f64) -> f64 {
        let mut s: Vec<f64> = v.iter().copied().filter(|x| !x.is_nan()).map(|x| x + 0.0).collect();
        s.sort_by(f64::total_cmp);
        if s.is_empty() {
            return f64::NAN;
        }
        let h = (s.len() - 1) as f64 * p;
        let (a, b) = (s[h.floor() as usize], s[h.ceil() as usize]);
        if a == b {
            a
        } else if h.fract() == 0.5 {
            (a + b) / 2.0
        } else {
            a + (b - a) * h.fract()
        }
    }

    /// The percentiles of `v` given `step` values at a time, holding `room`; and the passes it took.
    fn run(v: &[f64], ps: &[f64], room: usize, step: usize) -> (Vec<f64>, u32) {
        let mut q = Quantiles::with_room(ps.to_vec(), room);
        loop {
            v.chunks(step).for_each(|c| q.push(c));
            if !q.end_pass() {
                return (q.values(), q.passes);
            }
        }
    }

    fn same(a: &[f64], b: &[f64]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x == y || (x.is_nan() && y.is_nan()))
    }

    const PS: [f64; 6] = [0.5, 0.95, 0.99, 0.0, 1.0, 0.123];

    #[test]
    fn numpys_default_percentile() {
        // numpy.percentile([1, 2, 3, 4], [50, 95, 99, 25]) and of [15, 20, 35, 40, 50] at 40
        let (v, _) = run(&[4.0, 1.0, 3.0, 2.0], &[0.5, 0.95, 0.99, 0.25], KEPT, 4);
        assert_eq!(v[0], 2.5);
        assert!((v[1] - 3.85).abs() < 1e-12 && (v[2] - 3.97).abs() < 1e-12 && v[3] == 1.75, "{v:?}");
        assert_eq!(run(&[50.0, 15.0, 40.0, 20.0, 35.0], &[0.4], KEPT, 2).0, [29.0]);
    }

    #[test]
    fn few_values_take_one_pass_and_many_two() {
        let v: Vec<f64> = (0..20_000u64).map(|i| ((i * 7919) % 20_011) as f64 / 8.0 - 500.0).collect();
        let want: Vec<f64> = PS.iter().map(|&p| plain(&v, p)).collect();
        let (got, passes) = run(&v, &PS, KEPT, 777);
        assert!(same(&got, &want) && passes == 1, "{got:?} {want:?} {passes}");
        let (got, passes) = run(&v, &PS, 5000, 777);
        assert!(same(&got, &want) && passes == 2, "{got:?} {want:?} {passes}");
    }

    #[test]
    fn values_too_close_for_the_first_counts_take_more_passes_and_stay_exact() {
        // neighbours in the last bits only: the tables of all four passes
        let base = 1_000_000.0f64.to_bits();
        let v: Vec<f64> = (0..4096u64).map(|i| f64::from_bits(base + (i * 1237) % 4096)).collect();
        let (got, passes) = run(&v, &PS, 1, 100);
        assert!(same(&got, &PS.map(|p| plain(&v, p))), "{got:?}");
        assert_eq!(passes, 4);
    }

    #[test]
    fn repeated_values_settle_without_being_kept() {
        // a flag: half the file one value, half the other; each is known once its part holds only it
        let v: Vec<f64> = (0..1000).map(|i| (i % 2) as f64).collect();
        let (got, passes) = run(&v, &[0.5, 0.95, 0.1], 10, 64);
        assert_eq!((got, passes), (vec![0.5, 1.0, 0.0], 2));
        assert_eq!(run(&[3.0; 100], &[0.5], 10, 7), (vec![3.0], 1), "one value over and over");
    }

    #[test]
    fn missing_values_are_none_and_nothing_gives_nan() {
        let nan = f64::NAN;
        assert_eq!(run(&[nan, 2.0, nan, 1.0, 9.0], &[0.5], KEPT, 2).0, [2.0]);
        assert_eq!(run(&[nan, 2.0, nan, 1.0, 9.0], &[0.5], 1, 2).0, [2.0]);
        assert!(run(&[nan, nan], &[0.5, 0.95], KEPT, 1).0.iter().all(|x| x.is_nan()));
        assert!(run(&[], &[0.5], KEPT, 1).0[0].is_nan());
        let mut none = Quantiles::new(vec![]);
        none.push(&[1.0]);
        assert!(!none.end_pass() && none.values().is_empty());
        let mut q = Quantiles::new(vec![0.5]);
        q.push(&[nan, 1.0]);
        q.end_pass();
        assert_eq!(q.count(), 1);
    }

    #[test]
    fn signs_and_infinities_sort_as_numbers() {
        let inf = f64::INFINITY;
        let v = [0.0, -0.0, -1.5, inf, -inf, 3.0, -3.0];
        for room in [1, 3, 100] {
            assert_eq!(run(&v, &[0.0, 0.5, 1.0, 1.0 / 6.0], room, 3).0, [-inf, 0.0, inf, -3.0], "{room}");
        }
        // between an infinite value and the next there is no number: the infinite one, never NaN
        assert_eq!(run(&[-inf, 1.0], &[0.25], KEPT, 2).0, [-inf]);
        assert_eq!(run(&[1.0, inf], &[0.25], KEPT, 2).0, [inf]);
        for x in [0.0, 1.0, -1.0, 5e-324, -5e-324, f64::MAX, f64::MIN, inf, -inf, 0.1] {
            assert_eq!(value(key(x)), x);
        }
    }

    proptest! {
        /// Whatever the values, the pieces they come in and the room: the definition's number, to the last bit.
        #[test]
        fn any_values_in_any_pieces(
            v in prop::collection::vec(prop_oneof![
                4 => -100.0..100.0f64,
                1 => any::<f64>(),
                1 => (-3i32..3).prop_map(f64::from),
                1 => Just(f64::NAN),
            ], 0..400),
            room in 1usize..500,
            step in 1usize..100,
            p in 0.0..=1.0f64,
        ) {
            prop_assume!(v.iter().all(|x| !x.is_infinite()));
            let ps = [p, 0.5, 0.95];
            let want: Vec<f64> = ps.iter().map(|&p| plain(&v, p)).collect();
            let (got, passes) = run(&v, &ps, room, step);
            prop_assert!(same(&got, &want), "{got:?} {want:?}");
            prop_assert!(passes <= 4);
        }
    }
}
