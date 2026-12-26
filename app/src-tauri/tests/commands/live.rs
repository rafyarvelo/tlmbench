//! Live sources: a growing file, a replay and a socket, followed as the app follows them.

use std::io::Write;
use std::net::TcpListener;
use std::time::Duration;

use serde_json::{Value, json};

use crate::app::plugins;
use crate::daemon::{Daemon, channel, ns};

const DESCRIPTOR: &str = r#"
schema = 1
name = "Bench box"
record_size = 4
time = { source = "rate", rate_hz = 1000.0 }
fields = [ { name = "n", type = "u16", offset = 0 }, { name = "level", type = "u16", offset = 2, unit = "mV" } ]
"#;

/// A box on this machine that sends 1,000 records a second to whoever connects: a counter, and 100 more than it.
fn sender() -> String {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("tcp://{}", l.local_addr().unwrap());
    std::thread::spawn(move || {
        for s in l.incoming() {
            let Ok(mut s) = s else { return };
            std::thread::spawn(move || {
                for i in 0..60_000u16 {
                    let r = [i.to_le_bytes(), (i.wrapping_add(100)).to_le_bytes()].concat();
                    if s.write_all(&r).is_err() {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(1));
                }
            });
        }
    });
    addr
}

fn state(d: &mut Daemon, o: &Value) -> Value {
    d.ok("live_state", json!({ "file": o["id"] }))
}

#[test]
fn a_growing_file_is_recorded_and_followed() {
    let mut d = Daemon::start();
    let csv = d.write("log.csv", "time,x\n0,1\n1,2\n");
    let dir = d.home().join("recordings");
    let args = json!({ "endpoint": format!("file://{csv}"), "name": "Rig", "dir": dir });
    let o = d.ok("live_connect", json!({ "args": args }));
    assert_eq!((&o["name"], &o["siblings"]), (&json!("Rig"), &json!([])));
    d.until("the rows there", |d| state(d, &o)["samples"] == 2);
    std::fs::OpenOptions::new().append(true).open(&csv).unwrap().write_all(b"2,3\n3,50\n").unwrap();
    d.until("the rows appended", |d| state(d, &o)["samples"] == 4);
    let s = state(&mut d, &o);
    assert_eq!((&s["range"], &s["recording"], &s["stopped"]), (&json!(["0", ns(3.0)]), &json!(true), &json!(false)));
    let v = d.ok("values_at", json!({ "file": o["id"], "channels": [channel(&o, "x")], "t": ns(3.0) }));
    assert_eq!(v[0]["value"], 50.0);

    // a recipe and a check follow it as it grows
    d.ok("recipe_save", json!({ "recipe": { "name": "Twice", "expr": "x * 2" } }));
    let args = json!({ "file": o["id"], "recipes": ["Twice", "Gone"], "exclude": [], "progress": "__CHANNEL__:7" });
    let with = d.ok("derive_apply", args);
    let twice = channel(&with, "Twice");
    assert_eq!(with["skipped"][0]["name"], "Gone");
    let set = json!({ "schema": 1, "name": "Limits", "runs_on_any_file": true, "check": [{ "name": "Low", "expect": "x < 40" }] });
    d.ok("check_set_save", json!({ "set": set }));
    let count = |d: &mut Daemon| {
        d.ok("checks_run", json!({ "file": o["id"], "sets": ["Limits"] }))[0]["result"]["outcomes"][0]["count"].clone()
    };
    assert_eq!(count(&mut d), 1);
    std::fs::OpenOptions::new().append(true).open(&csv).unwrap().write_all(b"4,1\n5,60\n6,1\n").unwrap();
    d.until("three more rows", |d| state(d, &o)["samples"] == 7);
    assert_eq!(count(&mut d), 2);
    let v = d.ok("values_at", json!({ "file": o["id"], "channels": [twice], "t": ns(5.0) }));
    assert_eq!(v[0]["value"], 120.0);
    let event = json!({ "id": "e1", "name": "Bang", "start": ns(5.0), "duration": "0" });
    assert_eq!(d.ok("event_save", json!({ "file": o["id"], "event": event })).as_array().unwrap().len(), 1);

    // listed while it records, which keeps it from being deleted; stopped, it can go
    let l = d.ok("recordings_list", json!({ "dir": dir }));
    assert_eq!((l.as_array().unwrap().len(), &l[0]["recording"]), (1, &json!(true)));
    let gone = json!({ "path": l[0]["path"], "dir": dir });
    assert!(d.refused("recording_delete", gone.clone()).contains("still being recorded"));
    let h = d.ok("live_stop", json!({ "file": o["id"] }));
    assert_eq!(h["records_written"], 7);
    assert_eq!(d.ok("live_stop", json!({ "file": o["id"] }))["records_written"], 7, "stopping again says the same");
    assert_eq!(state(&mut d, &o)["stopped"], true);
    d.ok("close", json!({ "file": o["id"] }));
    assert_eq!(d.refused("live_state", json!({ "file": o["id"] })), "that source is not open");
    d.until("the session is let go", |d| d.ask("recording_delete", gone.clone()).is_ok());
    assert_eq!(d.ok("recordings_list", json!({ "dir": dir })), json!([]));
}

