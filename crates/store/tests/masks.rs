//! Masked samples are a view (D-filt-02), and the gaps setting reaches missing values and masked rows (S4.2-13).

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use tlmbench_core::mask::Mask;
use tlmbench_core::{Timestamp, Viewport};
use tlmbench_decode::descriptor::{DType, Descriptor, Endian, Field, SCHEMA, TimeSpec};
use tlmbench_decode::reference;
use tlmbench_expr::Recipe;
use tlmbench_store::checks::{Check, CheckSet, Verdict, run_set};
use tlmbench_store::{Opened, Precision, RecEnv, Request, Store};

const N: usize = 200_000;
const T0: i64 = 1_700_000_000_000_000_000;
/// 10 kHz.
const DT: i64 = 100_000;
/// `a` has no value here: a missing value in the data.
const HOLE: std::ops::Range<usize> = 100_000..100_500;
/// The rows a table's Apply to charts leaves out.
const MASKED: std::ops::Range<usize> = 150_000..160_000;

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
        time: TimeSpec::Rate { rate_hz: 10_000.0, t0_ns: T0 },
        fields: vec![field("a", 0), field("b", 4)],
    };
    let path = dir.join("rec.tlm");
    let mut w = std::io::BufWriter::new(fs::File::create(&path).unwrap());
    reference::write_header(&mut w, &desc).unwrap();
    for i in 0..N {
        let a = if HOLE.contains(&i) { f32::NAN } else { (i as f32 * 0.001).sin() };
        w.write_all(&a.to_le_bytes()).unwrap();
        w.write_all(&(i as f32).to_le_bytes()).unwrap(); // b is the sample number
    }
    w.flush().unwrap();
    path
}

fn open(dir: &Path, cache: &Path) -> Opened {
    let store = Store::new(Some(cache));
    let o = store.open(&recording(dir), None).unwrap();
    o.build(&mut |_, _| {}).unwrap();
    o
}

fn t(i: usize) -> Timestamp {
    T0 + i as i64 * DT
}

/// The one view of channel 0 over samples `from..to`, asking the way the app does (`connect` is the gaps setting).
fn view(o: &Opened, from: usize, to: usize, connect: bool, mask: &Mask) -> tlmbench_store::View {
    let vp = Viewport { t0: t(from), t1: t(to), width_px: 400, raw_max: 0 };
    let r = Request { channels: vec![0], gap_factors: vec![], vp, connect_gaps: connect };
    o.view_batch_masked(&[r], Precision::Exact, mask).pop().unwrap().pop().unwrap()
}

