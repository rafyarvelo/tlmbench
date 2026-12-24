//! The store end to end: builds, reopens, resumes, queries, and never writes beside the data.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use tlmbench_core::{TraceKind, Viewport};
use tlmbench_decode::descriptor::TimeUnit;
use tlmbench_decode::descriptor::{DType, Descriptor, Endian, Field, SCHEMA, TimeSpec};
use tlmbench_decode::reference;
use tlmbench_store::{Limits, Precision, Request, Status, Store};

/// Samples per channel: a little over three 4^10-sample blocks.
const N: usize = 3 * (1 << 20) + 12_345;

fn value(c: usize, i: usize) -> f32 {
    let x = (i as f32 * 0.0007 * (c + 1) as f32).sin() * 10.0 + ((i * 7919 + c) % 101) as f32 * 0.01;
    match i {
        _ if i.is_multiple_of(400_009) => 50.0,
        _ if (2_000_000..2_005_000).contains(&i) => f32::NAN,
        _ => x,
    }
}

/// A two-channel interleaved .tlm at 10 kHz in `dir`.
fn recording(dir: &Path) -> PathBuf {
    let field = |name: &str, offset| Field {
        name: name.into(),
        dtype: DType::F32,
        offset,
        unit: None,
        scale: 1.0,
        value_offset: 0.0,
        category: None,
        bits: None,
        plugin: None,
        size: 0,
        params: None,
    };
    let desc = Descriptor {
        sequence: None,
        files: Vec::new(),
        packet_types: Vec::new(),
        events: Vec::new(),
        companion: None,
        packets: None,
        schema: SCHEMA,
        name: None,
        endian: Endian::Little,
        header_size: 0,
        record_size: 8,
        time: TimeSpec::Rate { rate_hz: 10_000.0, t0_ns: 1_700_000_000_000_000_000 },
        fields: vec![field("a", 0), field("b", 4)],
    };
    let path = dir.join("rec.tlm");
    let mut w = std::io::BufWriter::new(fs::File::create(&path).unwrap());
    reference::write_header(&mut w, &desc).unwrap();
    for i in 0..N {
        w.write_all(&value(0, i).to_le_bytes()).unwrap();
        w.write_all(&value(1, i).to_le_bytes()).unwrap();
    }
    w.flush().unwrap();
    path
}

/// Path → (size, modified) for every file under `dir`.
fn snapshot(dir: &Path) -> Vec<(PathBuf, u64, std::time::SystemTime)> {
    let mut out: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| {
            let m = e.metadata().unwrap();
            (e.path(), m.len(), m.modified().unwrap())
        })
        .collect();
    out.sort();
    out
}

/// Equal traces, NaN (a gap) equal to NaN.
fn same(a: &tlmbench_core::Trace, b: &tlmbench_core::Trace) -> bool {
    (a.kind, a.bucket_ns, &a.t) == (b.kind, b.bucket_ns, &b.t)
        && a.y.iter().map(|y| y.to_bits()).eq(b.y.iter().map(|y| y.to_bits()))
}

fn views(first: i64, last: i64) -> Vec<Viewport> {
    let span = last - first;
    let mut out = vec![Viewport { t0: first, t1: last + 1, width_px: 1999, raw_max: 0 }];
    for k in 1..12i64 {
        let t0 = first + span * k / 13 - 777_777 * k;
        out.push(Viewport { t0, t1: t0 + span / (k * k * 3) + 1, width_px: 300 + 97 * k as u32, raw_max: 0 });
    }
    out
}

