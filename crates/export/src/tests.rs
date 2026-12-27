#[cfg(target_os = "linux")]
#[path = "../../decode/tests/disk/mod.rs"]
mod disk;

use std::fs;
use std::path::Path;

use tlmbench_core::Recording;
use tlmbench_core::chunks::Held;
use tlmbench_decode::OpenOptions;

use super::*;

fn open(path: &Path, cache: &Path) -> Box<dyn Recording> {
    tlmbench_decode::open(
        path,
        &OpenOptions {
            descriptor: None,
            part: None,
            profile: None,
            cache_dir: Some(cache.to_owned()),
            adjust: Vec::new(),
        },
    )
    .unwrap()
}

/// Every channel's shown values and the times of `r`, for comparing round trips.
fn contents(r: &dyn Recording) -> (Vec<Timestamp>, Vec<Vec<f64>>) {
    let n = r.info().samples;
    let h = Held::default();
    let values = (0..r.info().channels.len()).map(|c| (0..n).map(|i| r.value_at(c, i, &h)).collect()).collect();
    (r.read_times(0, n), values)
}

fn same(a: &[Vec<f64>], b: &[Vec<f64>]) -> bool {
    a.len() == b.len()
        && a.iter()
            .zip(b)
            .all(|(x, y)| x.len() == y.len() && x.iter().zip(y).all(|(p, q)| p == q || p.is_nan() && q.is_nan()))
}

/// A big-endian fixed-width file with a scaled i16 and an f32 (NaN in places), 150k records at 1 kHz from a date.
fn scaled_file(dir: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let desc = dir.join("bench.toml");
    fs::write(
        &desc,
        "schema = 1\nendian = \"big\"\nrecord_size = 6\n[time]\nsource = \"rate\"\nrate_hz = 1000.0\n\
         t0_ns = 1793491200000000000\n[[fields]]\nname = \"volts\"\ntype = \"i16\"\noffset = 0\nunit = \"V\"\n\
         scale = 0.001\n[[fields]]\nname = \"temp\"\ntype = \"f32\"\noffset = 2\n",
    )
    .unwrap();
    let mut bytes = Vec::new();
    for i in 0..150_000u32 {
        bytes.extend_from_slice(&((i % 2000) as i16 - 1000).to_be_bytes());
        let t = if i % 997 == 0 { f32::NAN } else { i as f32 * 0.1 };
        bytes.extend_from_slice(&t.to_be_bytes());
    }
    let data = dir.join("bench.bin");
    fs::write(&data, bytes).unwrap();
    (data, desc)
}

#[test]
fn csv_and_parquet_read_back_exactly() {
    let tmp = tempfile::tempdir().unwrap();
    let (data, desc) = scaled_file(tmp.path());
    let cache = tmp.path().join("cache");
    let src = tlmbench_decode::open(
        &data,
        &OpenOptions {
            descriptor: Some(desc),
            part: None,
            profile: None,
            cache_dir: Some(cache.clone()),
            adjust: Vec::new(),
        },
    )
    .unwrap();
    let (times, values) = contents(src.as_ref());
    for format in [Format::Csv, Format::Parquet] {
        let out = tmp.path().join(format!("out.{}", format.extension()));
        let w = export(src.as_ref(), &Options::new(format, vec![0, 1], 0, usize::MAX), &out).unwrap();
        assert_eq!(w.rows, 150_000);
        let back = open(&out, &cache);
        let mut names: Vec<_> = back.info().channels.iter().map(|c| (c.name.clone(), c.unit.clone())).collect();
        let (t2, mut v2) = contents(back.as_ref());
        if format == Format::Csv {
            // a CSV's time column is a channel of its own when it is read back, in seconds
            assert_eq!(names.remove(0), ("time".to_owned(), Some("s".to_owned())));
            v2.remove(0);
        }
        assert_eq!(names, [("volts".to_owned(), Some("V".to_owned())), ("temp".to_owned(), None)], "{format:?}");
        assert_eq!(t2, times, "{format:?}");
        // CSV reads every number as f64: the f32 column's shortest text is the f32, so compare as f32
        let v2: Vec<Vec<f64>> = match format {
            Format::Csv => vec![v2[0].clone(), v2[1].iter().map(|&v| v as f32 as f64).collect()],
            _ => v2,
        };
        assert!(same(&v2, &values), "{format:?}");
        let manifest = fs::read_to_string(&w.manifest).unwrap();
        assert_eq!(manifest.lines().nth(1), Some(&*format!("volts,V,f64,,out.{}", format.extension())));
    }
    // no temporary files left
    assert!(fs::read_dir(tmp.path()).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with('.')));
}

