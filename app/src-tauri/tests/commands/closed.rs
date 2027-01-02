//! A tab closes, or a window reloads, while the page still has something to ask about its file: every command says that
//! the file isn't open, none answers from another file or takes the app down. And a time the page can't have meant is
//! named, not read as zero.

use serde_json::{Value, json};

use crate::daemon::{Daemon, flight, ns};

/// Everything the page asks about one open file or a tab of several, with arguments that work while it is open.
fn asks(file: &Value, out: &str) -> Vec<(&'static str, Value)> {
    let span = json!({ "t0": "0", "t1": ns(9.0) });
    let filters = json!([{ "col": "c0", "expr": "> 5" }]);
    let progress = "__CHANNEL__:9";
    let event = json!({ "id": "a", "name": "a", "start": "0", "duration": "0", "category": "alarm" });
    let check = json!({ "name": "x", "kind": "check", "expect": "ramp < 5" });
    let export = json!({ "file": file, "format": "csv", "out": out, "channels": [0], "from": "0", "until": ns(1.0),
                         "layout": "wide", "time": "auto", "raw": false });
    let html = json!({ "file": file, "out": out, "layout": null, "channels": [0], "raw": [], "mode": "auto",
                       "budget": null, "from": null, "until": null, "sets": [], "detail": null, "singleLimit": null });
    vec![
        (
            "view",
            json!({ "file": file, "generation": 1, "entries": [{ "id": 1, "channels": [0], "t0": "0", "t1": ns(9.0), "widthPx": 100 }] }),
        ),
        ("rows", json!({ "file": file, "channels": [0], "span": span, "offset": 0, "limit": 5 })),
        ("values_at", json!({ "file": file, "channels": [0], "t": "0" })),
        ("stats", json!({ "file": file, "channels": [0], "span": span })),
        ("spectrum", json!({ "file": file, "channels": [0], "t0": "0", "t1": ns(9.0) })),
        (
            "spectrogram",
            json!({ "file": file, "channel": 0, "t0": "0", "t1": ns(9.0), "ask": { "cols": 10, "rows": 10 } }),
        ),
        (
            "xy_points",
            json!({ "file": file, "span": span, "ask": { "x": 0, "ys": [1], "grid": [100, 100], "rect": null } }),
        ),
        ("widgets_frame", json!({ "file": file, "t": "0", "view": span, "widgets": [{ "channel": 0 }] })),
        ("missing_between", json!({ "file": file, "channels": [0], "t0": "0", "t1": ns(9.0) })),
        ("table_query", json!({ "file": file, "span": span, "filters": filters, "sort": [], "token": 1 })),
        ("table_summary", json!({ "file": file, "span": span, "channel": 0, "percentiles": [], "token": 2 })),
        ("table_mask", json!({ "file": file, "tab": 1, "owner": 1, "filters": filters, "token": 3 })),
        ("table_marks", json!({ "file": file, "token": 1, "t0": "0", "t1": ns(9.0), "widthPx": 100 })),
        ("file_events", json!({ "file": file, "channels": ["mode"] })),
        ("events_list", json!({ "file": file })),
        ("event_save", json!({ "file": file, "event": event })),
        ("event_delete", json!({ "file": file, "id": "a" })),
        ("checks_run", json!({ "file": file, "sets": [] })),
        ("check_preview", json!({ "file": file, "check": check })),
        ("derive_check", json!({ "file": file, "expr": "ramp + 1" })),
        ("derive_apply", json!({ "file": file, "recipes": [], "exclude": [], "progress": progress })),
        ("adjust_apply", json!({ "file": file, "adjust": [], "recipes": [], "exclude": [], "progress": progress })),
        ("hold", json!({ "file": file })),
        (
            "group_set",
            json!({ "members": [{ "file": file, "knots": [] }, { "file": file, "knots": [] }], "progress": progress }),
        ),
        ("export_data", json!({ "req": export })),
        ("export_html", json!({ "req": html })),
        ("export_html_sizes", json!({ "file": file, "channels": [0], "raw": [] })),
    ]
}

#[test]
fn a_closed_file_answers_nothing_and_says_so() {
    let mut d = Daemon::start();
    let (csv, other) = (d.write("flight.csv", flight()), d.write("other.csv", flight()));
    let kept = d.open(&other);
    let o = d.open(&csv);
    let out = d.data().join("out").to_str().unwrap().to_owned();
    // the arguments are ones that work: what is refused below is the file
    for (cmd, args) in asks(&o["id"], &out).into_iter().filter(|a| !matches!(a.0, "group_set" | "export_html")) {
        if matches!(cmd, "view" | "rows" | "xy_points" | "spectrogram") {
            d.raw(cmd, args);
        } else {
            d.ok(cmd, args);
        }
    }
    let _ = std::fs::remove_file(&out);
    d.ok("close", json!({ "file": o["id"] }));
    for (cmd, args) in asks(&o["id"], &out) {
        let why = d.refused(cmd, args);
        assert_eq!(why, "that file is not open", "{cmd}");
    }
    assert!(!std::path::Path::new(&out).exists(), "no export of a closed file");
    // a tab of several files that is gone, or never was one
    for (cmd, args) in [
        ("group_state", json!({ "group": o["id"] })),
        ("group_map", json!({ "group": o["id"], "slot": 1, "knots": [["0", "1"], ["2", "3"]] })),
        ("align_estimate", json!({ "group": kept["id"], "slot": 1, "method": { "method": "starts" } })),
    ] {
        assert_eq!(d.refused(cmd, args), "that tab has one file", "{cmd}");
    }
    let pair = json!({ "folder": d.data(), "primary": kept["id"], "file": o["id"] });
    assert_eq!(d.refused("timemap_find", pair), "that file is not open");
    for (cmd, args) in [
        ("live_state", json!({ "file": o["id"] })),
        ("live_stop", json!({ "file": o["id"] })),
        ("live_pause", json!({ "file": o["id"], "paused": true })),
        ("live_trigger", json!({ "file": o["id"], "spec": null })),
    ] {
        assert_eq!(d.refused(cmd, args), "that source is not open", "{cmd}");
    }
    // the file still open answers as before
    assert_eq!(d.ok("values_at", json!({ "file": kept["id"], "channels": [0], "t": ns(1.0) }))[0]["index"], 100);
}

#[test]
fn a_time_that_is_no_time_is_named() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let o = d.open(&csv);
    let out = d.data().join("out").to_str().unwrap().to_owned();
    let told = |cmd: &str| !matches!(cmd, "missing_between"); // says "bad time"
    let mut seen = 0;
    for (cmd, args) in asks(&o["id"], &out) {
        // each command that takes a span, with its end or its start as text no clock writes
        for (from, to) in [(ns(9.0), "soon"), ("0".to_owned(), "1e3")] {
            let text = args.to_string().replacen(&format!("\"{from}\""), &format!("\"{to}\""), 1);
            let wrong: Value = serde_json::from_str(&text).unwrap();
            let takes_a_time = matches!(
                cmd,
                "view"
                    | "rows"
                    | "values_at"
                    | "stats"
                    | "spectrum"
                    | "xy_points"
                    | "spectrogram"
                    | "widgets_frame"
                    | "missing_between"
                    | "table_query"
                    | "table_summary"
                    | "table_marks"
                    | "export_data"
            );
            if wrong == args || !takes_a_time {
                continue;
            }
            let why = d.refused(cmd, wrong);
            assert!(why.contains(if told(cmd) { to } else { "bad time" }), "{cmd}: {why}");
            seen += 1;
        }
    }
    assert!(seen >= 20, "{seen}");
}