#[test]
fn builds_reopens_and_answers_like_raw_samples() {
    let data = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let path = recording(data.path());
    let before = snapshot(data.path());
    let store = Store::new(Some(cache.path()));

    let opened = store.open(&path, None).unwrap();
    assert_eq!(opened.status(), Status::Missing);
    let mut calls = 0;
    opened
        .build(&mut |done, total| {
            calls += 1;
            assert!(done <= total && total == N as u64);
        })
        .unwrap();
    assert!(calls >= 4, "progress after each block");
    assert_eq!(opened.status(), Status::Built);
    let info = opened.recording().info().clone();
    let (first, last) = (info.t_first.unwrap(), info.t_last.unwrap());
    for vp in views(first, last) {
        for c in 0..2 {
            let v = opened.view(c, vp, 4.0, Precision::Exact);
            assert!(same(&v.trace, &opened.recording().trace(c, vp)), "channel {c}, {vp:?}");
            assert!(v.from_pyramid && v.built_until.is_none());
        }
    }
    let vp = Viewport { t0: first, t1: last + 1, width_px: 1999, raw_max: 0 };
    let coarse = opened.views(&[0, 1], vp, &[4.0, 4.0], Precision::Coarse);
    assert!(coarse.iter().all(|v| v.coarse && v.from_pyramid));
    assert!(coarse[0].trace.y.contains(&50.0), "coarse views keep every spike too");
    let whole = opened.view(0, vp, 4.0, Precision::Exact);
    assert!(!whole.coarse);
    assert_eq!(whole.trace.kind, TraceKind::M4);
    assert!(whole.trace.y.iter().any(|y| y.is_nan()), "the NaN run is a gap");
    assert!(whole.trace.y.contains(&50.0), "every spike is kept");

    // stats against brute force
    let (a, b) = (123_457usize, 2_765_432usize);
    let st = opened.stats(&[1], opened.recording().time_at(a), opened.recording().time_at(b)).unwrap().remove(0);
    let real: Vec<f64> = (a..b).map(|i| value(1, i)).filter(|v| !v.is_nan()).map(f64::from).collect();
    assert_eq!(st.count, real.len() as u64);
    assert_eq!(st.max.unwrap().0, real.iter().copied().fold(f64::MIN, f64::max));
    assert!((st.mean - real.iter().sum::<f64>() / real.len() as f64).abs() < 1e-9);

    // nearest sample
    let t = opened.recording().time_at(1000) + 40_000; // 0.4 of a period after sample 1000
    assert_eq!(opened.nearest(0, t).map(|(i, _, _)| i), Some(1000));
    drop(opened);

    // a second open reads the built pyramid without building
    let again = store.open(&path, None).unwrap();
    assert_eq!(again.status(), Status::Built);
    assert_eq!(snapshot(data.path()), before, "nothing written beside the data");
}

#[test]
fn an_interrupted_build_resumes_where_it_stopped() {
    let data = tempfile::tempdir().unwrap();
    let path = recording(data.path());
    let (c1, c2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());

    // build in one go in c1, for reference
    let whole = Store::new(Some(c1.path())).open(&path, None).unwrap();
    whole.build(&mut |_, _| {}).unwrap();

    // in c2, stop after the second block
    let store = Store::new(Some(c2.path()));
    let first = store.open(&path, None).unwrap();
    let blocks = std::cell::Cell::new(0);
    first
        .build(&mut |done, _| {
            if done > 0 {
                blocks.set(blocks.get() + 1);
            }
            if blocks.get() == 2 {
                first.cancel();
            }
        })
        .unwrap();
    assert_eq!(first.status(), Status::Building { done: 2 << 20, total: N as u64 });
    // views are exact meanwhile: from the built blocks, raw beyond
    let info = first.recording().info().clone();
    for vp in views(info.t_first.unwrap(), info.t_last.unwrap()) {
        let v = first.view(1, vp, 4.0, Precision::Exact);
        assert!(same(&v.trace, &first.recording().trace(1, vp)), "{vp:?}");
        assert!(v.built_until.is_some());
    }
    drop(first);
    let building: Vec<_> = store.entries().unwrap().into_iter().filter(|e| e.building).collect();
    assert_eq!(building.len(), 1);

    let second = store.open(&path, None).unwrap();
    let mut starts = None;
    second
        .build(&mut |done, _| {
            starts.get_or_insert(done);
        })
        .unwrap();
    assert_eq!(starts, Some(2 << 20), "resumed after two blocks");
    assert_eq!(second.status(), Status::Built);
    let dir = |root: &Path| root.join("pyr/v3").join(second.key());
    for f in ["levels.pyr", "gaps.bin"] {
        assert_eq!(fs::read(dir(c1.path()).join(f)).unwrap(), fs::read(dir(c2.path()).join(f)).unwrap(), "{f}");
    }
}

