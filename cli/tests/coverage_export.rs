//! `tlmbench export html` at its edges: shared views by name, several files and how they line up, slots in a
//! layout, packet files, refusals and the viewer folder (R6c.3).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn run(cache: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tlmbench"))
        .args(["export", "html", "--cache"])
        .arg(cache)
        .args(args)
        .output()
        .unwrap()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

fn manifest(out: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(out.join("export.json")).unwrap()).unwrap()
}

/// `name`: 30 rows of `volts`, one every 0.1 s from `start` s.
fn csv(path: &Path, start: f64) {
    let mut t = String::from("time,volts\n");
    for i in 0..30 {
        t.push_str(&format!("{:.1},{}\n", start + i as f64 * 0.1, i % 5));
    }
    std::fs::write(path, t).unwrap();
}

fn channel_names(m: &serde_json::Value, file: usize) -> Vec<String> {
    m["files"][file]["channels"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap().to_owned()).collect()
}

#[test]
fn a_shared_view_is_found_by_name_or_file_name_in_the_nearest_folder_and_a_missing_one_lists_the_others() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = dir.path().join("runs");
    std::fs::create_dir_all(f.join(".tlmbench/views")).unwrap();
    csv(&f.join("a.csv"), 0.0);
    std::fs::write(
        f.join(".tlmbench/views/first.json"),
        r#"{"schema":1,"name":"Overview","panes":[{"channels":["volts"],"view":"chart"}]}"#,
    )
    .unwrap();
    std::fs::write(f.join(".tlmbench/views/second.json"), r#"{"schema":1,"name":"Detail","panes":[]}"#).unwrap();
    std::fs::write(f.join(".tlmbench/views/notes.json"), "not json").unwrap();
    let a = f.join("a.csv");
    for (n, name) in [("by-name", "overview"), ("by-file", "FIRST")] {
        let out = dir.path().join(n);
        let o = run(cache.path(), &[s(&a), "--no-viewer", "--layout", name, "--out", s(&out)]);
        assert!(o.status.success(), "{name}: {}", stderr(&o));
        assert_eq!(manifest(&out)["layout"]["name"], "Overview", "{name}");
    }
    let o = run(cache.path(), &[s(&a), "--no-viewer", "--layout", "Missing", "--out", s(&dir.path().join("x"))]);
    assert_eq!(o.status.code(), Some(3));
    let e = stderr(&o);
    assert!(e.contains("no view called \"Missing\" (found: ") && e.contains("Detail") && e.contains("Overview"), "{e}");
    // a view file that isn't JSON
    let bad = dir.path().join("bad.json");
    std::fs::write(&bad, "{").unwrap();
    let o = run(cache.path(), &[s(&a), "--no-viewer", "--layout", s(&bad), "--out", s(&dir.path().join("x"))]);
    assert_eq!(o.status.code(), Some(3));
    assert!(stderr(&o).contains("doesn't read: "), "{}", stderr(&o));
}

#[test]
fn several_files_share_a_clock_or_start_together_unless_a_saved_alignment_says_otherwise() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = dir.path().join("runs");
    std::fs::create_dir_all(f.join(".tlmbench/timemaps")).unwrap();
    let (a, overlapping, later) = (f.join("a.csv"), f.join("b.csv"), f.join("c.csv"));
    csv(&a, 0.0);
    csv(&overlapping, 1.0);
    csv(&later, 100.0);
    let slot = |file: &Path, map: Option<&str>| -> serde_json::Value {
        let tm = f.join(".tlmbench/timemaps/a--b.toml");
        match map {
            Some(t) => std::fs::write(&tm, t).unwrap(),
            None => drop(std::fs::remove_file(&tm)),
        }
        let out = dir.path().join("out");
        let o = run(cache.path(), &[s(&a), s(file), "--no-viewer", "--out", s(&out)]);
        assert!(o.status.success(), "{}", stderr(&o));
        manifest(&out)["group"]["slots"][0].clone()
    };
    // the files' times overlap: one session, one clock
    let v = slot(&overlapping, None);
    assert_eq!(
        (v["file"].as_u64(), v["method"].as_str(), v["knots"].as_array().map(Vec::len)),
        (Some(1), Some("clock"), Some(0))
    );
    // separate runs line up at their starts
    let v = slot(&later, None);
    assert_eq!(v["method"], "starts");
    assert_eq!(v["knots"], serde_json::json!([["100000000000", "0"]]));
    // a saved alignment for the pair, found by the files' names, wins
    let map = "schema = 1\nprimary = \"a.csv\"\nfile = \"b.csv\"\nmethod = \"offset\"\nseconds = 2.5\nlocked = true\nknots = [[0, 2500000000]]\n";
    let v = slot(&overlapping, Some(map));
    assert_eq!(
        (v["method"].as_str(), v["seconds"].as_f64(), v["locked"].as_bool()),
        (Some("offset"), Some(2.5), Some(true))
    );
    assert_eq!(v["knots"], serde_json::json!([["0", "2500000000"]]));
    // a map for another pair of names is not this pair's
    let v = slot(&overlapping, Some(&map.replace("b.csv", "other.csv")));
    assert_eq!(v["method"], "clock");
}

