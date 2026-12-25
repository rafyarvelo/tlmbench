//! Rules and checks on a file opened in the page: the app's own code (`crates/store/src/checks_core.rs`, included as
//! source) over the samples the page holds, so a set gives the verdicts here that it gives in the app. The rows read the
//! file's own channels, adjusted (scale, offset, missing values), and the library's recipes by name, as the app's do: a
//! derived channel on show is not read, its recipe is.
//!
//! The page runs them in a Worker of its own: [`source`] says which channels a set of rows reads, [`column`] hands
//! them over a stretch at a time, and the Worker's core runs [`run`] on what it was given.

use serde_json::{Value, json};
use tlmbench_core::recording::TimeSource;
use tlmbench_expr::{CHUNK, Recipe};

use crate::checks_core::{self, Check, CheckSet, SetResult, events_of, prepare, rollup, run_check, run_check_swept};
use crate::data::{Ds, State, Tm};
use crate::derive::{DsEnv, ExprEnvIn};

fn file(st: &State, k: u32) -> Result<&Ds, String> {
    st.files.get(k as usize).and_then(|f| f.as_ref()).ok_or_else(|| "that file is not open".to_string())
}

/// The file's own channels, as they are adjusted, with the labels and limits expressions can name.
fn env<'a>(d: &'a Ds, names: &ExprEnvIn) -> DsEnv<'a> {
    DsEnv::new(d, d.cols.iter().take(d.base).map(|c| c.raw.slice(d.len)).collect()).with(names)
}

/// Runs `sets` on file `k`: for each that is for the file, its results and the read-only events they make (the app's
/// `checks_run`). `counted` leaves out a set for any file where none of its rows can run, as a folder run does.
pub fn run(
    st: &State,
    k: u32,
    sets: &[CheckSet],
    library: &[Recipe],
    names: &ExprEnvIn,
    counted: bool,
) -> Result<Value, String> {
    let d = file(st, k)?;
    let env = env(d, names);
    let t_first = d.info.t_first.unwrap_or(0);
    let mut out = Vec::new();
    for set in sets.iter().filter(|s| s.is_for(&d.info.path)) {
        let outcomes: Vec<_> =
            set.checks.iter().map(|row| run_check_swept(&env, row, t_first, library, CHUNK)).collect();
        let result = SetResult { set: set.name.clone(), rollup: rollup(set, &outcomes), outcomes };
        if counted && !set.counts(&result) {
            continue;
        }
        let events = events_of(set, &result);
        out.push(json!({ "set": set.name, "result": result, "events": events, "t_first": t_first.to_string() }));
    }
    Ok(json!(out))
}

/// One row on file `k`: the editor's preview (the app's `check_preview`).
pub fn one(st: &State, k: u32, row: &Check, library: &[Recipe], names: &ExprEnvIn) -> Result<Value, String> {
    let d = file(st, k)?;
    Ok(json!(run_check(&env(d, names), row, d.info.t_first.unwrap_or(0), library)))
}

/// What the page hands its checks Worker: the file as `open_export` takes one (slot 0, its own channels, no samples yet)
/// and `reads`, the channels these rows read, through the recipes they name.
pub fn source(st: &State, k: u32, rows: &[Check], library: &[Recipe]) -> Result<Value, String> {
    let d = file(st, k)?;
    let own = &d.info.channels[..d.base];
    let time = match (&d.info.time, &d.tm) {
        (TimeSource::Rate { hz }, Tm::Rate(r)) => json!({ "kind": "rate", "t0": r.t0.to_string(), "hz": hz }),
        // rows with no time are a second apart to an expression, whichever way they are told
        (_, Tm::Rate(r)) => json!({ "kind": "rate", "t0": r.t0.to_string(), "hz": 1.0 }),
        (_, Tm::Col(_)) => json!({ "kind": "column" }),
    };
    let mut reads: Vec<usize> = Vec::new();
    let env = env(d, &ExprEnvIn::default());
    for text in rows.iter().flat_map(|r| [Some(&r.expect), r.when.as_ref()]).flatten() {
        // a row that can't run reads nothing: the Worker's core says why, from the channels' names alone
        let Ok(e) = prepare(text, library, &env) else { continue };
        for n in e.names().iter().flat_map(|n| n.split('|')) {
            if let Some(c) = own.iter().position(|c| c.name == n.trim())
                && !reads.contains(&c)
            {
                reads.push(c);
            }
        }
    }
    reads.sort_unstable();
    let channels: Vec<Value> = own.iter().map(|c| json!({ "name": c.name, "labels": c.labels })).collect();
    Ok(json!({
        "file": { "k": 0, "samples": d.len, "time": time, "channels": channels, "path": d.info.path, "part": d.info.part, "format": d.info.format },
        "reads": reads,
    }))
}