/// Zoomed views of an interleaved file read through decoded chunks: the same traces, stats and values as in place,
/// with the chunk cache within its budget.
#[test]
fn chunked_reads_answer_like_reads_in_place() {
    let data = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let path = recording(data.path());
    let chunk_bytes = 4 * tlmbench_core::chunks::CHUNK_SAMPLES as u64;
    let chunked = Store::new(Some(cache.path())).with_chunk_budget(80 * chunk_bytes);
    let in_place = Store::new(Some(cache.path())).with_chunk_budget(0);
    let a = chunked.open(&path, None).unwrap();
    a.build(&mut |_, _| {}).unwrap();
    let b = in_place.open(&path, None).unwrap();
    let (first, last) = (a.recording().info().t_first.unwrap(), a.recording().info().t_last.unwrap());
    for vp in views(first, last) {
        for p in [Precision::Exact, Precision::Coarse] {
            for (x, y) in a.views(&[0, 1], vp, &[4.0, 4.0], p).iter().zip(&b.views(&[0, 1], vp, &[4.0, 4.0], p)) {
                assert!(same(&x.trace, &y.trace), "{vp:?} {p:?}");
            }
        }
        assert!(chunked.chunk_cache().bytes() <= 80 * chunk_bytes);
    }
    assert!(!chunked.chunk_cache().is_empty(), "zoomed views decoded chunks");
    assert!(in_place.chunk_cache().is_empty());
    // a 1M-sample view: chunks 1 to 16 of each channel, decoded together
    chunked.chunk_cache().clear();
    let t = |i: usize| a.recording().time_at(i);
    a.views(&[0, 1], Viewport { t0: t(70_000), t1: t(1_070_000), width_px: 1736, raw_max: 0 }, &[], Precision::Exact);
    assert_eq!(chunked.chunk_cache().len(), 2 * 16);
    let (i, j) = (12_345, 2_999_999);
    let st = |o: &tlmbench_store::Opened| o.stats(&[0, 1], t(i), t(j)).unwrap();
    for (x, y) in st(&a).iter().zip(&st(&b)) {
        assert_eq!((x.count, x.min, x.max), (y.count, y.min, y.max));
        assert!((x.mean - y.mean).abs() < 1e-9);
    }
    let at = t(2_100_000) + 3;
    assert_eq!(a.values_at(&[0, 1], at), b.values_at(&[0, 1], at));
    drop(a);
    assert!(chunked.chunk_cache().is_empty(), "closing forgets its chunks");
}

/// A batch answers each entry (its own channels, span and width) as a view of it alone would.
#[test]
fn a_batch_answers_like_its_entries_alone() {
    let data = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let path = recording(data.path());
    let store = Store::new(Some(cache.path()));
    let o = store.open(&path, None).unwrap();
    o.build(&mut |_, _| {}).unwrap();
    let t = |i: usize| o.recording().time_at(i);
    let zoomed = |w| Viewport { t0: t(1_000_000), t1: t(1_400_000), width_px: w, raw_max: 0 };
    let whole = Viewport { t0: t(0), t1: t(N - 1) + 1, width_px: 1200, raw_max: 0 };
    let requests = [
        Request { channels: vec![0], gap_factors: vec![4.0], vp: zoomed(900), connect_gaps: false },
        Request { channels: vec![1, 0], gap_factors: vec![], vp: zoomed(437), connect_gaps: false },
        Request { channels: vec![1], gap_factors: vec![4.0], vp: whole, connect_gaps: false },
    ];
    for p in [Precision::Coarse, Precision::Exact] {
        let batch = o.view_batch(&requests, p);
        assert_eq!(batch.len(), 3);
        for (r, views) in requests.iter().zip(&batch) {
            let alone = o.views(&r.channels, r.vp, &r.gap_factors, p);
            assert_eq!(views.iter().map(|v| v.channel).collect::<Vec<_>>(), r.channels);
            assert!(views.iter().zip(&alone).all(|(a, b)| same(&a.trace, &b.trace) && a.coarse == b.coarse));
        }
    }
}

