//! A tab of several files on one timeline: its channels, its time maps, and what reads across the files.

use serde_json::{Value, json};
use tlmbench_core::wire;

use crate::daemon::{Daemon, channel, flight, ns, rows};

/// Two flights in one tab, the second `shift` seconds later on the shared clock: `(group, first, second)`.
fn two(d: &mut Daemon, shift: f64) -> (Value, Value, Value) {
    let (a, b) = (d.write("a.csv", flight()), d.write("b.csv", flight().replace(",95\n", ",60\n")));
    let (a, b) = (d.open(&a), d.open(&b));
    let knots = json!([["0", ns(shift)], [ns(1.0), ns(1.0 + shift)]]);
    let members = json!([{ "file": a["id"], "knots": [] }, { "file": b["id"], "knots": knots }]);
    let g = d.ok("group_set", json!({ "members": members, "progress": "__CHANNEL__:8" }));
    (g, a, b)
}

#[test]
fn two_files_share_a_timeline() {
    let mut d = Daemon::start();
    let (g, a, b) = two(&mut d, 5.0);
    assert_eq!(g["range"], json!(["0", ns(14.99)]));
    let slots = g["slots"].as_array().unwrap();
    let n = a["info"]["channels"].as_array().unwrap().len();
    assert_eq!((&slots[1]["file"], &slots[1]["first"], &slots[1]["count"]), (&b["id"], &json!(n), &json!(n)));
    assert_eq!(slots[1]["own"], json!(["0", ns(9.99)]), "its own times stay its own");
    let (ramp, temp) = (channel(&a, "ramp"), channel(&a, "temp"));

    // at 7 s of the shared clock the second file is at its own 2 s
    let v = d.ok("values_at", json!({ "file": g["id"], "channels": [ramp, n + ramp, 99], "t": ns(7.0) }));
    assert_eq!((&v[0]["value"], &v[1]["value"], v.as_array().unwrap().len()), (&json!(700.0), &json!(200.0), 2));
    assert_eq!(v[1]["t"], ns(7.0));
    // its spike shows at 10 s, in the statistics' times and in the drawn view
    let span = json!({ "t0": ns(9.0), "t1": ns(11.0) });
    let s = d.ok("stats", json!({ "file": g["id"], "channels": [n + temp], "span": span }));
    assert_eq!((&s[0]["max"], &s[0]["maxT"]), (&json!(60.0), &json!(ns(10.0))));
    let pane = json!({ "id": 1, "channels": [temp, n + temp], "t0": ns(9.0), "t1": ns(11.0), "widthPx": 100 });
    let b = wire::decode_batch(&d.raw("view", json!({ "file": g["id"], "generation": 1, "entries": [pane] }))).unwrap();
    assert_eq!(b.entries[0].1.traces[1].y_max, 60.0);
    // gauges, XY and the spectrum take a channel of either file
    let f = d.ok(
        "widgets_frame",
        json!({ "file": g["id"], "t": ns(7.0), "view": span, "widgets": [{ "channel": n + ramp }] }),
    );
    assert_eq!(f["widgets"][0]["value"], 200.0);
    let ask = json!({ "x": ramp, "ys": [n + ramp], "grid": [100, 100] });
    let xy = d.raw("xy_points", json!({ "file": g["id"], "span": { "t0": ns(5.0), "t1": ns(9.0) }, "ask": ask }));
    assert_eq!(&xy[..4], b"TLMX");
    assert!(u32::from_le_bytes(xy[52..56].try_into().unwrap()) > 0, "the files overlap from 5 s to 10 s");
    let s = d.ok("spectrum", json!({ "file": g["id"], "channels": [n + temp], "t0": ns(5.0), "t1": ns(14.0) }));
    assert_eq!(s[0]["channel"], n + temp);
    let ask = json!({ "file": g["id"], "channel": n + temp, "t0": ns(0.0), "t1": ns(15.0), "ask": { "cols": 15, "rows": 9 } });
    let s = d.raw("spectrogram", ask);
    let (cols, rows) = (s[4] as usize, s[8] as usize);
    let blank = |j: usize| {
        s[104 + 4 * j * rows..][..4 * rows].chunks_exact(4).all(|x| f32::from_le_bytes(x.try_into().unwrap()).is_nan())
    };
    assert!(cols == 15 && blank(2) && !blank(9), "the second file starts at 5 s");
}

