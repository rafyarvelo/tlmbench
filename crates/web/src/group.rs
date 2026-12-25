//! Several files of an export on one timeline: a tab's slots, each with the map from its own clock to the shared one
//! (`tlmbench_core::timemap`). Channels are numbered slot after slot and slot `n` > 1 names its channels `name·n`, as
//! the app's groups do. Every query is answered per file by the same sparse-aware code a single file uses
//! (`ops.rs`): the span goes through the inverse of the file's map, and the times that come back through the map, so
//! changing an alignment rebuilds nothing and the integrity rule (a raw sample or an exact aggregate, never a guess)
//! holds across files.

use serde_json::{Value, json};
use tlmbench_core::Timestamp;
use tlmbench_core::timemap::TimeMap;

use crate::align_core::{self, Aligned, Method, PluginEstimate, Side};
use crate::data::{Ds, State};
use crate::derive::Foreign;

/// A tab's files: `(file id, map)` in slot order, the first being the primary.
pub struct Group {
    pub members: Vec<(u32, TimeMap)>,
}

/// One file of a tab as a query sees it.
pub struct Slot<'a> {
    pub ds: &'a Ds,
    pub map: TimeMap,
    /// The slot's first channel in the group's numbering.
    pub first: usize,
}

/// The slots of `id`: a group's files, or the one file with the identity map.
pub fn slots(st: &State, id: u32) -> Result<Vec<Slot<'_>>, String> {
    let file =
        |f: u32| st.files.get(f as usize).and_then(|x| x.as_ref()).ok_or_else(|| "that file is not open".to_string());
    match st.groups.get(&id) {
        Some(g) => {
            let mut first = 0;
            g.members
                .iter()
                .map(|(f, map)| {
                    let ds = file(*f)?;
                    let s = Slot { ds, map: map.clone(), first };
                    first += ds.info.channels.len();
                    Ok(s)
                })
                .collect()
        }
        None => Ok(vec![Slot { ds: file(id)?, map: TimeMap::identity(), first: 0 }]),
    }
}

/// The slot and the channel's number in its own file.
pub fn route(slots: &[Slot], c: usize) -> Option<(usize, usize)> {
    slots
        .iter()
        .enumerate()
        .find_map(|(i, s)| (c >= s.first && c < s.first + s.ds.info.channels.len()).then(|| (i, c - s.first)))
}

fn knots_in(v: &Value) -> Result<TimeMap, String> {
    let knots: Result<Vec<(i64, i64)>, String> = v
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .map(|k| {
            let at = |i: usize| {
                k.get(i).and_then(Value::as_str).and_then(|s| s.parse::<i64>().ok()).ok_or("a knot is two times")
            };
            Ok((at(0)?, at(1)?))
        })
        .collect();
    TimeMap::new(knots?).map_err(|e| e.to_string())
}

/// The tab as the page's `group_set`, `group_state` and `group_map` answer: the merged channel list and every slot.
pub fn opened(st: &State, id: u32) -> Result<Value, String> {
    let sl = slots(st, id)?;
    let mut info = sl[0].ds.info.clone();
    info.channels.clear();
    for (i, s) in sl.iter().enumerate() {
        for c in &s.ds.info.channels {
            let mut c = c.clone();
            if i > 0 {
                c.name = format!("{}·{}", c.name, i + 1);
            }
            info.channels.push(c);
        }
    }
    // the shared timeline: the primary's start to the last file's end, a file that starts earlier extends the start
    let spans: Vec<Option<(i64, i64)>> =
        sl.iter().map(|s| s.ds.info.t_first.zip(s.ds.info.t_last).map(|(a, b)| s.map.span(a, b))).collect();
    let start = spans.iter().flatten().map(|s| s.0).min();
    let end = spans.iter().flatten().map(|s| s.1).max();
    info.t_first = start;
    info.t_last = end;
    let members =
        st.groups.get(&id).map(|g| g.members.iter().map(|(f, _)| *f).collect::<Vec<_>>()).unwrap_or_else(|| vec![id]);
    let slots: Vec<Value> = sl
        .iter()
        .zip(&members)
        .map(|(s, f)| {
            json!({
                "file": f, "first": s.first, "count": s.ds.info.channels.len(),
                "knots": s.map.knots.iter().map(|(a, b)| [a.to_string(), b.to_string()]).collect::<Vec<_>>(),
                "own": s.ds.info.t_first.zip(s.ds.info.t_last).map(|(a, b)| (a.to_string(), b.to_string())),
            })
        })
        .collect();
    Ok(json!({
        "id": id, "info": info,
        "range": start.zip(end).map(|(a, b)| (a.to_string(), b.to_string())),
        "status": { "state": "built" }, "slots": slots,
    }))
}