/// Each channel breaks its line at its own gap factor, from the one gap index (nothing is rebuilt).
#[test]
fn gap_factors_apply_per_channel() {
    let data = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let field = |name: &str, dtype, offset| Field {
        name: name.into(),
        dtype,
        offset,
        unit: None,
        scale: 1.0,
        value_offset: 0.0,
        category: None,
        bits: None,
        plugin: None,
        size: 0,
        params: None,
    };
    let desc = Descriptor {
        sequence: None,
        files: Vec::new(),
        packet_types: Vec::new(),
        events: Vec::new(),
        companion: None,
        packets: None,
        schema: SCHEMA,
        name: None,
        endian: Endian::Little,
        header_size: 0,
        record_size: 12,
        time: TimeSpec::Field { field: "t".into(), unit: TimeUnit::Us, t0_ns: 0, channel: false },
        fields: vec![field("t", DType::I64, 0), field("a", DType::F32, 8)],
    };
    let path = data.path().join("gaps.tlm");
    let mut w = std::io::BufWriter::new(fs::File::create(&path).unwrap());
    reference::write_header(&mut w, &desc).unwrap();
    // 100 µs steps, with a 3× jump before sample 3000 and a 6× jump before sample 6000
    let mut t = 0i64;
    for i in 0..10_000 {
        t += match i {
            3000 => 300,
            6000 => 600,
            _ => 100,
        };
        w.write_all(&t.to_le_bytes()).unwrap();
        w.write_all(&((i % 17) as f32).to_le_bytes()).unwrap();
    }
    w.flush().unwrap();
    drop(w);
    let store = Store::new(Some(cache.path()));
    let o = store.open(&path, None).unwrap();
    o.build(&mut |_, _| {}).unwrap();
    // the time column's chunk index is kept with the pyramid, and searches through it find the same samples
    let index = fs::read(cache.path().join("pyr/v3").join(o.key()).join("times.bin")).unwrap();
    assert_eq!(index.len(), 8);
    drop(o);
    let o = store.open(&path, None).unwrap();
    assert_eq!(o.status(), Status::Built);
    let vp = Viewport { t0: 0, t1: t * 1000 + 1, width_px: 100, raw_max: 0 };
    let gaps = |f: f64| o.view(0, vp, f, Precision::Exact).trace.y.iter().filter(|y| y.is_nan()).count();
    assert_eq!((gaps(2.0), gaps(4.0), gaps(8.0)), (2, 1, 0));
    let both = o.views(&[0, 0], vp, &[2.0, 8.0], Precision::Exact);
    let nan = |k: usize| both[k].trace.y.iter().filter(|y| y.is_nan()).count();
    assert_eq!((nan(0), nan(1)), (2, 0));
    assert_eq!(gaps(1.0), 2, "factors below 2 count as 2");
}

#[test]
fn eviction_keeps_what_is_in_use() {
    let data = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let path = recording(data.path());
    let store = Store::new(Some(cache.path()));
    let opened = store.open(&path, None).unwrap();
    opened.build(&mut |_, _| {}).unwrap();
    // a stale entry from an older recording, in an older layout
    let stale = cache.path().join("pyr/v1/0123456789abcdef0123456789abcdef");
    fs::create_dir_all(&stale).unwrap();
    fs::write(stale.join("c0.pyr"), vec![0u8; 4096]).unwrap();

    // keep-newest off: the stale folder is newer than the pyramid (it has no `opened` marker)
    store.set_limits(Limits { cap: 1, min_free: 0, keep_newest: false });
    let removed = store.evict().unwrap();
    assert_eq!(removed, vec![stale]);
    assert!(cache.path().join("pyr/v3").join(opened.key()).is_dir(), "in use: kept");
    drop(opened);
    let removed = store.evict().unwrap();
    assert_eq!(removed.len(), 1, "no longer in use: evicted");
}

#[test]
fn eviction_keeps_a_packet_index_while_its_source_is_open() {
    // Gate 4 (Nov 23): on a disk under `min_free`, building a 10 GB packet file's pyramid evicted the packet index it
    // had just built, so every reopen decoded the whole file again (53 s instead of 0.04 s)
    let data = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let path = recording(data.path());
    let store = Store::new(Some(cache.path()));
    let opened = store.open(&path, None).unwrap();
    let fp = tlmbench_decode::cache::fingerprint(&path).unwrap();
    let entry = |kind: &str, name: &str, marker: &str| {
        let dir = cache.path().join(kind).join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("index.bin"), vec![0u8; 4096]).unwrap();
        fs::write(dir.join("opened"), marker).unwrap();
        dir
    };
    let ours = entry("packets", "0123456789abcdef0123456789abcdef", &fp);
    let plugin = entry("plugin", "1123456789abcdef0123456789abcdef", &fp);
    let other = entry("packets", "2123456789abcdef0123456789abcdef", "ffffffffffffffffffffffffffffffff");
    let unnamed = entry("payload", "3123456789abcdef0123456789abcdef", "");

    store.set_limits(Limits { cap: 0, min_free: u64::MAX, keep_newest: false });
    let mut removed = store.evict().unwrap();
    removed.sort();
    let mut want = vec![other, unnamed];
    want.sort();
    assert_eq!(removed, want, "entries of sources nobody has open go");
    assert!(ours.is_dir() && plugin.is_dir(), "the open source's packet index and plugin decode stay");
    drop(opened);
    let removed = store.evict().unwrap();
    assert!(removed.contains(&ours) && removed.contains(&plugin), "closed: they age out like any entry");
}