#[test]
fn a_socket_previews_connects_triggers_and_pauses() {
    let mut d = Daemon::start();
    let desc = d.write("box.toml", DESCRIPTOR);
    let addr = sender();
    let ask = |read: bool| json!({ "endpoint": addr, "descriptor": desc, "read": read });
    let p = d.ok("live_preview", ask(false));
    assert_eq!(
        (&p["detail"], &p["channels"]),
        (&json!("4 bytes a frame, 1000 Hz"), &json!([["n", null], ["level", "mV"]]))
    );
    // read for a second: the latest values, and that they came
    let p = d.ok("live_preview", ask(true));
    let value = |n: &str| p["values"].as_array().unwrap().iter().find(|v| v[0] == n).unwrap()[1].as_f64().unwrap();
    assert_eq!(value("level") - value("n"), 100.0);
    assert!(p["seen_hz"].as_f64().unwrap() > 1.0);
    assert!(d.refused("live_preview", json!({ "endpoint": addr })).starts_with("Choose the frames' descriptor"));

    let o = d.ok("live_connect", json!({ "args": { "endpoint": addr, "descriptor": desc, "record": false } }));
    assert_eq!(o["name"], json!(addr), "called by its address without a name");
    let session = std::path::PathBuf::from(state(&mut d, &o)["session"].as_str().unwrap());
    assert!(session.starts_with(d.home().join("cache")), "one that isn't kept lives in the cache");
    // fires once as the counter passes a level ahead of it
    let level = state(&mut d, &o)["samples"].as_u64().unwrap() + 300;
    let spec = json!({ "channel": "n", "kind": "rise", "level": level, "pre": 0.01, "post": 0.01, "repeat": false });
    assert_eq!(d.ok("live_trigger", json!({ "file": o["id"], "spec": spec }))["armed"], true);
    d.until("the trigger fires", |d| state(d, &o)["trigger"]["count"] == 1);
    assert_eq!(d.ok("live_trigger", json!({ "file": o["id"], "spec": null }))["armed"], false);
    let odd = json!({ "channel": "nothing(", "kind": "rise", "level": 1, "pre": 0, "post": 0, "repeat": false });
    assert!(d.ask("live_trigger", json!({ "file": o["id"], "spec": odd })).is_err());
    d.ok("live_pause", json!({ "file": o["id"], "paused": true }));
    d.ok("live_pause", json!({ "file": o["id"], "paused": false }));
    let before = state(&mut d, &o)["samples"].as_u64().unwrap();
    d.until("it goes on after the pause", |d| state(d, &o)["samples"].as_u64().unwrap() > before);

    // another source joins its session, and the session goes with the last of them
    let second = d.ok("live_connect", json!({ "args": { "endpoint": addr, "descriptor": desc, "addTo": o["id"] } }));
    assert_eq!(state(&mut d, &second)["session"], json!(session));
    d.ok("close", json!({ "file": o["id"] }));
    assert!(session.is_dir());
    d.ok("close", json!({ "file": second["id"] }));
    d.until("the session's folder is removed", |_| !session.exists());
}

#[test]
fn a_replay_runs_a_recording_again() {
    let mut d = Daemon::start();
    let mut csv = String::from("time,x\n");
    (0..200).for_each(|i| csv += &format!("{:.2},{i}\n", f64::from(i) / 100.0));
    let csv = d.write("old.csv", csv);
    let endpoint = format!("replay://{csv}?speed=20");
    let p = d.ok("live_preview", json!({ "endpoint": endpoint }));
    assert!(p["detail"].as_str().unwrap().ends_with("200 samples"), "{p}");
    assert!(p["values"].as_array().unwrap().contains(&json!(["x", 199.0])));
    let o = d.ok("live_connect", json!({ "args": { "endpoint": endpoint, "record": false } }));
    d.until("the replay ends", |d| state(d, &o)["health"]["ended"] == true);
    d.until("all of it is followed", |d| state(d, &o)["samples"] == 200);
}

