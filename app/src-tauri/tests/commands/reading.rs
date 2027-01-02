//! Opening a recording and reading it: values, views, rows, statistics, gauges, XY, spectrum, and a table's queries.

use serde_json::json;
use tlmbench_core::wire;

use crate::daemon::{Daemon, channel, flight, ns, rows};

#[test]
fn a_file_opens_with_its_channels_and_closes_for_good() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let o = d.open(&csv);
    assert_eq!(o["info"]["samples"], 1000);
    assert_eq!(o["range"], json!(["0", ns(9.99)]));
    assert_eq!(o["info"]["channels"][channel(&o, "temp")]["unit"], "degC");
    let id = &o["id"];
    d.ok("close", json!({ "file": id }));
    let gone = d.refused("values_at", json!({ "file": id, "channels": [0], "t": "0" }));
    assert_eq!(gone, "that file is not open");
    assert_eq!(d.refused("hold", json!({ "file": id })), "that file is not open");
    let missing = d.data().join("nothing.csv");
    assert!(d.refused("open", json!({ "path": missing, "progress": "__CHANNEL__:7" })).contains("nothing.csv"));
    assert!(d.data().read_dir().unwrap().count() == 1, "nothing is written beside the data");
}

#[test]
fn a_long_files_summaries_report_their_progress() {
    let mut d = Daemon::start();
    let mut csv = String::from("time,x\n");
    (0..300_000).for_each(|i| csv += &format!("{i},{}\n", i % 100));
    let path = d.write("long.csv", csv);
    let o = d.open(&path);
    d.until("the last of its progress", |d| {
        d.ok("usage", json!({})); // messages come between replies
        d.messages(7).last().is_some_and(|m| m["done"] == m["total"])
    });
    let all = d.messages(7);
    assert!(all.iter().all(|m| m["error"].is_null() && m["total"] == 300_000), "{all:?}");
    assert_eq!(all.last().unwrap()["builtUntil"], o["range"][1], "summarized to its last sample");
}

#[test]
fn values_are_real_samples_and_a_missing_one_says_so() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let o = d.open(&csv);
    let (ramp, temp) = (channel(&o, "ramp"), channel(&o, "temp"));
    // the nearest sample to 1.204 s is row 120, whose temperature cell is empty; channel 99 isn't there
    let v = d.ok("values_at", json!({ "file": o["id"], "channels": [ramp, temp, 99], "t": ns(1.204) }));
    assert_eq!(
        v,
        json!([
            { "channel": ramp, "index": 120, "t": ns(1.2), "value": 120.0 },
            { "channel": temp, "index": 120, "t": ns(1.2), "value": null },
        ])
    );
    let bad = d.refused("values_at", json!({ "file": o["id"], "channels": [ramp], "t": "soon" }));
    assert!(bad.starts_with("time \"soon\""), "{bad}");
}

#[test]
fn a_view_draws_every_pane_over_its_own_span() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let o = d.open(&csv);
    let (ramp, mode, temp) = (channel(&o, "ramp"), channel(&o, "mode"), channel(&o, "temp"));
    let pane = |id: u32, channels: Vec<usize>, a: f64, b: f64| json!({ "id": id, "channels": channels, "t0": ns(a), "t1": ns(b), "widthPx": 100 });
    let args = json!({ "file": o["id"], "generation": 7, "entries": [
        pane(1, vec![ramp, mode, 99], 0.0, 10.0),
        pane(2, vec![temp], 4.0, 6.0),
    ] });
    let b = wire::decode_batch(&d.raw("view", args.clone())).unwrap();
    assert_eq!(b.generation, 7);
    assert_eq!(b.entries.iter().map(|e| e.0).collect::<Vec<_>>(), [1, 2]);
    let (first, second) = (&b.entries[0].1.traces, &b.entries[1].1.traces);
    assert_eq!(first.len(), 2, "a channel the file doesn't have is left out");
    assert_eq!((first[0].y_min, first[0].y_max), (0.0, 999.0));
    assert_eq!((second[0].y_min, second[0].y_max), (20.0, 95.0), "the spike is in the second pane's span");
    // the first, quick answer has the same panes and channels
    let mut coarse = args;
    coarse["precision"] = json!("coarse");
    let c = wire::decode_batch(&d.raw("view", coarse)).unwrap();
    assert_eq!(c.entries[0].1.traces.iter().map(|t| t.channel as usize).collect::<Vec<_>>(), [ramp, mode]);
    // following a live edge: only the points from there on come
    let mut tail = pane(3, vec![ramp], 0.0, 10.0);
    tail["since"] = json!(ns(9.0));
    let t = wire::decode_batch(&d.raw("view", json!({ "file": o["id"], "generation": 8, "entries": [tail] }))).unwrap();
    let ys = &t.entries[0].1.traces[0].y;
    assert!(!ys.is_empty() && ys.iter().all(|&y| y >= 890.0), "{ys:?}");
}

