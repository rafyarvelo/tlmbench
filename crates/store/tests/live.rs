//! Recordings that grow: a live session's file followed while it is appended to answers views, values and stats
//! exactly as the same file opened whole at that length.

use std::fs;
use std::io::Write;
use std::path::Path;

use tlmbench_core::Viewport;
use tlmbench_decode::descriptor::{DType, Descriptor, Endian, Field, SCHEMA, TimeSpec, TimeUnit};
use tlmbench_decode::reference;
use tlmbench_store::{Opened, Precision, Request, Store};

fn value(c: usize, i: usize) -> f32 {
    match i {
        _ if i.is_multiple_of(70_001) => 40.0,
        _ if (300_000..300_500).contains(&i) => f32::NAN,
        _ => (i as f32 * 0.001 * (c + 1) as f32).sin() * 5.0 + ((i * 31 + c) % 17) as f32 * 0.05,
    }
}

/// Two f32 channels at 1 kHz, or (with `column`) an i64 time field with a jump every 250k samples.
fn descriptor(column: bool) -> Descriptor {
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
    let (time, fields, size) = if column {
        let t = TimeSpec::Field { field: "t".into(), unit: TimeUnit::Ns, t0_ns: 0, channel: false };
        (t, vec![field("t", DType::I64, 0), field("a", DType::F32, 8), field("b", DType::F32, 12)], 16)
    } else {
        (TimeSpec::Rate { rate_hz: 1000.0, t0_ns: 0 }, vec![field("a", DType::F32, 0), field("b", DType::F32, 4)], 8)
    };
    Descriptor {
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
        record_size: size,
        time,
        fields,
    }
}

fn append(path: &Path, column: bool, from: usize, to: usize) {
    let mut f = fs::OpenOptions::new().append(true).open(path).unwrap();
    let mut buf = Vec::new();
    for i in from..to {
        if column {
            let t = i as i64 * 1_000_000 + (i as i64 / 250_000) * 5_000_000_000;
            buf.extend_from_slice(&t.to_le_bytes());
        }
        buf.extend_from_slice(&value(0, i).to_le_bytes());
        buf.extend_from_slice(&value(1, i).to_le_bytes());
    }
    f.write_all(&buf).unwrap();
}

fn same(live: &Opened, whole: &Opened) {
    let info = whole.recording().info();
    let (t0, t1) = (info.t_first.unwrap(), info.t_last.unwrap() + 1);
    assert_eq!(live.recording().info().samples, info.samples);
    let span = t1 - t0;
    for (a, b, w) in [
        (t0, t1, 1500),
        (t0, t1, 7),
        (t0 + span / 3, t0 + span / 2, 900),
        (t1 - span / 50, t1, 600),
        (t1 - 3_000_000, t1 + 1_000_000_000, 300),
    ] {
        let req = Request {
            channels: vec![0, 1],
            gap_factors: vec![4.0, 4.0],
            vp: Viewport { t0: a, t1: b, width_px: w, raw_max: 0 },
            connect_gaps: false,
        };
        for precision in [Precision::Exact, Precision::Coarse] {
            let (l, o) = (
                live.view_batch(std::slice::from_ref(&req), precision),
                whole.view_batch(std::slice::from_ref(&req), Precision::Exact),
            );
            for (lv, ov) in l[0].iter().zip(&o[0]) {
                if precision == Precision::Exact {
                    assert!(
                        lv.trace.t == ov.trace.t
                            && lv.trace.y.iter().zip(&ov.trace.y).all(|(p, q)| p.to_bits() == q.to_bits()),
                        "{a}..{b} @ {w}"
                    );
                }
                assert!(lv.built_until.is_none());
            }
        }
    }
    // counts and extremes exactly; mean and spread to rounding (the sums add in another order)
    let close = |x: f64, y: f64| (x.is_nan() && y.is_nan()) || (x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1.0);
    for (a, b) in [(t0, t1), (t0 + span / 4, t1 - 1), (t1 - span / 100, t1)] {
        let (l, o) = (live.stats(&[0, 1], a, b).unwrap(), whole.stats(&[0, 1], a, b).unwrap());
        for (x, y) in l.iter().zip(&o) {
            assert!(
                (x.count, x.min, x.max) == (y.count, y.min, y.max) && close(x.mean, y.mean) && close(x.std, y.std),
                "{a}..{b}: {x:?} {y:?}"
            );
        }
    }
    let mid = t0 + span * 2 / 3;
    assert_eq!(live.values_at(&[0, 1], mid), whole.values_at(&[0, 1], mid));
}

fn follow(column: bool) {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let path = dir.path().join("live.tlm");
    let mut f = fs::File::create(&path).unwrap();
    reference::write_header(&mut f, &descriptor(column)).unwrap();
    drop(f);
    let store = Store::new(Some(&cache));
    append(&path, column, 0, 100);
    let live = store.open_live(&path).unwrap();
    // growth in uneven steps: past 4^9 samples (the top live level), and a record cut in half at one point
    let mut n = 100;
    for to in [1_000, 70_000, 600_001, 1_100_000] {
        append(&path, column, n, to);
        n = to;
        assert!(live.refresh().unwrap());
        let whole = store.open(&path, None).unwrap();
        whole.build(&mut |_, _| {}).unwrap();
        same(&live.opened(), &whole);
    }
    fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(&[1, 2, 3]).unwrap();
    assert!(!live.refresh().unwrap(), "half a record isn't a sample yet");
    let dirs = || fs::read_dir(cache.join("live")).map(|d| d.count()).unwrap_or(0);
    assert_eq!(dirs(), 1);
    drop(live);
    assert_eq!(dirs(), 0, "the growing pyramid goes with the Live");
}