#[test]
#[allow(clippy::single_range_in_vec_init)]
fn a_tabs_mask_makes_samples_missing_in_its_views_stats_and_values_only() {
    use tlmbench_core::mask::Mask;
    let data = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let path = recording(data.path());
    let store = Store::new(Some(cache.path()));
    let opened = store.open(&path, None).unwrap();
    opened.build(&mut |_, _| {}).unwrap();
    let info = opened.recording().info().clone();
    let (first, last) = (info.t_first.unwrap(), info.t_last.unwrap());
    let vp = Viewport { t0: first, t1: last + 1, width_px: 1500, raw_max: 0 };
    let unmasked = opened.view(0, vp, 4.0, Precision::Exact);
    let stats_all = opened.stats(&[0], first, last + 1).unwrap().pop().unwrap();

    // two tables of tab "a": the first 1M samples, and 100k samples in the middle (which the first doesn't touch);
    // tab "b"'s table (the same number) leaves out the last million, at the same time
    opened.set_mask("a", 1, Some(Mask::from_runs(vec![0..1_000_000])));
    opened.set_mask("a", 2, Some(Mask::from_runs(vec![2_500_000..2_600_000])));
    opened.set_mask("b", 1, Some(Mask::from_runs(vec![N - 1_000_000..N])));
    let mask = opened.mask("a");
    assert_eq!(mask.runs().to_vec(), vec![0..1_000_000, 2_500_000..2_600_000]);
    assert_eq!(opened.mask("b").runs().to_vec(), vec![N - 1_000_000..N]);
    assert!(opened.mask("c").is_empty(), "a tab with no table masking has no mask");

    let kept = |i: usize| i >= 1_000_000 && !(2_500_000..2_600_000).contains(&i);
    let want: Vec<f64> = (0..N).filter(|&i| kept(i)).map(|i| value(0, i) as f64).filter(|v| !v.is_nan()).collect();
    let s = opened.stats_masked(&[0], first, last + 1, &mask).unwrap().pop().unwrap();
    assert_eq!(s.count, want.len() as u64);
    assert_eq!(s.max.unwrap().0, want.iter().cloned().fold(f64::MIN, f64::max));
    assert_eq!(s.min.unwrap().0, want.iter().cloned().fold(f64::MAX, f64::min));
    let mean = want.iter().sum::<f64>() / want.len() as f64;
    assert!((s.mean - mean).abs() < 1e-6, "{} vs {mean}", s.mean);
    // a span entirely excluded has no samples
    let none = opened.stats_masked(&[0], first, first + 1_000_000, &mask).unwrap().pop().unwrap();
    assert_eq!((none.count, none.min), (0, None));
    // tab "b" sees its own: every sample but its last million, the first million included
    let b = opened.stats_masked(&[0], first, last + 1, &opened.mask("b")).unwrap().pop().unwrap();
    let want_b = (0..N - 1_000_000).filter(|&i| !(value(0, i) as f64).is_nan()).count();
    assert_eq!(b.count, want_b as u64);
    let b_first = opened.stats_masked(&[0], first, first + 1_000_000, &opened.mask("b")).unwrap().pop().unwrap();
    assert!(b_first.count > 0, "tab b's view of tab a's masked span is whole");
    // and a request with no mask (another tab, the CLI, an export) every sample
    assert_eq!(opened.stats(&[0], first, last + 1).unwrap().pop().unwrap().count, stats_all.count);

    let t_of = |i: usize| opened.recording().time_at(i);
    let req = || tlmbench_store::Request { channels: vec![0], gap_factors: vec![4.0], vp, connect_gaps: false };
    let view_in = |m: &Mask, p: Precision| opened.view_batch_masked(&[req()], p, m).pop().unwrap().pop().unwrap();
    let masked = view_in(&mask, Precision::Exact);
    assert!(!masked.from_pyramid);
    let finite = |t: &tlmbench_core::Trace, from: i64, to: i64| {
        t.t.iter().zip(&t.y).any(|(&t, y)| t >= from && t < to && y.is_finite())
    };
    assert!(!finite(&masked.trace, first, t_of(1_000_000) - 2_000_000), "nothing drawn over the first million");
    assert!(!finite(&masked.trace, t_of(2_500_000) + 2_000_000, t_of(2_600_000) - 2_000_000), "or the second run");
    assert!(finite(&masked.trace, t_of(1_100_000), t_of(2_400_000)), "the rest is drawn");
    // a coarse request is answered the same way: summaries can't tell which samples are left
    assert!(!view_in(&mask, Precision::Coarse).from_pyramid);
    // the same view for tab "b" at the same time: its first million drawn, its last not
    let in_b = view_in(&opened.mask("b"), Precision::Exact);
    assert!(finite(&in_b.trace, first, t_of(1_000_000) - 2_000_000), "tab b draws what tab a leaves out");
    assert!(!finite(&in_b.trace, t_of(N - 1_000_000) + 2_000_000, last), "and leaves out its own");
    // the unmasked view still comes from the pyramid, the same as before any mask
    let plain = opened.view(0, vp, 4.0, Precision::Exact);
    assert!(plain.from_pyramid && same(&plain.trace, &unmasked.trace));

    // values at a cursor inside a mask are missing, for that tab only
    let (_, _, v) = opened.values_at_masked(&[0, 1], t_of(500_000), &mask).unwrap();
    assert!(v.iter().all(|x| x.is_nan()));
    let (_, _, v) = opened.values_at_masked(&[0], t_of(500_000), &opened.mask("b")).unwrap();
    assert_eq!(v[0], value(0, 500_000) as f64);
    let (_, _, v) = opened.values_at_masked(&[0], t_of(1_500_000), &mask).unwrap();
    assert_eq!(v[0], value(0, 1_500_000) as f64);

    // taking a table's mask back leaves the tab's other table's, and the other tab's
    opened.set_mask("a", 1, None);
    assert_eq!(opened.mask("a").runs().to_vec(), vec![2_500_000..2_600_000]);
    opened.set_mask("a", 2, None);
    assert!(opened.mask("a").is_empty());
    assert!(!opened.mask("b").is_empty());
    // a closed tab's masks go with it
    opened.drop_masks(|s| s == "b");
    assert!(opened.mask("b").is_empty());
    assert!(same(&view_in(&opened.mask("a"), Precision::Exact).trace, &unmasked.trace));
    let again = opened.stats(&[0], first, last + 1).unwrap().pop().unwrap();
    assert_eq!((again.count, again.max), (stats_all.count, stats_all.max));
}