#[test]
fn a_connection_that_cannot_be_made_says_why() {
    let mut d = Daemon::start();
    let connect = |args: Value| json!({ "args": args });
    assert!(d.refused("live_connect", connect(json!({ "endpoint": "ftp://x" }))).contains("expected tcp://"));
    let gone = d.data().join("gone.toml");
    let e = d.refused("live_connect", connect(json!({ "endpoint": "tcp://127.0.0.1:9", "descriptor": gone })));
    assert!(e.contains("gone.toml"), "{e}");
    let bad = d.write("bad.toml", "schema = 1\nfields = 3");
    let e = d.refused("live_connect", connect(json!({ "endpoint": "tcp://127.0.0.1:9", "descriptor": bad })));
    assert!(e.contains("bad.toml"), "{e}");
    let e = d.refused("live_connect", connect(json!({ "endpoint": "tcp://127.0.0.1:9", "plugin": "Nobody" })));
    assert!(e.starts_with("The plugin \"Nobody\" isn't loaded"), "{e}");
    assert_eq!(
        d.refused("live_connect", connect(json!({ "endpoint": "tcp://x", "addTo": 9 }))),
        "that session is not open"
    );
    for cmd in ["live_pause", "live_trigger", "live_stop"] {
        assert_eq!(d.refused(cmd, json!({ "file": 9, "paused": true })), "that source is not open", "{cmd}");
    }
}

#[test]
fn a_packet_streams_types_preview_by_name() {
    let mut d = Daemon::start();
    let desc = d.write(
        "two.toml",
        r#"
schema = 1
name = "Two"
[packets]
sync = "A55A"
header_size = 3
id = { offset = 2, type = "u8" }
[[packet_types]]
id = 1
name = "imu"
record_size = 1
time = { source = "rate", rate_hz = 1.0 }
fields = [ { name = "a", type = "u8", offset = 3 } ]
[[packet_types]]
id = 2
name = "gps"
record_size = 1
time = { source = "rate", rate_hz = 1.0 }
fields = [ { name = "b", type = "u8", offset = 3 } ]
"#,
    );
    let ask = |read: bool| json!({ "endpoint": "udp://127.0.0.1:0", "descriptor": desc, "read": read });
    let p = d.ok("live_preview", ask(false));
    assert_eq!(p["detail"], "packets of 2 types (imu, gps), recorded as received");
    assert_eq!(d.refused("live_preview", ask(true)), "A packet stream previews in its own tab once connected");
}

#[test]
fn a_log_started_over_goes_on_as_the_next_part_with_its_trigger() {
    let mut d = Daemon::start();
    let csv = d.write("log.csv", "time,x\n0,1\n1,2\n");
    let o = d.ok("live_connect", json!({ "args": { "endpoint": format!("file://{csv}"), "record": false } }));
    d.until("the first rows", |d| state(d, &o)["samples"] == 2);
    let spec = json!({ "channel": "x", "kind": "rise", "level": 50, "pre": 0, "post": 0, "repeat": true });
    d.ok("live_trigger", json!({ "file": o["id"], "spec": spec }));
    assert_eq!(state(&mut d, &o)["part"], 1);
    std::fs::write(&csv, "time,x\n0,7\n").unwrap();
    d.until("the new part", |d| state(d, &o)["part"] == 2 && state(d, &o)["samples"] == 1);
    assert_eq!(state(&mut d, &o)["trigger"]["armed"], true);
    std::fs::OpenOptions::new().append(true).open(&csv).unwrap().write_all(b"1,7\n2,60\n").unwrap();
    d.until("it fires in the new part", |d| state(d, &o)["trigger"]["count"] == 1);
    let s = state(&mut d, &o);
    assert_eq!(s["health"]["files"].as_array().unwrap().len(), 2, "both parts are kept: {s}");
}

