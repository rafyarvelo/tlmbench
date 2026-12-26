//! What depends on where the command runs: a terminal (its progress), the environment's variables, output that can't be
//! written, a build that is killed, a process put to sleep. Linux only: `script` gives a command a terminal, `/dev/full`
//! is a disk that is always full.
#![cfg(target_os = "linux")]

use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_tlmbench");
const BOX: &str = "schema = 1\nrecord_size = 4\ntime = { source = \"rate\", rate_hz = 1000.0 }\nfields = [{ name = \"n\", type = \"u32\", offset = 0 }]\n";

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// The command on a terminal of its own; what the terminal showed.
fn on_a_terminal(args: &[&str]) -> String {
    let line = std::iter::once(BIN).chain(args.iter().copied()).map(|a| format!("'{a}'")).collect::<Vec<_>>().join(" ");
    let o = Command::new("script").args(["-qec", &line, "/dev/null"]).stdin(Stdio::null()).output().unwrap();
    assert!(o.status.success(), "{}{}", text(&o.stdout), text(&o.stderr));
    text(&o.stdout)
}

fn csv(dir: &Path, name: &str) -> std::path::PathBuf {
    let p = dir.join(name);
    let rows: String = (0..2000).map(|i| format!("{},{}\n", i as f64 / 100.0, i % 7)).collect();
    std::fs::write(&p, format!("time,v\n{rows}")).unwrap();
    p
}

/// Fixed-width frames of a counter, with their descriptor beside them.
fn counter(dir: &Path, n: u32) -> std::path::PathBuf {
    let p = dir.join("counter.bin");
    std::fs::write(&p, (0..n).flat_map(|i| i.to_le_bytes()).collect::<Vec<u8>>()).unwrap();
    std::fs::write(dir.join("counter.toml"), BOX).unwrap();
    p
}

#[test]
fn progress_shows_on_a_terminal_and_only_there() {
    let dir = tempfile::tempdir().unwrap();
    let file = csv(dir.path(), "run.csv");
    let folder = dir.path().join("many");
    std::fs::create_dir_all(&folder).unwrap();
    let many: Vec<_> = (0..3).map(|k| csv(&folder, &format!("r{k}.csv"))).collect();
    let cache = |n: &str| dir.path().join(n).display().to_string();
    let shown = on_a_terminal(&["cache", "build", s(&file), "--cache", &cache("a")]);
    assert!(shown.contains("run.csv: 100%"), "{shown:?}");
    let stats = ["stats", s(&many[0]), s(&many[1]), s(&many[2]), "--cache"];
    let shown = on_a_terminal(&[&stats[..], &[&cache("a")]].concat());
    assert!(shown.contains(" of 3 files"), "{shown:?}");

    let piped = |args: &[&str]| Command::new(BIN).args(args).output().unwrap();
    let o = piped(&["cache", "build", s(&file), "--cache", &cache("b")]);
    assert!(o.status.success() && !text(&o.stderr).contains('%'), "a log gets no progress: {}", text(&o.stderr));
    let o = piped(&[&stats[..], &[&cache("b")]].concat());
    assert!(o.status.success() && !text(&o.stderr).contains(" of 3 files"), "{}", text(&o.stderr));
}

#[test]
fn a_recording_counts_on_a_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let desc = dir.path().join("box.toml");
    std::fs::write(&desc, BOX).unwrap();
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("tcp://{}", l.local_addr().unwrap());
    let device = std::thread::spawn(move || {
        let mut s = l.accept().unwrap().0;
        let sent: Vec<u8> = (0..500u32).flat_map(|i| i.to_le_bytes()).collect();
        s.write_all(&sent).unwrap();
        // still connected when the count is drawn, once a second
        std::thread::sleep(Duration::from_millis(1500));
    });
    let out = dir.path().join("sessions");
    let shown = on_a_terminal(&["record", &url, "--descriptor", s(&desc), "--out", s(&out)]);
    device.join().unwrap();
    assert!(shown.contains("\r500 records, 0 dropped, 0 missing"), "{shown:?}");
    assert!(shown.contains("500 records in "), "and the summary after it: {shown:?}");
}

#[test]
fn the_environment_says_where_the_cache_and_the_recordings_are() {
    let dir = tempfile::tempdir().unwrap();
    let home = dir.path().join("home");
    let file = csv(dir.path(), "run.csv");
    let run = |vars: &[(&str, &Path)], args: &[&str]| {
        let mut c = Command::new(BIN);
        c.args(args).env_remove("TLMBENCH_CACHE").env_remove("TLMBENCH_RECORDINGS");
        c.env("HOME", &home).env("XDG_CACHE_HOME", home.join("cache")).env("XDG_DATA_HOME", home.join("data"));
        let o = c.envs(vars.iter().map(|v| (v.0, v.1))).output().unwrap();
        assert!(o.status.success(), "{}", text(&o.stderr));
        text(&o.stdout)
    };
    let mine = dir.path().join("mine");
    run(&[("TLMBENCH_CACHE", &mine)], &["cache", "build", s(&file)]);
    assert!(mine.join("csv").is_dir() && !home.exists(), "only where the variable says");
    run(&[], &["cache", "build", s(&file)]);
    assert!(home.join("cache").is_dir(), "without it, the system's cache folder");

    let url = format!("replay://{}?speed=1000", file.display());
    let sessions = dir.path().join("sessions");
    let o = run(&[("TLMBENCH_RECORDINGS", &sessions), ("TLMBENCH_CACHE", &mine)], &["record", &url]);
    assert!(o.starts_with(s(&sessions)), "{o}");
    let empty = Path::new("");
    let o = run(&[("TLMBENCH_RECORDINGS", empty), ("TLMBENCH_CACHE", &mine)], &["record", &url]);
    assert!(o.starts_with(s(&home.join("data/TelemetryBench/Recordings"))), "{o}");
}