#[test]
fn statistics_are_exact_over_the_span() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let o = d.open(&csv);
    let (ramp, temp) = (channel(&o, "ramp"), channel(&o, "temp"));
    // rows 100 to 199: the first half of the temperatures is missing
    let span = json!({ "t0": ns(1.0), "t1": ns(2.0) });
    let s = d.ok("stats", json!({ "file": o["id"], "channels": [ramp, temp, 99], "span": span }));
    assert_eq!(s.as_array().unwrap().len(), 2);
    assert_eq!(s[0]["count"], 100);
    assert_eq!((&s[0]["min"], &s[0]["max"]), (&json!(100.0), &json!(199.0)));
    assert_eq!((&s[0]["minT"], &s[0]["maxT"]), (&json!(ns(1.0)), &json!(ns(1.99))));
    assert_eq!(s[0]["mean"], 149.5);
    assert_eq!((&s[1]["count"], &s[1]["mean"], &s[1]["std"]), (&json!(50), &json!(20.0), &json!(0.0)));
    // nothing in the span: no numbers, not zeros
    let span = json!({ "t0": ns(1.0), "t1": ns(1.2) });
    let s = d.ok("stats", json!({ "file": o["id"], "channels": [temp], "span": span }));
    assert_eq!((&s[0]["count"], &s[0]["min"], &s[0]["mean"]), (&json!(0), &json!(null), &json!(null)));
}

#[test]
fn gauges_and_xy_read_the_view() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let o = d.open(&csv);
    let (ramp, mode, temp) = (channel(&o, "ramp"), channel(&o, "mode"), channel(&o, "temp"));
    let f = d.ok(
        "widgets_frame",
        json!({ "file": o["id"], "t": ns(5.5), "view": { "t0": ns(4.5), "t1": ns(6.0) }, "widgets": [
            { "channel": temp, "minmax": true }, { "channel": mode, "run": true }, { "channel": ramp, "trace": 50 },
        ] }),
    );
    assert_eq!((&f["index"], &f["t"]), (&json!(550), &json!(ns(5.5))));
    let w = f["widgets"].as_array().unwrap();
    assert_eq!((&w[0]["value"], &w[0]["min"], &w[0]["max"]), (&json!(20.0), &json!(20.0), &json!(95.0)));
    assert_eq!((&w[1]["value"], &w[1]["runStart"]), (&json!(1.0), &json!(ns(4.0))), "mode 1 began at 4 s");
    let trace = w[2]["trace"].as_array().unwrap();
    assert!(trace.len() >= 4 && trace.len().is_multiple_of(2), "pairs of a place in the view and a value");

    let b = d.raw(
        "xy_points",
        json!({ "file": o["id"], "span": { "t0": ns(0.0), "t1": ns(10.0) },
                "ask": { "x": ramp, "ys": [mode, 99], "grid": [200, 100] } }),
    );
    let u32_at = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let f64_at = |o: usize| f64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    assert_eq!((&b[..4], u32_at(4)), (&b"TLMX"[..], 1), "one series: the file has no channel 99");
    assert_eq!(u32_at(8) & 2, 2, "the reply has the range");
    let range: Vec<f64> = (0..4).map(|k| f64_at(16 + 8 * k)).collect();
    assert_eq!(range, [0.0, 999.0, 0.0, 2.0]);
    let (series, n) = (u32_at(48) as usize, u32_at(52) as usize);
    assert_eq!(series, mode);
    assert!(n > 0 && b.len() == 56 + 24 * n, "a time, an x and a y for each point");
}

