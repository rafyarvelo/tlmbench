//! Derived channels end to end: recipes evaluated chunk by chunk into a cache entry that opens like a recording.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use tlmbench_core::Viewport;
use tlmbench_decode::descriptor::{DType, Descriptor, Endian, Field, SCHEMA, TimeSpec};
use tlmbench_decode::reference;
use tlmbench_expr::{Recipe, eval_chunked, parse};
use tlmbench_store::{Precision, RecEnv, Store};

/// A little over a chunk (2^20 samples), so evaluation runs in two.
const N: usize = (1 << 20) + 54_321;

fn value(c: usize, i: usize) -> f32 {
    if (700_000..700_050).contains(&i) {
        return f32::NAN;
    }
    (i as f32 * 0.003 * (c + 1) as f32).sin() * 5.0 + ((i * 7919 + c) % 101) as f32 * 0.01
}

fn recording(dir: &Path) -> PathBuf {
    let field = |name: &str, offset| Field {
        name: name.into(),
        dtype: DType::F32,
        offset,
        unit: Some("V".into()),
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
        time: TimeSpec::Rate { rate_hz: 1000.0, t0_ns: 1_700_000_000_000_000_000 },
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

fn recipe(name: &str, expr: &str, unit: Option<&str>) -> Recipe {
    Recipe {
        name: name.into(),
        expr: expr.into(),
        unit: unit.map(Into::into),
        category: Some("Derived".into()),
        decimals: Some(2),
        automatic: true,
    }
}

fn column(o: &tlmbench_store::Opened, c: usize) -> Vec<f64> {
    o.recording().read(c, 0, o.recording().info().samples).to_f64(1.0, 0.0)
}

#[test]
fn derived_channels_match_the_engine_and_reopen_from_the_cache() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    fs::create_dir(&data).unwrap();
    let src = recording(&data);
    let store = Store::new(Some(&tmp.path().join("cache")));
    let base = store.open(&src, None).unwrap();

    let recipes = [
        recipe("Sum", "a + b", Some("V")),
        recipe("Smooth", "sma(a, 50)", None),
        recipe("Mean a", "mean(a)", None),
        recipe("Low pass", "lowpass(a, 20)", None),
        recipe("Centred", "(a - mean(a)) / std(a)", None),
        recipe("Smooth squared", "Smooth ^ 2", None), // uses another recipe
        recipe("Needs c", "a + c", None),
    ];
    let d = store.open_derived(&base, &recipes).unwrap();
    let o = d.opened.as_ref().unwrap();
    assert_eq!(d.names, ["Sum", "Smooth", "Mean a", "Low pass", "Centred", "Smooth squared"]);
    assert_eq!(d.skipped.len(), 1);
    assert_eq!((d.skipped[0].0.as_str(), d.skipped[0].1.msg.as_str()), ("Needs c", "There's no channel called c"));

    let info = o.recording().info();
    assert_eq!((info.samples, info.format.as_str()), (N, "Derived"));
    assert_eq!(info.t_first, base.recording().info().t_first);
    assert_eq!(info.t_last, base.recording().info().t_last);
    assert_eq!(info.channels[0].unit.as_deref(), Some("V"));
    assert_eq!(info.channels[0].category.as_deref(), Some("Derived"));

    // every channel is what the engine gives in one go over the whole recording
    let env = RecEnv::new(base.recording());
    for (k, r) in recipes[..6].iter().enumerate() {
        let src = if r.name == "Smooth squared" { "sma(a, 50) ^ 2" } else { &r.expr };
        let whole = eval_chunked(&parse(src).unwrap(), &env, usize::MAX).unwrap();
        let got = column(o, k);
        let want: Vec<f64> = match &whole {
            tlmbench_expr::Val::Ser(s) => s.v.clone(),
            v => vec![v.number().unwrap(); N],
        };
        assert_eq!(got.len(), want.len(), "{}", r.name);
        for i in (0..N).step_by(997).chain([0, N - 1, 700_000, 700_049, 1 << 20]) {
            let (g, w) = (got[i], want[i]);
            assert!(
                (g.is_nan() && w.is_nan()) || (g - w).abs() <= 1e-9 * w.abs().max(1.0),
                "{} at {i}: {g} vs {w}",
                r.name
            );
        }
    }
    // a one-number recipe is a flat line; the gap shows as a gap in what's computed from a
    assert!(column(o, 2).windows(2).all(|w| w[0] == w[1]));
    assert!(column(o, 1)[700_010].is_nan());

    // the derived recording has a pyramid and draws like any channel
    o.build(&mut |_, _| {}).unwrap();
    let vp = Viewport { t0: info.t_first.unwrap(), t1: info.t_last.unwrap(), width_px: 400, raw_max: 0 };
    let v = o.view(1, vp, 3.0, Precision::Exact);
    assert!(!v.trace.y.is_empty());

    // reopening reads the cache: nothing is rebuilt
    let entry = store.root().join("derived");
    let dirs: Vec<_> = fs::read_dir(&entry).unwrap().flatten().collect();
    assert_eq!(dirs.len(), 1);
    let manifest = dirs[0].path().join("manifest.json");
    let before = fs::metadata(&manifest).unwrap().modified().unwrap();
    drop(d);
    let again = store.open_derived(&base, &recipes).unwrap();
    assert_eq!(fs::metadata(&manifest).unwrap().modified().unwrap(), before);
    assert_eq!(again.names.len(), 6);

    // changing one recipe is a new entry, the old one stays until evicted
    let mut changed = recipes.to_vec();
    changed[0].expr = "a - b".into();
    let third = store.open_derived(&base, &changed).unwrap();
    assert_eq!(fs::read_dir(&entry).unwrap().count(), 2);
    assert_ne!(column(third.opened.as_ref().unwrap(), 0)[10], column(again.opened.as_ref().unwrap(), 0)[10]);

    // nothing was written beside the source
    assert_eq!(fs::read_dir(&data).unwrap().count(), 1);
}

#[test]
fn a_recording_with_a_time_column_keeps_its_times() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("p.csv");
    let mut text = String::from("time,v,i\n");
    let mut t = 0.0f64;
    for k in 0..5000 {
        t += 0.01 + (k % 7) as f64 * 0.001;
        text.push_str(&format!("{t:.4},{},{}\n", k % 13, 2 + k % 3));
    }
    fs::write(&src, text).unwrap();
    let store = Store::new(Some(&tmp.path().join("cache")));
    let base = store.open(&src, None).unwrap();
    let d = store
        .open_derived(
            &base,
            &[
                recipe("P", "v * i", Some("W")),
                recipe("Rate of v", "rate(v)", None),
                recipe("Slow", "sma(v, 0.5s)", None),
            ],
        )
        .unwrap();
    let o = d.opened.unwrap();
    let (b, r) = (base.recording(), o.recording());
    assert_eq!(r.read_times(0, 5000), b.read_times(0, 5000));
    let p = r.read(0, 0, 5000).to_f64(1.0, 0.0);
    // the base's channel 0 is its time column
    let v = b.read(1, 0, 5000).to_f64(1.0, 0.0);
    let i = b.read(2, 0, 5000).to_f64(1.0, 0.0);
    assert!((0..5000).all(|k| p[k] == v[k] * i[k]));
    // rate() uses the real intervals: dv / dt between neighbouring samples
    let rate = r.read(1, 0, 5000).to_f64(1.0, 0.0);
    let times = b.read_times(0, 5000);
    let k = 100;
    let want = (v[k] - v[k - 1]) / ((times[k] - times[k - 1]) as f64 / 1e9);
    assert!((rate[k] - want).abs() < 1e-6 * want.abs().max(1.0), "{} vs {want}", rate[k]);
}