#[test]
fn output_that_cannot_be_written_fails_the_command_with_the_reason() {
    let dir = tempfile::tempdir().unwrap();
    let file = csv(dir.path(), "run.csv");
    let cache = dir.path().join("cache");
    for args in [
        &["info", s(&file)][..],
        &["info", s(&file), "--json"],
        &["inspect", s(&file)],
        &["stats", s(&file)],
        &["query", "stats", s(&file)],
        &["query", "rows", s(&file)],
        &["query", "view", s(&file)],
        &["query", "values", s(&file), "--at", "1"],
        &["derive", s(&file), "--expr", "v * 2"],
    ] {
        let full = std::fs::File::options().write(true).open("/dev/full").unwrap();
        let o = Command::new(BIN).args(args).args(["--cache", s(&cache)]).stdout(full).output().unwrap();
        assert_eq!(o.status.code(), Some(2), "{args:?}: {}", text(&o.stderr));
        assert!(text(&o.stderr).starts_with("tlmbench: No space left on device"), "{args:?}: {}", text(&o.stderr));
    }
}

#[test]
fn a_build_that_was_killed_goes_on_where_it_was() {
    let dir = tempfile::tempdir().unwrap();
    // five blocks of about a million samples, each waited for
    let file = counter(dir.path(), 5 << 20);
    let (cache, desc) = (dir.path().join("cache"), dir.path().join("counter.toml"));
    let args = ["cache", "build", s(&file), "--descriptor", s(&desc), "--cache", s(&cache)];
    let mut slow =
        Command::new(BIN).args(args).env("TLMBENCH_SLOW_BUILD", "400").stdout(Stdio::null()).spawn().unwrap();
    let progress = || -> Option<serde_json::Value> {
        let pyr = std::fs::read_dir(cache.join("pyr/v3")).ok()?.flatten().map(|e| e.path().join("progress.json"));
        serde_json::from_slice(&std::fs::read(pyr.into_iter().find(|p| p.is_file())?).ok()?).ok()
    };
    let started = Instant::now();
    while progress().is_none_or(|p| p["blocks_done"].as_u64() < Some(2)) {
        assert!(started.elapsed() < Duration::from_secs(60) && slow.try_wait().unwrap().is_none(), "it is under way");
        std::thread::sleep(Duration::from_millis(5));
    }
    slow.kill().unwrap();
    slow.wait().unwrap();
    assert!(progress().is_some(), "half built");
    let o = Command::new(BIN).args(["cache", "list", "--cache", s(&cache)]).output().unwrap();
    assert!(text(&o.stdout).contains("(build not finished)"), "{}", text(&o.stdout));
    let o = Command::new(BIN).args(args).output().unwrap();
    assert!(o.status.success(), "{}", text(&o.stderr));
    let query = ["query", "stats", s(&file), "--descriptor", s(&desc), "--cache", s(&cache)];
    let o = Command::new(BIN).args(query).output().unwrap();
    let line = text(&o.stdout).lines().nth(1).unwrap().to_owned();
    let n = 5u64 << 20;
    assert!(line.starts_with(&format!("n,{n},0,0,{},", n - 1)), "every sample counted once: {line}");
    assert!(line.contains(&format!(",{},", (n - 1) as f64 / 2.0)), "{line}");
    let o = Command::new(BIN).args(["cache", "list", "--cache", s(&cache)]).output().unwrap();
    assert!(!text(&o.stdout).contains("not finished"), "{}", text(&o.stdout));
}

#[test]
fn a_recording_put_to_sleep_and_woken_goes_on() {
    let dir = tempfile::tempdir().unwrap();
    let desc = dir.path().join("box.toml");
    std::fs::write(&desc, BOX).unwrap();
    let port = std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let out = dir.path().join("sessions");
    let url = format!("udp://{port}");
    let child = Command::new(BIN)
        .args(["record", &url, "--descriptor", s(&desc), "--out", s(&out), "--idle-end", "1.5", "--json"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let device = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
    let signal = |s: &str| {
        assert!(Command::new("kill").args([s, &child.id().to_string()]).status().unwrap().success());
        std::thread::sleep(Duration::from_millis(30));
    };
    let size = || -> u64 {
        let session = std::fs::read_dir(&out).ok().and_then(|mut d| d.next()?.ok());
        session.and_then(|e| e.path().join("source-1.bin").metadata().ok()).map_or(0, |m| m.len())
    };
    let started = Instant::now();
    while size() == 0 {
        assert!(started.elapsed() < Duration::from_secs(20), "it listens");
        device.send_to(&0u32.to_le_bytes(), port).unwrap();
        std::thread::sleep(Duration::from_millis(20));
    }
    // a wait for the next datagram is cut short each time (Ctrl+Z, then fg)
    for _ in 0..5 {
        signal("-STOP");
        signal("-CONT");
    }
    let before = size();
    for i in 1..=100u32 {
        device.send_to(&i.to_le_bytes(), port).unwrap();
    }
    let o = child.wait_with_output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap_or_else(|e| panic!("{e}: {}", text(&o.stderr)));
    assert_eq!(v["health"]["error"], serde_json::json!(null));
    let kept = std::fs::read(v["file"].as_str().unwrap()).unwrap();
    assert_eq!(kept[before as usize..], (1..=100u32).flat_map(|i| i.to_le_bytes()).collect::<Vec<u8>>());
}
