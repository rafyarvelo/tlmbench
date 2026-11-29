//! What a person says about a channel that changes its values: a scale and offset (shown = stored × scale + offset,
//! after any the format has) and which samples are missing (stored values from a list, outside a valid range, or
//! while a condition held). [`Adjusted`] applies them inside the decoder's own reads, so pyramids, views, statistics,
//! derived channels and exports all see the same values; its layout id carries them, so a change is a new pyramid.

use std::ops::Range;

use crate::chunks::{Chunk, Held};
use crate::mask::{Mask, Masked};
use crate::recording::{ChannelOp, Channels, RecordingInfo, TimesOp};
use crate::{Samples, TimeIndex, Value};

/// One channel's adjustments (`scale` 1 and `offset` 0 change nothing).
#[derive(Clone, Debug, PartialEq)]
pub struct ChannelAdjust {
    pub scale: f64,
    pub offset: f64,
    /// Stored values that mean "missing" (sentinels such as -9999 or 65535).
    pub values: Vec<f64>,
    /// Stored values below `lo` or above `hi` are missing.
    pub lo: Option<f64>,
    pub hi: Option<f64>,
    /// Samples missing while a condition held (the expression's result, evaluated by the caller).
    pub when: Option<Mask>,
}

impl Default for ChannelAdjust {
    fn default() -> Self {
        Self { scale: 1.0, offset: 0.0, values: Vec::new(), lo: None, hi: None, when: None }
    }
}

impl ChannelAdjust {
    pub fn is_identity(&self) -> bool {
        self.scale == 1.0 && self.offset == 0.0 && !self.has_missing()
    }

    pub fn has_missing(&self) -> bool {
        !self.values.is_empty()
            || self.lo.is_some()
            || self.hi.is_some()
            || self.when.as_ref().is_some_and(|m| !m.is_empty())
    }

    fn id(&self, out: &mut Vec<u8>) {
        for v in [self.scale, self.offset] {
            out.extend_from_slice(&v.to_le_bytes());
        }
        for v in &self.values {
            out.push(b'v');
            out.extend_from_slice(&v.to_le_bytes());
        }
        for (tag, v) in [(b'l', self.lo), (b'h', self.hi)] {
            if let Some(v) = v {
                out.push(tag);
                out.extend_from_slice(&v.to_le_bytes());
            }
        }
        if let Some(m) = &self.when {
            for r in m.runs() {
                out.push(b'w');
                out.extend_from_slice(&(r.start as u64).to_le_bytes());
                out.extend_from_slice(&(r.end as u64).to_le_bytes());
            }
        }
    }
}

/// The samples of one channel `adj` calls missing from its stored values (not the `when` ones), as runs.
struct Scan<'a>(&'a ChannelAdjust);

impl ChannelOp for Scan<'_> {
    type Out = Vec<Range<usize>>;

    fn run<T: crate::Times + ?Sized, S: Samples + ?Sized>(self, _: &T, values: &S) -> Self::Out {
        let a = self.0;
        let mut runs: Vec<Range<usize>> = Vec::new();
        for (i, v) in values.range(0, values.len()).enumerate() {
            let v = v.to_f64();
            if v.is_nan() {
                continue;
            }
            let bad = a.values.contains(&v) || a.lo.is_some_and(|lo| v < lo) || a.hi.is_some_and(|hi| v > hi);
            if !bad {
                continue;
            }
            match runs.last_mut() {
                Some(r) if r.end == i => r.end = i + 1,
                _ => runs.push(i..i + 1),
            }
        }
        runs
    }
}

/// A channel's operation, run over its values with the missing samples as NaN.
struct MissingOp<'m, O> {
    op: O,
    mask: &'m Mask,
}

impl<O: ChannelOp> ChannelOp for MissingOp<'_, O> {
    type Out = O::Out;

    fn run<T: crate::Times + ?Sized, S: Samples + ?Sized>(self, times: &T, values: &S) -> O::Out {
        self.op.run(times, &Masked { values, mask: self.mask })
    }
}

/// A decoder's channels with a person's adjustments applied.
#[derive(Debug)]
pub struct Adjusted<C: Channels> {
    inner: C,
    /// By channel: the extra scale and offset, and the samples missing (empty: none).
    transform: Vec<(f64, f64)>,
    missing: Vec<Mask>,
    id: Vec<u8>,
}