#[test]
fn spectrum_of_a_channel_over_the_time_view() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("p.csv");
    // 200 Hz, a 12.5 Hz tone of amplitude 3 on an offset of 40; irregular times keep the same mean rate
    let mut text = String::from("time,v\n");
    for i in 0..8000 {
        let t = i as f64 / 200.0;
        text.push_str(&format!("{t:.3},{}\n", 40.0 + 3.0 * (2.0 * std::f64::consts::PI * 12.5 * t).sin()));
    }
    std::fs::write(&src, text).unwrap();
    let store = Store::new(Some(&tmp.path().join("cache")));
    let o = store.open(&src, None).unwrap();
    let info = o.recording().info();
    let (t0, t1) = (info.t_first.unwrap(), info.t_last.unwrap());
    let s = o.spectrum(1, t0, t1, 16384).unwrap();
    assert_eq!(s.n, 4096);
    assert!((s.peak_hz - 12.5).abs() < 0.1, "{}", s.peak_hz);
    assert!(s.peak_amp > 2.5 && s.peak_amp < 3.2, "{}", s.peak_amp);
    // a short view has fewer points; under 16 samples there is nothing to show
    let one_second = (t0 + 5_000_000_000, t0 + 6_000_000_000);
    assert_eq!(o.spectrum(1, one_second.0, one_second.1, 16384).unwrap().n, 128);
    assert!(o.spectrum(1, t0, t0 + 50_000_000, 16384).is_none());
    assert_eq!(o.spectrum(1, t0, t1, 1024).unwrap().n, 1024);
}

