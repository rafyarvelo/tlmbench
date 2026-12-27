//! A folder's shared configuration: Share, Use the folder's, Export, and what the page is told about the folder.

use serde_json::{Value, json};

use crate::daemon::{Daemon, flight, ns};

/// What the page sends as yours: a category, a widget, an icon, a layout and the open recording.
fn own(file: &Value) -> Value {
    json!({
        "categories": [{ "id": "burn", "name": "Burn", "color": "#ff8800" }],
        "widgets": [{ "id": "bar", "name": "Bar", "svg": "<svg xmlns=\"http://www.w3.org/2000/svg\"/>" }],
        "icons": [{ "name": "flame", "svg": "<svg xmlns=\"http://www.w3.org/2000/svg\"/>" }],
        "views": [{ "file": "mine.tlmview.json", "view": { "schema": 1, "name": "mine", "panes": [] } }],
        "recordings": [{ "name": "flight.csv", "file": file }],
        "channels": { "temp": { "unit": "degC", "decimals": 1 } },
    })
}

fn keys(scan: &Value) -> Vec<String> {
    let rows = scan["rows"].as_array().unwrap();
    rows.iter().map(|r| format!("{}:{}", r["kind"].as_str().unwrap(), r["key"].as_str().unwrap())).collect()
}

#[test]
fn sharing_writes_what_was_picked_and_a_teammate_can_use_it() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let folder = d.data();
    d.ok("recipe_save", json!({ "recipe": { "name": "Double", "expr": "ramp * 2" } }));
    let o = d.open(&csv);
    let event = json!({ "id": "e1", "name": "Launch", "start": ns(2.0), "duration": "0" });
    d.ok("event_save", json!({ "file": o["id"], "event": event }));
    let mine = own(&o["id"]);
    let scan = d.ok("config_scan", json!({ "folder": folder, "own": mine }));
    assert_eq!((&scan["writable"], &scan["git"]), (&json!(true), &json!(false)));
    assert!(scan["rows"].as_array().unwrap().iter().all(|r| r["state"] == "new"), "{scan}");
    let all = keys(&scan);
    for kind in ["views:", "events:", "categories:", "recipes:", "widgets:", "icons:", "channels:"] {
        assert!(all.iter().any(|k| k.starts_with(kind)), "{kind} in {all:?}");
    }
    assert!(!folder.join(".tlmbench").exists(), "looking writes nothing");

    // one thing picked: that one alone
    let recipe: Vec<&String> = all.iter().filter(|k| k.starts_with("recipes:")).collect();
    let wrote = d.ok("config_share", json!({ "folder": folder, "own": mine, "keys": recipe }));
    assert_eq!(wrote.as_array().unwrap().len(), 1, "{wrote}");
    d.ok("config_share", json!({ "folder": folder, "own": mine, "keys": all }));
    let scan = d.ok("config_scan", json!({ "folder": folder, "own": mine }));
    assert!(scan["rows"].as_array().unwrap().iter().all(|r| r["state"] == "same"), "{scan}");
    let view: Value =
        serde_json::from_slice(&std::fs::read(folder.join(".tlmbench/views/mine.tlmview.json")).unwrap()).unwrap();
    assert_eq!(view["by"], "tester", "a shared layout says who shared it");

    // the teammate: another app with nothing of its own, pointed at the folder
    let mut t = Daemon::start();
    let used = t.ok("config_use", json!({ "folder": folder }));
    assert_eq!((&used["recipes"], &used["problems"]), (&json!(["Double"]), &json!([])));
    assert_eq!(used["from"]["categories"][0]["name"], "Burn");
    let o = t.open(&csv);
    let l = t.ok("events_list", json!({ "file": o["id"] }));
    assert_eq!((&l[0]["name"], &l[0]["by"]), (&json!("Launch"), &json!("tester")));
    // taken for good: only what was picked comes back
    let pick: Vec<&String> =
        all.iter().filter(|k| ["recipes:", "categories:", "views:"].iter().any(|p| k.starts_with(p))).collect();
    let p = t.ok("config_pull", json!({ "folder": folder, "own": {}, "keys": pick }));
    assert_eq!(p["taken"], json!(["recipes/double.toml"]), "the rest is the settings' to keep");
    assert_eq!(p["from"]["categories"][0]["id"], "burn");
    assert_eq!(
        (&p["from"]["widgets"], &p["from"]["icons"], &p["from"]["channels"]),
        (&json!([]), &json!([]), &json!({}))
    );
    assert_eq!(p["views"][0]["file"], "mine.tlmview.json");
    // the other way round: a widget, an icon and the channels, without the categories and layouts
    let pick: Vec<&String> =
        all.iter().filter(|k| ["widgets:", "icons:", "channels:"].iter().any(|p| k.starts_with(p))).collect();
    let p = t.ok("config_pull", json!({ "folder": folder, "own": {}, "keys": pick }));
    assert_eq!((&p["from"]["categories"], &p["views"]), (&json!([]), &json!([])), "{p}");
    assert!(p["from"]["widgets"].as_array().unwrap().len() == 1 && p["from"]["icons"].as_array().unwrap().len() == 1);
    assert!(!p["from"]["channels"].as_object().unwrap().is_empty());
    t.ok("config_use", json!({ "folder": null }));
    assert_eq!(t.ok("recipes_list", json!({}))[0]["name"], "Double", "it stays without the folder");
}