#[test]
fn raw_keeps_stored_types_and_a_span() {
    let tmp = tempfile::tempdir().unwrap();
    let (data, desc) = scaled_file(tmp.path());
    let cache = tmp.path().join("cache");
    let src = tlmbench_decode::open(
        &data,
        &OpenOptions {
            descriptor: Some(desc),
            part: None,
            profile: None,
            cache_dir: Some(cache.clone()),
            adjust: Vec::new(),
        },
    )
    .unwrap();
    let out = tmp.path().join("raw.parquet");
    let mut o = Options::new(Format::Parquet, vec![0], 1000, 3000);
    o.raw = true;
    export(src.as_ref(), &o, &out).unwrap();
    let back = open(&out, &cache);
    assert_eq!(back.info().channels[0].dtype, "i16");
    assert_eq!(back.info().samples, 2000);
    assert_eq!(back.info().t_first, Some(src.time_at(1000)));
    assert_eq!(back.value_at(0, 0, &Held::default()), 0.0); // (1000 % 2000) - 1000
}

#[test]
fn long_layout_and_arrow() {
    let tmp = tempfile::tempdir().unwrap();
    let csv = tmp.path().join("in.csv");
    fs::write(&csv, "t,a,b [m]\n0,1,2\n0.5,3,\n").unwrap();
    let cache = tmp.path().join("cache");
    let src = open(&csv, &cache);
    let out = tmp.path().join("long.csv");
    // channels 1 and 2: channel 0 is the CSV's time column
    let mut o = Options::new(Format::Csv, vec![1, 2], 0, usize::MAX);
    o.layout = Layout::Long;
    export(src.as_ref(), &o, &out).unwrap();
    assert_eq!(fs::read_to_string(&out).unwrap(), "time,channel,value\n0,a,1\n0,b,2\n0.5,a,3\n0.5,b,\n");

    let arrow = tmp.path().join("w.arrow");
    export(src.as_ref(), &Options::new(Format::Arrow, vec![1, 2], 0, usize::MAX), &arrow).unwrap();
    let r = arrow_ipc::reader::FileReader::try_new(fs::File::open(&arrow).unwrap(), None).unwrap();
    let schema = r.schema();
    assert_eq!(schema.field(0).name(), "time_ns");
    assert_eq!(schema.field(2).metadata().get("unit").map(String::as_str), Some("m"));
    let batches: Vec<_> = r.map(|b| b.unwrap()).collect();
    assert_eq!(batches.iter().map(|b| b.num_rows()).sum::<usize>(), 2);
}

#[test]
fn resampling_holds_the_last_value() {
    let tmp = tempfile::tempdir().unwrap();
    let csv = tmp.path().join("in.csv");
    fs::write(&csv, "t,v\n0,1\n0.25,2\n1,3\n").unwrap();
    let cache = tmp.path().join("cache");
    let src = open(&csv, &cache);
    let out = tmp.path().join("grid.csv");
    let mut o = Options::new(Format::Csv, vec![1], 0, usize::MAX);
    o.resample_hz = Some(2.0);
    export(src.as_ref(), &o, &out).unwrap();
    let text = fs::read_to_string(&out).unwrap();
    assert!(text.starts_with("# resampled to 2 Hz"), "{text}");
    assert!(text.ends_with("time,v\n0,1\n0.5,2\n1,3\n"), "{text}");
    // and the app reads its own export back
    assert_eq!(open(&out, &cache).info().samples, 3);
}