#[test]
fn a_widget_frame_answers_value_min_max_and_run_start_in_one_call() {
    use tlmbench_store::widgets::WidgetReq;
    let data = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let path = recording(data.path());
    let store = Store::new(Some(cache.path()));
    let opened = store.open(&path, None).unwrap();
    // before the build: values and runs answer, min and max wait for the exact statistics
    let t_of = |i: usize| opened.recording().time_at(i);
    let reqs = [
        WidgetReq { channel: 0, minmax: true, run: true, trace: 0 },
        WidgetReq { channel: 1, minmax: false, run: false, trace: 110 },
    ];
    let view = (t_of(1_000_000), t_of(1_500_000));
    let f = opened.widgets_frame(t_of(1_200_000), view, &reqs).unwrap();
    assert_eq!(f.index, 1_200_000);
    assert_eq!(f.widgets[0].value, Some(value(0, 1_200_000) as f64));
    assert_eq!(f.widgets[1].value, Some(value(1, 1_200_000) as f64));
    assert_eq!((f.widgets[0].min, f.widgets[0].max), (None, None));
    assert_eq!(f.widgets[0].run_start, Some(t_of(1_200_000)), "every sample differs: a run of one");
    assert_eq!(f.widgets[1].run_start, None, "not asked for");
    assert!(f.widgets[0].trace.is_empty());
    let tr = &f.widgets[1].trace;
    assert!(tr.len() > 50 && tr.len() <= 4 * 110 + 20, "a trace of about a pixel column per point: {}", tr.len());
    assert!(tr.iter().all(|p| (-0.01..=1.01).contains(&p.0) || p.0.is_nan()), "x is a fraction of the view");

    opened.build(&mut |_, _| {}).unwrap();
    let f = opened.widgets_frame(t_of(1_200_000), view, &reqs).unwrap();
    let seen: Vec<f64> = (1_000_000..=1_200_000).map(|i| value(0, i) as f64).collect();
    assert_eq!(f.widgets[0].min, Some(seen.iter().cloned().fold(f64::MAX, f64::min)));
    assert_eq!(f.widgets[0].max, Some(seen.iter().cloned().fold(f64::MIN, f64::max)));
    assert_eq!(f.widgets[1].min, None);

    // inside the run of missing samples the value is missing and the run began at its first sample
    let f = opened.widgets_frame(t_of(2_002_000), (t_of(1_900_000), t_of(2_100_000)), &reqs).unwrap();
    assert_eq!(f.widgets[0].value, None);
    assert_eq!(f.widgets[0].run_start, Some(t_of(2_000_046)), "2,000,045 holds the 50.0 spike");
    // a time past the view's end reads the view's span only
    let f = opened.widgets_frame(t_of(1_800_000), view, &reqs).unwrap();
    let all: Vec<f64> = (1_000_000..1_500_000).map(|i| value(0, i) as f64).collect();
    assert_eq!(f.widgets[0].max, Some(all.iter().cloned().fold(f64::MIN, f64::max)));
}