/// With Break a missing value or a masked row leaves a gap (NaN) in the line; with Connect the gap is dropped and the
/// join is marked, so the UI draws it dashed. Both the pyramid path and the masked path.
#[test]
fn the_gaps_setting_applies_to_missing_values_and_masked_rows() {
    let (data, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let o = open(data.path(), cache.path());

    let check = |from: usize, to: usize, hole: std::ops::Range<usize>, what: &str, mask: &Mask| {
        let broken = view(&o, from, to, false, mask);
        assert!(broken.trace.y.iter().any(|y| y.is_nan()), "{what}: Break leaves a gap");
        assert!(broken.dashed.is_empty(), "{what}: and draws nothing dashed");
        let joined = view(&o, from, to, true, mask);
        assert!(joined.trace.y.iter().all(|y| !y.is_nan()), "{what}: Connect drops the gap");
        assert_eq!(joined.dashed.len(), 1, "{what}: one join");
        let j = joined.dashed[0] as usize;
        let (before, after) = (joined.trace.t[j - 1], joined.trace.t[j]);
        // the dashed segment spans the whole hole (to within a bucket either side)
        let slack = 3 * (t(to) - t(from)) / 400;
        assert!(before <= t(hole.start) + slack && after >= t(hole.end) - slack, "{what}: {before} {after}");
        assert!(after - before >= (hole.len() as i64 - 1) * DT, "{what}: it crosses the hole");
    };

    // a missing value in the data
    check(90_000, 110_000, HOLE, "missing values", &Mask::default());
    // rows Apply to charts leaves out
    o.set_mask("w#1", 1, Some(Mask::from_runs(vec![MASKED])));
    check(140_000, 170_000, MASKED, "masked rows", &o.mask("w#1"));
}

fn recipe(name: &str, expr: &str) -> Recipe {
    Recipe {
        name: name.into(),
        expr: expr.into(),
        unit: None,
        category: Some("Derived".into()),
        decimals: None,
        automatic: true,
    }
}

/// A mask changes what views, statistics and values show; a derived channel, a check or rule and an export still read
/// every sample.
#[test]
fn masked_samples_are_still_there_for_derived_channels_checks_and_exports() {
    let (data, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let store = Store::new(Some(cache.path()));
    let o = store.open(&recording(data.path()), None).unwrap();
    o.build(&mut |_, _| {}).unwrap();
    let all = |c: usize| o.recording().read(c, 0, N).to_f64(1.0, 0.0);
    let rec = o.recording();
    let set = CheckSet {
        schema: SCHEMA,
        name: "Mask".into(),
        runs_on_any_file: true,
        files: Vec::new(),
        info_groups: Vec::new(),
        detail: None,
        checks: vec![Check {
            name: "b below 155000".into(),
            expect: "b < 155000".into(),
            enabled: true,
            group: "G".into(),
            ..Check::default()
        }],
    };
    let first = rec.info().t_first.unwrap();
    let checks = |o: &Opened| run_set(&RecEnv::new(o.recording()), &set, first, &[]);
    let before = checks(&o);
    assert_eq!(before.outcomes[0].verdict, Verdict::Fail);

    o.set_mask("w#2", 7, Some(Mask::from_runs(vec![MASKED])));
    let mask = o.mask("w#2");

    // the mask is a view: values and statistics at the masked rows are missing
    let (_, _, v) = o.values_at_masked(&[1], t(155_000), &mask).unwrap();
    assert!(v[0].is_nan(), "the cursor sees a missing value");
    let s = o.stats_masked(&[1], t(MASKED.start), t(MASKED.end), &mask).unwrap().pop().unwrap();
    assert_eq!(s.count, 0, "statistics skip the masked rows");
    let v = view(&o, 140_000, 170_000, false, &mask);
    // another tab's views of the same file show every sample
    let other = view(&o, 140_000, 170_000, false, &o.mask("w#3"));
    assert!(other.trace.y.iter().all(|y| y.is_finite()), "an unmasked tab keeps the line");
    let inside = |t0: i64| t0 > t(MASKED.start + 100) && t0 < t(MASKED.end - 100);
    assert!(!v.trace.t.iter().zip(&v.trace.y).any(|(&t, y)| inside(t) && y.is_finite()), "the line is gone");

    // a derived channel computes over them
    let d = store.open_derived(&o, &[recipe("Twice b", "b * 2")]).unwrap();
    let col = d.opened.as_ref().unwrap().recording().read(0, 0, N).to_f64(1.0, 0.0);
    assert_eq!(col[155_000], 310_000.0);
    assert_eq!(col[MASKED.start], 2.0 * MASKED.start as f64);
    assert_eq!(col.iter().filter(|v| v.is_nan()).count(), 0);

    // a check (or rule) sees them: the verdict, the count, the time and where the violation starts are the same
    let after = checks(&o);
    let (x, y) = (&before.outcomes[0], &after.outcomes[0]);
    assert_eq!((x.verdict, x.count, x.runs.len()), (y.verdict, y.count, y.runs.len()));
    assert_eq!(x.secs, y.secs);
    assert_eq!(y.runs[0].start, t(155_000), "the violation starts inside the masked rows");
    // the cached path the app uses answers the same
    assert_eq!(store.run_checks(&o, &set, &[]).unwrap().outcomes[0].count, y.count);

    // an export writes the masked rows with their values
    let out = data.path().join("out.csv");
    let opts = tlmbench_export::Options::new(tlmbench_export::Format::Csv, vec![1], MASKED.start, MASKED.start + 5);
    let w = tlmbench_export::export(o.recording(), &opts, &out).unwrap();
    assert_eq!(w.rows, 5);
    let text = fs::read_to_string(&out).unwrap();
    for i in MASKED.start..MASKED.start + 5 {
        assert!(text.lines().any(|l| l.ends_with(&format!(",{i}"))), "row {i} is exported: {text}");
    }
    // and the data the export read is the file's, the same before and after
    assert_eq!(all(1)[155_000], 155_000.0);
}