/// Samples `a..b` of a channel as f64, or of the times (`None`) as i64 nanoseconds, little-endian: what `put_raw` and
/// `put_times` read.
pub fn column(st: &State, k: u32, channel: Option<usize>, a: usize, b: usize) -> Result<Vec<u8>, String> {
    let d = file(st, k)?;
    let (a, b) = (a.min(d.len), b.min(d.len));
    match (channel, &d.tm) {
        (None, Tm::Col(t)) => Ok(t.get(a..b).ok_or("no such samples")?.iter().flat_map(|t| t.to_le_bytes()).collect()),
        (None, Tm::Rate(_)) => Ok(Vec::new()),
        (Some(c), _) => {
            let v = d.cols.get(c).and_then(|c| c.raw.slice(d.len)).ok_or("no such channel")?;
            Ok(v.get(a..b).ok_or("no such samples")?.iter().flat_map(|v| v.to_le_bytes()).collect())
        }
    }
}

/// A set as the page keeps it: named, with this version's schema.
pub fn keep(set: &Value) -> Result<CheckSet, String> {
    let mut s: CheckSet = serde_json::from_value(set.clone()).map_err(|e| e.to_string())?;
    if s.name.trim().is_empty() {
        return Err("A check set needs a name".into());
    }
    s.schema = checks_core::SCHEMA;
    Ok(s)
}

