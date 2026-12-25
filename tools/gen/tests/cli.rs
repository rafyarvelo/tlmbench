//! Runs the `tlmbench-gen` binary: the files it writes, `--append`, `--send` with `--verify`, and its errors.

use std::io::Read;
use std::net::{TcpStream, UdpSocket};
use std::path::Path;
use std::process::{Command, Output};
use std::time::Duration;

use tlmbench_decode::descriptor::{DType, Descriptor, TimeSpec, TimeUnit};
use tlmbench_decode::reference;

fn run_gen(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tlmbench-gen")).args(args).output().unwrap()
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn json(o: &Output) -> serde_json::Value {
    serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {}", stdout(o)))
}

fn f32s(bytes: &[u8]) -> Vec<f32> {
    bytes.chunks(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect()
}

#[test]
fn a_tlm_has_the_samples_channels_rate_and_start_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let o = run_gen(&[
        "--samples",
        "50",
        "--channels",
        "3",
        "--rate",
        "100",
        "--format",
        "tlm",
        "--out",
        s(dir.path()),
        "--name",
        "a",
        "--start",
        "2026-01-01T00:00:10Z",
    ]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(stdout(&o).contains("a.tlm"), "{}", stdout(&o));
    let bytes = std::fs::read(dir.path().join("a.tlm")).unwrap();
    let (start, d) = reference::read_header(&bytes).unwrap();
    let names: Vec<_> = d.fields.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["signal_0", "signal_1", "signal_2"]);
    assert!(d.fields.iter().all(|f| f.dtype == DType::F32 && f.unit.as_deref() == Some("V")));
    let t0 = 1_767_225_600_000_000_000i64 + 10_000_000_000;
    assert!(matches!(d.time, TimeSpec::Rate { rate_hz, t0_ns } if rate_hz == 100.0 && t0_ns == t0), "{:?}", d.time);
    assert_eq!(d.record_size, 12);
    let vals = f32s(&bytes[start..]);
    assert_eq!(vals.len(), 50 * 3);
    // sine of amplitude 10 plus noise of 0.5: every value is finite and within bounds (no spike this early)
    assert!(vals.iter().all(|v| v.abs() <= 10.5), "{vals:?}");
}

#[test]
fn the_same_seed_writes_the_same_bytes_and_another_seed_differs() {
    let dir = tempfile::tempdir().unwrap();
    for (name, seed) in [("a", "5"), ("b", "5"), ("c", "6")] {
        let o = run_gen(&[
            "--samples",
            "200",
            "--rate",
            "100",
            "--format",
            "tlm,csv",
            "--out",
            s(dir.path()),
            "--name",
            name,
            "--seed",
            seed,
        ]);
        assert!(o.status.success(), "{}", stderr(&o));
    }
    let r = |n: &str| std::fs::read(dir.path().join(n)).unwrap();
    assert_eq!(r("a.tlm"), r("b.tlm"));
    assert_eq!(r("a.csv"), r("b.csv"));
    assert_ne!(r("a.tlm"), r("c.tlm"));
    assert_ne!(r("a.csv"), r("c.csv"));
}

#[test]
fn a_csv_has_a_header_with_units_and_one_row_per_sample_at_the_rate() {
    let dir = tempfile::tempdir().unwrap();
    let o = run_gen(&[
        "--samples",
        "30",
        "--channels",
        "2",
        "--rate",
        "10",
        "--format",
        "csv",
        "--out",
        s(dir.path()),
        "--name",
        "c",
    ]);
    assert!(o.status.success(), "{}", stderr(&o));
    let text = std::fs::read_to_string(dir.path().join("c.csv")).unwrap();
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines[0], "time_s,signal_0 [V],signal_1 [V]");
    assert_eq!(lines.len(), 31);
    let t0 = 1_767_225_600u64;
    for (i, l) in lines[1..].iter().enumerate() {
        let c: Vec<_> = l.split(',').collect();
        assert_eq!(c.len(), 3, "{l}");
        // 10 Hz: one fraction digit
        assert_eq!(c[0], format!("{}.{}", t0 + i as u64 / 10, i % 10), "{l}");
        for v in &c[1..] {
            assert_eq!(v.split('.').nth(1).unwrap().len(), 4, "{l}");
        }
    }
}

