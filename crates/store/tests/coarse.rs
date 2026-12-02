//! The first view of a wide file (Dec 2): a full view of a long file whose pixels are too narrow for summaries to
//! pay read every raw sample in view, and an interleaved file's samples are its whole size (580 MB of 773 f64
//! channels read in 21 s from a slow USB disk to draw one pane). The coarse first view now comes from the pyramid
//! alone; the exact one follows.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use tlmbench_core::pyramid::{Summary, build_levels, level_lengths, summarize};
use tlmbench_core::{
    ChannelInfo, ChannelOp, Channels, RateTimes, RecordingInfo, Samples, TimeSource, Times, TimesOp, Viewport,
};
use tlmbench_store::{MemoryPyramid, Opened, Precision, Store};

/// Values that count every sample read (as an interleaved file's would be: each one a record's page).
struct Counted<'a> {
    v: &'a [f64],
    reads: &'a AtomicUsize,
}

impl Samples for Counted<'_> {
    type Item = f64;
    fn len(&self) -> usize {
        self.v.len()
    }
    fn get(&self, i: usize) -> f64 {
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.v[i]
    }
    fn range(&self, start: usize, end: usize) -> impl DoubleEndedIterator<Item = f64> + ExactSizeIterator + Clone {
        self.reads.fetch_add(end - start, Ordering::Relaxed);
        self.v[start..end].iter().copied()
    }
}

#[derive(Debug)]
struct Wide {
    info: RecordingInfo,
    times: RateTimes,
    values: Vec<Vec<f64>>,
    reads: Arc<AtomicUsize>,
}

impl Channels for Wide {
    fn describe(&self) -> &RecordingInfo {
        &self.info
    }
    fn dispatch<O: ChannelOp>(&self, channel: usize, op: O) -> O::Out {
        op.run(&self.times, &Counted { v: &self.values[channel], reads: &self.reads })
    }
    fn dispatch_times<O: TimesOp>(&self, op: O) -> O::Out {
        op.run(&self.times)
    }
    fn layout_id(&self) -> Vec<u8> {
        Vec::new()
    }
}

/// A full view of 96,000 samples over 1,500 pixels (64 a pixel, as the owner's 580 MB file): coarse, it reads no
/// sample, only summaries (O(pyramid), not O(file)), and shows every extreme; exact, it reads them all.
#[test]
fn a_coarse_full_view_of_a_long_file_reads_the_summaries_not_the_samples() {
    let (n, channels) = (96_000usize, 3usize);
    let times = RateTimes::from_rate(0, 1000.0, n);
    let values: Vec<Vec<f64>> =
        (0..channels).map(|c| (0..n).map(|i| ((i * (c + 3)) % 977) as f64 - (c * 10) as f64).collect()).collect();
    let mut spiked = values;
    spiked[1][54_321] = 1e6; // a spike the coarse view must show
    let info = RecordingInfo {
        path: PathBuf::from("wide"),
        format: "test".into(),
        part: None,
        samples: n,
        time: TimeSource::Rate { hz: 1000.0 },
        t_first: Some(0),
        t_last: Some(times.at(n - 1)),
        channels: (0..channels)
            .map(|c| ChannelInfo {
                name: format!("c{c}"),
                unit: None,
                dtype: "f64",
                category: None,
                labels: Vec::new(),
            })
            .collect(),
        skipped: Vec::new(),
        notes: Vec::new(),
    };
    let levels: Vec<Vec<Vec<Summary>>> =
        spiked.iter().map(|v| build_levels(summarize(&times, v.as_slice(), 0, n))).collect();
    let pyramid = MemoryPyramid {
        channels: levels
            .iter()
            .map(|ls| ls.iter().flat_map(|l| bytemuck::cast_slice::<_, u8>(l).to_vec()).collect())
            .collect(),
        lens: level_lengths(n),
        done: n,
        gaps: Default::default(),
    };
    let reads = Arc::new(AtomicUsize::new(0));
    let rec = Wide { info, times, values: spiked.clone(), reads: reads.clone() };
    let mem = Store::in_memory(64 << 20);
    let o = Opened::in_memory(&mem, Box::new(rec), Some(pyramid));
    let count = |_: &Opened| reads.load(Ordering::Relaxed);

    let vp = Viewport { t0: 0, t1: times.at(n - 1) + 1, width_px: 1500, raw_max: 0 };
    let views = o.views(&[0, 1, 2], vp, &[], Precision::Coarse);
    let summaries = n.div_ceil(256);
    // the times of a few samples a summary, and no value
    assert_eq!(count(&o), 0, "a coarse full view read sample values");
    for v in &views {
        assert!(v.coarse && v.from_pyramid, "channel {} not from the summaries", v.channel);
        assert!(!v.trace.t.is_empty() && v.trace.t.len() <= 4 * summaries + 4, "{} points", v.trace.t.len());
        assert!(v.trace.t.is_sorted(), "times go back");
        let (lo, hi) =
            spiked[v.channel].iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), &x| (l.min(x), h.max(x)));
        let shown = v.trace.y.iter().filter(|y| !y.is_nan());
        let (slo, shi) = shown.fold((f32::INFINITY, f32::NEG_INFINITY), |(l, h), &y| (l.min(y), h.max(y)));
        assert_eq!((slo as f64, shi as f64), (lo, hi), "channel {}: an extreme is hidden", v.channel);
        // every point is a real sample at its own time
        for (&t, &y) in v.trace.t.iter().zip(&v.trace.y) {
            let i = times.lower_bound(t);
            assert_eq!((times.at(i), y), (t, spiked[v.channel][i] as f32));
        }
    }

    // the exact view that follows reads every sample in view
    let exact = o.views(&[1], vp, &[], Precision::Exact);
    assert!(!exact[0].coarse);
    assert!(count(&o) >= n, "an exact view read {} of {n} samples", count(&o));

    // a short view (fewer samples than 16 summaries) stays raw and exact even when coarse is asked
    let short = Viewport { t0: 0, t1: times.at(3000), width_px: 1500, raw_max: 0 };
    assert!(!o.view(0, short, 3.0, Precision::Coarse).coarse);
}
