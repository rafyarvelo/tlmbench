//! Recipes and derived channels, events, and checks on a file.

use serde_json::{Value, json};

use crate::daemon::{Daemon, channel, flight, ns};

fn recipe(name: &str, expr: &str, automatic: bool) -> Value {
    json!({ "recipe": { "name": name, "expr": expr, "automatic": automatic } })
}

fn apply(d: &mut Daemon, file: &Value, recipes: &[&str], exclude: &[&str]) -> Value {
    let args = json!({ "file": file, "recipes": recipes, "exclude": exclude, "progress": "__CHANNEL__:7" });
    let o = d.ok("derive_apply", args);
    d.built(&o);
    o
}

#[test]
fn a_recipe_adds_its_channel_and_says_why_it_cannot() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    d.ok("recipe_save", recipe("Double", "ramp * 2", false));
    d.ok("recipe_save", recipe("Mode off", "mode - 1", true));
    d.ok("recipe_save", recipe("Fuel", "fuel_kg * 2", false));
    // the automatic one is there from the start, after the file's own channels
    let o = d.open(&csv);
    let own = channel(&o, "Mode off");
    assert_eq!(o["derived"], json!([{ "channel": own, "name": "Mode off", "expr": "mode - 1", "automatic": true }]));
    assert_eq!(own, o["info"]["channels"].as_array().unwrap().len() - 1);

    let o = apply(&mut d, &o["id"], &["Double", "Fuel", "Gone"], &["Mode off"]);
    assert_eq!(o["derived"].as_array().unwrap().len(), 1);
    let v = d.ok("values_at", json!({ "file": o["id"], "channels": [channel(&o, "Double")], "t": ns(3.0) }));
    assert_eq!(v[0]["value"], 600.0);
    let skipped = o["skipped"].as_array().unwrap();
    let why = |n: &str| skipped.iter().find(|s| s["name"] == n).unwrap()["why"].as_str().unwrap().to_owned();
    assert_eq!(why("Gone"), "There is no recipe with that name");
    assert!(why("Fuel").contains("fuel_kg"), "{}", why("Fuel"));

    // none left: the file's own channels
    let o = apply(&mut d, &o["id"], &[], &["Mode off"]);
    assert_eq!(o["derived"], json!([]));
    let none = json!({ "file": 99, "recipes": [], "exclude": [], "progress": "__CHANNEL__:7" });
    assert_eq!(d.refused("derive_apply", none), "that file is not open");
}

/// Apply to charts on, a derived channel added, the table closed, the derived channel removed: the charts, Measure and
/// Stats went back to the file as it was masked before, with no table left to say so or take it back.
#[test]
fn rows_a_table_left_out_are_not_back_once_the_derived_channels_go() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    d.ok("recipe_save", recipe("Double", "ramp * 2", false));
    let o = d.open(&csv);
    let ramp = channel(&o, "ramp");
    let mask = json!({ "file": o["id"], "tab": 1, "owner": 0, "filters": [{ "col": format!("c{ramp}"), "expr": "< 500" }], "token": 1 });
    let max = |d: &mut Daemon| {
        let span = json!({ "t0": "0", "t1": ns(10.0) });
        d.ok("stats", json!({ "file": o["id"], "tab": 1, "channels": [ramp], "span": span }))[0]["max"].clone()
    };
    let all = max(&mut d);
    d.ok("table_mask", mask.clone());
    let left = max(&mut d);
    assert!(left.as_f64() < all.as_f64() && left.as_f64() < Some(500.0), "{left} of {all}");

    // the table masks the file it now sees too, and takes that back when it closes
    apply(&mut d, &o["id"], &["Double"], &[]);
    d.ok("table_mask", mask);
    assert_eq!(max(&mut d), left);
    d.ok("table_unmask", json!({ "file": o["id"], "tab": 1, "owner": 0 }));
    assert_eq!(max(&mut d), all);
    apply(&mut d, &o["id"], &[], &[]);
    assert_eq!(max(&mut d), all);
}

