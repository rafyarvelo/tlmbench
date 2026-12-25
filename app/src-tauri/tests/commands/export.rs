//! Export data, Export to HTML, and the files the page writes where the person chose.

use serde_json::{Value, json};

use crate::daemon::{Daemon, channel, flight, ns};

#[test]
fn every_data_format_reads_back() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let o = d.open(&csv);
    let ramp = channel(&o, "ramp");
    let out = d.dir.path().canonicalize().unwrap().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let req = |format: &str, name: &str| {
        json!({ "req": { "file": o["id"], "format": format, "out": out.join(name), "channels": [ramp],
                         "from": ns(1.0), "until": ns(2.0), "layout": "wide", "time": "auto", "raw": false } })
    };
    for (format, name) in [("csv", "a.csv"), ("parquet", "a.parquet"), ("hdf5", "a.h5"), ("mat", "a.mat")] {
        let e = d.ok("export_data", req(format, name));
        assert_eq!(e["rows"], 100, "{format}");
        assert!(std::path::Path::new(e["channelsFile"].as_str().unwrap()).is_file(), "{format}: the channel list");
        let back = d.open(e["path"].as_str().unwrap());
        assert_eq!(back["info"]["samples"], 100, "{format}");
        let c = channel(&back, "ramp");
        let v = d.ok("values_at", json!({ "file": back["id"], "channels": [c], "t": back["range"][1] }));
        assert_eq!(v[0]["value"], 199.0, "{format}: its last row is the span's");
    }
    assert_eq!(d.ok("export_data", req("arrow", "a.arrow"))["rows"], 100);
    // the time as asked for, one line a value
    let mut long = req("csv", "long.csv");
    long["req"]["layout"] = json!("long");
    long["req"]["time"] = json!("ns");
    d.ok("export_data", long.clone());
    let text = std::fs::read_to_string(out.join("long.csv")).unwrap();
    assert!(text.lines().nth(1).unwrap().starts_with("1000000000,"), "{text:.80}");
    long["req"]["time"] = json!("iso");
    assert!(d.ok("export_data", long.clone())["rows"].is_u64());
    long["req"]["time"] = json!("seconds");
    d.ok("export_data", long);
    let text = std::fs::read_to_string(out.join("long.csv")).unwrap();
    let t: f64 = text.lines().nth(1).unwrap().split(',').next().unwrap().parse().unwrap();
    assert_eq!(t, 1.0);
    assert_eq!(d.refused("export_data", req("docx", "a.docx")), "\"docx\" isn't an export format");
}

fn html(o: &Value, out: &std::path::Path, channels: Vec<usize>) -> Value {
    json!({ "req": { "file": o["id"], "out": out, "layout": null, "channels": channels, "raw": [], "mode": "auto",
                     "budget": null, "from": null, "until": null, "sets": [], "detail": null, "singleLimit": null } })
}

#[test]
fn an_html_export_holds_the_files_events_and_checks() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let set = json!({ "schema": 1, "name": "Limits", "check": [{ "name": "Cool", "expect": "temp < 90" }] });
    d.ok("check_set_save", json!({ "set": set }));
    let o = d.open(&csv);
    let event = json!({ "id": "e1", "name": "Launch", "start": ns(2.0), "duration": "0" });
    d.ok("event_save", json!({ "file": o["id"], "event": event }));
    let (ramp, temp) = (channel(&o, "ramp"), channel(&o, "temp"));
    let s = d.ok("export_html_sizes", json!({ "file": o["id"], "channels": [ramp, temp, 99], "raw": [temp] }));
    assert!(s["light"].as_u64().unwrap() > 0 && s["full"].as_u64().unwrap() > s["light"].as_u64().unwrap(), "{s}");

    let out = d.dir.path().canonicalize().unwrap().join("html");
    let mut req = html(&o, &out, vec![ramp, temp]);
    req["req"]["sets"] = json!(["Limits"]);
    let e = d.ok("export_html", req);
    assert!(e["bytes"].as_u64().unwrap() > 0);
    let done = d.event("html-export-progress");
    assert!(done["total"].as_u64().unwrap() >= done["done"].as_u64().unwrap());
    let mut text = String::new();
    for f in walk(&out).iter().filter(|p| p.extension().is_some_and(|e| e == "json")) {
        text += &std::fs::read_to_string(f).unwrap();
    }
    assert!(text.contains("Launch") && text.contains("Cool"), "the export's own description names both");
    // a span, and a raw window that doesn't read
    let mut bad = html(&o, &out, vec![ramp]);
    bad["req"]["detail"] = json!("lots");
    assert!(d.ask("export_html", bad).is_err());
}

fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        if e.path().is_dir() { out.extend(walk(&e.path())) } else { out.push(e.path()) }
    }
    out
}