#[test]
fn a_pane_channel_with_a_slot_number_belongs_to_that_files_channels() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (a, b) = (dir.path().join("a.csv"), dir.path().join("b.csv"));
    csv(&a, 0.0);
    std::fs::write(&b, "time,volts,amps\n0,1,2\n1,2,3\n2,3,4\n").unwrap();
    let view = dir.path().join("v.json");
    std::fs::write(&view, r#"{"schema":1,"name":"Both","panes":[{"channels":["volts","amps·2"],"view":"chart"},{"channels":["volts·1"],"view":"chart"}]}"#).unwrap();
    let out = dir.path().join("out");
    let o = run(cache.path(), &[s(&a), s(&b), "--no-viewer", "--layout", s(&view), "--out", s(&out)]);
    assert!(o.status.success(), "{}", stderr(&o));
    let m = manifest(&out);
    // slot 1 keeps volts (its own, and "volts·1" is a plain name); slot 2 only the amps the layout names
    assert_eq!(channel_names(&m, 0), ["volts"]);
    assert_eq!(channel_names(&m, 1), ["amps"]);
}

#[test]
fn a_full_export_a_missing_check_set_and_bad_options_are_told_apart() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = dir.path().join("a.csv");
    csv(&a, 0.0);
    let out = dir.path().join("out");
    let o = run(cache.path(), &[s(&a), "--no-viewer", "--mode", "full", "--out", s(&out), "--json"]);
    assert!(o.status.success(), "{}", stderr(&o));
    let v: serde_json::Value = serde_json::from_slice(&o.stdout).unwrap();
    assert_eq!(v["report"]["mode"], "full");
    let sets = dir.path().join(".tlmbench/checks");
    std::fs::create_dir_all(&sets).unwrap();
    std::fs::write(sets.join("one.toml"), "schema = 1\nname = \"One\"\nruns_on_any_file = true\n").unwrap();
    for (extra, why) in [
        (vec!["--checks", "Nope"], "no check set called \"Nope\" (found: "),
        (vec!["--detail", "sideways"], "--detail: "),
        (vec!["--budget", "lots"], "\"lots\" is not a size (250MB, 1GB or bytes)"),
        (vec!["--single-limit", "huge"], "is not a size"),
    ] {
        let mut args = vec![s(&a), "--no-viewer", "--out", s(&out)];
        args.extend(extra.iter().copied());
        let o = run(cache.path(), &args);
        assert_eq!(o.status.code(), Some(3), "{extra:?}: {}", stderr(&o));
        assert!(stderr(&o).contains(why), "{extra:?}: {}", stderr(&o));
    }
    let e = stderr(&run(cache.path(), &[s(&a), "--no-viewer", "--checks", "Nope", "--out", s(&out)]));
    assert!(e.contains("One"), "the sets found are named: {e}");
}