/// The Spectrogram view: a tone that changes half-way through a CSV with a gap, at the rate of its samples and not of its
/// length; what a tab's Apply to charts leaves out is blank.
#[test]
fn a_spectrogram_of_a_channel_with_a_gap_and_rows_left_out() {
    use tlmbench_core::mask::Mask;
    use tlmbench_expr::spectrogram::{Ask, Spectrogram};
    const S: i64 = 1_000_000_000;
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("p.csv");
    // 200 Hz: 10 Hz over 0 to 40 s, nothing for 100 s, 60 Hz over 140 to 180 s
    let mut text = String::from("time,v\n");
    for i in 0..16_000 {
        let (t, hz) = if i < 8_000 { (i as f64 / 200.0, 10.0) } else { (i as f64 / 200.0 + 100.0, 60.0) };
        text.push_str(&format!("{t:.3},{}\n", 5.0 + 2.0 * (std::f64::consts::TAU * hz * t).sin()));
    }
    std::fs::write(&src, text).unwrap();
    let store = Store::new(Some(&tmp.path().join("cache")));
    let o = store.open(&src, None).unwrap();
    let ask = Ask { cols: 180, rows: 100, ..Ask::default() };
    let get = |channel: usize, mask: &Mask| o.spectrogram(channel, (0, 180 * S), |t| t, &ask, mask);
    // the gap doesn't count, before the recording is scanned for its gaps and after
    let s = get(1, &Mask::default()).unwrap();
    assert!((s.rate - 200.0).abs() < 0.5, "{}", s.rate);
    o.build(&mut |_, _| {}).unwrap();
    let s = get(1, &Mask::default()).unwrap();
    assert!((s.rate - 200.0).abs() < 0.5, "{}", s.rate);
    assert_eq!(s.cols, 180, "a column a second");
    let top = |s: &Spectrogram, j: usize| {
        let c = &s.amp[j * s.rows..(j + 1) * s.rows];
        let r = (1..s.rows).filter(|&r| !c[r].is_nan()).max_by(|&a, &b| c[a].total_cmp(&c[b]))?;
        Some((s.hz.0 + (r as f64 + 0.5) * (s.hz.1 - s.hz.0) / s.rows as f64, c[r]))
    };
    for (j, want) in [(2, 10.0), (37, 10.0), (142, 60.0), (177, 60.0)] {
        let (hz, a) = top(&s, j).unwrap();
        assert!((hz - want).abs() < 2.0 && (1.6..2.2).contains(&a), "{j} s: {hz} Hz, {a}");
    }
    assert!((45..135).all(|j| top(&s, j).is_none()), "nothing is drawn over the gap");
    // samples 2000 to 4000 (10 to 20 s) left out
    let s = get(1, &Mask::from_runs(vec![2000..3000, 3000..4000])).unwrap();
    assert!((12..18).all(|j| top(&s, j).is_none()) && top(&s, 5).is_some() && top(&s, 25).is_some());
    assert!(get(9, &Mask::default()).is_none(), "no such channel");
}