#[test]
fn a_tab_of_two_live_files_grows_with_them() {
    let mut d = Daemon::start();
    let (a, b) = (d.write("a.csv", "time,x\n0,1\n1,2\n"), d.write("b.csv", "time,y\n0,5\n1,6\n"));
    let mut connect = |p: &str| {
        let o = d.ok("live_connect", json!({ "args": { "endpoint": format!("file://{p}"), "record": false } }));
        d.until("its rows", |d| state(d, &o)["samples"] == 2);
        o
    };
    let (la, lb) = (connect(&a), connect(&b));
    let members = json!([{ "file": la["id"], "knots": [] }, { "file": lb["id"], "knots": [] }]);
    let g = d.ok("group_set", json!({ "members": members, "progress": "__CHANNEL__:8" }));
    assert_eq!(g["range"], json!(["0", ns(1.0)]));
    std::fs::OpenOptions::new().append(true).open(&b).unwrap().write_all(b"2,7\n3,8\n").unwrap();
    d.until("the tab reaches the new rows", |d| {
        d.ok("group_state", json!({ "group": g["id"] }))["range"] == json!(["0", ns(3.0)])
    });
    let y = g["slots"][1]["first"].as_u64().unwrap() as usize + channel(&lb, "y");
    let v = d.ok("values_at", json!({ "file": g["id"], "channels": [y], "t": ns(3.0) }));
    assert_eq!(v[0]["value"], 8.0);
    // the tab's events are its first file's
    let event = json!({ "id": "e1", "name": "Bang", "start": "0", "duration": "0" });
    d.ok("event_save", json!({ "file": g["id"], "event": event }));
    assert_eq!(d.ok("events_list", json!({ "file": la["id"] })).as_array().unwrap().len(), 1);
    assert_eq!(d.ok("events_list", json!({ "file": lb["id"] })), json!([]));
}

#[test]
fn a_packet_stream_opens_a_source_for_each_type() {
    let mut d = Daemon::start();
    let kind = |id: u8, name: &str| {
        format!(
            "[[packet_types]]\nid = {id}\nname = \"{name}\"\nrecord_size = 1\ntime = {{ source = \"rate\", rate_hz = 1.0 }}\n\
             fields = [{{ name = \"{name}_v\", type = \"u8\", offset = 3 }}]\n"
        )
    };
    let text = format!(
        "schema = 1\nname = \"Two\"\n[packets]\nsync = \"A55A\"\nheader_size = 3\nid = {{ offset = 2, type = \"u8\" }}\n{}{}",
        kind(1, "imu"),
        kind(2, "gps")
    );
    let desc = d.write("two.toml", text);
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("tcp://{}", l.local_addr().unwrap());
    let sending = std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        for i in 0..30u8 {
            s.write_all(&[0xA5, 0x5A, 1 + i % 2, i]).unwrap();
        }
        s // open until the test has read them
    });
    let args = json!({ "endpoint": addr, "descriptor": desc, "name": "Rig", "record": false });
    let o = d.ok("live_connect", json!({ "args": args }));
    let _socket = sending.join().unwrap();
    assert_eq!((&o["name"], &o["siblings"][0]["name"]), (&json!("Rig · imu"), &json!("Rig · gps")));
    let gps = o["siblings"][0].clone();
    for (s, name, last) in [(&o, "imu_v", 28.0), (&gps, "gps_v", 29.0)] {
        d.until("all of its packets", |d| state(d, s)["samples"] == 15);
        let v = d.ok("values_at", json!({ "file": s["id"], "channels": [channel(s, name)], "t": ns(99.0) }));
        assert_eq!(v[0]["value"], last);
    }
}

#[test]
fn a_preview_says_how_a_stream_is_timed() {
    let mut d = Daemon::start();
    let mut detail = |time: &str, more: &str| {
        let fields =
            "fields = [ { name = \"t\", type = \"u32\", offset = 4 }, { name = \"v\", type = \"u32\", offset = 8 } ]";
        let text = format!("schema = 1\nrecord_size = 12\n{time}\n{fields}\n{more}");
        let desc = d.write("d.toml", text);
        let p = d.ok("live_preview", json!({ "endpoint": "tcp://127.0.0.1:9", "descriptor": desc }));
        (p["detail"].as_str().unwrap().to_owned(), p["channels"].clone())
    };
    let field = "time = { source = \"field\", field = \"t\", unit = \"ms\" }";
    assert_eq!(detail(field, ""), ("12 bytes a frame, time from t".into(), json!([["v", null]])));
    let counter = "time = { source = \"counter\", field = \"t\", clock_hz = 1000.0 }";
    assert_eq!(detail(counter, "").0, "12 bytes a frame, t counting at 1000 Hz");
    assert_eq!(detail("", "").0, "12 bytes a frame, numbered");
    let framed = "[packets]\nsync = \"A55A\"\nheader_size = 4\nlength = { offset = 2, type = \"u16\" }";
    assert_eq!(detail(field, framed).0, "packets, time from t, recorded as received");
    // a file shows its own channels and last values, and an empty one none
    let csv = d.write("a.csv", "time,x\n0,1\n1,2\n");
    let p = d.ok("live_preview", json!({ "endpoint": format!("file://{csv}") }));
    assert_eq!(p["values"].as_array().unwrap().last().unwrap(), &json!(["x", 2.0]));
    // nobody there: the reason, not a wait
    let desc = d.write("box.toml", DESCRIPTOR);
    let quiet = std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
    let ask = json!({ "endpoint": format!("udp://{quiet}"), "descriptor": desc, "read": true });
    assert_eq!(d.refused("live_preview", ask), "Nothing arrived in a second");
}