#[test]
fn a_csv_and_a_tlm_of_one_seed_hold_the_same_values() {
    let dir = tempfile::tempdir().unwrap();
    let o = run_gen(&["--samples", "40", "--channels", "2", "--rate", "100", "--out", s(dir.path()), "--name", "x"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let bytes = std::fs::read(dir.path().join("x.tlm")).unwrap();
    let (start, _) = reference::read_header(&bytes).unwrap();
    let tlm = f32s(&bytes[start..]);
    let text = std::fs::read_to_string(dir.path().join("x.csv")).unwrap();
    let csv: Vec<f32> = text
        .lines()
        .skip(1)
        .flat_map(|l| l.split(',').skip(1).map(|v| v.parse().unwrap()).collect::<Vec<f32>>())
        .collect();
    assert_eq!(csv.len(), tlm.len());
    for (a, b) in csv.iter().zip(&tlm) {
        assert!((a - b).abs() < 1e-4, "{a} vs {b}");
    }
}

#[test]
fn the_default_name_says_the_samples_and_channels_and_size_sets_the_samples() {
    let dir = tempfile::tempdir().unwrap();
    let o = run_gen(&["--size", "400", "--channels", "2", "--rate", "10", "--format", "tlm", "--out", s(dir.path())]);
    assert!(o.status.success(), "{}", stderr(&o));
    let bytes = std::fs::read(dir.path().join("synth-50-2ch.tlm")).unwrap();
    let (start, _) = reference::read_header(&bytes).unwrap();
    assert_eq!(bytes.len() - start, 50 * 2 * 4);
}

#[test]
fn the_out_folder_comes_from_tlmbench_data_when_not_given_and_is_created() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("deep/er");
    let o = Command::new(env!("CARGO_BIN_EXE_tlmbench-gen"))
        .args(["--samples", "5", "--rate", "10", "--format", "csv", "--name", "d"])
        .env("TLMBENCH_DATA", &out)
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", stderr(&o));
    assert!(out.join("d.csv").exists());
}

#[test]
fn a_sample_rate_that_does_not_divide_a_second_still_gives_exact_nanosecond_times() {
    let dir = tempfile::tempdir().unwrap();
    let o = run_gen(&["--samples", "4", "--rate", "3", "--format", "csv", "--out", s(dir.path()), "--name", "r"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let text = std::fs::read_to_string(dir.path().join("r.csv")).unwrap();
    let times: Vec<_> = text.lines().skip(1).map(|l| l.split(',').next().unwrap()).collect();
    assert_eq!(times, ["1767225600.000000000", "1767225600.333333333", "1767225600.666666666", "1767225601.000000000"]);
}

#[test]
fn a_start_before_1970_writes_a_negative_time() {
    let dir = tempfile::tempdir().unwrap();
    let o = run_gen(&[
        "--samples",
        "2",
        "--rate",
        "1",
        "--format",
        "csv",
        "--out",
        s(dir.path()),
        "--name",
        "n",
        "--start",
        "1969-12-31T23:59:59Z",
    ]);
    assert!(o.status.success(), "{}", stderr(&o));
    let text = std::fs::read_to_string(dir.path().join("n.csv")).unwrap();
    let times: Vec<_> = text.lines().skip(1).map(|l| l.split(',').next().unwrap()).collect();
    assert_eq!(times, ["-1", "0"]);
}

#[test]
fn every_packet_format_writes_a_bin_and_a_descriptor_that_reads_back_the_records() {
    let dir = tempfile::tempdir().unwrap();
    let o = run_gen(&[
        "--samples",
        "25",
        "--channels",
        "2",
        "--rate",
        "100",
        "--per-packet",
        "10",
        "--format",
        "packets,zstd,lz4,gzip",
        "--out",
        s(dir.path()),
        "--name",
        "p",
    ]);
    assert!(o.status.success(), "{}", stderr(&o));
    for f in ["packets", "zstd", "lz4", "gzip"] {
        let bin = dir.path().join(format!("p.{f}.bin"));
        let toml = std::fs::read_to_string(dir.path().join(format!("p.{f}.toml"))).unwrap();
        let d = Descriptor::parse(&toml).unwrap();
        let p = d.packets.as_ref().unwrap();
        assert_eq!(format!("{:?}", p.compression).to_lowercase(), if f == "packets" { "none" } else { f });
        let names: Vec<_> = d.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["signal_0", "signal_1", "packet"]);
        assert!(std::fs::metadata(&bin).unwrap().len() > 0, "{f}");
    }
    // uncompressed: 3 packets (10, 10, 5 records), each 16 header + payload + 4 CRC, sync EB90, length at 2
    let b = std::fs::read(dir.path().join("p.packets.bin")).unwrap();
    assert_eq!(b.len(), 3 * (16 + 4) + 25 * 8);
    assert_eq!(&b[..2], &[0xEB, 0x90]);
    assert_eq!(u32::from_le_bytes(b[2..6].try_into().unwrap()), 80);
    let second = 16 + 80 + 4;
    assert_eq!(u64::from_le_bytes(b[second + 8..second + 16].try_into().unwrap()), 1);
    let third = 2 * second;
    assert_eq!(u32::from_le_bytes(b[third + 2..third + 6].try_into().unwrap()), 40);
    assert_eq!(u64::from_le_bytes(b[third + 8..third + 16].try_into().unwrap()), 2);
}

#[test]
fn descriptor_out_alone_writes_the_sender_descriptor_and_no_recording() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("d.toml");
    let o = run_gen(&["--descriptor-out", s(&path), "--channels", "2", "--rate", "250", "--out", s(dir.path())]);
    assert!(o.status.success(), "{}", stderr(&o));
    let d = Descriptor::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(d.sequence.as_deref(), Some("seq"));
    assert_eq!(d.fields.len(), 3);
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

#[test]
fn append_writes_a_header_then_every_row_at_the_rate_with_complete_lines() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("log.csv");
    let o = run_gen(&["--append", s(&path), "--channels", "2", "--rate", "100", "--seconds", "0.3"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let report = json(&o);
    assert_eq!(report["rows"], 30);
    assert_eq!(report["parts"], serde_json::json!([30]));
    let text = std::fs::read_to_string(&path).unwrap();
    assert!(text.ends_with('\n'));
    let lines: Vec<_> = text.lines().collect();
    assert_eq!(lines[0], "time_s,signal_0 [V],signal_1 [V]");
    assert_eq!(lines.len(), 31);
    for (i, l) in lines[1..].iter().enumerate() {
        let c: Vec<_> = l.split(',').collect();
        assert_eq!(c.len(), 3, "{l}");
        assert_eq!(c[0], format!("0.{:06}", i * 10_000), "{l}");
    }
}

#[test]
fn append_with_rotate_at_starts_the_file_again_from_row_zero_and_reports_both_parts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("log.csv");
    let o = run_gen(&["--append", s(&path), "--rate", "200", "--seconds", "0.6", "--rotate-at", "0.2"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let report = json(&o);
    let parts: Vec<u64> = report["parts"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
    assert_eq!(parts.len(), 2, "{report}");
    assert_eq!(parts[0] + parts[1], 120);
    assert!(parts[0] > 0 && parts[1] > 0, "{parts:?}");
    let text = std::fs::read_to_string(&path).unwrap();
    let lines: Vec<_> = text.lines().collect();
    // the file holds only the second part: a header and rows from 0.000000
    assert_eq!(lines.len() as u64, 1 + parts[1]);
    assert_eq!(lines[0], "time_s,signal_0 [V]");
    assert!(lines[1].starts_with("0.000000,"), "{}", lines[1]);
}

#[test]
fn rotate_at_needs_append_and_append_conflicts_with_send() {
    let o = run_gen(&["--rotate-at", "1"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("--append"), "{}", stderr(&o));
    let o = run_gen(&["--append", "x.csv", "--send", "udp://127.0.0.1:9"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("cannot be used with"), "{}", stderr(&o));
}

/// A `.tlm` as the app records an --append file tailed: time (ns) and f64 values, one record per CSV row.
fn tailed_tlm(csv: &Path, out: &Path, corrupt_row: Option<usize>) {
    let mut d = Descriptor::parse(&std::fs::read_to_string(csv.with_extension("toml")).unwrap()).unwrap();
    let text = std::fs::read_to_string(csv).unwrap();
    let channels = text.lines().next().unwrap().split(',').count() - 1;
    d.sequence = None;
    d.fields.truncate(channels + 1);
    for (k, f) in d.fields.iter_mut().enumerate() {
        f.dtype = if k == 0 { DType::I64 } else { DType::F64 };
        f.offset = 8 * k as u64;
        if k == 0 {
            f.name = "time".into();
        }
    }
    d.record_size = 8 * (channels as u64 + 1);
    d.time = TimeSpec::Field { field: "time".into(), unit: TimeUnit::Ns, t0_ns: 0, channel: false };
    let mut bytes = Vec::new();
    reference::write_header(&mut bytes, &d).unwrap();
    for (n, l) in text.lines().skip(1).enumerate() {
        let mut c = l.split(',');
        let t: i64 = c.next().unwrap().replace('.', "").parse::<i64>().unwrap() * 1000;
        bytes.extend_from_slice(&t.to_le_bytes());
        for v in c {
            let mut x: f64 = v.parse().unwrap();
            if corrupt_row == Some(n) {
                x += 1.0;
            }
            bytes.extend_from_slice(&x.to_le_bytes());
        }
    }
    std::fs::write(out, bytes).unwrap();
}

#[test]
fn verify_accepts_a_tailed_recording_of_an_append_file_and_names_the_first_wrong_row() {
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("log.csv");
    let (tlm, bad) = (dir.path().join("t.tlm"), dir.path().join("bad.tlm"));
    let o = run_gen(&[
        "--append",
        s(&csv),
        "--channels",
        "2",
        "--rate",
        "100",
        "--seconds",
        "0.2",
        "--descriptor-out",
        s(&csv.with_extension("toml")),
    ]);
    assert!(o.status.success(), "{}", stderr(&o));
    tailed_tlm(&csv, &tlm, None);
    tailed_tlm(&csv, &bad, Some(7));

    let o = run_gen(&["--verify", s(&tlm), "--rate", "100", "--expect", "20"]);
    assert_eq!(o.status.code(), Some(0), "{}{}", stdout(&o), stderr(&o));
    let r = json(&o);
    assert_eq!(
        (r["records"].clone(), r["ok"].clone(), r["first_mismatch"].clone()),
        (20.into(), true.into(), serde_json::Value::Null)
    );

    let o = run_gen(&["--verify", s(&bad), "--rate", "100"]);
    assert_eq!(o.status.code(), Some(1));
    let r = json(&o);
    assert_eq!((r["first_mismatch"].clone(), r["ok"].clone()), (7.into(), false.into()));

    let o = run_gen(&["--verify", s(&tlm), "--rate", "100", "--expect", "21"]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(json(&o)["expected"], 21);
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

/// A `.tlm` of the sender's records (as a receiver would record them).
fn sender_tlm(dir: &Path, name: &str, channels: &str, rate: &str, records: &[u8]) -> std::path::PathBuf {
    let toml = dir.join(format!("{name}.toml"));
    let o = run_gen(&["--descriptor-out", s(&toml), "--channels", channels, "--rate", rate]);
    assert!(o.status.success(), "{}", stderr(&o));
    let d = Descriptor::parse(&std::fs::read_to_string(&toml).unwrap()).unwrap();
    let mut bytes = Vec::new();
    reference::write_header(&mut bytes, &d).unwrap();
    bytes.extend_from_slice(records);
    let path = dir.join(format!("{name}.tlm"));
    std::fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn send_over_udp_streams_numbered_records_that_verify_accepts_and_a_changed_byte_fails() {
    let dir = tempfile::tempdir().unwrap();
    let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
    sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let addr = format!("udp://{}", sock.local_addr().unwrap());
    let child = Command::new(env!("CARGO_BIN_EXE_tlmbench-gen"))
        .args(["--send", &addr, "--channels", "2", "--rate", "1000", "--seconds", "0.2"])
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut got = Vec::new();
    let mut buf = vec![0u8; 65536];
    while got.len() < 200 * 16 {
        let n = sock.recv(&mut buf).unwrap();
        assert_eq!(n % 16, 0);
        got.extend_from_slice(&buf[..n]);
    }
    let out = child.wait_with_output().unwrap();
    let report = json(&out);
    assert_eq!(report["sent"], 200);
    assert!(report["records_per_s"].as_f64().unwrap() > 0.0);
    assert!(report["behind_max_s"].is_number() && report["kept_pace"].is_boolean());
    for (i, r) in got.chunks(16).enumerate() {
        assert_eq!(u64::from_le_bytes(r[..8].try_into().unwrap()), i as u64);
    }

    let tlm = sender_tlm(dir.path(), "ok", "2", "1000", &got);
    let o = run_gen(&["--verify", s(&tlm), "--rate", "1000", "--expect", "200"]);
    assert_eq!(o.status.code(), Some(0), "{}{}", stdout(&o), stderr(&o));
    assert_eq!(json(&o)["records"], 200);

    let mut bad = got.clone();
    bad[16 * 3 + 9] ^= 0x40;
    let tlm = sender_tlm(dir.path(), "bad", "2", "1000", &bad);
    let o = run_gen(&["--verify", s(&tlm), "--rate", "1000"]);
    assert_eq!(o.status.code(), Some(1));
    assert_eq!(json(&o)["first_mismatch"], 3);

    let tlm = sender_tlm(dir.path(), "short", "2", "1000", &got[..16 * 10]);
    let o = run_gen(&["--verify", s(&tlm), "--rate", "1000", "--expect", "200"]);
    assert_eq!(o.status.code(), Some(1));
    let r = json(&o);
    assert_eq!((r["records"].clone(), r["first_mismatch"].clone()), (10.into(), serde_json::Value::Null));
}

#[test]
fn send_over_tcp_waits_for_a_client_then_streams_every_record() {
    let port = free_port();
    let addr = format!("tcp://127.0.0.1:{port}");
    let child = Command::new(env!("CARGO_BIN_EXE_tlmbench-gen"))
        .args(["--send", &addr, "--channels", "1", "--rate", "500", "--seconds", "0.2"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let mut stream = None;
    for _ in 0..200 {
        if let Ok(c) = TcpStream::connect(("127.0.0.1", port)) {
            stream = Some(c);
            break;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let mut got = Vec::new();
    stream.expect("the sender listens").read_to_end(&mut got).unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(json(&out)["sent"], 100);
    assert_eq!(got.len(), 100 * 12);
    for (i, r) in got.chunks(12).enumerate() {
        assert_eq!(u64::from_le_bytes(r[..8].try_into().unwrap()), i as u64);
    }
}

#[test]
fn send_refuses_a_file_endpoint_and_says_to_use_append() {
    let o = run_gen(&["--send", "file:///tmp/x", "--seconds", "0.1"]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("--send takes tcp:// or udp://"), "{}", stderr(&o));
}

#[test]
fn a_send_endpoint_that_is_not_a_url_is_refused_by_the_parser() {
    let o = run_gen(&["--send", "carrier-pigeon"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("expected tcp://host:port"), "{}", stderr(&o));
}

#[test]
fn verify_of_a_missing_file_or_a_file_that_is_no_recording_fails_with_a_message() {
    let dir = tempfile::tempdir().unwrap();
    let o = run_gen(&["--verify", s(&dir.path().join("nope.tlm"))]);
    assert_eq!(o.status.code(), Some(1));
    // not found, as every system names it (gen prints the error's debug form, `Os { code: 2, kind: NotFound, .. }`, and
    // the system's words differ: "No such file", "cannot find the file")
    assert!(stderr(&o).contains("NotFound"), "{}", stderr(&o));
    let junk = dir.path().join("junk.tlm");
    std::fs::write(&junk, b"just some text, not a recording at all").unwrap();
    let o = run_gen(&["--verify", s(&junk)]);
    assert_eq!(o.status.code(), Some(1));
    assert!(stderr(&o).contains("not a tlmbench reference file"), "{}", stderr(&o));
}

#[test]
fn verify_of_a_plain_tlm_that_is_not_a_sender_recording_is_refused() {
    // a --tlm with a rate time base but a single field per channel: it has records, none of them the sender's
    let dir = tempfile::tempdir().unwrap();
    let o = run_gen(&["--samples", "10", "--rate", "100", "--format", "tlm", "--out", s(dir.path()), "--name", "g"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let o = run_gen(&["--verify", s(&dir.path().join("g.tlm")), "--rate", "100"]);
    assert_eq!(o.status.code(), Some(1), "{}", stdout(&o));
    assert_eq!(json(&o)["ok"], false);
}

#[test]
fn zero_channels_or_a_zero_rate_exit_2_with_a_message() {
    let dir = tempfile::tempdir().unwrap();
    for args in [["--channels", "0"], ["--rate", "0"]] {
        let o = run_gen(&[args[0], args[1], "--samples", "1", "--out", s(dir.path())]);
        assert_eq!(o.status.code(), Some(2), "{args:?}");
        assert!(stderr(&o).contains("--channels and --rate must be at least 1"), "{}", stderr(&o));
    }
}

#[test]
fn a_start_that_is_not_a_time_exits_2_and_quotes_it() {
    let dir = tempfile::tempdir().unwrap();
    let o = run_gen(&["--samples", "1", "--start", "tomorrow", "--out", s(dir.path())]);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("--start \"tomorrow\" is not an ISO 8601 time"), "{}", stderr(&o));
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
fn bad_counts_and_conflicting_options_are_usage_errors() {
    let o = run_gen(&["--samples", "lots"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("\"lots\""), "{}", stderr(&o));
    let o = run_gen(&["--samples", "5", "--size", "5"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("cannot be used with"), "{}", stderr(&o));
    let o = run_gen(&["--format", "tiff"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("invalid value"), "{}", stderr(&o));
    let o = run_gen(&["--expect", "3"]);
    assert_eq!(o.status.code(), Some(2));
    assert!(stderr(&o).contains("--verify"), "{}", stderr(&o));
}

#[test]
fn help_lists_the_options_the_gates_use() {
    let o = run_gen(&["--help"]);
    assert!(o.status.success());
    let h = stdout(&o);
    for flag in [
        "--samples",
        "--size",
        "--channels",
        "--rate",
        "--format",
        "--out",
        "--send",
        "--append",
        "--verify",
        "--descriptor-out",
    ] {
        assert!(h.contains(flag), "{flag} missing");
    }
}

/// `--stress all` at the small preset: every file opens through the real readers (the folder's descriptors found by
/// name), with the rows `expected.json` lists, the power cycles flagged as time going backwards, the damaged packets'
/// records left out and the Parquet file with no footer refused.
#[test]
fn stress_files_open_with_the_rows_and_trouble_expected_json_says() {
    use tlmbench_core::TimeSource;
    use tlmbench_decode::{OpenOptions, open_all};

    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("stress");
    let o = run_gen(&["--stress", "all", "--out", s(&out)]);
    assert!(o.status.success(), "{}", stderr(&o));
    let expected: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.join("expected.json")).unwrap()).unwrap();
    assert_eq!(expected["preset"], "small");
    let opts = OpenOptions { cache_dir: Some(dir.path().join("cache")), ..Default::default() };
    let files = expected["files"].as_array().unwrap();
    assert_eq!(files.len(), 21, "{files:?}");
    for f in files {
        let name = f["file"].as_str().unwrap();
        let path = out.join(name);
        assert_eq!(std::fs::metadata(&path).unwrap().len(), f["bytes"].as_u64().unwrap(), "{name}");
        if name.ends_with("no-footer.parquet") {
            let e = open_all(&path, &opts).err().unwrap_or_else(|| panic!("{name} opened"));
            assert!(e.to_string().contains("no-footer.parquet"), "{e}");
            continue;
        }
        let recs = open_all(&path, &opts).unwrap_or_else(|e| panic!("{name}: {e}"));
        let samples = |part: Option<&str>| {
            let r = recs.iter().find(|r| r.info().part.as_deref() == part).unwrap_or_else(|| panic!("{name} {part:?}"));
            r.info().samples as u64
        };
        let notes = recs.iter().flat_map(|r| r.info().notes.clone()).collect::<Vec<_>>().join("\n");
        if let Some(types) = f["types"].as_object() {
            assert_eq!(recs.len(), types.len(), "{name}");
            for (t, v) in types {
                assert_eq!(samples(Some(t)), v["rows"].as_u64().unwrap(), "{name} · {t}");
            }
        } else if name.ends_with("damaged.zstd.bin") {
            let lost = f["rows_in_damaged_packets"].as_u64().unwrap();
            assert!(lost > 0);
            assert_eq!(samples(None), f["rows"].as_u64().unwrap() - lost, "{name}");
        } else if name.ends_with("messy.csv") {
            // rows whose time doesn't parse (text, the header again) and blank lines aren't samples
            let b = &f["broken"];
            let gone =
                ["time_unparsable", "header_again", "blank_line"].iter().map(|k| b[k].as_u64().unwrap()).sum::<u64>();
            assert_eq!(samples(None), f["rows"].as_u64().unwrap() - gone, "{name}");
            let back = b["time_backwards"].as_u64().unwrap();
            assert!(notes.contains(&format!("Time goes backwards in {back} rows")), "{name}: {notes}");
        } else {
            assert_eq!(samples(None), f["rows"].as_u64().unwrap(), "{name}");
        }
        // power cycles: each restart is flagged once, and the boots are placed one after another, not stacked
        if let Some(n) = f["time_restarts"].as_u64() {
            assert!(n > 0 && notes.contains(&format!("Time goes backwards in {n} ")), "{name}: {notes}");
            let i = recs[0].info();
            let span = (i.t_last.unwrap() - i.t_first.unwrap()) as f64;
            if name.contains("uptime") {
                // 100 Hz, each boot one interval after the one before: the rows' own span
                assert!((span - (i.samples - 1) as f64 * 1e7).abs() < 1e7 * n as f64, "{name}: {span}");
            }
            let t = |k: usize| recs[0].time_at(k);
            assert!((1..i.samples).step_by(97).all(|k| t(k) > t(k - 1)), "{name}: times rise");
        }
        if f["resets_read_as_backwards"].as_u64().is_some_and(|n| n > 0) {
            let n = f["resets_read_as_backwards"].as_u64().unwrap();
            assert!(notes.contains(&format!("Time goes backwards in {n} ")), "{name}: {notes}");
        }
        // what was left out is said: damaged packets, rows whose time doesn't parse, cells that aren't numbers
        if name.ends_with("damaged.zstd.bin") {
            assert!(notes.contains("packets were damaged (a bad checksum"), "{name}: {notes}");
        }
        if name.ends_with("messy.csv") {
            let b = &f["broken"];
            // blank lines aren't rows; the ones whose time doesn't parse are counted
            let left = b["time_unparsable"].as_u64().unwrap() + b["header_again"].as_u64().unwrap();
            assert!(notes.contains(&format!("{left} rows were left out")), "{name}: {notes}");
            // one `#VALUE!` no longer makes a column of numbers text
            let names: Vec<&str> = recs[0].info().channels.iter().map(|c| c.name.as_str()).collect();
            assert!(names.contains(&"Current") && names.contains(&"Current (2)"), "{names:?}");
            assert!(notes.contains("Column \"Current\": ") && notes.contains("#VALUE!"), "{notes}");
            assert!(recs[0].info().skipped.is_empty(), "{:?}", recs[0].info().skipped);
        }
        if name.starts_with("no-time/") {
            assert_eq!(recs[0].info().time, TimeSource::Index, "{name}");
        }
    }
}

/// A live recording is kept raw: a tailed log's bytes, or the frames with their descriptor's copy beside them.
#[test]
fn verify_reads_a_raw_live_recording_as_it_was_received() {
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("log.csv");
    let args = ["--append", s(&log), "--channels", "2", "--rate", "500", "--seconds", "0.2"];
    assert!(run_gen(&args).status.success());
    let verify = |p: &Path, expect: &str| run_gen(&["--verify", s(p), "--rate", "500", "--expect", expect]);
    let o = verify(&log, "100");
    assert_eq!((o.status.code(), json(&o)["records"].clone()), (Some(0), 100.into()));
    // cut in the middle of a row, as a recording stopped there is: the whole rows count
    let text = std::fs::read(&log).unwrap();
    let cut = dir.path().join("cut.csv");
    std::fs::write(&cut, &text[..text.len() - 3]).unwrap();
    assert_eq!(json(&verify(&cut, "99"))["ok"], true);
    assert_eq!(verify(&cut, "100").status.code(), Some(1), "one is missing");
    // a changed row is named
    let bad = dir.path().join("bad.csv");
    let mut lines: Vec<String> = String::from_utf8(text).unwrap().lines().map(String::from).collect();
    lines[8].push('9');
    std::fs::write(&bad, lines.join("\n") + "\n").unwrap();
    assert_eq!(json(&verify(&bad, "100"))["first_mismatch"], 7);

    // frames: the records alone, and `.tlmbench/decoders/<name>.toml` says how to read them
    let sock = UdpSocket::bind("127.0.0.1:0").unwrap();
    sock.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let (addr, stamp) = (format!("udp://{}", sock.local_addr().unwrap()), dir.path().join("stamp.json"));
    let args = ["--send", &addr, "--channels", "1", "--rate", "500", "--seconds", "0.1", "--start-stamp", s(&stamp)];
    let child = Command::new(env!("CARGO_BIN_EXE_tlmbench-gen")).args(args).stdout(std::process::Stdio::null()).spawn();
    let (mut got, mut buf) = (Vec::new(), vec![0u8; 65536]);
    while got.len() < 50 * 12 {
        let n = sock.recv(&mut buf).unwrap();
        got.extend_from_slice(&buf[..n]);
    }
    assert!(child.unwrap().wait().unwrap().success());
    // the stamp is the system clock's time at the start, for the receiver's latency
    let at: serde_json::Value = serde_json::from_slice(&std::fs::read(&stamp).unwrap()).unwrap();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs_f64() * 1e3;
    assert!((0.0..60_000.0).contains(&(now - at["start_unix_ms"].as_f64().unwrap())), "{at}");
    let raw = dir.path().join("source-1.bin");
    std::fs::write(&raw, &got).unwrap();
    let o = verify(&raw, "50");
    assert!(stderr(&o).contains("no descriptor copy at"), "{}", stderr(&o));
    let decoders = dir.path().join(".tlmbench/decoders");
    std::fs::create_dir_all(&decoders).unwrap();
    let toml = decoders.join("source-1.toml");
    assert!(run_gen(&["--descriptor-out", s(&toml), "--channels", "1", "--rate", "500"]).status.success());
    let o = verify(&raw, "50");
    assert_eq!(o.status.code(), Some(0), "{}{}", stdout(&o), stderr(&o));
}