/// Times over 292 years apart (a damaged file) don't fit in 64 bits as a difference: the rows still span them.
#[test]
fn resampling_times_too_far_apart_to_subtract() {
    let tmp = tempfile::tempdir().unwrap();
    let csv = tmp.path().join("in.csv");
    fs::write(&csv, "t,v\n-9000000000,1\n9000000000,2\n").unwrap();
    let src = open(&csv, &tmp.path().join("cache"));
    let out = tmp.path().join("grid.csv");
    let mut o = Options::new(Format::Csv, vec![1], 0, usize::MAX);
    o.resample_hz = Some(1e-9);
    export(src.as_ref(), &o, &out).unwrap();
    let text = fs::read_to_string(&out).unwrap();
    assert_eq!(text.lines().count(), 21, "a note, the header and a row every 1e9 s: {text}");
    assert!(text.ends_with("2255-03-14T16:00:00Z,2\n"), "{text}");
}

/// D-cli-04: a resampled block reads its samples a stretch at a time across the channels, rather than the block's
/// whole span channel by channel; sparser and denser than the data, each row still holds every channel's last value.
#[test]
fn resampling_picks_the_last_sample_across_stretches_of_the_file() {
    let tmp = tempfile::tempdir().unwrap();
    let csv = tmp.path().join("in.csv");
    let n = 20_000;
    let mut text = String::from("t,a,b\n");
    for i in 0..n {
        text += &format!("{},{},{}\n", i as f64 / 1000.0, i, i as f64 * 0.5);
    }
    fs::write(&csv, text).unwrap();
    let cache = tmp.path().join("cache");
    let src = open(&csv, &cache);
    for hz in [7.0, 1500.0] {
        let out = tmp.path().join(format!("r{hz}.csv"));
        let mut o = Options::new(Format::Csv, vec![1, 2], 0, usize::MAX);
        o.resample_hz = Some(hz);
        export(src.as_ref(), &o, &out).unwrap();
        let rows: Vec<(f64, f64)> = fs::read_to_string(&out)
            .unwrap()
            .lines()
            .skip_while(|l| !l.starts_with("time,"))
            .skip(1)
            .map(|l| {
                let f: Vec<f64> = l.split(',').skip(1).map(|x| x.parse().unwrap()).collect();
                (f[0], f[1])
            })
            .collect();
        let period = 1e9 / hz;
        let steps = ((n - 1) as f64 * 1e6 / period).floor() as usize + 1;
        assert_eq!(rows.len(), steps, "{hz} Hz");
        for (k, &(a, b)) in rows.iter().enumerate() {
            let t = (k as f64 * period).round() as i64;
            let i = (t / 1_000_000).min(n as i64 - 1) as f64;
            assert_eq!((a, b), (i, i * 0.5), "{hz} Hz, row {k}");
        }
    }
}

#[test]
fn hdf5_and_mat_read_back_exactly() {
    let tmp = tempfile::tempdir().unwrap();
    let (data, desc) = scaled_file(tmp.path());
    let cache = tmp.path().join("cache");
    let src = tlmbench_decode::open(
        &data,
        &OpenOptions {
            descriptor: Some(desc),
            part: None,
            profile: None,
            cache_dir: Some(cache.clone()),
            adjust: Vec::new(),
        },
    )
    .unwrap();
    let (times, values) = contents(src.as_ref());

    let h5 = tmp.path().join("out.h5");
    export(src.as_ref(), &Options::new(Format::Hdf5, vec![0, 1], 0, usize::MAX), &h5).unwrap();
    let f = hdf5::File::open(&h5).unwrap();
    assert_eq!(f.dataset("time_ns").unwrap().read_raw::<i64>().unwrap(), times);
    assert_eq!(f.dataset("volts").unwrap().read_raw::<f64>().unwrap(), values[0]);
    let unit: hdf5::types::VarLenUnicode = f.dataset("volts").unwrap().attr("unit").unwrap().read_scalar().unwrap();
    assert_eq!(unit.as_str(), "V");
    let temp: Vec<f64> = f.dataset("temp").unwrap().read_raw::<f32>().unwrap().iter().map(|&v| v as f64).collect();
    assert!(same(&[temp], &values[1..]));

    let mat = tmp.path().join("out.mat");
    let mut o = Options::new(Format::Mat, vec![0, 1], 0, usize::MAX);
    o.raw = true;
    export(src.as_ref(), &o, &mat).unwrap();
    let head = fs::read(&mat).unwrap();
    assert!(head.starts_with(b"MATLAB 7.3 MAT-file"));
    assert_eq!(&head[124..128], b"\x00\x02IM");
    let f = hdf5::File::open(&mat).unwrap();
    let volts = f.dataset("volts").unwrap();
    assert_eq!(volts.shape(), [1, 150_000]);
    let class: hdf5::types::FixedAscii<5> = volts.attr("MATLAB_class").unwrap().read_scalar().unwrap();
    assert_eq!(class.as_str(), "int16");
    let raw = volts.read_raw::<i16>().unwrap();
    assert_eq!((raw[0], raw[1999], raw[2000]), (-1000, 999, -1000));
    assert_eq!(f.dataset("time_ns").unwrap().read_raw::<i64>().unwrap(), times);
    assert!(fs::read_dir(tmp.path()).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().starts_with('.')));
}