#[test]
fn a_spectrum_finds_the_tone() {
    let mut d = Daemon::start();
    let mut csv = String::from("time,tone\n");
    for i in 0..1000 {
        let t = f64::from(i) / 100.0;
        csv += &format!("{t:.2},{}\n", 3.0 * (std::f64::consts::TAU * 6.25 * t).sin());
    }
    let path = d.write("tone.csv", csv);
    let o = d.open(&path);
    let c = channel(&o, "tone");
    let s = d.ok("spectrum", json!({ "file": o["id"], "channels": [c], "t0": "0", "t1": ns(10.0) }));
    let near = |v: &serde_json::Value, want: f64, by: f64| (v.as_f64().unwrap() - want).abs() < by;
    assert!(
        near(&s[0]["peak_hz"], 6.25, 0.01) && near(&s[0]["peak_amp"], 3.0, 0.1),
        "{} {}",
        s[0]["peak_hz"],
        s[0]["peak_amp"]
    );
    assert!(near(&s[0]["nyquist"], 50.0, 0.1));
    // under 16 samples there is no spectrum to show
    let s = d.ok("spectrum", json!({ "file": o["id"], "channels": [c], "t0": "0", "t1": ns(0.1) }));
    assert_eq!(s, json!([]));
}

/// The Spectrogram view's reply: the tone moves from 5 to 20 Hz half-way through, and the rows a table's Apply to charts
/// leaves out of this tab are blank in it and in no other tab.
#[test]
fn a_spectrogram_follows_the_tone_and_the_tabs_filter() {
    let mut d = Daemon::start();
    let mut csv = String::from("time,tone,part\n");
    for i in 0..6000 {
        let t = f64::from(i) / 100.0;
        let hz = if t < 30.0 { 5.0 } else { 20.0 };
        csv += &format!("{t:.2},{},{}\n", 3.0 * (std::f64::consts::TAU * hz * t).sin(), i / 1000);
    }
    let path = d.write("sweep.csv", csv);
    let o = d.open(&path);
    let c = channel(&o, "tone");
    let bad = d.refused("spectrogram", json!({ "file": o["id"], "channel": c, "t0": "0", "t1": "1" }));
    assert!(bad.contains("ask"), "{bad}");
    let ask = |d: &mut Daemon, tab: u32, t1: f64| {
        let b = d.raw(
            "spectrogram",
            json!({ "file": o["id"], "channel": c, "t0": "0", "t1": ns(t1), "tab": tab,
                                            "ask": { "cols": 60, "rows": 50, "window": null, "hz": null } }),
        );
        assert_eq!(&b[..4], b"TLMG");
        let u = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
        let f = |at: usize| f64::from_le_bytes(b[at..at + 8].try_into().unwrap());
        let (cols, rows, lo, hi) = (u(4), u(8), f(48), f(56));
        let amp: Vec<f32> = b[104..].as_chunks::<4>().0.iter().map(|x| f32::from_le_bytes(*x)).collect();
        assert_eq!(amp.len(), cols * rows);
        // the strongest frequency of each column, if it has any
        (0..cols)
            .map(|j| {
                let c = &amp[j * rows..(j + 1) * rows];
                let r = (1..rows).filter(|&r| !c[r].is_nan()).max_by(|&a, &b| c[a].total_cmp(&c[b]))?;
                Some(lo + (r as f64 + 0.5) * (hi - lo) / rows as f64)
            })
            .collect::<Vec<_>>()
    };
    let near = |v: Option<f64>, want: f64| v.is_some_and(|v| (v - want).abs() < 1.5);
    let s = ask(&mut d, 1, 60.0);
    assert!(s.len() == 60 && near(s[10], 5.0) && near(s[50], 20.0), "{s:?}");
    // rows with part 1 only: 10 to 20 s
    let part = format!("c{}", channel(&o, "part"));
    let filters = json!([{ "col": part, "expr": "1..1" }]);
    d.ok("table_mask", json!({ "file": o["id"], "tab": 1, "owner": 1, "filters": filters, "token": 3 }));
    let s = ask(&mut d, 1, 60.0);
    assert!(near(s[15], 5.0) && s[5].is_none() && s[30..].iter().all(Option::is_none), "{s:?}");
    assert!(near(ask(&mut d, 2, 60.0)[50], 20.0), "another tab's is whole");
    assert!(ask(&mut d, 2, 0.1).is_empty(), "under 16 samples");
}