#[test]
fn the_recipe_library_saves_renames_and_travels() {
    let mut d = Daemon::start();
    assert!(d.refused("recipe_save", recipe("Bad", "ramp * (", false)).contains("(at "));
    d.ok("recipe_save", recipe("One", "a + 1", false));
    let mut rename = recipe("Uno", "a + 1", false);
    rename["replacing"] = json!("One");
    d.ok("recipe_save", rename);
    let names = |d: &mut Daemon| -> Vec<String> {
        let l = d.ok("recipes_list", json!({}));
        l.as_array().unwrap().iter().map(|r| r["name"].as_str().unwrap().to_owned()).collect()
    };
    assert_eq!(names(&mut d), ["Uno"]);
    let text = d.ok("recipes_export", json!({ "names": [] }));
    d.ok("recipe_delete", json!({ "name": "Uno" }));
    assert!(names(&mut d).is_empty());
    assert_eq!(d.ok("recipes_import", json!({ "text": text })), json!(["Uno"]));
    assert_eq!(names(&mut d), ["Uno"]);
    assert!(d.ask("recipes_import", json!({ "text": "not a recipe" })).is_err());
}

#[test]
fn the_derive_dialog_previews_or_points_at_the_mistake() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let o = d.open(&csv);
    let r = d.ok("derive_check", json!({ "file": o["id"], "expr": "ramp + 1" }));
    assert!(r["error"].is_null() && r["preview"].is_object(), "{r}");
    let r = d.ok("derive_check", json!({ "file": o["id"], "expr": "ramp + nothing" }));
    assert!(r["preview"].is_null());
    assert_eq!(r["error"]["at"], 7, "{r}");
    // a value label from Settings reads as its number
    d.ok("set_expr_env", json!({ "labels": [{ "channel": "mode", "text": "cruise", "value": 1.0 }], "limits": [] }));
    d.ok("recipe_save", recipe("Cruising", "mode == 'cruise'", false));
    let o = apply(&mut d, &o["id"], &["Cruising"], &[]);
    let c = channel(&o, "Cruising");
    let at = |d: &mut Daemon, t: f64| {
        d.ok("values_at", json!({ "file": o["id"], "channels": [c], "t": ns(t) }))[0]["value"].clone()
    };
    assert_eq!((at(&mut d, 1.0), at(&mut d, 5.0), at(&mut d, 8.0)), (json!(0.0), json!(1.0), json!(0.0)));
}

#[test]
fn events_are_kept_with_the_file_and_signed() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let o = d.open(&csv);
    let event = |id: &str, t: f64| json!({ "file": o["id"], "event": { "id": id, "name": id, "start": ns(t), "duration": "0" } });
    d.ok("event_save", event("late", 5.0));
    let l = d.ok("event_save", event("early", 1.0));
    assert_eq!((&l[0]["id"], &l[1]["id"]), (&json!("early"), &json!("late")), "in start order");
    assert_eq!(l[0]["by"], "tester");
    let mut noted = event("early", 1.0);
    noted["event"]["note"] = json!("Checked:\nfine");
    assert_eq!(d.ok("event_save", noted)[0]["note"], "Checked:\nfine");
    let l = d.ok("event_delete", json!({ "file": o["id"], "id": "late" }));
    assert_eq!(l.as_array().unwrap().len(), 1);
    // the file closed and opened again still has it
    d.ok("close", json!({ "file": o["id"] }));
    let o = d.open(&csv);
    assert_eq!(d.ok("events_list", json!({ "file": o["id"] })), l);
    // a marked channel's changes are the file's own events
    let l = d.ok("file_events", json!({ "file": o["id"], "channels": ["mode", "nothing"] }));
    let l = l.as_array().unwrap();
    let starts: Vec<&Value> = l.iter().map(|e| &e["start"]).collect();
    assert!(starts.contains(&&json!(ns(4.0))) && starts.contains(&&json!(ns(7.0))), "{starts:?}");
    assert!(l.iter().all(|e| e["source"] == "file"));
}

fn set(name: &str, checks: Value) -> Value {
    json!({ "set": { "schema": 1, "name": name, "runs_on_any_file": true, "check": checks } })
}