/// `group_set`: puts the files in `members` on one timeline (the first is the primary), as the group `group` or a new one.
pub fn set(st: &mut State, group: Option<u32>, members: &Value) -> Result<Value, String> {
    let list = members.as_array().filter(|m| !m.is_empty()).ok_or("A tab needs a file")?;
    let mut parts = Vec::new();
    for m in list {
        let f = m["file"].as_u64().ok_or("no file")? as u32;
        if st.files.get(f as usize).and_then(|x| x.as_ref()).is_none() {
            return Err("that file is not open".into());
        }
        parts.push((f, knots_in(&m["knots"])?));
    }
    // group ids start past the file ids an export can have
    let id = group.unwrap_or_else(|| (1000..).find(|i| !st.groups.contains_key(i)).expect("free id"));
    st.groups.insert(id, Group { members: parts });
    opened(st, id)
}

/// `group_map`: one slot's map replaced (a nudge, a method's result); nothing is rebuilt.
pub fn set_map(st: &mut State, id: u32, slot: usize, knots: &Value) -> Result<Value, String> {
    let map = knots_in(knots)?;
    let g = st.groups.get_mut(&id).ok_or("that tab has one file")?;
    g.members.get_mut(slot).ok_or("no such file in this tab")?.1 = map;
    opened(st, id)
}

/// The other files' channels as a recipe of tab `id`'s primary may name them: `Close·2`, and by the file's short name
/// (`prefixes`, in slot order) `MS Close`. None for a tab of one file.
pub fn foreign<'a>(st: &'a State, id: u32, prefixes: &[String]) -> Vec<Foreign<'a>> {
    let mut out: Vec<Foreign> = Vec::new();
    let mut short: Vec<Foreign> = Vec::new();
    for (i, (f, map)) in st.groups.get(&id).map(|g| g.members.as_slice()).unwrap_or_default().iter().enumerate().skip(1)
    {
        let Some(ds) = st.files.get(*f as usize).and_then(|x| x.as_ref()) else { continue };
        let prefix = prefixes.get(i).map(|p| p.trim()).filter(|p| !p.is_empty());
        for (k, c) in ds.info.channels.iter().enumerate() {
            out.push(Foreign { name: format!("{}·{}", c.name, i + 1), ds, channel: k, map: map.clone() });
            if let Some(p) = prefix {
                short.push(Foreign { name: format!("{p} {}", c.name), ds, channel: k, map: map.clone() });
            }
        }
    }
    out.extend(short);
    out
}

/// The primary, its map and file `slot` of tab `id`: what an alignment method works on.
fn pair(st: &State, id: u32, slot: usize) -> Result<(&Ds, TimeMap, &Ds), String> {
    if !st.groups.contains_key(&id) {
        return Err("that tab has one file".into());
    }
    let sl = slots(st, id)?;
    match sl.get(slot) {
        Some(t) if slot > 0 => Ok((sl[0].ds, sl[0].map.clone(), t.ds)),
        _ => Err("the primary file is what the others line up with".into()),
    }
}

/// A found map as the app's `align_estimate` answers it.
fn found(a: &Aligned) -> Value {
    json!({
        "knots": a.map.knots.iter().map(|(a, b)| [a.to_string(), b.to_string()]).collect::<Vec<_>>(),
        "residuals": a.residuals.iter().map(|(t, r)| json!([t.to_string(), r])).collect::<Vec<_>>(),
        "quality": a.quality, "note": a.note, "channel": a.channel,
    })
}