#[test]
fn adjustments_scale_a_channel_and_call_values_missing() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let adjust = json!([{ "channel": "ramp", "scale": 2.0, "offset": 1.0 }, { "channel": "temp", "values": [95.0] }]);
    let o = d.open_with(json!({ "path": csv, "adjust": adjust }));
    let (ramp, temp) = (channel(&o, "ramp"), channel(&o, "temp"));
    let at = json!({ "file": o["id"], "channels": [ramp, temp], "t": ns(5.05) });
    let v = d.ok("values_at", at.clone());
    assert_eq!((&v[0]["value"], &v[1]["value"]), (&json!(1011.0), &json!(null)));
    let missing = o["missing"].as_array().unwrap();
    assert!(missing.iter().any(|m| m["channel"] == temp && m["count"] == 10), "{missing:?}");
    // between two times: the spike alone, ten samples of 10 ms
    let m = d.ok("missing_between", json!({ "file": o["id"], "channels": [ramp, temp], "t0": ns(4.0), "t1": ns(6.0) }));
    assert_eq!(m, json!([{ "channel": temp, "count": 10, "ns": 100_000_000 }]));
    assert_eq!(
        d.refused("missing_between", json!({ "file": o["id"], "channels": [temp], "t0": "x", "t1": "1" })),
        "bad time"
    );
    // taken back: the same file id reads as recorded
    let back = d.ok(
        "adjust_apply",
        json!({ "file": o["id"], "adjust": [], "recipes": [], "exclude": [], "progress": "__CHANNEL__:7" }),
    );
    assert_eq!(back["id"], o["id"]);
    let v = d.ok("values_at", at);
    assert_eq!((&v[0]["value"], &v[1]["value"]), (&json!(505.0), &json!(95.0)));
}

#[test]
fn a_table_pages_through_its_rows() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let o = d.open(&csv);
    let (ramp, temp) = (channel(&o, "ramp"), channel(&o, "temp"));
    let span = json!({ "t0": ns(1.0), "t1": ns(3.0) });
    let ask = |offset: u64, limit: u32| json!({ "file": o["id"], "channels": [ramp, temp, 99], "span": span, "offset": offset, "limit": limit });
    let r = rows(&d.raw("rows", ask(48, 4)));
    assert_eq!((r.first, r.total), (148, 200));
    assert_eq!(r.times, [148, 149, 150, 151].map(|i| i * 10_000_000));
    assert_eq!(r.columns[0], [148.0, 149.0, 150.0, 151.0]);
    assert!(r.columns[1][0].is_nan() && r.columns[1][2] == 20.0, "a missing cell is no number");
    assert_eq!(r.columns.len(), 2, "the file has no channel 99");
    // past the end: no rows, and the count still says how many there are
    let r = rows(&d.raw("rows", ask(500, 4)));
    assert_eq!((r.times.len(), r.total), (0, 200));
}