impl<C: Channels> Adjusted<C> {
    /// `inner` with `adjust` (by channel name; names the recording lacks are ignored). Channels with missing rules
    /// are read once now to find their missing samples.
    pub fn new(inner: C, adjust: &[(String, ChannelAdjust)]) -> Self {
        let n = inner.describe().channels.len();
        let mut transform = vec![(1.0, 0.0); n];
        let mut missing = vec![Mask::default(); n];
        let mut id = inner.layout_id();
        id.extend_from_slice(b"|adjusted");
        for (name, a) in adjust {
            let Some(c) = inner.describe().channels.iter().position(|ch| &ch.name == name) else { continue };
            if a.is_identity() {
                continue;
            }
            transform[c] = (a.scale, a.offset);
            if a.has_missing() {
                let mut m = Mask::from_runs(inner.dispatch(c, Scan(a)));
                if let Some(w) = &a.when {
                    m = m.union(w);
                }
                missing[c] = m;
            }
            id.extend_from_slice(&(c as u64).to_le_bytes());
            a.id(&mut id);
        }
        Self { inner, transform, missing, id }
    }
}

impl<C: Channels> Channels for Adjusted<C> {
    fn describe(&self) -> &RecordingInfo {
        self.inner.describe()
    }

    fn dispatch<O: ChannelOp>(&self, channel: usize, op: O) -> O::Out {
        let m = &self.missing[channel];
        if m.is_empty() {
            self.inner.dispatch(channel, op)
        } else {
            self.inner.dispatch(channel, MissingOp { op, mask: m })
        }
    }

    fn dispatch_held<O: ChannelOp>(&self, channel: usize, held: &Held, op: O) -> O::Out {
        let m = &self.missing[channel];
        if m.is_empty() {
            self.inner.dispatch_held(channel, held, op)
        } else {
            self.inner.dispatch_held(channel, held, MissingOp { op, mask: m })
        }
    }

    fn chunked(&self, channel: usize) -> bool {
        self.inner.chunked(channel)
    }

    fn decode_chunks(&self, channels: &[usize], chunks: Range<usize>) -> Vec<Vec<Chunk>> {
        self.inner.decode_chunks(channels, chunks)
    }

    fn set_time_index(&self, index: TimeIndex) {
        self.inner.set_time_index(index)
    }

    fn dispatch_times<O: TimesOp>(&self, op: O) -> O::Out {
        self.inner.dispatch_times(op)
    }

    fn transform(&self, channel: usize) -> (f64, f64) {
        let (s0, o0) = self.inner.transform(channel);
        let (s, o) = self.transform[channel];
        (s0 * s, o0 * s + o)
    }

    fn layout_id(&self) -> Vec<u8> {
        self.id.clone()
    }

    fn prefetch(&self, ranges: &[Range<usize>]) {
        Channels::prefetch(&self.inner, ranges)
    }

    fn summarize_all(&self, start: usize, end: usize) -> Vec<Vec<crate::pyramid::Summary>> {
        if self.missing.iter().all(Mask::is_empty) {
            return self.inner.summarize_all(start, end);
        }
        // the inner one's block read would see the missing samples as numbers: summarize channel by channel
        struct Op(usize, usize);
        impl ChannelOp for Op {
            type Out = Vec<crate::pyramid::Summary>;
            fn run<T: crate::Times + ?Sized, S: Samples + ?Sized>(self, times: &T, values: &S) -> Self::Out {
                crate::pyramid::summarize(times, values, self.0, self.1)
            }
        }
        (0..self.inner.describe().channels.len()).map(|c| self.dispatch(c, Op(start, end))).collect()
    }

    fn missing_mask(&self, channel: usize) -> Mask {
        self.missing[channel].clone()
    }
}