/// A tab put together while its files are still being summarized opens at once and says how far the files are, counted
/// over all of them, until they are done; then its statistics are there.
#[test]
fn a_tab_of_files_still_being_prepared_says_how_far_they_are() {
    // each file waits 0.4 s once it is summarized
    let mut d = Daemon::with(|_, c| {
        c.env("TLMBENCH_SLOW_BUILD", "400");
    });
    let mut members = Vec::new();
    for name in ["a.csv", "b.csv"] {
        let path = d.write(name, flight());
        let o = d.ok("open", json!({ "path": path, "progress": "__CHANNEL__:7" }));
        members.push(json!({ "file": o["id"], "knots": [] }));
    }
    let g = d.ok("group_set", json!({ "members": members, "progress": "__CHANNEL__:8" }));
    let span = json!({ "t0": "0", "t1": ns(9.99) });
    let stats = json!({ "file": g["id"], "channels": [0], "span": span });
    assert!(d.ok("stats", stats.clone()).is_null(), "it opened before its files were done");
    d.until("the tab says that both files are done", |d| {
        let _ = d.ok("group_state", json!({ "group": g["id"] }));
        d.messages(8).iter().any(|m| m["done"] == 2000)
    });
    let said: Vec<u64> = d.messages(8).iter().map(|m| m["done"].as_u64().unwrap()).collect();
    assert!(d.messages(8).iter().all(|m| m["total"] == 2000 && m["error"].is_null()), "{:?}", d.messages(8));
    assert!(said.is_sorted() && said.iter().any(|&n| n < 2000), "{said:?}");
    assert!(!d.ok("stats", stats).is_null());
}

#[test]
fn a_table_holds_the_other_files_columns_at_its_rows() {
    let mut d = Daemon::start();
    let (g, a, _) = two(&mut d, 5.0);
    let n = a["info"]["channels"].as_array().unwrap().len();
    let ramp = channel(&a, "ramp");
    let span = json!({ "t0": ns(6.0), "t1": ns(8.0) });
    let page = |query: Value| json!({ "file": g["id"], "channels": [ramp, n + ramp], "span": span, "offset": 0, "limit": 2, "query": query });
    let r = rows(&d.raw("rows", page(Value::Null)));
    assert_eq!(r.columns, [[600.0, 601.0], [100.0, 101.0]]);
    // filtered by the other file's column, and masked by it
    let filters = json!([{ "col": format!("c{}", n + ramp), "expr": ">= 150" }]);
    let q = json!({ "file": g["id"], "span": span, "filters": filters, "sort": [], "token": 1 });
    assert_eq!(d.ok("table_query", q)["matched"], 150, "from 6.5 s, where the second file is at 150");
    let r = rows(&d.raw("rows", page(json!(1))));
    assert_eq!((r.index, r.columns), (vec![650, 651], vec![vec![650.0, 651.0], vec![150.0, 151.0]]));
    let m = d.ok("table_mask", json!({ "file": g["id"], "tab": 1, "owner": 1, "filters": filters, "token": 2 }));
    assert_eq!((&m["done"], &m["total"]), (&json!(true), &json!(1000)));
}