#[test]
fn xy_points_pair_by_time_reduce_on_a_grid_and_follow_the_zoom() {
    use tlmbench_store::xy::XyReq;
    let data = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let path = recording(data.path());
    let store = Store::new(Some(cache.path()));
    let opened = store.open(&path, None).unwrap();
    let t_of = |i: usize| opened.recording().time_at(i);
    let q = XyReq {
        x: 0,
        ys: vec![1],
        t0: t_of(100_000),
        t1: t_of(200_000),
        rect: None,
        grid: (16, 8),
        max_points: 1_000_000,
    };
    let r = opened.xy_points(&q);
    let all: Vec<(f64, f64)> = (100_000..200_000).map(|i| (value(0, i) as f64, value(1, i) as f64)).collect();
    let rg = r.range.unwrap();
    assert_eq!(rg[0], all.iter().map(|p| p.0).fold(f64::MAX, f64::min));
    assert_eq!(rg[3], all.iter().map(|p| p.1).fold(f64::MIN, f64::max));
    let s = &r.series[0];
    assert!(s.x.len() < all.len() / 2, "reduced: {} of {}", s.x.len(), all.len());
    assert!(s.x.len() > 100);
    assert_eq!((s.x[0], s.y[0]), all[0], "the first sample starts the line");
    assert_eq!(s.t[0], t_of(100_000));
    assert!(s.t.windows(2).all(|w| w[0] < w[1]), "in time order");
    // every point is a real sample pair
    assert!(s.x.iter().zip(&s.y).all(|(&x, &y)| all.contains(&(x, y))));

    // a zoom returns the points in it and the neighbours that connect them
    let rect = [rg[0] + (rg[1] - rg[0]) * 0.4, rg[0] + (rg[1] - rg[0]) * 0.6, rg[2], rg[3]];
    let z = opened.xy_points(&XyReq { rect: Some(rect), ..q.clone() });
    let zs = &z.series[0];
    assert!(zs.x.len() < s.x.len());
    let in_rect = |x: f64| x >= rect[0] && x <= rect[1];
    assert!(zs.x.iter().filter(|&&x| in_rect(x)).count() >= all.iter().filter(|p| in_rect(p.0)).count() / 40);
    // missing samples break the line with one NaN pair per stretch (the spike at 2,000,045 splits this one in two)
    let g = opened.xy_points(&XyReq { t0: t_of(1_999_000), t1: t_of(2_006_000), ..q.clone() });
    let gs = &g.series[0];
    assert_eq!(gs.x.iter().filter(|x| x.is_nan()).count(), 2);
    assert!(gs.x.iter().zip(&gs.y).all(|(x, y)| x.is_nan() == y.is_nan()));
    // past max_points every n-th point is kept
    let m = opened.xy_points(&XyReq { max_points: 50, ..q.clone() });
    assert!(m.sampled && m.series[0].x.len() <= 60);
}