#[test]
fn html_export_writes_data_files_and_trims_to_the_budget() {
    use crate::html::{self, Mode};
    let tmp = tempfile::tempdir().unwrap();
    let (data, desc) = scaled_file(tmp.path());
    let src = tlmbench_decode::open(
        &data,
        &OpenOptions {
            descriptor: Some(desc),
            part: None,
            profile: None,
            cache_dir: Some(tmp.path().join("cache")),
            adjust: Vec::new(),
        },
    )
    .unwrap();
    let (times, values) = contents(src.as_ref());
    let file = |raw: Vec<usize>| html::File {
        name: "run".into(),
        rec: src.as_ref(),
        channels: vec![0, 1],
        raw,
        windows: Vec::new(),
    };

    let out = tmp.path().join("site");
    let r = html::export(
        &out,
        &[file(vec![])],
        serde_json::json!({ "layout": { "name": "L" } }),
        &html::Options::default(),
    )
    .unwrap();
    assert_eq!(r.mode, Mode::Full);
    assert!(!r.trimmed);
    let m: serde_json::Value = serde_json::from_slice(&fs::read(out.join("export.json")).unwrap()).unwrap();
    assert_eq!(m["format"], "tlmbench-export");
    assert_eq!(m["layout"]["name"], "L");
    assert_eq!(m["files"][0]["samples"], 150_000);
    // the raw chunks hold the shown values exactly
    let raw: Vec<f64> = fs::read(out.join("data/f0/c0.0.bin"))
        .unwrap()
        .chunks(8)
        .map(|b| f64::from_le_bytes(b.try_into().unwrap()))
        .collect();
    assert_eq!(raw[..], values[0][..raw.len()]);
    // times are in files unless a rate gives them
    let kind = m["files"][0]["time"]["kind"].as_str().unwrap().to_owned();
    if kind == "column" {
        let t: Vec<i64> = fs::read(out.join("data/f0/t.0.bin"))
            .unwrap()
            .chunks(8)
            .map(|b| i64::from_le_bytes(b.try_into().unwrap()))
            .collect();
        assert_eq!(t[..], times[..t.len()]);
    }
    assert!(m["checksums"]["data/f0/c0.pyr.bin"].is_string());

    // Light keeps raw samples only for the marked channels, and a tiny budget drops the finest levels
    let light = tmp.path().join("light");
    let r = html::export(
        &light,
        &[file(vec![1])],
        serde_json::json!({}),
        &html::Options { mode: Mode::Light, ..Default::default() },
    )
    .unwrap();
    assert_eq!(r.mode, Mode::Light);
    assert!(!light.join("data/f0/c0.0.bin").exists() && light.join("data/f0/c1.0.bin").exists());
    let tiny = tmp.path().join("tiny");
    let r = html::export(
        &tiny,
        &[file(vec![])],
        serde_json::json!({}),
        &html::Options { budget: 40_000, ..Default::default() },
    )
    .unwrap();
    assert!(r.trimmed && r.mode == Mode::Light);
    assert!(r.files[0].channels.iter().all(|c| c.first_level > 4));

    // Light with windows: a channel without raw keeps the samples inside them, as whole files named in the manifest
    let n = times.len();
    let (t0, t1) = (times[n / 3], times[n / 3 + 5_000]);
    let (u0, u1) = (times[n / 3 + 4_000], times[n / 3 + 9_000]); // overlaps the first: one window
    let (v0, v1) = (times[n - 2_000], times[n - 1] + 1);
    let w = tmp.path().join("windows");
    let f = html::File {
        name: "run".into(),
        rec: src.as_ref(),
        channels: vec![0, 1],
        raw: vec![1],
        windows: vec![(t0, t1), (u0, u1), (v0, v1)],
    };
    // progress: one step for reading the file, one per channel written, ending at the total
    let mut steps = Vec::new();
    let opts = html::Options { mode: Mode::Light, ..Default::default() };
    html::export_with(&w, &[f], serde_json::json!({}), &opts, &mut |d, t| steps.push((d, t))).unwrap();
    assert_eq!(steps, vec![(0, 3), (1, 3), (2, 3), (3, 3)]);
    let m: serde_json::Value = serde_json::from_slice(&fs::read(w.join("export.json")).unwrap()).unwrap();
    let chunks = m["files"][0]["channels"][0]["raw_chunks"].as_array().unwrap();
    let spans: Vec<(usize, usize)> =
        chunks.iter().map(|c| (c[0].as_u64().unwrap() as usize, c[1].as_u64().unwrap() as usize)).collect();
    let (a, b, c, d) = (n / 3, n / 3 + 9_000, n - 2_000, n);
    assert_eq!(spans, vec![(a, b - a), (c, d - c)], "overlapping windows join; each is one file");
    // every held sample is the shown value at its index, and nothing else is held
    for (j, &(s, len)) in spans.iter().enumerate() {
        let got: Vec<f64> = fs::read(w.join(format!("data/f0/c0.{j}.bin")))
            .unwrap()
            .chunks(8)
            .map(|x| f64::from_le_bytes(x.try_into().unwrap()))
            .collect();
        assert_eq!(got[..], values[0][s..s + len]);
    }
    assert!(!w.join("data/f0/c0.2.bin").exists());
    // the marked channel keeps every sample
    let all = m["files"][0]["channels"][1]["raw_chunks"].as_array().unwrap();
    assert_eq!(all.iter().map(|c| c[1].as_u64().unwrap()).sum::<u64>(), n as u64);
    assert!(m["checksums"]["data/f0/c0.1.bin"].is_string());
}