#[test]
fn a_query_filters_sorts_and_steps_through_its_matches() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let o = d.open(&csv);
    let (ramp, temp) = (channel(&o, "ramp"), channel(&o, "temp"));
    let span = json!({ "t0": "0", "t1": ns(10.0) });
    let filters = json!([{ "col": format!("c{temp}"), "expr": "> 90" }]);
    let sort = json!([{ "col": format!("c{ramp}"), "desc": true }]);
    let q = d.ok("table_query", json!({ "file": o["id"], "span": span, "filters": filters, "sort": sort, "token": 1 }));
    assert_eq!(q, json!({ "matched": 10, "total": 1000, "done": true, "hits": 1 }));
    let page = |token: u32| json!({ "file": o["id"], "channels": [ramp], "span": span, "offset": 0, "limit": 3, "query": token });
    let r = rows(&d.raw("rows", page(1)));
    assert_eq!((r.index, r.columns), (vec![509, 508, 507], vec![vec![509.0, 508.0, 507.0]]));
    // the only match runs from row 500, which the sort put last
    let hit = d.ok("table_hit", json!({ "file": o["id"], "token": 1, "k": 0 }));
    assert_eq!(hit, json!({ "t0": ns(5.0), "t1": ns(5.09), "pos": 9 }));
    assert_eq!(d.ok("table_hit", json!({ "file": o["id"], "token": 1, "k": 1 })), json!(null));
    assert_eq!(d.ok("table_hit", json!({ "file": o["id"], "token": 5, "k": 0 })), json!(null));
    let marks = d.ok("table_marks", json!({ "file": o["id"], "token": 1, "t0": "0", "t1": ns(10.0), "widthPx": 100 }));
    assert_eq!(marks, json!({ "hits": [[ns(5.0), ns(5.09)]], "excluded": [] }));

    // the next query replaces it: time filters read in seconds, or in sample numbers when the column shows those
    let by_time = |expr: &str, unit: &str| {
        json!({ "file": o["id"], "span": span, "filters": [{ "col": "t", "expr": expr, "unit": unit }], "sort": [],
                "token": 2, "dropToken": 1 })
    };
    assert_eq!(d.ok("table_query", by_time(">= 9.5", ""))["matched"], 50);
    assert_eq!(d.ok("table_query", by_time(">= 990", "samples"))["matched"], 10);
    let hit = d.ok("table_hit", json!({ "file": o["id"], "token": 2, "k": 0 }));
    assert_eq!(hit["pos"], 0);
    assert_eq!(d.refused("rows", page(1)), "that query is gone");

    // what can't be asked is said, not guessed
    let ask = |col: &str, expr: &str| json!({ "file": o["id"], "span": span, "filters": [{ "col": col, "expr": expr }], "sort": [], "token": 3 });
    assert_eq!(d.refused("table_query", ask("c99", "> 1")), "no column 99");
    assert_eq!(d.refused("table_query", ask("x", "> 1")), "column \"x\"");
    assert!(d.refused("table_query", ask("t", "banana")).contains("banana"));
    assert!(d.ok("filter_check", json!({ "expr": "banana" })).as_str().unwrap().contains("banana"));
    assert_eq!(d.ok("filter_check", json!({ "expr": "> 5 and < 9" })), json!(null));
    d.ok("table_cancel", json!({ "token": 3 })); // nothing runs under it: nothing happens
}

#[test]
fn apply_to_charts_leaves_rows_out_of_that_tab_only() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let o = d.open(&csv);
    let temp = channel(&o, "temp");
    let span = json!({ "t0": "0", "t1": ns(10.0) });
    let mask = |owner: u32, expr: &str| json!({ "file": o["id"], "tab": 1, "owner": owner, "filters": [{ "col": format!("c{temp}"), "expr": expr }], "token": 9 });
    let max = |d: &mut Daemon, tab: u32| {
        d.ok("stats", json!({ "file": o["id"], "channels": [temp], "span": span, "tab": tab }))[0]["max"].clone()
    };
    let m = d.ok("table_mask", mask(1, "< 90"));
    assert_eq!((&m["matched"], &m["total"], &m["done"]), (&json!(940), &json!(1000), &json!(true)));
    assert_eq!((max(&mut d, 1), max(&mut d, 2)), (json!(20.0), json!(95.0)));
    let marks = json!({ "file": o["id"], "t0": "0", "t1": ns(10.0), "widthPx": 1000, "tab": 1 });
    let excluded = d.ok("table_marks", marks.clone())["excluded"].clone();
    assert_eq!(excluded, json!([[ns(1.0), ns(1.49)], [ns(5.0), ns(5.09)]]));
    // clearing the table's filter takes it back, and so does closing the tab
    assert_eq!(d.ok("table_mask", mask(1, ""))["matched"], 0);
    assert_eq!(max(&mut d, 1), 95.0);
    d.ok("table_mask", mask(1, "< 90"));
    d.ok("table_mask", mask(2, "> 0"));
    d.ok("table_unmask", json!({ "file": o["id"], "tab": 1, "owner": 1 }));
    assert_eq!(max(&mut d, 1), 95.0);
    d.ok("table_unmask", json!({ "file": o["id"], "tab": 1 }));
    assert_eq!(d.ok("table_marks", marks)["excluded"], json!([]));
}