/// A MAT file opened again with other import settings (no time array, an assumed rate) is decoded with them: its
/// cache entries are its settings' own, as a CSV's are (owner, rc.7 14.17: Import settings… on a .mat failed).
#[test]
fn a_mat_file_opened_with_other_import_settings_uses_them() {
    use tlmbench_decode::profile::{ImportProfile, RateChoice, TimeChoice};
    use tlmbench_export::{Format, Options, TimeFormat};
    let data = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    let csv = data.path().join("run.csv");
    let mut text = String::from("time,volts\n");
    for i in 0..600 {
        text.push_str(&format!("{},{}\n", i as f64 / 10.0, i));
    }
    fs::write(&csv, text).unwrap();
    let mat = data.path().join("run.mat");
    {
        let src = Store::new(Some(cache.path())).open(&csv, None).unwrap();
        let mut o = Options::new(Format::Mat, vec![0], 0, usize::MAX);
        o.raw = true;
        o.time = TimeFormat::Seconds;
        tlmbench_export::export(src.recording(), &o, &mat).unwrap();
    }
    let span = |profile: ImportProfile| {
        let opened = Store::new(Some(cache.path())).with_profile(Some(profile)).open(&mat, None).unwrap();
        // other settings are another pyramid: never the one built for the settings before
        assert_eq!(opened.status(), Status::Missing, "a pyramid of its own");
        opened.build(&mut |_, _| {}).unwrap();
        let info = opened.recording().info().clone();
        (info.t_last.unwrap() - info.t_first.unwrap(), info.channels.len())
    };
    let timed = ImportProfile {
        time: TimeChoice::Column { name: "time".into(), unit: Some("s".into()) },
        ..Default::default()
    };
    assert_eq!(span(timed).0, 59_900_000_000, "timed by its time array: 59.9 s");
    let assumed =
        ImportProfile { time: TimeChoice::None, rate: RateChoice::Assume { hz: 100.0 }, ..Default::default() };
    assert_eq!(span(assumed).0, 5_990_000_000, "no time, 100 Hz assumed: 5.99 s");
}

/// A row over 4 KB makes a build's blocks 16k samples, shorter than a time-index chunk (64k): the index still has one
/// time every 64k samples, so the built pyramid opens again (stress `wide`, Dec 20: every such file failed as damaged).
#[test]
fn a_wide_recording_with_blocks_shorter_than_a_time_chunk_builds_and_reopens() {
    let data = tempfile::tempdir().unwrap();
    let cache = tempfile::tempdir().unwrap();
    const CHANNELS: usize = 1100;
    const ROWS: usize = 70_000; // 5 blocks of 16k, 2 time chunks
    let field = |name: String, dtype, offset| Field {
        name,
        dtype,
        offset,
        unit: None,
        scale: 1.0,
        value_offset: 0.0,
        category: None,
        bits: None,
        plugin: None,
        size: 0,
        params: None,
    };
    let mut fields = vec![field("t".into(), DType::I64, 0)];
    fields.extend((0..CHANNELS).map(|c| field(format!("c{c}"), DType::F32, 8 + 4 * c as u64)));
    let desc = Descriptor {
        sequence: None,
        files: Vec::new(),
        packet_types: Vec::new(),
        events: Vec::new(),
        companion: None,
        packets: None,
        schema: SCHEMA,
        name: None,
        endian: Endian::Little,
        header_size: 0,
        record_size: 8 + 4 * CHANNELS as u64,
        time: TimeSpec::Field { field: "t".into(), unit: TimeUnit::Us, t0_ns: 0, channel: false },
        fields,
    };
    let path = data.path().join("wide.tlm");
    let mut w = std::io::BufWriter::new(fs::File::create(&path).unwrap());
    reference::write_header(&mut w, &desc).unwrap();
    let mut row = vec![0u8; 8 + 4 * CHANNELS];
    for i in 0..ROWS {
        row[..8].copy_from_slice(&(i as i64 * 1000).to_le_bytes());
        for c in 0..CHANNELS {
            row[8 + 4 * c..12 + 4 * c].copy_from_slice(&((i + c) as f32).to_le_bytes());
        }
        w.write_all(&row).unwrap();
    }
    w.flush().unwrap();
    drop(w);
    let store = Store::new(Some(cache.path()));
    let o = store.open(&path, None).unwrap();
    o.build(&mut |_, _| {}).unwrap();
    let index = fs::read(cache.path().join("pyr/v3").join(o.key()).join("times.bin")).unwrap();
    assert_eq!(index.len(), 2 * 8, "one time every 64k samples, not one a block");
    drop(o);
    let o = store.open(&path, None).unwrap();
    assert_eq!(o.status(), Status::Built);
    let st = o.stats(&[CHANNELS - 1], 0, i64::MAX).unwrap().remove(0);
    assert_eq!(st.count, ROWS as u64);
    assert_eq!(st.max.unwrap().0, (ROWS - 1 + CHANNELS - 1) as f64);
}