#[test]
fn raw_windows_are_centred_capped_and_parsed() {
    use crate::html::Window;
    let s = 1_000_000_000i64;
    let w = Window::default();
    // an instant: 30 s centred on it
    assert_eq!(w.around(100 * s, 0), (85 * s, 115 * s));
    // 3x the duration when longer than 30 s: a 20 s event gets 60 s, centred on it
    assert_eq!(w.around(100 * s, 20 * s), (80 * s, 140 * s));
    // capped at 10 minutes, but the event is always inside
    assert_eq!(w.around(1000 * s, 400 * s), (1000 * s + 200 * s - 300 * s, 1000 * s + 200 * s + 300 * s));
    let (a, b) = w.around(0, 900 * s);
    assert!(a <= 0 && b >= 900 * s);
    // --detail
    assert_eq!(Window::parse("0").unwrap(), None);
    assert_eq!(Window::parse("3x,30s,10min").unwrap(), Some(Window::default()));
    assert_eq!(Window::parse("45s").unwrap().unwrap().min_ns, 45 * s);
    let custom = Window::parse("2x,10s,2min").unwrap().unwrap();
    assert_eq!((custom.factor, custom.min_ns, custom.cap_ns), (2.0, 10 * s, 120 * s));
    assert!(Window::parse("soon").is_err() && Window::parse("1s,2s,3s").is_err());
}