/// 2 s lost of a minute stretch the mean spacing by 3%: a spectrogram read at that rate took samples twice or not at all, and
/// drew lines beside the tone that aren't in the data.
#[test]
fn a_spectrogram_has_no_false_lines_after_a_short_gap() {
    use tlmbench_expr::spectrogram::Ask;
    const S: i64 = 1_000_000_000;
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("p.csv");
    let mut text = String::from("time,v\n");
    for i in (0..30_000).filter(|i| !(20_000..21_000).contains(i)) {
        let t = i as f64 / 500.0;
        text.push_str(&format!("{t:.3},{}\n", (std::f64::consts::TAU * 110.0 * t).sin()));
    }
    std::fs::write(&src, text).unwrap();
    let store = Store::new(Some(&tmp.path().join("cache")));
    let o = store.open(&src, None).unwrap();
    let ask = Ask { cols: 100, rows: 100, ..Ask::default() };
    for built in [false, true] {
        if built {
            o.build(&mut |_, _| {}).unwrap();
        }
        let s = o.spectrogram(1, (0, 60 * S), |t| t, &ask, &Default::default()).unwrap();
        assert!((s.rate - 500.0).abs() < 0.01, "{}", s.rate);
        let df = (s.hz.1 - s.hz.0) / s.rows as f64;
        // the columns at the recording's ends and the gap's edges are cut short, which spreads a tone
        for (j, c) in s.amp.chunks(s.rows).enumerate().filter(|(j, _)| (2..64).contains(j) || (72..98).contains(j)) {
            for (r, a) in c.iter().enumerate() {
                let hz = s.hz.0 + (r as f64 + 0.5) * df;
                assert!((hz - 110.0).abs() < 15.0 || *a < 2e-3, "built {built}, column {j}: {a} at {hz} Hz");
            }
        }
        // the Spectrum view, with the gap in its window: one peak, and the axis ends at half the rate
        let s = o.spectrum(1, 20 * S, 58 * S, 16384).unwrap();
        assert!((s.nyquist - 250.0).abs() < 0.01 && (s.peak_hz - 110.0).abs() < 0.1, "{} {}", s.nyquist, s.peak_hz);
        let beside = s.mag.iter().enumerate().skip(1).filter(|(k, _)| (*k as f64 * s.df - 110.0).abs() > 10.0);
        assert!(beside.fold(0.0, |m: f64, (_, a)| m.max(*a)) < 2e-3);
    }
}

/// A file with no time column has a sample a second: its frequencies are per sample.
#[test]
fn a_spectrogram_of_a_file_with_no_time() {
    use tlmbench_expr::spectrogram::Ask;
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("n.csv");
    let rows: String = (0..2000).map(|i| format!("{},{}\n", i % 10, (i * 7) % 3)).collect();
    std::fs::write(&src, format!("a,b\n{rows}")).unwrap();
    let o = Store::new(Some(&tmp.path().join("cache"))).open(&src, None).unwrap();
    let info = o.recording().info();
    assert!(matches!(info.time, tlmbench_core::TimeSource::Index), "{:?}", info.time);
    let view = (info.t_first.unwrap(), info.t_last.unwrap());
    let ask = Ask { cols: 50, rows: 65, window: Some(128), ..Ask::default() };
    let s = o.spectrogram(0, view, |t| t, &ask, &Default::default()).unwrap();
    assert!((s.rate - 1.0).abs() < 1e-9 && s.uneven == 0.0, "{} {}", s.rate, s.uneven);
    assert!((s.peak.unwrap().1 - 0.1).abs() < 0.01, "{:?}", s.peak);
}

/// Times over 292 years apart (a damaged file) don't fit in 64 bits as a difference: the span still has its spectrum.
#[test]
fn a_spectrum_of_times_too_far_apart_to_subtract() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("wide.csv");
    let mut text = String::from("time,v\n");
    for i in 0..=180i64 {
        text.push_str(&format!("{},{}\n", (i - 90) * 100_000_000, i % 4));
    }
    std::fs::write(&src, text).unwrap();
    let store = Store::new(Some(&tmp.path().join("cache")));
    let o = store.open(&src, None).unwrap();
    let info = o.recording().info();
    let s = o.spectrum(1, info.t_first.unwrap(), info.t_last.unwrap(), 16384).unwrap();
    assert_eq!(s.n, 128);
    // one cycle every four samples, a sample every 1e8 s
    assert!((s.peak_hz * 1e8 - 0.25).abs() < 0.01, "{}", s.peak_hz);
    // and its spectrogram is asked for without a panic, whatever such a clock makes of it
    let ask = tlmbench_expr::spectrogram::Ask { cols: 10, rows: 10, ..Default::default() };
    o.spectrogram(1, (info.t_first.unwrap(), info.t_last.unwrap()), |t| t, &ask, &Default::default());
}