#[test]
fn check_sets_run_on_the_open_file_and_on_a_folders_files() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let cold = d.write("cold.csv", flight().replace(",95\n", ",21\n"));
    let other = d.write("other.csv", "time,x\n0,1\n1,2\n2,3\n");
    d.ok(
        "check_set_save",
        set(
            "Limits",
            json!([
                { "name": "Cool", "expect": "temp < 90" },
                { "name": "Cruise", "kind": "rule", "expect": "mode == 1", "category": "phase" },
            ]),
        ),
    );
    let o = d.open(&csv);
    let run = json!({ "file": o["id"], "sets": ["Limits", "Gone"] });
    let r = d.ok("checks_run", run.clone());
    assert_eq!(r.as_array().unwrap().len(), 1, "a set that isn't there is left out");
    let outcomes = &r[0]["result"]["outcomes"];
    assert_eq!((&outcomes[0]["verdict"], &outcomes[0]["count"]), (&json!("fail"), &json!(1)));
    assert_eq!((&outcomes[1]["verdict"], &outcomes[1]["count"]), (&json!("mark"), &json!(1)));
    assert_eq!(outcomes[0]["worst"], 95.0);
    let starts: Vec<&Value> = r[0]["events"].as_array().unwrap().iter().map(|e| &e["start"]).collect();
    assert!(starts.contains(&&json!(ns(5.0))) && starts.contains(&&json!(ns(4.0))), "{starts:?}");
    assert_eq!(d.ok("checks_run", run), r, "the kept result reads the same");

    // files that aren't open: a pass, and one with none of the set's channels, which it isn't for
    let r = d.ok("checks_run_path", json!({ "path": cold, "sets": ["Limits"] }));
    assert_eq!(r[0]["result"]["outcomes"][0]["verdict"], "pass");
    assert_eq!(d.ok("checks_run_path", json!({ "path": other, "sets": ["Limits"] })), json!([]));
    // no set is for the file: it isn't even opened (it doesn't exist)
    let missing = d.data().join("missing.csv");
    assert_eq!(d.ok("checks_run_path", json!({ "path": missing, "sets": ["Gone"] })), json!([]));
    assert!(d.ask("checks_run_path", json!({ "path": missing, "sets": ["Limits"] })).is_err());

    // the editor's preview of one row, not kept
    let p = d.ok("check_preview", json!({ "file": o["id"], "check": { "name": "x", "expect": "ramp <" } }));
    assert_eq!(p["verdict"], "err");
    let p = d.ok("check_preview", json!({ "file": o["id"], "check": { "name": "x", "expect": "max(ramp) < 999" } }));
    assert_eq!((&p["verdict"], &p["value"]), (&json!("fail"), &json!(999.0)));

    let mut rename = set("Bounds", json!([]));
    rename["replacing"] = json!("Limits");
    d.ok("check_set_save", rename);
    let names = |d: &mut Daemon| {
        let l = d.ok("check_sets_list", json!({}));
        l.as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap().to_owned()).collect::<Vec<_>>()
    };
    assert_eq!(names(&mut d), ["Bounds"]);
    d.ok("check_set_delete", json!({ "name": "Bounds" }));
    assert!(names(&mut d).is_empty());
}

#[test]
fn checks_read_your_value_labels_and_limits_and_count_the_edge() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let labels = json!([{ "channel": "mode", "text": "cruise", "value": 1.0 }]);
    let limits = json!([{ "channel": "temp", "alarm": false, "lo": null, "hi": 90.0 }]);
    d.ok("set_expr_env", json!({ "labels": labels, "limits": limits }));
    d.ok(
        "check_set_save",
        set(
            "Edges",
            json!([
                { "name": "At most 95", "expect": "temp <= 95" },
                { "name": "Under 95", "expect": "temp < 95" },
                { "name": "Below 700 in cruise", "expect": "ramp < 700", "when": "mode == 'cruise'" },
                { "name": "Hot", "kind": "rule", "expect": "past_warn(temp)" },
            ]),
        ),
    );
    let o = d.open(&csv);
    let r = d.ok("checks_run", json!({ "file": o["id"], "sets": ["Edges"] }));
    let got: Vec<_> = r[0]["result"]["outcomes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| (o["verdict"].as_str().unwrap().to_owned(), o["count"].as_u64().unwrap()))
        .collect();
    assert_eq!(got, [("pass".into(), 0), ("fail".into(), 1), ("pass".into(), 0), ("mark".into(), 1)]);
}