#[cfg(test)]
// a mask of one run is meant (`vec![1..2]`), not a vector of the numbers 1 and 2
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::recording::{ChannelInfo, TimeSource};
    use crate::{Recording, Viewport};

    /// Two f64 channels held in memory: the second one is "chunked", the first has its own scale and offset.
    #[derive(Debug)]
    struct Mem {
        info: RecordingInfo,
        times: Vec<i64>,
        cols: Vec<Vec<f64>>,
        index: Mutex<Vec<TimeIndex>>,
        prefetched: Mutex<Vec<Range<usize>>>,
    }

    impl Mem {
        fn new(a: Vec<f64>, b: Vec<f64>) -> Self {
            let channel = |name: &str| ChannelInfo {
                name: name.into(),
                unit: None,
                dtype: "f64",
                category: None,
                labels: Vec::new(),
            };
            let n = a.len();
            Self {
                info: RecordingInfo {
                    path: "mem".into(),
                    format: "memory".into(),
                    part: None,
                    samples: n,
                    time: TimeSource::Index,
                    t_first: Some(0),
                    t_last: Some(n as i64 - 1),
                    channels: vec![channel("a"), channel("b")],
                    skipped: Vec::new(),
                    notes: Vec::new(),
                },
                times: (0..n as i64).map(|i| i * 1_000_000_000).collect(),
                cols: vec![a, b],
                index: Mutex::new(Vec::new()),
                prefetched: Mutex::new(Vec::new()),
            }
        }
    }

    impl Channels for Mem {
        fn describe(&self) -> &RecordingInfo {
            &self.info
        }
        fn dispatch<O: ChannelOp>(&self, channel: usize, op: O) -> O::Out {
            op.run(&self.times, &self.cols[channel])
        }
        fn dispatch_times<O: TimesOp>(&self, op: O) -> O::Out {
            op.run(&self.times)
        }
        fn chunked(&self, channel: usize) -> bool {
            channel == 1
        }
        fn decode_chunks(&self, channels: &[usize], chunks: Range<usize>) -> Vec<Vec<Chunk>> {
            channels
                .iter()
                .map(|&c| chunks.clone().map(|k| Chunk::from_values(&[(10 * c + k) as u32])).collect())
                .collect()
        }
        fn set_time_index(&self, index: TimeIndex) {
            self.index.lock().unwrap().push(index);
        }
        fn transform(&self, channel: usize) -> (f64, f64) {
            if channel == 0 { (2.0, 1.0) } else { (1.0, 0.0) }
        }
        fn layout_id(&self) -> Vec<u8> {
            b"mem".to_vec()
        }
        fn prefetch(&self, ranges: &[Range<usize>]) {
            self.prefetched.lock().unwrap().extend_from_slice(ranges);
        }
    }

    /// A channel's values as the op sees them.
    struct Read(usize, usize);

    impl ChannelOp for Read {
        type Out = Vec<f64>;
        fn run<T: crate::Times + ?Sized, S: Samples + ?Sized>(self, _: &T, values: &S) -> Vec<f64> {
            values.range(self.0, self.1).map(|v| v.to_f64()).collect()
        }
    }

    fn adjust(name: &str, a: ChannelAdjust) -> Vec<(String, ChannelAdjust)> {
        vec![(name.to_string(), a)]
    }

    fn same(a: &[f64], b: &[f64]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x == y || (x.is_nan() && y.is_nan()))
    }

    #[test]
    fn a_default_adjustment_changes_nothing() {
        let a = ChannelAdjust::default();
        assert_eq!((a.scale, a.offset, a.lo, a.hi), (1.0, 0.0, None, None));
        assert!(a.values.is_empty() && a.when.is_none());
        assert!(a.is_identity() && !a.has_missing());
        assert!(!ChannelAdjust { scale: 2.0, ..Default::default() }.is_identity());
        assert!(!ChannelAdjust { offset: 0.5, ..Default::default() }.is_identity());
        // an empty condition marks nothing missing
        let empty = ChannelAdjust { when: Some(Mask::default()), ..Default::default() };
        assert!(empty.is_identity());
        let when = ChannelAdjust { when: Some(Mask::from_runs(vec![1..2])), ..Default::default() };
        assert!(when.has_missing() && !when.is_identity());
    }

    #[test]
    fn names_the_recording_lacks_and_identity_rules_are_ignored() {
        let inner = Mem::new(vec![1.0, 2.0], vec![3.0, 4.0]);
        let rules = vec![("nope".to_string(), ChannelAdjust { scale: 9.0, ..Default::default() })];
        let adj = Adjusted::new(inner, &rules);
        assert_eq!(Channels::layout_id(&adj), b"mem|adjusted".to_vec());
        assert_eq!(Channels::transform(&adj, 0), (2.0, 1.0));

        let inner = Mem::new(vec![1.0, 2.0], vec![3.0, 4.0]);
        let adj = Adjusted::new(inner, &adjust("b", ChannelAdjust::default()));
        assert_eq!(
            Channels::layout_id(&adj),
            b"mem|adjusted".to_vec(),
            "an identity rule adds nothing to the layout id"
        );
        assert!(Channels::missing_mask(&adj, 1).is_empty());
    }

    #[test]
    fn the_scale_and_offset_come_after_the_decoders_own() {
        let inner = Mem::new(vec![1.0, 2.0], vec![3.0, 4.0]);
        let adj = Adjusted::new(
            inner,
            &[("a".to_string(), ChannelAdjust { scale: 10.0, offset: 5.0, ..Default::default() })],
        );
        // shown = (stored × 2 + 1) × 10 + 5
        assert_eq!(Channels::transform(&adj, 0), (20.0, 15.0));
        assert_eq!(Channels::transform(&adj, 1), (1.0, 0.0));
        // the stored values are untouched
        assert_eq!(adj.dispatch(0, Read(0, 2)), vec![1.0, 2.0]);
        assert_eq!(adj.value_at(0, 1, &Held::default()), 2.0 * 20.0 + 15.0);
    }

    #[test]
    fn the_layout_id_carries_every_adjustment() {
        let id =
            |a: ChannelAdjust| Channels::layout_id(&Adjusted::new(Mem::new(vec![1.0], vec![2.0]), &adjust("a", a)));
        let base = ChannelAdjust { scale: 2.0, ..Default::default() };
        let ids = [
            id(base.clone()),
            id(ChannelAdjust { offset: 1.0, ..base.clone() }),
            id(ChannelAdjust { values: vec![-9999.0], ..base.clone() }),
            id(ChannelAdjust { lo: Some(0.0), ..base.clone() }),
            id(ChannelAdjust { hi: Some(0.0), ..base.clone() }),
            id(ChannelAdjust { when: Some(Mask::from_runs(vec![0..1])), ..base.clone() }),
            id(ChannelAdjust { when: Some(Mask::from_runs(vec![0..2])), ..base.clone() }),
        ];
        for (i, a) in ids.iter().enumerate() {
            for b in &ids[i + 1..] {
                assert_ne!(a, b, "a change is a new layout id");
            }
        }
        assert_eq!(ids[0], id(base), "the same adjustment gives the same id");
        // the tags: sentinel, low, high and condition runs are in the id after the scale and offset
        let lo_hi = id(ChannelAdjust { lo: Some(1.0), hi: Some(2.0), ..Default::default() });
        assert!(lo_hi.windows(1).any(|w| w[0] == b'l') && lo_hi.windows(1).any(|w| w[0] == b'h'));
        assert!(ids[5].contains(&b'w') && ids[2].contains(&b'v'));
    }

    #[test]
    fn missing_samples_read_as_nan_through_every_dispatch() {
        let a = vec![1.0, -9999.0, 3.0, f64::NAN, 200.0, 6.0, -50.0, 8.0];
        let rules = adjust(
            "a",
            ChannelAdjust {
                values: vec![-9999.0],
                lo: Some(0.0),
                hi: Some(100.0),
                when: Some(Mask::from_runs(vec![5..6])),
                ..Default::default()
            },
        );
        let adj = Adjusted::new(Mem::new(a.clone(), vec![0.0; 8]), &rules);
        let nan = f64::NAN;
        let want = [1.0, nan, 3.0, nan, nan, nan, nan, 8.0];
        assert!(same(&adj.dispatch(0, Read(0, 8)), &want));
        assert!(same(&adj.dispatch_held(0, &Held::default(), Read(2, 6)), &want[2..6]));
        // the other channel has no rule: its own values
        assert_eq!(adj.dispatch(1, Read(0, 2)), vec![0.0, 0.0]);
        assert_eq!(adj.dispatch_held(1, &Held::default(), Read(0, 2)), vec![0.0, 0.0]);
        // the sentinel, the out-of-range samples (4: above, 6: below) and the condition's one, as runs; the NaN
        // that was stored is not "adjusted" so it is not in the mask
        assert_eq!(Channels::missing_mask(&adj, 0).runs(), &[1..2, 4..7]);
        assert!(Channels::missing_mask(&adj, 1).is_empty());
    }

    #[test]
    fn a_condition_and_stored_rules_join_into_one_mask() {
        let rules = adjust(
            "a",
            ChannelAdjust { values: vec![5.0], when: Some(Mask::from_runs(vec![1..3, 6..7])), ..Default::default() },
        );
        let adj = Adjusted::new(Mem::new(vec![0.0, 0.0, 5.0, 5.0, 0.0, 0.0, 5.0], vec![0.0; 7]), &rules);
        assert_eq!(Channels::missing_mask(&adj, 0).runs(), &[1..4, 6..7], "touching runs join");
    }

    #[test]
    fn views_and_stats_skip_the_missing_samples() {
        let a = vec![1.0, 2.0, 1000.0, 4.0];
        let rules = adjust("a", ChannelAdjust { hi: Some(100.0), ..Default::default() });
        let adj = Adjusted::new(Mem::new(a, vec![0.0; 4]), &rules);
        let vp = Viewport { t0: 0, t1: 4_000_000_000, width_px: 10, raw_max: 100 };
        let trace = adj.trace(0, vp);
        // shown = stored × 2 + 1; the missing sample is a gap
        let y: Vec<f32> = trace.y.clone();
        assert_eq!(y[0], 3.0);
        assert_eq!(y[1], 5.0);
        assert!(y[2].is_nan());
        assert_eq!(y[3], 9.0);
    }

    #[test]
    fn summaries_leave_out_the_missing_samples() {
        let a: Vec<f64> = (0..600).map(|i| i as f64).collect();
        let b: Vec<f64> = (0..600).map(|i| (i % 7) as f64).collect();
        // nothing missing anywhere: the inner decoder's own summaries
        let plain = Adjusted::new(Mem::new(a.clone(), b.clone()), &[]);
        let inner = Mem::new(a.clone(), b.clone());
        let p = Channels::summarize_all(&plain, 0, 600);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0], Channels::summarize_all(&inner, 0, 600)[0]);
        assert_eq!(p[0].iter().map(|s| s.count).sum::<u64>(), 600);

        // channel a loses every sample from 100 up
        let adj = Adjusted::new(Mem::new(a, b), &adjust("a", ChannelAdjust { hi: Some(99.0), ..Default::default() }));
        let s = Channels::summarize_all(&adj, 0, 600);
        assert_eq!(s[0].iter().map(|x| x.count).sum::<u64>(), 100);
        assert_eq!(s[0][0].max, 99.0);
        assert_eq!(s[0][2].count, 0, "samples 512..600 are all missing");
        assert_eq!(s[1].iter().map(|x| x.count).sum::<u64>(), 600, "the other channel keeps its samples");
        assert_eq!(adj.summarize(0, 0, 256)[0].max, 99.0);
    }

    #[test]
    fn what_the_adjustment_does_not_change_goes_to_the_decoder() {
        let adj = Adjusted::new(Mem::new(vec![1.0, 2.0], vec![3.0, 4.0]), &[]);
        assert_eq!(adj.describe().format, "memory");
        assert!(!Channels::chunked(&adj, 0) && Channels::chunked(&adj, 1));
        let chunks = Channels::decode_chunks(&adj, &[0, 1], 2..4);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0][1].values::<u32>(), &[3]);
        assert_eq!(chunks[1][0].values::<u32>(), &[12]);
        assert!(Channels::decode_chunks(&adj, &[], 0..0).is_empty());

        Channels::set_time_index(&adj, TimeIndex(vec![0, 5]));
        assert_eq!(adj.inner.index.lock().unwrap().as_slice(), &[TimeIndex(vec![0, 5])]);
        Channels::prefetch(&adj, &[0..1, 4..9]);
        assert_eq!(adj.inner.prefetched.lock().unwrap().as_slice(), &[0..1, 4..9]);

        struct Len;
        impl TimesOp for Len {
            type Out = (usize, i64);
            fn run<T: crate::Times + ?Sized>(self, times: &T) -> (usize, i64) {
                (times.len(), times.at(1))
            }
        }
        assert_eq!(adj.dispatch_times(Len), (2, 1_000_000_000));
    }
}