#[test]
fn a_nudge_moves_one_file_and_a_method_only_suggests() {
    let mut d = Daemon::start();
    let (g, a, b) = two(&mut d, 5.0);
    let moved = json!([["0", ns(-1.0)], [ns(1.0), "0"]]);
    let m = d.ok("group_map", json!({ "group": g["id"], "slot": 1, "knots": moved }));
    assert_eq!((&m["range"], &m["slots"][1]["knots"]), (&json!([ns(-1.0), ns(9.99)]), &moved));
    assert_eq!(d.ok("group_state", json!({ "group": g["id"] }))["range"], m["range"]);
    let bad = json!({ "group": g["id"], "slot": 7, "knots": [] });
    assert_eq!(d.refused("group_map", bad), "no such file in this tab");
    assert_eq!(d.refused("group_state", json!({ "group": 99 })), "that tab has one file");

    // both flights have the same ramp: the match is at no shift, and the tab keeps the nudge until told
    let method = json!({ "method": "starts" });
    let e = d.ok("align_estimate", json!({ "group": g["id"], "slot": 1, "method": method }));
    assert_eq!(e["knots"][0][0], e["knots"][0][1], "both start at 0: no shift");
    assert_eq!(d.ok("group_state", json!({ "group": g["id"] }))["range"], m["range"]);
    let first = d.refused("align_estimate", json!({ "group": g["id"], "slot": 0, "method": method }));
    assert_eq!(first, "the primary file is what the others line up with");

    // a tab needs files, and open ones
    assert_eq!(d.refused("group_set", json!({ "members": [], "progress": "__CHANNEL__:8" })), "A tab needs a file");
    let gone = json!([{ "file": 99, "knots": [] }]);
    assert_eq!(
        d.refused("group_set", json!({ "members": gone, "progress": "__CHANNEL__:8" })),
        "that file is not open"
    );
    let odd = json!([{ "file": a["id"], "knots": [] }, { "file": b["id"], "knots": [["x", "1"]] }]);
    assert!(d.refused("group_set", json!({ "members": odd, "progress": "__CHANNEL__:8" })).starts_with("time \"x\""));
}

#[test]
fn a_recipe_of_the_first_file_reads_the_second_by_its_short_name() {
    let mut d = Daemon::start();
    let (g, a, _) = two(&mut d, 5.0);
    let r = d.ok("derive_check", json!({ "file": g["id"], "expr": "ramp - \"B ramp\"", "prefixes": ["A", "B"] }));
    assert!(r["preview"].is_object(), "{r}");
    d.ok("recipe_save", json!({ "recipe": { "name": "Behind", "expr": "ramp - \"B ramp\"" } }));
    let args = json!({ "file": a["id"], "recipes": ["Behind"], "exclude": [], "group": g["id"], "prefixes": ["A", "B"],
                       "progress": "__CHANNEL__:7" });
    let o = d.ok("derive_apply", args);
    assert_eq!(o["skipped"], json!([]));
    // 5 s later at 100 Hz: 500 rows behind
    let v = d.ok("values_at", json!({ "file": o["id"], "channels": [channel(&o, "Behind")], "t": ns(8.0) }));
    assert_eq!(v[0]["value"], 500.0);
}

#[test]
fn an_alignment_is_kept_for_the_pair() {
    let mut d = Daemon::start();
    let (_, a, b) = two(&mut d, 5.0);
    let folder = d.data();
    let find = json!({ "folder": folder, "primary": a["id"], "file": b["id"] });
    assert_eq!(d.ok("timemap_find", find.clone()), json!(null));
    let knots = json!([["0", "5000000000"], ["1000000000", "6000000000"]]);
    let map = json!({ "folder": folder, "primary": a["id"], "file": b["id"], "method": "manual", "seconds": 5.0, "locked": true, "knots": knots });
    d.ok("timemap_save", json!({ "map": map }));
    d.ok("timemap_save", json!({ "map": map })); // the same again changes nothing
    let kept: Vec<_> = std::fs::read_dir(d.home().join("cache/timemaps")).unwrap().flatten().collect();
    assert_eq!(kept.len(), 1);
    let m = d.ok("timemap_find", find);
    assert_eq!(
        (&m["method"], &m["seconds"], &m["locked"], &m["knots"]),
        (&json!("manual"), &json!(5.0), &json!(true), &knots)
    );
    let other_way = json!({ "folder": folder, "primary": b["id"], "file": a["id"] });
    assert_eq!(d.ok("timemap_find", other_way), json!(null));
    let mut bad = map;
    bad["knots"] = json!([["zero", "1"]]);
    assert!(d.ask("timemap_save", json!({ "map": bad })).is_err());
}
