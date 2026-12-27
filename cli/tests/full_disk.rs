//! The command line on a disk that fills up (Linux: see `disk`): a script hears of it (exit code 2 or 3, and why on
//! stderr), what was there before stays, and nothing half-made is left.
#![cfg(target_os = "linux")]

#[path = "../../crates/decode/tests/disk/mod.rs"]
mod disk;

use std::path::Path;
use std::process::{Command, Output, Stdio};

use disk::{FULL, ignoring_the_signal, room_of};

/// `tlmbench` where no file can grow past `room` bytes.
fn run(room: Option<u64>, args: &[&str]) -> Output {
    let mut c = Command::new("prlimit");
    c.arg(format!("--fsize={}:", room.map_or("unlimited".into(), |b| b.to_string())));
    let inner = ignoring_the_signal(env!("CARGO_BIN_EXE_tlmbench"));
    c.arg(inner.get_program()).args(inner.get_args()).args(args).output().unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<_> =
        std::fs::read_dir(dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

#[test]
fn an_export_or_a_report_that_does_not_fit_leaves_the_file_before_it() {
    let dir = tempfile::tempdir().unwrap();
    let (cache, out) = (dir.path().join("cache"), dir.path().join("out"));
    std::fs::create_dir_all(&out).unwrap();
    let csv = dir.path().join("run.csv");
    let rows: String = (0..3000).map(|i| format!("{},{}\n", i as f64 / 100.0, i % 50)).collect();
    std::fs::write(&csv, format!("time,volts\n{rows}")).unwrap();
    let o = run(None, &["info", s(&csv), "--cache", s(&cache)]);
    assert!(o.status.success(), "{}", stderr(&o));

    for format in ["csv", "parquet", "arrow", "hdf5", "mat"] {
        let args = ["convert", s(&csv), "--to", format, "--out", s(&out), "--cache", s(&cache)];
        assert!(run(None, &args).status.success(), "{format}");
        let made = names(&out);
        let file = out.join(made.iter().find(|n| !n.ends_with(".channels.csv")).unwrap_or(&made[0]));
        std::fs::write(&file, "the one before").unwrap();
        let o = run(Some(2000), &args);
        assert_eq!(o.status.code(), Some(2), "{format}: {}", stderr(&o));
        assert!(
            stderr(&o).contains(if matches!(format, "hdf5" | "mat") { "HDF5" } else { FULL }),
            "{format}: {}",
            stderr(&o)
        );
        assert_eq!(std::fs::read(&file).unwrap(), b"the one before", "{format}");
        assert_eq!(names(&out), made, "{format}: nothing half-made");
        std::fs::remove_dir_all(&out).unwrap();
        std::fs::create_dir_all(&out).unwrap();
    }

    // a check run's results, which another program reads: the old ones, not half of the new
    let sets = dir.path().join(".tlmbench/checks");
    std::fs::create_dir_all(&sets).unwrap();
    std::fs::write(
        sets.join("limits.toml"),
        "schema = 1\nname = \"Limits\"\nruns_on_any_file = true\n\n[[check]]\nname = \"Volts\"\nexpect = \"volts < 60\"\n",
    )
    .unwrap();
    let all = ["junit", "csv", "json", "html", "pdf"];
    for r in all {
        let args = ["check", s(&csv), "--set", "Limits", "--report", r, "--out", s(&out), "--cache", s(&cache)];
        let first = run(None, &args);
        assert!(first.status.success(), "{r}: {}", stderr(&first));
        let made = names(&out);
        let before = std::fs::read(out.join(&made[0])).unwrap();
        let o = run(Some(20), &args);
        assert_eq!(o.status.code(), Some(2), "{r}: {}", stderr(&o));
        assert!(stderr(&o).contains(FULL), "{r}: {}", stderr(&o));
        assert_eq!((names(&out), std::fs::read(out.join(&made[0])).unwrap()), (made, before), "{r}");
        std::fs::remove_dir_all(&out).unwrap();
        std::fs::create_dir_all(&out).unwrap();
    }
}

#[test]
fn a_recording_that_fills_the_disk_ends_with_the_reason_while_the_device_still_sends() {
    use std::io::Write;
    let dir = tempfile::tempdir().unwrap();
    let desc = dir.path().join("box.toml");
    std::fs::write(
        &desc,
        "schema = 1\nrecord_size = 4\ntime = { source = \"rate\", rate_hz = 1000.0 }\nfields = [{ name = \"n\", type = \"u32\", offset = 0 }]\n",
    )
    .unwrap();
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("tcp://{}", l.local_addr().unwrap());
    let sessions = dir.path().join("sessions");
    let child = ignoring_the_signal(env!("CARGO_BIN_EXE_tlmbench"))
        .args(["record", &url, "--descriptor", s(&desc), "--out", s(&sessions), "--json"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut device = l.accept().unwrap().0;
    let sent: Vec<u8> = (0..2000u32).flat_map(|i| i.to_le_bytes()).collect();
    room_of(child.id(), Some(5000));
    device.write_all(&sent).unwrap();
    // the device stays connected: the command ends by itself, not when the stream does
    let o = child.wait_with_output().unwrap();
    drop(device);
    assert_eq!(o.status.code(), Some(2), "{}", stderr(&o));
    assert!(stderr(&o).contains(FULL), "{}", stderr(&o));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    let kept = std::fs::read(v["file"].as_str().unwrap()).unwrap();
    assert_eq!(kept, sent[..5000], "all that fitted, as it came");
}