/// A decoder plugin reads a stream from a socket (Connect's Plugin): the preview says what it is, the bytes are recorded as
/// they came, under the plugin's extension and in the recordings folder, and its channels are there once connected.
#[test]
fn a_plugin_decodes_a_stream_recorded_as_it_came() {
    let mut d = Daemon::with(|home, c| {
        c.env("TLMBENCH_RECORDINGS", home.join("kept"));
    });
    let plugins = d.data().join(".tlmbench/plugins");
    std::fs::create_dir_all(&plugins).unwrap();
    std::fs::copy(plugins::build("template-decoder", "my_decoder.wasm"), plugins.join("my_decoder.wasm")).unwrap();
    let found = d.ok("plugins_scan", json!({ "nativeOn": [], "trusted": [plugins] }));
    assert!(found.as_array().unwrap().is_empty(), "a folder's plugins wait until the folder is used: {found}");
    d.ok("config_use", json!({ "folder": d.data() }));
    let found = d.ok("plugins_scan", json!({ "nativeOn": [], "trusted": [plugins] }));
    assert_eq!(found[0]["status"]["state"], "loaded", "{found}");

    let mut sent = b"DEMO".to_vec();
    sent.extend(u32::MAX.to_le_bytes()); // still being written
    for i in 0..500u64 {
        sent.extend((i * 1000).to_le_bytes());
        sent.extend((i as f32 * 0.5).to_le_bytes());
        sent.extend((i as i16).to_le_bytes());
    }
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = format!("tcp://{}", listener.local_addr().unwrap());
    let data = sent.clone();
    let server = std::thread::spawn(move || {
        let (mut s, _) = listener.accept().unwrap();
        s.write_all(&data).unwrap();
        s
    });
    let ask = |plugin: &str, read: bool| json!({ "endpoint": addr, "plugin": plugin, "read": read });
    let p = d.ok("live_preview", ask("demo", false));
    assert!(p["detail"].as_str().unwrap().ends_with("(plugin), recorded as received"), "{p}");
    assert_eq!((&p["raw_ext"], &p["channels"]), (&json!("demo"), &json!([])));
    assert!(d.refused("live_preview", ask("demo", true)).contains("once connected"));
    assert!(d.refused("live_preview", ask("nobody", false)).contains("nobody"));

    let o = d.ok("live_connect", json!({ "args": { "endpoint": addr, "plugin": "demo", "name": "Bench" } }));
    let socket = server.join().unwrap();
    d.until("every record is decoded", |d| state(d, &o)["samples"] == 500);
    let names: Vec<_> = o["info"]["channels"].as_array().unwrap().iter().map(|c| c["name"].clone()).collect();
    assert!(names.len() >= 2, "{names:?}");
    let end = state(&mut d, &o)["range"][1].clone();
    let last = d.ok("values_at", json!({ "file": o["id"], "channels": [0], "t": end }));
    assert_eq!(last[0]["value"], 249.5);
    let session = std::path::PathBuf::from(state(&mut d, &o)["session"].as_str().unwrap());
    assert!(session.starts_with(d.home().join("kept")), "{session:?}: the recordings folder of the environment");
    assert_eq!(std::fs::read(session.join("source-1.demo")).unwrap(), sent, "the bytes as they came");
    drop(socket);
    let all = d.ok("recordings_list", json!({}));
    assert_eq!(all[0]["path"], json!(session), "{all}");
}