/// `align_estimate`: what a method finds for file `slot` against the primary, without applying it. `events` holds the
/// two files' own events by name (`[primary's, this file's]`, each `[name, start]`), kept by the page.
pub fn estimate(st: &State, id: u32, slot: usize, method: &Method, events: &Value) -> Result<Value, String> {
    let (r, rmap, t) = pair(st, id, slot)?;
    let list = |i: usize| -> Result<Vec<(String, Timestamp)>, String> {
        let l: Option<Vec<(String, String)>> =
            serde_json::from_value(events[i].clone()).map_err(|e| format!("events: {e}"))?;
        l.unwrap_or_default().into_iter().map(|(n, t)| Ok((n, crate::ops::time(&t)?))).collect()
    };
    let (re, te) = (|| list(0), || list(1));
    let a = align_core::estimate(&Side { rec: r, events: &re }, &rmap, &Side { rec: t, events: &te }, method)?;
    Ok(found(&a))
}

/// What an estimator plugin that reads `channels` is given: a header (the starts-aligned map as its hint, and each
/// series' name and length, the primary's then this file's), then each series' times (i64) and values (f64).
pub fn plugin_input(st: &State, id: u32, slot: usize, channels: &[String]) -> Result<(Value, Vec<u8>), String> {
    let (r, rmap, t) = pair(st, id, slot)?;
    let hint = align_core::starts(r, &rmap, t)?;
    let mut data = Vec::new();
    let mut side = |rec: &Ds, map: Option<&TimeMap>| -> Result<Vec<Value>, String> {
        let series = align_core::plugin_input(rec, map, channels)?;
        Ok(series
            .into_iter()
            .map(|s| {
                s.t.iter().for_each(|t| data.extend_from_slice(&t.to_le_bytes()));
                s.v.iter().for_each(|v| data.extend_from_slice(&v.to_le_bytes()));
                json!({ "name": s.name, "n": s.t.len() })
            })
            .collect())
    };
    let (reference, target) = (side(r, Some(&rmap))?, side(t, None)?);
    let knots: Vec<[String; 2]> = hint.knots.iter().map(|(a, b)| [a.to_string(), b.to_string()]).collect();
    Ok((json!({ "hint": knots, "reference": reference, "target": target }), data))
}

