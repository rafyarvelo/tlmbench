//! A build that is stopped and resumed on a recording with a time column (coverage, R6c.3, Nov 26): the times kept for
//! every 64k-th sample have to come out the same as in a build that was never stopped.

use std::fs;
use std::io::Write;
use std::path::Path;

use tlmbench_decode::descriptor::{DType, Descriptor, Endian, Field, SCHEMA, TimeSpec, TimeUnit};
use tlmbench_decode::reference;
use tlmbench_store::{Status, Store};

fn field(name: &str, dtype: DType, offset: u64) -> Field {
    Field {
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
    }
}

fn write(path: &Path, n: usize) {
    let d = Descriptor {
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
        time: TimeSpec::Field { field: "time".into(), unit: TimeUnit::Ns, t0_ns: 0, channel: false },
        fields: vec![field("time", DType::I64, 0), field("v", DType::F32, 8)],
    };
    let mut w = std::io::BufWriter::new(fs::File::create(path).unwrap());
    reference::write_header(&mut w, &d).unwrap();
    for i in 0..n {
        // a little jitter, so the times are not on a grid
        w.write_all(&((i as i64) * 1_000_000 + (i as i64 % 7) * 1000).to_le_bytes()).unwrap();
        w.write_all(&((i % 1000) as f32).to_le_bytes()).unwrap();
    }
    w.flush().unwrap();
}

#[test]
fn a_resumed_build_of_a_time_column_keeps_the_times_of_the_blocks_already_done() {
    let data = tempfile::tempdir().unwrap();
    let path = data.path().join("t.tlm");
    let n = (1usize << 20) + (1 << 18);
    write(&path, n);
    let (c1, c2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let whole = Store::new(Some(c1.path())).open(&path, None).unwrap();
    whole.build(&mut |_, _| {}).unwrap();

    let store = Store::new(Some(c2.path()));
    let first = store.open(&path, None).unwrap();
    let blocks = std::cell::Cell::new(0);
    first
        .build(&mut |done, _| {
            if done > 0 {
                blocks.set(blocks.get() + 1);
            }
            if blocks.get() == 1 {
                first.cancel();
            }
        })
        .unwrap();
    assert_eq!(first.status(), Status::Building { done: 1 << 20, total: n as u64 });
    drop(first);
    let second = store.open(&path, None).unwrap();
    let mut starts = None;
    second
        .build(&mut |done, _| {
            starts.get_or_insert(done);
        })
        .unwrap();
    assert_eq!(starts, Some(1 << 20), "resumed after the first block");
    assert_eq!(second.status(), Status::Built);
    let dir = |root: &Path| root.join("pyr/v3").join(second.key());
    for f in ["levels.pyr", "gaps.bin", "times.bin"] {
        assert_eq!(fs::read(dir(c1.path()).join(f)).unwrap(), fs::read(dir(c2.path()).join(f)).unwrap(), "{f}");
    }
    // the time index answers a search near the end the same in both
    let (a, b) = (whole.recording(), second.recording());
    let t = a.time_at(n - 5000);
    assert_eq!((a.lower_bound(t), b.lower_bound(t)), (n - 5000, n - 5000));
}

/// A wide fixed-width file (the owner's rc.4 file: 773 f64 fields after a long header) builds into one levels file
/// however many channels it has: v2's file per channel, each created and flushed, made a 58 MB file of 773 channels take
/// 3.2 s to build where the summaries took 0.3 s. The entry's files don't grow with the channels, and the pyramid
/// answers each channel as its samples say.
#[test]
fn a_wide_file_builds_into_one_levels_file() {
    let (channels, n, header) = (300usize, 3000usize, 517usize);
    let d = Descriptor {
        sequence: None,
        files: Vec::new(),
        packet_types: Vec::new(),
        events: Vec::new(),
        companion: None,
        packets: None,
        schema: SCHEMA,
        name: None,
        endian: Endian::Little,
        header_size: header as u64,
        record_size: channels as u64 * 8,
        time: TimeSpec::Rate { rate_hz: 100.0, t0_ns: 0 },
        fields: (0..channels).map(|c| field(&format!("c{c}"), DType::F64, c as u64 * 8)).collect(),
    };
    let data = tempfile::tempdir().unwrap();
    let path = data.path().join("wide.bin");
    let desc = data.path().join("wide.bin.toml");
    fs::write(&desc, d.to_toml()).unwrap();
    let value = |i: usize, c: usize| ((i * (c + 1)) % 1000) as f64 - c as f64;
    let mut bytes = vec![0u8; header];
    for i in 0..n {
        for c in 0..channels {
            bytes.extend(value(i, c).to_le_bytes());
        }
    }
    fs::write(&path, bytes).unwrap();
    let root = tempfile::tempdir().unwrap();
    let o = Store::new(Some(root.path())).open(&path, Some(&desc)).unwrap();
    o.build(&mut |_, _| {}).unwrap();
    assert_eq!(o.status(), Status::Built);
    let dir = root.path().join("pyr/v3").join(o.key());
    let mut files: Vec<String> =
        fs::read_dir(&dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into()).collect();
    files.sort();
    assert_eq!(files, ["gaps.bin", "levels.pyr", "manifest.json", "opened"]);
    // reopened from the cache, each channel's stats are its own
    let again = Store::new(Some(root.path())).open(&path, Some(&desc)).unwrap();
    assert_eq!(again.status(), Status::Built);
    let picks = [0usize, 1, 149, 299];
    let stats = again.stats(&picks, 0, i64::MAX).unwrap();
    for (s, &c) in stats.iter().zip(&picks) {
        let vals: Vec<f64> = (0..n).map(|i| value(i, c)).collect();
        let (lo, hi) = vals.iter().fold((f64::MAX, f64::MIN), |(a, b), &v| (a.min(v), b.max(v)));
        assert_eq!((s.count, s.min.map(|m| m.0), s.max.map(|m| m.0)), (n as u64, Some(lo), Some(hi)), "channel {c}");
    }
}