#[test]
fn a_folder_without_configuration_or_with_a_broken_file_says_so() {
    let mut d = Daemon::start();
    let folder = d.data();
    let u = d.ok("config_use", json!({ "folder": folder }));
    assert_eq!((&u["dir"], &u["writable"], &u["recipes"]), (&json!(null), &json!(true), &json!([])));
    d.write(".tlmbench/recipes/bad.toml", "name = ");
    let u = d.ok("config_use", json!({ "folder": folder }));
    assert!(u["problems"][0]["path"].as_str().unwrap().contains("bad.toml"), "{u}");
}

#[test]
fn layouts_are_shared_by_name_only() {
    let mut d = Daemon::start();
    let folder = d.data();
    let share = |file: &str| json!({ "folder": folder, "file": file, "view": { "name": "one" } });
    assert_eq!(d.ok("shared_views", json!({ "folder": folder })), json!([]));
    d.ok("share_view", share("one.tlmview.json"));
    d.write(".tlmbench/views/broken.tlmview.json", "{");
    d.write(".tlmbench/views/readme.txt", "x");
    let l = d.ok("shared_views", json!({ "folder": folder }));
    assert_eq!(l.as_array().unwrap().len(), 2);
    assert!(l[0]["view"].is_null() && l[0]["error"].is_string(), "the broken one says why");
    assert_eq!((&l[1]["view"]["name"], &l[1]["view"]["by"]), (&json!("one"), &json!("tester")));
    for bad in ["../out.tlmview.json", "one.json", ""] {
        assert!(d.refused("share_view", share(bad)).ends_with("isn't a view file name"), "{bad}");
    }
}

#[test]
fn a_renamed_recording_keeps_its_shared_events() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let folder = d.data();
    let o = d.open(&csv);
    let event = json!({ "id": "e1", "name": "Launch", "start": ns(2.0), "duration": "0" });
    d.ok("event_save", json!({ "file": o["id"], "event": event }));
    let mine = json!({ "recordings": [{ "name": "flight.csv", "file": o["id"] }] });
    let all = keys(&d.ok("config_scan", json!({ "folder": folder, "own": mine })));
    d.ok("config_share", json!({ "folder": folder, "own": mine, "keys": all }));
    let now = json!([{ "name": "flight-7.csv", "file": o["id"] }]);
    let r = d.ok("shared_renames", json!({ "folder": folder, "recordings": now }));
    assert_eq!((&r[0]["from"], &r[0]["to"]), (&json!("flight.csv"), &json!("flight-7.csv")));
    assert_eq!(d.ok("shared_renames_apply", json!({ "folder": folder, "recordings": now })), 1);
    assert_eq!(d.ok("shared_renames", json!({ "folder": folder, "recordings": now })), json!([]));
}

#[test]
fn everything_exports_to_a_folder_of_its_own() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let o = d.open(&csv);
    let mine = own(&o["id"]);
    d.ok("config_mirror", json!({ "own": mine }));
    let out = d.dir.path().canonicalize().unwrap().join("mine");
    let wrote = d.ok("config_export", json!({ "out": out, "own": mine }));
    assert!(wrote.as_array().unwrap().iter().any(|f| f.as_str().unwrap().ends_with("mine.tlmview.json")), "{wrote}");
}

#[test]
fn gitignore_gains_only_the_lines_it_lacks() {
    let mut d = Daemon::start();
    let folder = d.data();
    let args = json!({ "folder": folder, "lines": ["*.csv", " ", "*.tlm"] });
    assert_eq!(d.refused("config_gitignore", args.clone()), "that folder isn't a git repository");
    d.write(".git/HEAD", "ref: refs/heads/main\n");
    d.write(".gitignore", "target\n*.csv");
    assert_eq!(d.ok("config_gitignore", args.clone()), json!(["*.tlm"]));
    assert_eq!(std::fs::read_to_string(folder.join(".gitignore")).unwrap(), "target\n*.csv\n*.tlm\n");
    assert_eq!(d.ok("config_gitignore", args), json!([]));
    assert_eq!(d.ok("config_scan", json!({ "folder": folder, "own": {} }))["git"], true);
}