#[test]
fn a_recording_joins_its_derived_channels_without_rebuilding_a_pyramid() {
    use std::sync::Arc;
    use tlmbench_core::table::{Col, Filter, SortKey};
    use tlmbench_store::Status;
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    fs::create_dir(&data).unwrap();
    let src = recording(&data);
    let store = Store::new(Some(&tmp.path().join("cache")));
    let base = Arc::new(store.open(&src, None).unwrap());
    let d =
        store.open_derived(&base, &[recipe("Sum", "a + b", Some("V")), recipe("Slow", "sma(a, 100)", None)]).unwrap();
    let joined = store.join(base.clone(), Arc::new(d.opened.unwrap())).unwrap();
    assert!(joined.is_joined());
    let names: Vec<&str> = joined.recording().info().channels.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["a", "b", "Sum", "Slow"]);
    assert_eq!(joined.status(), Status::Missing);

    // building the joined recording builds each part's pyramid (nothing of its own) and puts them side by side
    joined.build(&mut |_, _| {}).unwrap();
    assert_eq!(joined.status(), Status::Built);
    let pyramids =
        fs::read_dir(store.root().join("pyr").join("v3")).unwrap().flatten().filter(|e| e.path().is_dir()).count();
    assert_eq!(pyramids, 2, "the recording's and the derived entry's");

    let info = joined.recording().info();
    let vp = Viewport { t0: info.t_first.unwrap(), t1: info.t_last.unwrap(), width_px: 300, raw_max: 0 };
    let views = joined.views(&[0, 2, 3], vp, &[3.0; 3], Precision::Exact);
    assert_eq!(views.iter().map(|v| v.channel).collect::<Vec<_>>(), [0, 2, 3]);
    assert!(views.iter().all(|v| !v.trace.y.is_empty()));

    // stats of a derived channel come from its own pyramid and agree with the part opened alone
    let both = joined.stats(&[1, 2], vp.t0, vp.t1 + 1).unwrap();
    let alone = base.stats(&[1], vp.t0, vp.t1 + 1).unwrap();
    assert_eq!(both[0].count, alone[0].count);
    assert!(both[1].count > 0 && (both[1].mean - (both[0].mean + 0.0)).abs() < 100.0);
    let (_, _, v) = joined.values_at(&[0, 1, 2], vp.t0 + 5_000_000_000).unwrap();
    assert!((v[2] - (v[0] + v[1])).abs() < 1e-3, "{v:?}");

    // a table filters on a derived column and shows a raw one
    let rows = joined.select_rows(
        (vp.t0, vp.t1 + 1),
        vec![(Col::Channel(2), Filter::parse("> 9").unwrap().unwrap())],
        vec![SortKey { col: Col::Channel(2), descending: true }],
        &|_| true,
    );
    let (first, rows) = rows.unwrap();
    assert!(!rows.ids.is_empty());
    let top = first + rows.ids[0] as usize;
    assert!(joined.recording().value_at(2, top, &Default::default()) > 9.0);
    let at = |c: usize| joined.recording().value_at(c, top, &Default::default());
    let (a, b, sum) = (at(0), at(1), at(2));
    assert!((sum - (a + b)).abs() < 1e-3, "{a} + {b} = {sum}");
}