/// The sets in a folder's `.tlmbench/checks/`, by the texts of its files in name order (a later file wins a name); one
/// that doesn't read is left out.
pub fn shared(texts: impl Iterator<Item = String>) -> Vec<CheckSet> {
    let mut out: Vec<CheckSet> = Vec::new();
    for s in texts.filter_map(|t| checks_core::from_toml(&t).ok()) {
        match out.iter_mut().find(|o| o.name == s.name) {
            Some(o) => *o = s,
            None => out.push(s),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;
    use crate::{Reply, call_native};

    /// The recordings, sets and recipes the app's results are kept for (its README says who is held to them).
    fn agree() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../store/tests/agree")
    }

    fn read(rel: &str) -> Vec<u8> {
        std::fs::read(agree().join(rel)).unwrap()
    }

    fn json_of(rel: &str) -> Value {
        serde_json::from_slice(&read(rel)).unwrap()
    }

    fn call(cmd: &str, args: Value, bin: &[u8]) -> Value {
        match call_native(cmd, &args, bin).unwrap_or_else(|e| panic!("{cmd}: {e}")) {
            Reply::Json(v) => v,
            Reply::Bytes(b) => json!(b.len()),
        }
    }

    fn bytes(cmd: &str, args: Value) -> Vec<u8> {
        match call_native(cmd, &args, &[]).unwrap_or_else(|e| panic!("{cmd}: {e}")) {
            Reply::Bytes(b) => b,
            Reply::Json(v) => panic!("{cmd}: {v}"),
        }
    }

    /// The folder's `.tlmbench/`, as the page reads one from its handle.
    fn folder() -> Value {
        let mut files = serde_json::Map::new();
        for dir in ["checks", "recipes"] {
            for f in std::fs::read_dir(agree().join(".tlmbench").join(dir)).unwrap() {
                let p = f.unwrap().path();
                let name = format!("{dir}/{}", p.file_name().unwrap().to_str().unwrap());
                files.insert(name, json!(std::fs::read_to_string(&p).unwrap()));
            }
        }
        call("config_of", json!({ "files": files }), &[])
    }

    /// Two values alike: text, whole numbers and shapes exactly, other numbers to 1e-12 (a sine's or a logarithm's last
    /// digit is the platform's).
    fn alike(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| alike(a, b)),
            (Value::Object(a), Value::Object(b)) => {
                a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| alike(v, w)))
            }
            (Value::Number(x), Value::Number(y)) => {
                let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
                x == y || (x - y).abs() <= 1e-12 * x.abs().max(y.abs())
            }
            _ => a == b,
        }
    }

    /// What the page's checks Worker does with a file: the core is given the channels its rows read, a stretch at a time.
    fn handed_over(from: u32, to: u32, rows: &[Value], library: &Value) -> Value {
        let s = call("checks_source", json!({ "file": from, "rows": rows, "library": library }), &[]);
        let mut file = s["file"].clone();
        file["k"] = json!(to);
        let n = file["samples"].as_u64().unwrap() as usize;
        call("open_export", json!({ "file": file }), &[]);
        let step = 700;
        for a in (0..n).step_by(step) {
            let t = bytes("column", json!({ "file": from, "channel": null, "from": a, "to": a + step }));
            call("put_times", json!({ "file": to }), &t);
            for c in s["reads"].as_array().unwrap() {
                let v = bytes("column", json!({ "file": from, "channel": c, "from": a, "to": a + step }));
                call("put_raw", json!({ "file": to, "chan": c }), &v);
            }
        }
        s["reads"].clone()
    }

    #[test]
    fn the_page_gives_the_apps_verdicts() {
        let (cases, want, shared) = (json_of("cases.json"), json_of("expected.json"), folder());
        let (sets, library) = (&shared["checks"], &shared["recipes"]);
        assert_eq!(sets.as_array().unwrap().len(), 4, "a set of a later schema is left out");
        assert_eq!(library.as_array().unwrap().len(), 2, "a recipe file that doesn't read is left out");
        let rows: Vec<Value> =
            sets.as_array().unwrap().iter().flat_map(|s| s["check"].as_array().unwrap().clone()).collect();
        let mut seen = 0;
        for (i, case) in cases["cases"].as_array().unwrap().iter().enumerate() {
            let (name, file) = (case["name"].as_str().unwrap(), case["file"].as_str().unwrap());
            let (here, there) = (2 * i as u32, 2 * i as u32 + 1);
            call("import_file", json!({ "file": here, "path": format!("local://agree/{file}") }), &read(file));
            // with the recipes on show as derived channels, as a tab has them: a check reads the recipe, not the channel
            let on_show = call(
                "apply",
                json!({ "file": here, "adjust": case["adjust"], "library": library, "env": cases["env"] }),
                &[],
            );
            let derived = on_show["derived"].as_array().unwrap().len();
            assert_eq!(derived, usize::from(file == "flight.csv"), "{name}: Power is automatic");
            let reads = handed_over(here, there, &rows, library);
            // the time column and Power, on show here, are read by no row
            if file == "flight.csv" {
                assert_eq!(reads, json!([1, 2, 3, 4, 5, 6]), "{name}: only the channels the rows read are handed over");
            }
            for at in [here, there] {
                let args = json!({ "file": at, "sets": sets, "library": library, "env": cases["env"] });
                let got = call("checks_run", args, &[]);
                let got = got.as_array().unwrap();
                let want = want[name].as_object().unwrap();
                assert_eq!(got.len(), want.len(), "{name}: the sets for this file");
                for g in got {
                    let w = &want[g["set"].as_str().unwrap()];
                    for (a, b) in g["result"]["outcomes"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .zip(w["result"]["outcomes"].as_array().unwrap())
                    {
                        assert!(alike(a, b), "{name}, {at}: {}\n got {a}\nwant {b}", g["set"]);
                        seen += 1;
                    }
                    for part in ["result", "events", "t_first"] {
                        assert!(alike(&g[part], &w[part]), "{name}, {at}: {}'s {part}", g["set"]);
                    }
                }
            }
        }
        assert!(seen > 200, "{seen} outcomes compared");
    }

    /// The app's `a_long_gap_does_not_make_a_bad_value_count_for_longer`, here and in the checks Worker.
    #[test]
    fn a_long_gap_does_not_make_a_bad_value_count_for_longer() {
        let row = |i: usize| {
            let t = i as f64 / 100.0 + if i < 1000 { 0.0 } else { 3600.0 };
            format!("{t:.2},{}\n", if i == 500 { 90 } else { 20 })
        };
        let csv = "time,temp\n".to_string() + &(0..2000).map(row).collect::<String>();
        call("import_file", json!({ "file": 0, "path": "local://hole.csv" }), csv.as_bytes());
        let check = |grace: f64| json!({ "name": "k", "expect": "temp < 80", "grace": grace });
        handed_over(0, 1, &[check(0.0)], &json!([]));
        for file in [0, 1] {
            let one = |grace: f64| {
                call("check_preview", json!({ "file": file, "check": check(grace), "library": [], "env": {} }), &[])
            };
            assert_eq!(one(0.2)["verdict"], "pass");
            let o = one(0.0);
            assert_eq!((o["count"].as_u64(), o["verdict"].as_str()), (Some(1), Some("fail")));
            assert!((o["secs"].as_f64().unwrap() - 0.01).abs() < 1e-9, "{o}");
        }
    }

    #[test]
    fn a_folder_run_leaves_out_a_set_where_nothing_runs() {
        call("import_file", json!({ "file": 0, "path": "local://runs/a.csv" }), b"time,v\n0,1\n1,5\n2,1\n");
        let set = |name: &str, expect: &str, any: bool| json!({ "schema": 1, "name": name, "runs_on_any_file": any, "check": [{ "name": "k", "expect": expect }] });
        let mut other = set("Others", "v < 3", true);
        other["files"] = json!(["b*.csv"]);
        let sets =
            json!([set("Here", "v < 3", true), set("Not here", "w < 3", true), set("Attached", "w < 3", false), other]);
        let names = |counted: bool| -> Vec<String> {
            let args = json!({ "file": 0, "sets": sets, "library": [], "env": {}, "counted": counted });
            let r = call("checks_run", args, &[]);
            r.as_array().unwrap().iter().map(|r| r["set"].as_str().unwrap().to_owned()).collect()
        };
        assert_eq!(names(false), ["Here", "Not here", "Attached"], "a set for other files never runs");
        assert_eq!(names(true), ["Here", "Attached"], "nor, in a folder run, one for any file with nothing to run");
        // the editor's preview: one row
        let row = json!({ "name": "k", "expect": "v < 3" });
        let o = call("check_preview", json!({ "file": 0, "check": row, "library": [], "env": {} }), &[]);
        assert_eq!(
            (o["verdict"].as_str(), o["count"].as_u64(), o["worst"].as_f64()),
            (Some("fail"), Some(1), Some(5.0))
        );
    }

    #[test]
    fn the_channels_handed_over_are_the_ones_the_rows_read() {
        let mut st = State::default();
        let csv = b"time,a,b,c,d\n0,1,2,3,4\n1,1,2,3,4\n";
        crate::import::import_file(&mut st, 0, "x.csv", csv, None).unwrap();
        let row = |expect: &str, when: Option<&str>| Check {
            expect: expect.into(),
            when: when.map(str::to_owned),
            ..Check::default()
        };
        let recipe = |name: &str, expr: &str| Recipe {
            name: name.into(),
            expr: expr.into(),
            unit: None,
            category: None,
            decimals: None,
            automatic: false,
        };
        let library = [recipe("R", "c + S"), recipe("S", "d * 2")];
        // the time is channel 0, a to d are 1 to 4
        let reads = |rows: &[Check]| source(&st, 0, rows, &library).unwrap()["reads"].clone();
        assert_eq!(reads(&[row("b > 1", Some("a == 1"))]), json!([1, 2]));
        assert_eq!(reads(&[row("R > 1", None)]), json!([3, 4]), "through the recipes it names");
        assert_eq!(reads(&[row("\"x|b\" > 1", None)]), json!([2]), "the name of several that the file has");
        // a row that can't run, or can't be read, needs nothing
        assert_eq!(reads(&[row("nope > a", None), row("a >", None), row("1 > 0", Some("nope"))]), json!([]));
        assert!(source(&st, 7, &[], &[]).is_err() && column(&st, 7, None, 0, 1).is_err());
        // a stretch past the end is what there is of it; a channel the file lacks is an error
        assert_eq!(column(&st, 0, Some(2), 1, 9).unwrap(), 2f64.to_le_bytes());
        assert_eq!(column(&st, 0, None, 1, 9).unwrap(), 1_000_000_000i64.to_le_bytes());
        assert!(column(&st, 0, Some(9), 0, 1).is_err());
        // and so is one that ends before it starts
        assert!(column(&st, 0, None, 1, 0).is_err() && column(&st, 0, Some(1), 1, 0).is_err());
        // a file sampled at a rate has no times to hand over: its rate says them
        crate::import::import_file(&mut st, 1, "even.csv", b"a\n1\n2\n", None).unwrap();
        assert!(column(&st, 1, None, 0, 2).unwrap().is_empty());
        assert_eq!(source(&st, 1, &[], &[]).unwrap()["file"]["time"]["kind"], "rate");
    }

    #[test]
    fn a_set_is_kept_named_and_goes_to_toml_and_back() {
        let e = call_native("check_set_keep", &json!({ "set": { "schema": 1, "name": " " } }), &[]).err();
        assert_eq!(e.as_deref(), Some("A check set needs a name"));
        assert!(call_native("check_set_keep", &json!({ "set": { "name": 3 } }), &[]).is_err());
        let set = json!({ "schema": 0, "name": "Mine", "check": [{ "name": "k", "expect": "v < 3" }] });
        let kept = call("check_set_keep", json!({ "set": set }), &[]);
        assert_eq!((kept["schema"].as_u64(), kept["check"][0]["severity"].as_str()), (Some(1), Some("fail")));
        let text = call("check_set_to_toml", json!({ "set": kept }), &[]);
        assert_eq!(call("check_set_from_toml", json!({ "text": text }), &[]), kept);
        let later = call_native("check_set_from_toml", &json!({ "text": "schema = 9\nname = \"x\"\n" }), &[]).err();
        assert!(later.unwrap().contains("schema 9 isn't supported"));
    }

    #[test]
    fn a_file_recorded_at_a_rate_is_handed_over_with_it() {
        let meta = json!({ "samples": 4, "time": { "kind": "rate", "t0": "500", "hz": 50.0 }, "channels": [{ "name": "v" }], "format": "demo" });
        let bin: Vec<u8> = [1f64, 2.0, 9.0, 1.0].iter().flat_map(|v| v.to_le_bytes()).collect();
        call("import_columns", json!({ "file": 0, "path": "a.demo", "meta": meta }), &bin);
        let row = json!({ "name": "k", "expect": "v < 3" });
        handed_over(0, 1, std::slice::from_ref(&row), &json!([]));
        let one =
            |file: u32| call("check_preview", json!({ "file": file, "check": row, "library": [], "env": {} }), &[]);
        assert_eq!(one(0), one(1));
        assert_eq!(one(1)["verdict"], "fail");
    }

    #[test]
    fn a_command_asked_wrong_is_an_error() {
        call("import_file", json!({ "file": 0, "path": "local://a.csv" }), b"time,v\n0,1\n1,5\n");
        let right = [
            ("checks_run", json!({ "file": 0, "sets": [], "library": [], "env": {} })),
            (
                "check_preview",
                json!({ "file": 0, "check": { "name": "k", "expect": "v > 0" }, "library": [], "env": {} }),
            ),
            ("checks_source", json!({ "file": 0, "rows": [], "library": [] })),
            ("column", json!({ "file": 0, "channel": 1, "from": 0, "to": 2 })),
            ("check_set_from_toml", json!({ "text": "schema = 1\nname = \"x\"\n" })),
            ("check_set_to_toml", json!({ "set": { "schema": 1, "name": "x" } })),
        ];
        for (cmd, args) in right {
            assert!(call_native(cmd, &args, &[]).is_ok(), "{cmd}");
            for k in args.as_object().unwrap().keys() {
                let mut wrong = args.clone();
                wrong[k] = json!({ "no": 1.5 });
                if k == "env" {
                    wrong[k] = json!({ "labels": 1 });
                }
                assert!(call_native(cmd, &wrong, &[]).is_err(), "{cmd} with a wrong {k}");
                if k == "file" {
                    wrong[k] = json!(99);
                    assert!(call_native(cmd, &wrong, &[]).is_err(), "{cmd} on a file that isn't open");
                }
            }
        }
    }

    #[test]
    fn a_later_file_of_a_folder_wins_a_name() {
        let set = |detail: &str| format!("schema = 1\nname = \"S\"\ndetail = \"{detail}\"\n");
        let got = shared([set("1s"), "nonsense".into(), set("2s")].into_iter());
        assert_eq!(got.iter().map(|s| s.detail.as_deref()).collect::<Vec<_>>(), [Some("2s")]);
        let r = |x: &str| format!("schema = 1\n[[recipe]]\nname = \"R\"\nexpr = \"{x}\"\n");
        let got = crate::derive::shared_recipes([r("a"), "nonsense".into(), r("b")].into_iter());
        assert_eq!(got.iter().map(|r| r.expr.as_str()).collect::<Vec<_>>(), ["b"]);
    }
}
