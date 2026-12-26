//! The app on a disk that fills up (Linux: see `disk`): each command that writes says so, what was there stays as it was,
//! nothing half-written is left, the app goes on answering, and the same command works once there is room.

use std::collections::BTreeMap;
use std::io::Write;
use std::net::TcpListener;
use std::path::Path;

use serde_json::{Value, json};

use crate::daemon::{Daemon, channel, flight, ns};
use crate::disk::FULL;

/// The files under each of `dirs` with what they hold.
fn held(dirs: &[&Path]) -> BTreeMap<String, Vec<u8>> {
    let mut out = BTreeMap::new();
    let mut todo: Vec<_> = dirs.iter().map(|d| d.to_path_buf()).collect();
    while let Some(p) = todo.pop() {
        if p.is_dir() {
            todo.extend(std::fs::read_dir(&p).unwrap().flatten().map(|e| e.path()));
        } else if p.is_file() {
            out.insert(p.display().to_string(), std::fs::read(&p).unwrap());
        }
    }
    out
}

/// Asks each command on the full disk, which has to refuse it and leave every file in `dirs` as it is; then asks each
/// again with room.
fn refused_then_done(d: &mut Daemon, room: u64, dirs: &[&Path], asks: &[(&str, Value)]) {
    let before = held(dirs);
    for (cmd, args) in asks {
        d.room(Some(room));
        let e = d.refused(cmd, args.clone());
        assert!(e.contains(FULL), "{cmd} says what is wrong: {e}");
        d.room(None);
        let after = held(dirs);
        for (f, bytes) in &before {
            assert_eq!(after.get(f), Some(bytes), "{cmd}: {f} stays as it was");
        }
        let new: Vec<_> = after.keys().filter(|f| !before.contains_key(*f) && !f.ends_with(".tmp")).collect();
        assert!(new.is_empty(), "{cmd} left {new:?}");
    }
    for (cmd, args) in asks {
        d.ok(cmd, args.clone());
    }
}

#[test]
fn what_you_made_stays_when_saving_over_it_fails() {
    let mut d = Daemon::on_a_small_disk();
    let csv = d.write("flight.csv", flight());
    let folder = d.data();
    let recipe = |name: &str, expr: &str| json!({ "name": name, "expr": expr });
    let set = |name: &str| json!({ "schema": 1, "name": name, "check": [{ "name": "Low", "expect": "ramp < 900" }] });
    let event = |name: &str| json!({ "id": "e1", "name": name, "start": ns(2.0), "duration": "0" });
    let view =
        |name: &str| json!({ "folder": folder, "file": "one.tlmview.json", "view": { "name": name, "panes": [] } });
    d.ok("settings_save", json!({ "changes": "{\"theme\":\"dark\"}" }));
    d.ok("recipe_save", json!({ "recipe": recipe("Double", "ramp * 2") }));
    d.ok("check_set_save", json!({ "set": set("Limits") }));
    let o = d.open(&csv);
    let other = d.write("other.csv", flight().replace("ramp", "slope"));
    let b = d.open(&other);
    d.ok("event_save", json!({ "file": o["id"], "event": event("Launch") }));
    d.ok("share_view", view("Mine"));
    let own = json!({ "recordings": [{ "name": "flight.csv", "file": o["id"] }] });
    let scan = d.ok("config_scan", json!({ "folder": folder, "own": own }));
    let row = |r: &Value| format!("{}:{}", r["kind"].as_str().unwrap(), r["key"].as_str().unwrap());
    let all: Vec<String> = scan["rows"].as_array().unwrap().iter().map(row).collect();
    d.ok("config_share", json!({ "folder": folder, "own": own, "keys": all }));
    std::fs::create_dir_all(folder.join(".git")).unwrap();
    d.write(".gitignore", "target\n");
    let map = |s: f64| {
        json!({ "map": { "folder": folder, "primary": o["id"], "file": b["id"], "method": "manual", "seconds": s, "locked": true,
                         "knots": [["0", ns(s)], ["1000000000", ns(s + 1.0)]] } })
    };
    d.ok("timemap_save", map(5.0));
    let renamed = json!([{ "name": "flight-7.csv", "file": o["id"] }]);

    let cache = d.home().join("cache");
    let kept: Vec<_> = ["recipes", "checks", "events", "timemaps"].iter().map(|k| cache.join(k)).collect();
    let config = d.home().join("config");
    let mut dirs: Vec<&Path> = kept.iter().map(|p| p.as_path()).collect();
    dirs.extend([config.as_path(), folder.as_path()]);
    assert!(dirs.iter().all(|p| !held(&[p]).is_empty()), "each has something to lose");
    let asks = [
        ("settings_save", json!({ "changes": "{\"theme\":\"light\"}" })),
        // a new name: the old one goes only once the new one is there
        ("recipe_save", json!({ "recipe": recipe("Twice", "ramp + ramp"), "replacing": "Double" })),
        ("check_set_save", json!({ "set": set("Bounds"), "replacing": "Limits" })),
        ("event_save", json!({ "file": o["id"], "event": event("Lift-off") })),
        ("timemap_save", map(6.0)),
        // the folder your team shares, and its repository
        ("share_view", view("Better")),
        ("config_gitignore", json!({ "folder": folder, "lines": ["*.csv"] })),
        ("shared_renames_apply", json!({ "folder": folder, "recordings": renamed })),
    ];
    refused_then_done(&mut d, 10, &dirs, &asks);
    let names =
        |l: Value| l.as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(names(d.ok("recipes_list", json!({}))), ["Twice"]);
    assert!(d.ok("settings_get", json!({})).as_str().unwrap().contains("light"));
    assert_eq!(std::fs::read_to_string(folder.join(".gitignore")).unwrap(), "target\n*.csv\n");
    assert_eq!(names(d.ok("events_list", json!({ "file": o["id"] }))), ["Lift-off"]);
}