#[test]
fn a_tab_of_two_files_exports_both_whole() {
    let mut d = Daemon::start();
    let (a, b) = (d.write("a.csv", flight()), d.write("b.csv", flight()));
    let (a, b) = (d.open(&a), d.open(&b));
    let knots = json!([["0", ns(5.0)], [ns(1.0), ns(6.0)]]);
    let members = json!([{ "file": a["id"], "knots": [] }, { "file": b["id"], "knots": knots }]);
    let g = d.ok("group_set", json!({ "members": members, "progress": "__CHANNEL__:8" }));
    let n = a["info"]["channels"].as_array().unwrap().len();
    let out = d.dir.path().canonicalize().unwrap().join("html");
    let mut req = html(&g, &out, vec![0, n]);
    d.ok("export_html", req.clone());
    let text: String = walk(&out)
        .iter()
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .map(|p| std::fs::read_to_string(p).unwrap())
        .collect();
    assert!(text.contains("a.csv") && text.contains("b.csv") && text.contains("\"slots\""));
    req["req"]["from"] = json!(ns(1.0));
    assert!(d.refused("export_html", req).starts_with("A time range isn't available"));
}

#[test]
fn a_one_file_export_is_one_file_or_says_the_build_has_no_viewer() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let o = d.open(&csv);
    let out = d.dir.path().canonicalize().unwrap().join("one.html");
    let mut req = html(&o, &out, vec![channel(&o, "ramp")]);
    req["req"]["single"] = json!(true);
    match d.ask("export_html", req.clone()) {
        Ok(e) => {
            assert_eq!(e["bytes"], std::fs::metadata(&out).unwrap().len());
            req["req"]["singleLimit"] = json!(1000);
            assert!(d.ask("export_html", req).is_err(), "over the limit it was given");
        }
        // a build without `just viewer` before it
        Err(e) => assert!(e.starts_with("This build has no one-file viewer") && !out.exists(), "{e}"),
    }
}

#[test]
fn the_page_writes_only_what_was_chosen() {
    let mut d = Daemon::start();
    let dir = d.data();
    let at = |n: &str| dir.join(n);
    d.ok("save_file", json!({ "path": at("view.png"), "bytes": [137, 80, 78, 71] }));
    assert_eq!(std::fs::read(at("view.png")).unwrap(), [137, 80, 78, 71]);
    d.ok("write_text_file", json!({ "path": at("report.csv"), "text": "a,b\n" }));
    assert_eq!(std::fs::read_to_string(at("report.csv")).unwrap(), "a,b\n");
    d.ok("export_view", json!({ "path": at("mine.json"), "view": { "name": "mine" } }));
    let v: Value = serde_json::from_str(&std::fs::read_to_string(at("mine.json")).unwrap()).unwrap();
    assert_eq!(v["name"], "mine");
    assert!(d.refused("export_view", json!({ "path": at("mine.txt"), "view": {} })).ends_with("isn't a .json file"));
    for (cmd, args) in [
        ("save_file", json!({ "path": at("no/such/x.png"), "bytes": [1] })),
        ("write_text_file", json!({ "path": at("no/such/x.csv"), "text": "" })),
        ("export_view", json!({ "path": at("no/such/x.json"), "view": {} })),
    ] {
        assert!(d.refused(cmd, args).contains("no/such/x"), "{cmd} names the file it couldn't write");
    }
}

#[test]
fn light_is_smaller_than_full_and_a_span_is_the_only_part_exported() {
    let mut d = Daemon::start();
    let mut csv = String::from("time,x\n");
    (0..40_000).for_each(|i| csv += &format!("{:.2},{}\n", f64::from(i) / 100.0, i % 97));
    let csv = d.write("long.csv", csv);
    let o = d.open(&csv);
    let x = channel(&o, "x");
    let root = d.dir.path().canonicalize().unwrap();
    let mut bytes = |mode: &str, more: Value| {
        let mut req = html(&o, &root.join(mode), vec![x]);
        req["req"]["mode"] = json!(mode);
        for (k, v) in more.as_object().unwrap() {
            req["req"][k] = v.clone();
        }
        d.ok("export_html", req)["report"]["bytes"].as_u64().unwrap()
    };
    let full = bytes("full", json!({}));
    let light = bytes("light", json!({ "detail": "0", "connectGaps": true }));
    let part = bytes("full", json!({ "from": ns(100.0), "until": ns(200.0) }));
    assert!(light < full && part < full / 2, "full {full}, light {light}, a quarter of it {part}");
    // samples at another rate, held between the recorded ones
    let out = root.join("slow.csv");
    let req = json!({ "file": o["id"], "format": "csv", "out": out, "channels": [x], "from": null, "until": null,
                      "layout": "wide", "time": "auto", "raw": false, "resampleHz": 10.0 });
    assert_eq!(d.ok("export_data", json!({ "req": req }))["rows"], 4000);
}