#[test]
fn a_single_file_carries_the_export_folder_and_the_core() {
    use crate::html;
    let tmp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(tmp.path().join("data/f0")).unwrap();
    std::fs::write(tmp.path().join("export.json"), br#"{"format":"tlmbench-export"}"#).unwrap();
    std::fs::write(tmp.path().join("data/f0/c0.0.bin"), [0u8, 1, 2, 3, 254, 255]).unwrap();
    let viewer = vec![
        ("index.html".to_string(), b"<body><!--TLM_FILES--><p>page</p></body>".to_vec()),
        ("tlmbench_web.wasm".to_string(), b"\0asm".to_vec()),
    ];
    let page = String::from_utf8(html::single_file(tmp.path(), &viewer).unwrap()).unwrap();
    assert!(page.starts_with("<body><script>window.__tlmFiles={") && page.ends_with("<p>page</p></body>"));
    // base64 of the three kinds of file (the standard alphabet, padded), by their paths
    assert!(page.contains(r#""export.json":"eyJmb3JtYXQiOiJ0bG1iZW5jaC1leHBvcnQifQ==""#), "{page}");
    assert!(page.contains(r#""data/f0/c0.0.bin":"AAECA/7/""#), "{page}");
    assert!(page.contains(r#""tlmbench_web.wasm":"AGFzbQ==""#), "{page}");
    // a viewer without the marker is refused rather than written without its data
    let bad = vec![("index.html".to_string(), b"<body></body>".to_vec())];
    assert!(html::single_file(tmp.path(), &bad).is_err());
}

#[test]
fn a_one_file_export_is_full_when_it_fits_the_limit_and_light_when_it_does_not() {
    use crate::html::{self, Mode};
    let viewer = vec![
        ("index.html".to_string(), b"<body><!--TLM_FILES--></body>".to_vec()),
        ("core.wasm".to_string(), vec![0u8; 3000]),
    ];
    // the page and the core: 29 bytes and 3000 as base64 (4000)
    assert_eq!(html::single_overhead(&viewer), 29 + 4000);
    assert_eq!(html::single_room(&viewer, 4029 + 3000), 2250);
    assert_eq!(html::single_room(&viewer, 10), 0);

    let tmp = tempfile::tempdir().unwrap();
    let (data, desc) = scaled_file(tmp.path());
    let src = tlmbench_decode::open(
        &data,
        &OpenOptions {
            descriptor: Some(desc),
            part: None,
            profile: None,
            cache_dir: Some(tmp.path().join("cache")),
            adjust: Vec::new(),
        },
    )
    .unwrap();
    let file =
        html::File { name: "run".into(), rec: src.as_ref(), channels: vec![0, 1], raw: vec![], windows: Vec::new() };
    let opts = html::Options::default();
    let none = serde_json::json!({});
    // 150,000 samples of two channels are 2.4 MB raw: under a 10 MB limit every raw sample goes in
    let page = tmp.path().join("out/big.html");
    let (r, size) =
        html::export_single(&page, std::slice::from_ref(&file), none.clone(), &opts, 10 << 20, &viewer, &mut |_, _| {})
            .unwrap();
    assert_eq!((r.mode, r.trimmed), (Mode::Full, false));
    assert_eq!(size, fs::metadata(&page).unwrap().len());
    assert!(size > 3_200_000 && size <= 10 << 20, "{size}");
    // under 1 MB it is Light, and still fits
    let small = tmp.path().join("small.html");
    let (r, size) =
        html::export_single(&small, std::slice::from_ref(&file), none.clone(), &opts, 1 << 20, &viewer, &mut |_, _| {})
            .unwrap();
    assert_eq!((r.mode, r.trimmed), (Mode::Light, true));
    assert!(size <= 1 << 20, "{size}");
    // an explicit Full that doesn't fit is refused, and nothing is left behind
    let refused = tmp.path().join("refused.html");
    let full = html::Options { mode: Mode::Full, ..html::Options::default() };
    let e = html::export_single(&refused, std::slice::from_ref(&file), none, &full, 1 << 20, &viewer, &mut |_, _| {})
        .unwrap_err();
    assert!(e.to_string().contains("limit"), "{e}");
    assert!(!refused.exists());
}

/// (Linux: see `disk`.) The page was written over the old one, so a full disk left half a page and no old one.
#[cfg(target_os = "linux")]
#[test]
fn a_one_file_export_that_does_not_fit_the_disk_leaves_the_page_before_it() {
    if !disk::own_process("tests::a_one_file_export_that_does_not_fit_the_disk_leaves_the_page_before_it") {
        return;
    }
    use crate::html;
    let tmp = tempfile::tempdir().unwrap();
    let csv = tmp.path().join("in.csv");
    std::fs::write(&csv, "time,v\n0,1\n1,2\n2,3\n").unwrap();
    let src = open(&csv, &tmp.path().join("cache"));
    let file =
        html::File { name: "run".into(), rec: src.as_ref(), channels: vec![0], raw: vec![], windows: Vec::new() };
    // each of the export's own files fits, the page with the viewer in it doesn't
    let viewer = vec![
        ("index.html".to_string(), b"<body><!--TLM_FILES--></body>".to_vec()),
        ("core.wasm".to_string(), vec![0u8; 30_000]),
    ];
    let dir = tmp.path().join("out");
    fs::create_dir_all(&dir).unwrap();
    let page = dir.join("run.html");
    fs::write(&page, "the page before").unwrap();
    let export = || {
        let (one, none) = (std::slice::from_ref(&file), serde_json::json!({}));
        html::export_single(&page, one, none, &html::Options::default(), 10 << 20, &viewer, &mut |_, _| {})
    };
    let e = disk::with_room(10_000, export).unwrap_err().to_string();
    assert!(e.contains(disk::FULL) && e.contains("run.html"), "{e}");
    assert_eq!(fs::read_to_string(&page).unwrap(), "the page before");
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    let (_, size) = export().unwrap();
    assert_eq!(size, fs::metadata(&page).unwrap().len());
}

#[test]
fn a_sets_own_detail_sets_the_windows_around_its_violations_unless_the_export_says_otherwise() {
    let s = 1_000_000_000i64;
    let default = crate::html::Window::default();
    // an event at 100 s, and a set's violation at 1000 s
    let events = [(100 * s, 0)];
    let marked = vec![(1000 * s, 0)];
    let plain = crate::html::window_spans(default, false, &events, &[(None, marked.clone())]).unwrap();
    assert_eq!(plain, vec![default.around(100 * s, 0), default.around(1000 * s, 0)], "no detail: the default");
    // the set says 10 s: its violation's window is 10 s wide, the event's still the default
    let own = crate::html::window_spans(default, false, &events, &[(Some("10s"), marked.clone())]).unwrap();
    assert_eq!(own[0], default.around(100 * s, 0));
    assert_eq!(own[1].1 - own[1].0, 10 * s);
    // an explicit --detail wins over the set
    let told = crate::html::window_spans(default, true, &events, &[(Some("10s"), marked.clone())]).unwrap();
    assert_eq!(told, plain);
    // 0 keeps none around the set's violations
    let none = crate::html::window_spans(default, false, &events, &[(Some("0"), marked.clone())]).unwrap();
    assert_eq!(none, vec![default.around(100 * s, 0)]);
    assert!(html::window_spans(default, false, &events, &[(Some("soon"), marked)]).is_err());
}

#[test]
fn exporting_all_channels_leaves_out_the_recordings_own_time_column() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path().join("cache");
    let csv = tmp.path().join("in.csv");
    fs::write(&csv, "time_s,volts,temp\n0,1,10\n1,2,20\n2,3,30\n").unwrap();
    let src = open(&csv, &cache);
    let names: Vec<_> = src.info().channels.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["time_s", "volts", "temp"]);
    // all channels: the time column is the time, written once
    let all = all_channels(src.as_ref());
    assert_eq!(all, [1, 2]);
    let out = tmp.path().join("all.csv");
    export(src.as_ref(), &Options::new(Format::Csv, all, 0, usize::MAX), &out).unwrap();
    let back = open(&out, &cache);
    let names: Vec<_> = back.info().channels.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["time", "volts", "temp"], "a round trip doesn't grow a column");
    // named: kept
    let out = tmp.path().join("named.csv");
    export(src.as_ref(), &Options::new(Format::Csv, vec![0, 1], 0, usize::MAX), &out).unwrap();
    let text = fs::read_to_string(&out).unwrap();
    assert!(text.lines().next().unwrap().starts_with("time,time_s"), "{text}");
}