#[test]
fn an_export_that_does_not_fit_leaves_the_one_before() {
    let mut d = Daemon::on_a_small_disk();
    let csv = d.write("flight.csv", flight());
    let o = d.open(&csv);
    let out = d.dir.path().canonicalize().unwrap().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let ramp = channel(&o, "ramp");
    let mut asks = Vec::new();
    for (format, name) in
        [("csv", "a.csv"), ("parquet", "a.parquet"), ("arrow", "a.arrow"), ("hdf5", "a.h5"), ("mat", "a.mat")]
    {
        std::fs::write(out.join(name), "the one before").unwrap();
        let req = json!({ "file": o["id"], "format": format, "out": out.join(name), "channels": [ramp], "from": null, "until": null,
                          "layout": "wide", "time": "auto", "raw": false });
        asks.push(("export_data", json!({ "req": req })));
    }
    for (cmd, name, what) in
        [("save_file", "v.png", "bytes"), ("write_text_file", "r.csv", "text"), ("export_view", "v.json", "view")]
    {
        std::fs::write(out.join(name), "the one before").unwrap();
        let v = match what {
            "bytes" => json!(vec![7; 3000]),
            "text" => json!("a,b\n".repeat(1000)),
            _ => json!({ "name": "v".repeat(3000) }),
        };
        asks.push((cmd, json!({ "path": out.join(name), what: v })));
    }
    refused_then_done(&mut d, 1000, &[&out], &asks);
    let back = d.open(out.join("a.h5").to_str().unwrap());
    assert_eq!(back["info"]["samples"], 1000, "the export made once there was room");
}