/// A source that is still connecting opens its tab with no sample yet (owner, Dec 3): the live view starts empty and
/// grows as the first records come.
#[test]
fn a_live_file_with_no_sample_yet_opens_and_grows() {
    for column in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("live.tlm");
        let mut f = fs::File::create(&path).unwrap();
        reference::write_header(&mut f, &descriptor(column)).unwrap();
        drop(f);
        let store = Store::new(Some(&dir.path().join("cache")));
        let live = store.open_live(&path).unwrap();
        assert_eq!(live.opened().recording().info().samples, 0);
        append(&path, column, 0, 1_000);
        assert!(live.refresh().unwrap());
        let whole = store.open(&path, None).unwrap();
        whole.build(&mut |_, _| {}).unwrap();
        same(&live.opened(), &whole);
    }
}

#[test]
fn a_growing_fixed_rate_file_answers_like_the_whole_file() {
    follow(false);
}

#[test]
fn a_growing_file_with_a_time_column_answers_like_the_whole_file() {
    follow(true);
}

#[test]
fn live_folders_count_in_the_cache_and_a_dead_process_leaves_none_behind() {
    let dir = tempfile::tempdir().unwrap();
    let cache = dir.path().join("cache");
    let path = dir.path().join("live.tlm");
    let mut f = fs::File::create(&path).unwrap();
    reference::write_header(&mut f, &descriptor(false)).unwrap();
    drop(f);
    append(&path, false, 0, 1000);
    let store = Store::new(Some(&cache));
    let live = store.open_live(&path).unwrap();
    // what a killed app leaves: a live folder and a session nobody holds, and a payload plugin's decode
    for (kind, name) in [("live", "live-dead-1"), ("live-sessions", "session-dead"), ("payload", "0123")] {
        let d = cache.join(kind).join(name);
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("data"), vec![0u8; 4096]).unwrap();
    }
    let kinds = |s: &Store| {
        let mut k: Vec<&str> = s.entries().unwrap().iter().map(|e| e.kind).collect();
        k.sort();
        k
    };
    // D-store-11: every folder the app writes is counted
    assert_eq!(kinds(&store), ["live", "live", "live-sessions", "payload"]);
    let swept = store.sweep_orphans();
    assert_eq!(swept.len(), 2, "{swept:?}");
    assert!(cache.join("live").read_dir().unwrap().count() == 1, "the running one stays");
    assert!(live.refresh().is_ok());
    // Clear cache empties what isn't in use, and leaves the live one that is
    store.clear().unwrap();
    assert_eq!(kinds(&store), ["live"]);
    drop(live);
    assert!(kinds(&store).is_empty());
}

/// A gap in a live recording doesn't make a bad value count for longer: at each length its checks say what they say of
/// the file opened whole.
#[test]
fn a_long_gap_in_a_live_recording_does_not_stretch_its_checks() {
    use tlmbench_store::checks::{Check, CheckSet, LiveSet, Verdict};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("gap.tlm");
    reference::write_header(&mut fs::File::create(&path).unwrap(), &descriptor(true)).unwrap();
    // 100 samples a second, an hour with nothing after sample 3000, `a` over its limit at samples 2000 and 4000
    let add = |from: i64, to: i64| {
        let mut f = fs::OpenOptions::new().append(true).open(&path).unwrap();
        for i in from..to {
            let t = i * 10_000_000 + if i >= 3000 { 3_600_000_000_000 } else { 0 };
            f.write_all(&t.to_le_bytes()).unwrap();
            f.write_all(&(if i == 2000 || i == 4000 { 90f32 } else { 20.0 }).to_le_bytes()).unwrap();
            f.write_all(&f32::from(i % 500 < 100).to_le_bytes()).unwrap();
        }
    };
    let row = |grace, when: Option<&str>| Check {
        name: "a".into(),
        expect: "a < 80".into(),
        when: when.map(Into::into),
        grace,
        enabled: true,
        ..Check::default()
    };
    let checks = vec![row(0.2, None), row(0.0, None), row(0.0, Some("b > 0"))];
    let set = CheckSet { name: "S".into(), checks, ..CheckSet::default() };
    let store = Store::new(Some(&dir.path().join("cache")));
    add(0, 1500);
    let live = store.open_live(&path).unwrap();
    let (mut state, mut n) = (LiveSet::default(), 1500);
    for to in [2500, 3000, 3001, 3700, 6000] {
        add(n, to);
        n = to;
        assert!(live.refresh().unwrap());
        let got = store.run_checks_live(&live.opened(), &set, &[], &mut state).outcomes;
        let whole = store.run_checks(&store.open(&path, None).unwrap(), &set, &[]).unwrap().outcomes;
        for (g, w) in got.iter().zip(&whole) {
            assert_eq!((g.verdict, g.count, &g.runs), (w.verdict, w.count, &w.runs), "at {n} samples");
            assert!((g.secs - w.secs).abs() < 1e-6, "at {n} samples: {g:?} {w:?}");
        }
        let bad = if n > 4000 { 2 } else { 1 };
        assert_eq!((got[0].verdict, got[1].count, got[2].count), (Verdict::Pass, bad, bad), "at {n} samples");
        assert!((got[1].secs - 0.01 * bad as f64).abs() < 1e-6, "at {n} samples: {:?}", got[1]);
    }
}