#[test]
fn a_viewer_folder_is_copied_whole_and_without_one_the_build_decides() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = dir.path().join("a.csv");
    csv(&a, 0.0);
    let viewer = dir.path().join("viewer");
    std::fs::create_dir_all(viewer.join("assets/deep")).unwrap();
    std::fs::write(viewer.join("index.html"), "<!doctype html>mine").unwrap();
    std::fs::write(viewer.join("assets/deep/app.js"), "1").unwrap();
    let out = dir.path().join("out");
    let o = run(cache.path(), &[s(&a), "--viewer", s(&viewer), "--out", s(&out)]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(std::fs::read_to_string(out.join("index.html")).unwrap(), "<!doctype html>mine");
    assert_eq!(std::fs::read_to_string(out.join("assets/deep/app.js")).unwrap(), "1");
    assert!(out.join("export.json").is_file());
    // the text report: the folder, the mode and the sizes, and each file's channels
    let text = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(
        text.starts_with(&format!("{} (", out.display())) && text.contains(" of ") && text.contains(" budget"),
        "{text}"
    );
    assert!(text.contains("  a.csv: 30 samples, ") && text.contains("    volts"), "{text}");
    // a folder with no index.html is no viewer: the built-in one, if this build has one
    let empty = dir.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    let out2 = dir.path().join("out2");
    let o = run(cache.path(), &[s(&a), "--viewer", s(&empty), "--out", s(&out2)]);
    if o.status.success() {
        assert!(out2.join("index.html").is_file());
    } else {
        assert_eq!(o.status.code(), Some(2));
        assert!(stderr(&o).contains("this build has no viewer"), "{}", stderr(&o));
    }
}

const PACKETS: &str = r#"
    schema = 1
    [packets]
    sync = "EB90"
    header_size = 8
    length = { offset = 2, type = "u16" }
    id = { offset = 4, type = "u8" }
    [[packet_types]]
    id = 1
    name = "gps"
    record_size = 4
    time = { source = "rate", rate_hz = 10.0 }
    fields = [ { name = "lat", type = "f32", offset = 8 } ]
    [[packet_types]]
    id = 2
    name = "imu"
    record_size = 4
    time = { source = "rate", rate_hz = 100.0 }
    fields = [ { name = "ax", type = "i16", offset = 8 } ]
"#;

#[test]
fn a_file_of_several_packet_types_must_be_told_which_one() {
    use tlmbench_decode::descriptor::Descriptor;
    use tlmbench_decode::packets::encode_packet;
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let d = Descriptor::parse(PACKETS).unwrap();
    let p = d.packets.as_ref().unwrap();
    let mut data = Vec::new();
    for i in 0..10u8 {
        for id in [1u8, 2] {
            let mut header = vec![0u8; 8];
            header[4] = id;
            data.extend(encode_packet(p, false, &header, &[i, 0, 0, 0]).unwrap());
        }
    }
    let (bin, toml): (PathBuf, PathBuf) = (dir.path().join("f.bin"), dir.path().join("f.toml"));
    std::fs::write(&bin, data).unwrap();
    std::fs::write(&toml, PACKETS).unwrap();
    let out = dir.path().join("out");
    let o = run(cache.path(), &[s(&bin), "--descriptor", s(&toml), "--no-viewer", "--out", s(&out)]);
    assert_eq!(o.status.code(), Some(3));
    assert!(stderr(&o).contains("holds 2 packet types: pick one with --type"), "{}", stderr(&o));
    let o = run(cache.path(), &[s(&bin), "--descriptor", s(&toml), "--type", "imu", "--no-viewer", "--out", s(&out)]);
    assert!(o.status.success(), "{}", stderr(&o));
    assert_eq!(manifest(&out)["files"][0]["samples"], 10);
}

#[test]
fn events_saved_in_the_app_cache_travel_with_the_file() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = dir.path().join("a.csv");
    csv(&a, 0.0);
    let store = tlmbench_store::Store::new(Some(cache.path()));
    let fingerprint = store.open(&a, None).unwrap().fingerprint().to_owned();
    tlmbench_store::events::save(
        store.root(),
        &fingerprint,
        tlmbench_store::events::Event {
            id: "e1".into(),
            name: "Brownout".into(),
            start: "500000000".into(),
            duration: "200000000".into(),
            category: String::new(),
            source: "user".into(),
            channels: vec!["volts".into()],
            by: None,
            note: Some("Battery sagged.\nSwap the pack.".into()),
        },
    )
    .unwrap();
    let out = dir.path().join("out");
    let o = run(cache.path(), &[s(&a), "--no-viewer", "--out", s(&out)]);
    assert!(o.status.success(), "{}", stderr(&o));
    let events = &manifest(&out)["events"][0]["events"];
    assert_eq!(events.as_array().unwrap().len(), 1, "{events}");
    assert_eq!((events[0]["name"].as_str(), events[0]["start"].as_str()), (Some("Brownout"), Some("500000000")));
    assert_eq!(events[0]["channels"], serde_json::json!(["volts"]));
    assert_eq!(events[0]["note"], "Battery sagged.\nSwap the pack.");
}