#[test]
fn a_recording_whose_cache_does_not_fit_says_so_and_opens_once_there_is_room() {
    let mut d = Daemon::on_a_small_disk();
    // 40 channels of 1,000 samples: 8 kB each, and 17.6 kB of summaries in one file
    let names: Vec<String> = (1..40).map(|k| format!("c{k}")).collect();
    let rows: String = (0..1000).map(|i| format!("{},{i}{}\n", i as f64 / 100.0, ",1".repeat(39))).collect();
    let csv = d.write("wide.csv", format!("time,ramp,{}\n{rows}", names.join(",")));
    let entries = |d: &Daemon| held(&[&d.home().join("cache/csv")]).len();
    // no room for its columns
    d.room(Some(5000));
    let args = json!({ "path": csv, "progress": "__CHANNEL__:7" });
    let e = d.refused("open", args.clone());
    assert!(e.contains(FULL), "{e}");
    assert_eq!(entries(&d), 0);
    // room for the columns and not for the summaries: it opens, and its progress says what is wrong
    d.room(Some(9000));
    let o = d.ok("open", args.clone());
    let v = d.ok("values_at", json!({ "file": o["id"], "channels": [channel(&o, "ramp")], "t": ns(5.0) }));
    assert_eq!(v[0]["value"], 500.0, "its samples are read as they are");
    d.until("the build says it failed", |d| {
        d.ok("settings_get", json!({}));
        d.messages(7).iter().any(|m| m["error"].as_str().is_some_and(|e| e.contains(FULL)))
    });
    // no room for a derived channel either: the recording stays open without it
    d.room(Some(5000));
    d.ok("recipe_save", json!({ "recipe": { "name": "Twice", "expr": "ramp * 2" } }));
    let derive = json!({ "file": o["id"], "recipes": ["Twice"], "exclude": [], "progress": "__CHANNEL__:7" });
    let e = d.refused("derive_apply", derive.clone());
    assert!(e.contains(FULL), "{e}");
    d.room(None);
    let with = d.ok("derive_apply", derive);
    let v = d.ok("values_at", json!({ "file": with["id"], "channels": [channel(&with, "Twice")], "t": ns(5.0) }));
    assert_eq!(v[0]["value"], 1000.0);
    d.ok("close", json!({ "file": o["id"] }));
    let o = d.open(&csv);
    assert_eq!(o["info"]["samples"], 1000);
}

#[test]
fn a_live_recording_that_fills_the_disk_stops_with_the_reason_and_what_came_is_kept() {
    let mut d = Daemon::on_a_small_disk();
    let desc = d.write(
        "box.toml",
        "schema = 1\nrecord_size = 4\ntime = { source = \"rate\", rate_hz = 1000.0 }\nfields = [{ name = \"n\", type = \"u32\", offset = 0 }]\n",
    );
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("tcp://{}", l.local_addr().unwrap());
    let dir = d.home().join("recordings");
    let sent: Vec<u8> = (0..3000u32).flat_map(|i| i.to_le_bytes()).collect();
    let first = sent[..4000].to_vec();
    let device = std::thread::spawn(move || {
        let mut s = l.accept().unwrap().0;
        s.write_all(&first).unwrap();
        s
    });
    let o = d.ok("live_connect", json!({ "args": { "endpoint": addr, "descriptor": desc, "dir": dir } }));
    let mut s = device.join().unwrap();
    let state = |d: &mut Daemon| d.ok("live_state", json!({ "file": o["id"] }));
    d.until("the first thousand", |d| state(d)["samples"] == 1000);
    d.room(Some(6001));
    s.write_all(&sent[4000..]).unwrap();
    d.until("it says why it stopped", |d| state(d).to_string().contains(FULL));
    let v = d.ok("values_at", json!({ "file": o["id"], "channels": [channel(&o, "n")], "t": ns(0.999) }));
    assert_eq!(v[0]["value"], 999.0, "what came is there to look at");
    let h = d.ok("live_stop", json!({ "file": o["id"] }));
    assert!(h["error"].as_str().unwrap().contains(FULL), "{h}");
    d.room(None);
    let list = d.ok("recordings_list", json!({ "dir": dir }));
    let file = list[0]["files"][0].as_str().unwrap().to_owned();
    let kept = std::fs::read(&file).unwrap();
    assert!(kept.len() >= 4000 && kept.len() <= 6001, "{}", kept.len());
    assert_eq!(kept, sent[..kept.len()], "to the byte");
    let again = d.open(&file);
    assert_eq!(again["info"]["samples"], kept.len() / 4, "and it opens as a recording");
}