/// What estimator plugin `name` answered, checked as the app checks it.
pub fn plugin_result(name: &str, e: &Value) -> Result<Value, String> {
    let time = |v: &Value| crate::ops::time(v.as_str().unwrap_or_default());
    let rows = |key: &str| e[key].as_array().map(Vec::as_slice).unwrap_or_default();
    let knots: Result<Vec<_>, String> = rows("knots").iter().map(|k| Ok((time(&k[0])?, time(&k[1])?))).collect();
    // a residual or a quality that isn't a number arrives as null
    let number = |v: &Value| v.as_f64().unwrap_or(f64::NAN);
    let residuals: Result<Vec<_>, String> =
        rows("residuals").iter().map(|r| Ok((time(&r[0])?, number(&r[1])))).collect();
    let est = PluginEstimate {
        knots: knots?,
        residuals: residuals?,
        quality: number(&e["quality"]),
        note: e["note"].as_str().map(str::to_owned),
    };
    Ok(found(&align_core::plugin_result(name, est)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tlmbench_core::RateTimes;
    use tlmbench_core::recording::{ChannelInfo, TimeSource};

    pub fn file(n: usize, names: &[&str]) -> Ds {
        let mut d = Ds::new(
            "f",
            "export",
            None,
            n,
            TimeSource::Rate { hz: 1000.0 },
            crate::data::Tm::Rate(RateTimes::from_rate(0, 1000.0, n)),
            names
                .iter()
                .map(|n| ChannelInfo {
                    name: (*n).into(),
                    unit: None,
                    dtype: "f64",
                    category: None,
                    labels: Vec::new(),
                })
                .collect(),
        );
        for c in &mut d.cols {
            c.raw = crate::data::Raw::whole((0..n).map(|i| i as f64).collect());
        }
        for k in 0..d.cols.len() {
            d.build_pyramid(k);
        }
        d
    }

    #[test]
    fn channels_number_slot_after_slot_and_name_by_slot() {
        let mut st = State::default();
        st.files.push(Some(file(1000, &["a", "b"])));
        st.files.push(Some(file(500, &["a"])));
        let g = set(&mut st, None, &json!([{ "file": 0, "knots": [] }, { "file": 1, "knots": [["0", "250000000"]] }]))
            .unwrap();
        let names: Vec<&str> =
            g["info"]["channels"].as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
        assert_eq!(names, ["a", "b", "a·2"]);
        assert_eq!(g["slots"][1]["first"], 2);
        // the shared timeline is the primary's start to the last file's end (file 2 ends 0.25 s + 0.5 s in)
        assert_eq!(g["range"][0], "0");
        assert_eq!(g["range"][1], "999000000");
        let sl = slots(&st, g["id"].as_u64().unwrap() as u32).unwrap();
        assert_eq!(route(&sl, 2), Some((1, 0)));
        assert_eq!(route(&sl, 3), None);
        // a map that runs backwards is refused
        assert!(set(&mut st, None, &json!([{ "file": 0, "knots": [["5", "1"], ["4", "2"]] }])).is_err());
    }

    /// Owner's 6.2 (Dec 14): Apply to charts on a tab of two files left the second file's charts whole.
    #[test]
    fn apply_to_charts_leaves_out_every_files_samples_in_the_rows_time() {
        let mut st = State::default();
        st.files.push(Some(file(1000, &["a"])));
        st.files.push(Some(file(500, &["b"])));
        // b starts 0.25 s along the shared timeline
        let g = set(&mut st, None, &json!([{ "file": 0, "knots": [] }, { "file": 1, "knots": [["0", "250000000"]] }]))
            .unwrap();
        let id = g["id"].as_u64().unwrap();
        let call = |st: &mut State, cmd: &str, a: Value| match crate::ops::dispatch(st, cmd, &a, &[]) {
            Ok(crate::Reply::Json(v)) => v,
            other => panic!("{cmd}: {:?}", other.err()),
        };
        // keep the primary's rows under 500 (0..499 ms): rows 500..999 (0.5..0.999 s) are left out
        let m = call(
            &mut st,
            "table_mask",
            json!({ "file": id, "tab": 1, "owner": 5, "filters": [{ "col": "c0", "expr": "< 500" }], "token": 1 }),
        );
        assert_eq!(m["matched"], 500, "{m}");
        let span = json!({ "t0": "0", "t1": "2000000000" });
        let s = call(&mut st, "stats", json!({ "file": id, "tab": 1, "channels": [0, 1], "span": span }));
        // b's samples at shared 0.5..0.999 s are its own 250..499: 250 left out, 250 kept
        assert_eq!((s[0]["count"].as_u64(), s[1]["count"].as_u64()), (Some(500), Some(250)), "{s}");
        let v = call(&mut st, "values_at", json!({ "file": id, "tab": 1, "channels": [1], "t": "600000000" }));
        assert_eq!(v[0]["value"], Value::Null, "{v}");
        let v = call(&mut st, "values_at", json!({ "file": id, "tab": 1, "channels": [1], "t": "400000000" }));
        assert_eq!(v[0]["value"].as_f64(), Some(150.0), "{v}");
        // another tab is untouched
        let s = call(&mut st, "stats", json!({ "file": id, "tab": 2, "channels": [1], "span": span }));
        assert_eq!(s[0]["count"].as_u64(), Some(500));
    }

    /// Two files that recorded one signal, the second starting 0.4 s into the first by its own clock (which starts at 0).
    fn two() -> (State, u32) {
        let wave = |t: f64| (t * 3.1).sin() + (t * 7.7).cos() + 0.3 * (t * 23.0).sin();
        let mut st = State::default();
        for (n, at) in [(4000, 0.0), (3000, 0.4)] {
            let mut f = file(n, &["sig", "tow"]);
            f.cols[0].raw = crate::data::Raw::whole((0..n).map(|i| wave(at + i as f64 / 1000.0)).collect());
            f.cols[1].raw = crate::data::Raw::whole((0..n).map(|i| 100.0 + at + i as f64 / 1000.0).collect());
            st.files.push(Some(f));
        }
        let g = set(&mut st, Some(7), &json!([{ "file": 0, "knots": [] }, { "file": 1, "knots": [] }])).unwrap();
        assert_eq!(g["id"], 7);
        (st, 7)
    }

    fn ask(st: &mut State, cmd: &str, a: Value) -> Result<Value, String> {
        match crate::ops::dispatch(st, cmd, &a, &[])? {
            crate::Reply::Json(v) => Ok(v),
            crate::Reply::Bytes(b) => {
                let n = u64::from_le_bytes(b[..8].try_into().unwrap()) as usize;
                Ok(json!([serde_json::from_slice::<Value>(&b[8..8 + n]).unwrap(), b[8 + n..].to_vec()]))
            }
        }
    }

    /// A table's summary in a tab of two files: over the rows a filter keeps, the other file's column is the value held at
    /// each row; over a span, the samples of its own file. A scale on that file changes both.
    #[test]
    fn a_tables_summary_covers_both_files() {
        let (mut st, g) = two();
        // file 2 starts 0.4 s along the timeline: its tow reads 100.4 there, as file 1's does
        ask(&mut st, "group_map", json!({ "group": g, "slot": 1, "knots": [["0", "400000000"]] })).unwrap();
        let span = json!({ "t0": "1000000000", "t1": "2000000000" });
        let filters = json!([{ "col": "c1", "expr": ">= 101" }]);
        let all = json!({ "t0": "0", "t1": "9000000000" });
        let q = json!({ "file": g, "span": all, "filters": filters, "sort": [], "token": 5 });
        ask(&mut st, "table_query", q).unwrap();
        let sum = |st: &mut State, query: Value| {
            let a = json!({ "file": g, "channel": 3, "span": span, "query": query, "percentiles": [0.5], "token": 6 });
            ask(st, "table_summary", a).unwrap()
        };
        let near = |v: &Value, want: f64| (v.as_f64().unwrap() - want).abs() < 1e-6;
        // file 1's rows from 1 s on (3,000 of them); file 2's last sample is held after its end at 3.4 s
        let s = sum(&mut st, json!(5));
        assert_eq!(s["count"], 3000, "{s}");
        assert!(near(&s["min"], 101.0) && near(&s["max"], 103.399) && s["minT"] == "1000000000", "{s}");
        let own = sum(&mut st, Value::Null);
        assert_eq!((&own["count"], &own["minT"]), (&json!(1000), &json!("1000000000")), "{own}");
        assert!(near(&own["min"], 101.0) && near(&own["percentiles"][0], 101.4995), "{own}");
        let ten = json!({ "file": 1, "adjust": [{ "channel": "tow", "scale": 10.0 }] });
        ask(&mut st, "apply", ten).unwrap();
        assert!(near(&sum(&mut st, json!(5))["min"], 1010.0) && near(&sum(&mut st, Value::Null)["min"], 1010.0));
    }

    /// The one channel a `missing_between` reply counts, and its count.
    fn counted(v: &Value) -> Option<(u64, u64)> {
        let l = v.as_array().unwrap();
        assert!(l.len() < 2, "{v}");
        l.first().map(|m| (m["channel"].as_u64().unwrap(), m["count"].as_u64().unwrap()))
    }

    /// Where a found map puts the target's start on the shared timeline, in ns.
    fn start(v: &Value) -> i64 {
        knots_in(&v["knots"]).unwrap().apply(0)
    }

    #[test]
    fn every_method_lines_a_file_up_with_the_primary() {
        let (mut st, g) = two();
        let mut find = |method: Value, events: Value| {
            ask(&mut st, "align_estimate", json!({ "group": g, "slot": 1, "method": method, "events": events }))
        };
        let none = Value::Null;
        assert_eq!(start(&find(json!({ "method": "starts" }), none.clone()).unwrap()), 0);
        assert_eq!(start(&find(json!({ "method": "clock" }), none.clone()).unwrap()), 0);
        assert_eq!(start(&find(json!({ "method": "manual", "seconds": 0.25 }), none.clone()).unwrap()), 250_000_000);
        let pairs = json!({ "method": "sync", "pairs": [["0", "400000000"], ["1000000000", "1400000000"]] });
        assert_eq!(start(&find(pairs, none.clone()).unwrap()), 400_000_000);
        // the signal itself, to the sample
        let x = find(json!({ "method": "xcorr", "channel": "sig" }), none.clone()).unwrap();
        assert!((start(&x) - 400_000_000).abs() < 1_000_000, "{x}");
        assert!(x["quality"].as_f64().unwrap() > 0.99 && x["channel"] == "sig", "{x}");
        assert!(x["note"].as_str().unwrap().starts_with("Matched on sig: +400."), "{x}");
        // a time both files record
        let t = find(json!({ "method": "timesource", "channel": "tow" }), none.clone()).unwrap();
        assert!((start(&t) - 400_000_000).abs() < 1_000, "{t}");
        // events of the same name, kept by the page
        let ev = json!([
            [["go", "900000000"], ["x", "5"], ["go", "1900000000"]],
            [["go", "500000000"], ["go", "1500000000"]]
        ]);
        let e = find(json!({ "method": "events", "name": null }), ev).unwrap();
        assert_eq!((start(&e), e["note"].as_str()), (400_000_000, Some("Paired 2 “go” events")));
        // what can't be done says why
        let why = |r: Result<Value, String>| r.unwrap_err();
        assert_eq!(
            why(find(json!({ "method": "events", "name": null }), none.clone())),
            "No event with the same name in both files"
        );
        assert_eq!(
            why(find(json!({ "method": "xcorr", "channel": "no" }), none.clone())),
            "Both files need a channel named no"
        );
        assert!(
            why(find(json!({ "method": "plugin", "name": "p" }), none.clone()))
                .starts_with("No alignment plugin named p")
        );
        assert!(
            why(find(json!({ "method": "events", "name": null }), json!([[["go", "soon"]], []])))
                .contains("not a time")
        );
        for (group, slot, w) in
            [(g, 0, "the primary file"), (g, 2, "the primary file"), (3, 1, "that tab has one file")]
        {
            let a = json!({ "group": group, "slot": slot, "method": { "method": "starts" } });
            assert!(why(ask(&mut st, "align_estimate", a)).starts_with(w));
        }
    }

    #[test]
    fn an_estimator_plugin_gets_what_it_asks_for_and_its_answer_is_checked() {
        let (mut st, g) = two();
        set_map(&mut st, g, 0, &json!([["0", "1000"]])).unwrap();
        let r = ask(&mut st, "align_plugin_input", json!({ "group": g, "slot": 1, "channels": ["tow"] })).unwrap();
        assert_eq!(
            r[0],
            json!({ "hint": [["0", "1000"]], "reference": [{ "name": "tow", "n": 4000 }], "target": [{ "name": "tow", "n": 3000 }] })
        );
        let b: Vec<u8> = serde_json::from_value(r[1].clone()).unwrap();
        assert_eq!(b.len(), 16 * 7000);
        let i = |k: usize| i64::from_le_bytes(b[8 * k..8 * k + 8].try_into().unwrap());
        // the primary's times on the shared timeline, then its values; the other file's on its own clock
        assert_eq!((i(0), i(1), f64::from_bits(i(4000) as u64)), (1000, 1_001_000, 100.0));
        assert_eq!((i(8000), f64::from_bits(i(11_000) as u64)), (0, 100.4));
        let e = ask(&mut st, "align_plugin_input", json!({ "group": g, "slot": 1, "channels": ["zz"] })).unwrap_err();
        assert_eq!(e, "Both files need a channel named zz");
        let mut answer = |e: Value| ask(&mut st, "align_plugin_result", json!({ "name": "p", "estimate": e }));
        let ok = answer(
            json!({ "knots": [["0", "5"]], "residuals": [["1", 2.0], ["2", null]], "quality": null, "note": "hi" }),
        );
        assert_eq!(
            ok.unwrap(),
            json!({ "knots": [["0", "5"]], "residuals": [["1", 2.0]], "quality": 0.0, "note": "hi", "channel": null })
        );
        let bad = answer(json!({ "knots": [["5", "0"], ["1", "1"]], "residuals": [], "quality": 1.0 })).unwrap_err();
        assert!(bad.starts_with("p returned a bad map: "), "{bad}");
        assert!(answer(json!({ "knots": [["x", "0"]] })).unwrap_err().contains("not a time"));
    }

    #[test]
    fn the_primarys_recipes_read_the_other_files_channels() {
        let mut st = State::default();
        st.files.push(Some(file(6, &["a"])));
        let mut slow = file(4, &["a", "b"]);
        // 2 ms a sample
        slow.tm = crate::data::Tm::Rate(RateTimes::from_rate(0, 500.0, 4));
        slow.info.time = TimeSource::Rate { hz: 500.0 };
        slow.refresh();
        st.files.push(Some(slow));
        // file 2 starts 2 ms after file 1
        let g = set(&mut st, Some(9), &json!([{ "file": 0, "knots": [] }, { "file": 1, "knots": [["0", "2000000"]] }]))
            .unwrap();
        let g = g["id"].as_u64().unwrap();
        let recipe = |name: &str, expr: &str| json!({ "name": name, "expr": expr });
        let library = json!([recipe("held", "`b·2` + 0"), recipe("diff", "a - `Slow a`"), recipe("none", "`b·3`")]);
        let w = json!({ "file": 0, "group": g, "prefixes": ["Fast", "Slow"], "library": library, "recipes": ["held", "diff", "none"] });
        let r = ask(&mut st, "apply", w.clone()).unwrap();
        let of = |st: &State, c: usize| -> Vec<f64> {
            let d = st.files[0].as_ref().unwrap();
            (0..d.len).map(|i| d.cols[c].raw.get(i).unwrap()).collect()
        };
        // on file 1's samples, each at file 2's last one (its first before it starts, as in the app)
        assert_eq!(of(&st, 1), [0.0, 0.0, 0.0, 0.0, 1.0, 1.0]);
        assert_eq!(of(&st, 2), [0.0, 1.0, 2.0, 3.0, 3.0, 4.0]);
        assert_eq!(r["skipped"][0], json!({ "name": "none", "why": "There's no channel called b·3" }));
        // the dialog's check reads them too, asked for the tab; a file on its own has no others
        let mut check = |file: u64, expr: &str| {
            ask(&mut st, "derive_check", json!({ "file": file, "expr": expr, "env": {}, "prefixes": ["Fast", "Slow"] }))
                .unwrap()
        };
        assert_eq!(check(g, "`Slow b` * 1")["preview"]["values"], 6);
        assert_eq!(check(0, "`Slow b` * 1")["error"]["msg"], "There's no channel called Slow b");
        // a channel's missing samples are counted in its own file: file 2's sample at 2 ms on its clock is at 4 ms here
        let gone = json!({ "file": 1, "adjust": [{ "channel": "a", "values": [1.0] }] });
        ask(&mut st, "apply", gone).unwrap();
        let mut missing = |t0: &str, t1: &str| {
            ask(&mut st, "missing_between", json!({ "file": g, "channels": [0, 3], "t0": t0, "t1": t1 })).unwrap()
        };
        assert_eq!(counted(&missing("0", "4000000")), Some((3, 1)));
        assert_eq!(counted(&missing("0", "3000000")), None);
        // and the file is still open after a recipe that fails
        assert!(ask(&mut st, "apply", json!({ "file": 0, "adjust": [{ "channel": "a", "when": "a <" }] })).is_err());
        assert_eq!(st.files[0].as_ref().unwrap().len, 6);
    }
}