#[test]
fn the_recipe_library_keeps_one_file_per_recipe() {
    use tlmbench_store::Library;
    let tmp = tempfile::tempdir().unwrap();
    let lib = Library::new(tmp.path());
    assert!(lib.list().is_empty());
    lib.save(&recipe("Power", "battery_v * current_a", Some("W")), None).unwrap();
    lib.save(&recipe("Accel magnitude", "sqrt(ax^2 + ay^2)", Some("g")), None).unwrap();
    lib.save(&recipe("Accel  magnitude!", "other", None), None).unwrap(); // the same file name stem, another recipe
    let names: Vec<String> = lib.list().into_iter().map(|r| r.name).collect();
    assert_eq!(names, ["Accel  magnitude!", "Accel magnitude", "Power"]);
    let files: Vec<String> = fs::read_dir(tmp.path().join("recipes"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(files.len(), 3, "{files:?}");
    assert!(files.contains(&"power.toml".to_string()));
    // the file is the shared format
    let text = fs::read_to_string(tmp.path().join("recipes/power.toml")).unwrap();
    assert!(
        text.contains("schema = 1") && text.contains("[[recipe]]") && text.contains("expr = \"battery_v * current_a\""),
        "{text}"
    );

    // editing in place, renaming (the old file goes), deleting
    let mut p = lib.get("Power").unwrap();
    p.expr = "battery_v * current_a / 1000".into();
    lib.save(&p, Some("Power")).unwrap();
    assert_eq!(lib.get("Power").unwrap().expr, "battery_v * current_a / 1000");
    p.name = "Power (kW)".into();
    lib.save(&p, Some("Power")).unwrap();
    assert!(lib.get("Power").is_none() && lib.get("Power (kW)").is_some());
    assert_eq!(lib.list().len(), 3);
    lib.delete("Power (kW)").unwrap();
    assert_eq!(lib.list().len(), 2);
    assert!(lib.save(&recipe("  ", "x", None), None).is_err());

    // export and import round trip through the shared text
    let text = lib.export(&["Accel magnitude".into()]);
    let other = Library::new(&tmp.path().join("other"));
    assert_eq!(other.import(&text).unwrap(), ["Accel magnitude"]);
    assert_eq!(other.get("Accel magnitude").unwrap(), lib.get("Accel magnitude").unwrap());
    assert!(other.import("schema = 9").is_err());
    // a damaged file is skipped by list and reported
    fs::write(tmp.path().join("recipes/broken.toml"), "not toml [").unwrap();
    assert_eq!(lib.list().len(), 2);
    assert_eq!(lib.problems().len(), 1);
}

#[test]
fn the_dialog_checks_an_expression_and_previews_it() {
    let tmp = tempfile::tempdir().unwrap();
    let src = tmp.path().join("p.csv");
    let mut text = String::from("time,v,i\n");
    for k in 0..1000 {
        text.push_str(&format!("{k},{},{}\n", k % 10, if k == 5 { String::new() } else { "2".to_string() }));
    }
    fs::write(&src, text).unwrap();
    let store = Store::new(Some(&tmp.path().join("cache")));
    let o = store.open(&src, None).unwrap();
    let rec = o.recording();
    let p = tlmbench_store::check(rec, "v * i").unwrap();
    assert_eq!((p.samples, p.values, p.min, p.max), (1000, 999, Some(0.0), Some(18.0)));
    assert!((p.mean.unwrap() - 9.0).abs() < 0.1 && p.number.is_none());
    // one number
    let p = tlmbench_store::check(rec, "max(v)").unwrap();
    assert_eq!((p.number, p.min), (Some(9.0), Some(9.0)));
    // errors name the character
    let e = tlmbench_store::check(rec, "v * (i").unwrap_err();
    assert_eq!((e.msg.as_str(), e.at), ("Expected \")\"", 6));
    assert_eq!(tlmbench_store::check(rec, "nope + 1").unwrap_err().msg, "There's no channel called nope");
    assert!(tlmbench_store::check(rec, "lowpass(v, 5000)").unwrap_err().msg.contains("below half the sample rate"));
    // a rolling function over a window works on the preview as it will on the file
    assert_eq!(tlmbench_store::check(rec, "sma(v, 10)").unwrap().values, 991);
}

#[test]
fn recipes_that_name_a_label_see_the_stores_labels_and_are_rebuilt_when_they_change() {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    fs::create_dir(&data).unwrap();
    let src = recording(&data);
    let store = Store::new(Some(&tmp.path().join("cache")));
    let base = store.open(&src, None).unwrap();
    let recipes = [recipe("Armed", "a == 'ARMED'", None)];
    let first = |store: &Store| {
        let d = store.open_derived(&base, &recipes).unwrap();
        let o = d.opened.expect("the recipe applies");
        column(&o, 0)[0]
    };

    let env = |n: f64| tlmbench_store::ExprEnv {
        labels: [(("a".to_string(), "ARMED".to_string()), n)].into(),
        ..Default::default()
    };
    store.set_expr_env(env(0.0)); // sample 0 of a is 0
    assert_eq!(first(&store), 1.0);
    store.set_expr_env(env(99.0));
    assert_eq!(first(&store), 0.0, "a new label value is a new cache entry, not the old result");

    // the same when the label, or a limit, stands in a recipe that the channel's own uses
    let limit = |hi: f64| tlmbench_store::ExprEnv {
        limits: [(("a".to_string(), false), (None, Some(hi)))].into(),
        ..env(if hi > 0.0 { 0.0 } else { 99.0 })
    };
    for inner in ["a == 'ARMED'", "1 - Past_Warn(a)"] {
        let recipes = [recipe("Inner", inner, None), recipe("Outer", "Inner * 1", None)];
        let outer = |store: &Store| {
            let o = store.open_derived(&base, &recipes[1..].iter().chain(&recipes[..1]).cloned().collect::<Vec<_>>());
            column(&o.unwrap().opened.expect("the recipes apply"), 0)[0]
        };
        store.set_expr_env(limit(1.0));
        assert_eq!(outer(&store), 1.0, "{inner}");
        store.set_expr_env(limit(-1.0));
        assert_eq!(outer(&store), 0.0, "{inner}");
    }
}

#[test]
fn adjusted_channels_scale_and_go_missing_where_asked_and_get_their_own_pyramid() {
    use tlmbench_core::chunks::Held;
    use tlmbench_store::Adjust;
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    fs::create_dir(&data).unwrap();
    let src = recording(&data);
    let root = tmp.path().join("cache");
    let plain = Store::new(Some(&root)).open(&src, None).unwrap();
    let held = Held::default();
    let at = |o: &tlmbench_store::Opened, c, i| o.recording().value_at(c, i, &held);

    let adj = |a: Adjust| Store::new(Some(&root)).with_adjust(vec![("a".into(), a)]).open(&src, None).unwrap();
    let scaled = adj(Adjust { scale: 2.0, offset: 1.0, hi: Some(3.0), ..Default::default() });
    assert_ne!(plain.key(), scaled.key(), "adjustments are part of the pyramid's key");
    let mut missing = 0;
    for i in 0..N {
        let raw = value(0, i) as f64;
        if raw > 3.0 {
            missing += 1;
        }
        if i < 3000 {
            let got = at(&scaled, 0, i);
            if raw > 3.0 {
                assert!(got.is_nan(), "sample {i} is above the valid range");
            } else {
                assert!((got - (raw * 2.0 + 1.0)).abs() < 1e-9, "sample {i}: {got} for {raw}");
            }
            assert_eq!(at(&scaled, 1, i), at(&plain, 1, i), "other channels are untouched");
        }
    }
    assert_eq!(scaled.recording().missing_mask(0).excluded(), missing);
    assert_eq!(scaled.recording().missing_mask(1).excluded(), 0);
    assert!(missing > 0);

    // a condition on another channel
    let when = adj(Adjust { when: Some("b > 4".into()), ..Default::default() });
    let want = (0..N).filter(|&i| value(1, i) as f64 > 4.0).count();
    assert_eq!(when.recording().missing_mask(0).excluded(), want);
    assert!(at(&when, 0, (0..N).find(|&i| value(1, i) > 4.0).unwrap()).is_nan());

    // sentinels
    let sent = adj(Adjust { values: vec![value(0, 5) as f64], ..Default::default() });
    assert!(at(&sent, 0, 5).is_nan());
    // a condition that doesn't parse is an error naming the mistake
    let bad = Store::new(Some(&root))
        .with_adjust(vec![("a".into(), Adjust { when: Some("b >".into()), ..Default::default() })])
        .open(&src, None);
    assert!(bad.unwrap_err().to_string().contains("Missing when"));
}

#[test]
fn events_are_kept_per_recording_in_the_cache_in_start_order() {
    use tlmbench_store::events::{self, Event};
    let tmp = tempfile::tempdir().unwrap();
    let ev = |id: &str, start: &str, dur: &str| Event {
        id: id.into(),
        name: format!("event {id}"),
        start: start.into(),
        duration: dur.into(),
        category: "alarm".into(),
        source: "user".into(),
        ..Default::default()
    };
    assert!(events::list(tmp.path(), "abc").unwrap().is_empty());
    events::save(tmp.path(), "abc", ev("b", "2000", "0")).unwrap();
    let all = events::save(tmp.path(), "abc", ev("a", "1700000000000000000", "5")).unwrap();
    assert_eq!(all.iter().map(|e| e.id.as_str()).collect::<Vec<_>>(), ["b", "a"], "start order, as numbers");
    assert_eq!(all[0].source, "user");
    // an edit replaces by id
    let mut e = ev("b", "2000", "0");
    e.name = "renamed".into();
    assert_eq!(events::save(tmp.path(), "abc", e).unwrap()[0].name, "renamed");
    assert!(events::list(tmp.path(), "other").unwrap().is_empty(), "another recording has its own");
    assert!(events::save(tmp.path(), "abc", ev("c", "soon", "0")).is_err());
    assert!(events::save(tmp.path(), "abc", ev("c", "1", "-5")).is_err());
    assert_eq!(events::delete(tmp.path(), "abc", "b").unwrap().len(), 1);
}

/// Masked samples are a view (design: Filters): a tab's mask leaves samples out of that tab's views, statistics and
/// values only. Derived channels, rules and checks (they read the recording through [`RecEnv`]) and exports (they read
/// `recording()`) see every sample.
#[test]
fn a_tabs_mask_leaves_derived_channels_rules_and_the_recording_whole() {
    use tlmbench_core::mask::Mask;
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    fs::create_dir(&data).unwrap();
    let src = recording(&data);
    let store = Store::new(Some(&tmp.path().join("cache")));
    let base = store.open(&src, None).unwrap();
    base.build(&mut |_, _| {}).unwrap();
    let before = column(&base, 0);
    // a tab leaves out the first half
    let half = 0..N / 2;
    base.set_mask("main#1", 0, Some(Mask::from_runs(vec![half])));
    let t = base.recording().time_at(1000);
    let (_, _, v) = base.values_at_masked(&[0], t, &base.mask("main#1")).unwrap();
    assert!(v[0].is_nan(), "the tab's value at a masked sample is missing");

    // what an export reads: every sample, as before
    let bits = |v: &[f64]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
    assert_eq!(bits(&column(&base, 0)), bits(&before));
    // a derived channel made while the mask is on reads every sample too
    let recipes = [recipe("Sum", "a + b", Some("V")), recipe("Smooth", "sma(a, 50)", None)];
    let d = store.open_derived(&base, &recipes).unwrap();
    let o = d.opened.as_ref().unwrap();
    let env = RecEnv::new(base.recording());
    for (k, r) in recipes.iter().enumerate() {
        let whole = match eval_chunked(&parse(&r.expr).unwrap(), &env, usize::MAX).unwrap() {
            tlmbench_expr::Val::Ser(s) => s.v,
            v => panic!("{v:?}"),
        };
        let got = column(o, k);
        for i in [100, 1000, N / 2 - 1, N / 2 + 10] {
            assert!(
                got[i].is_finite() && (got[i] - whole[i]).abs() <= 1e-9 * whole[i].abs().max(1.0),
                "{} at {i}",
                r.name
            );
        }
    }
    // and a rule's expression counts the masked samples
    let n = eval_chunked(&parse("count(a)").unwrap(), &env, usize::MAX).unwrap().number().unwrap();
    assert_eq!(n as usize, N - 50, "every sample but the file's own gap");
}

/// A recording's channels read for checks and recipes come through blocks decoded once for every channel read so far
/// (D-cli-04): whatever the order, the channel, the range and the thread, a read is what the file holds there.
#[test]
fn reads_through_shared_blocks_are_what_the_file_holds() {
    use tlmbench_expr::Env;
    let tmp = tempfile::tempdir().unwrap();
    let src = recording(tmp.path());
    let store = Store::new(Some(&tmp.path().join("cache")));
    let base = store.open(&src, None).unwrap();
    let rec = base.recording();
    let want = [column(&base, 0), column(&base, 1)];
    let env = RecEnv::new(rec);
    let block = 1 << 20;
    // a block at a time as checks read, then back to the start (past the blocks kept), shorter and unaligned reads,
    // a read across two blocks and to past the end
    let mut reads: Vec<(&str, usize, usize)> = Vec::new();
    for k in 0..N.div_ceil(block) {
        reads.push(("a", k * block, (k + 1) * block));
        reads.push(("b", k * block, (k + 1) * block));
    }
    reads.extend([
        ("b", 0, block),
        ("a", 12_345, 12_345 + 70_000),
        ("b", 100, 300),
        ("a", block - 5_000, block + 80_000),
        ("b", N - 70_000, N + 10),
    ]);
    let check = |&(name, a, b): &(&str, usize, usize)| {
        let s = env.read(name, a..b).unwrap();
        let c = usize::from(name == "b");
        let b = b.min(N);
        let got = &s.v;
        assert_eq!(got.len(), b - a, "{name} {a}..{b}");
        assert!(got.iter().zip(&want[c][a..b]).all(|(x, y)| x == y || (x.is_nan() && y.is_nan())), "{name} {a}..{b}");
    };
    reads.iter().for_each(check);
    // rows run together on threads
    std::thread::scope(|s| {
        for t in 0..3 {
            let reads = &reads;
            let check = &check;
            s.spawn(move || reads.iter().skip(t).step_by(2).for_each(check));
        }
    });
}
