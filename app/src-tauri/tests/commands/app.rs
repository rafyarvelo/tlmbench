//! The app around the recordings: settings shared by the windows, the windows themselves, the cache, and what a build
//! or a launch says of itself.

use std::path::PathBuf;

use serde_json::{Value, json};

use crate::daemon::{Daemon, flight, ns};

/// Builds the plugins the tests use, as the plugin crate's own tests do.
#[path = "../../../../crates/plugin/tests/common/mod.rs"]
pub mod plugins;

#[test]
fn two_windows_settings_merge_and_each_hears_of_the_others() {
    let mut d = Daemon::start();
    let mut other = d.connect();
    assert_eq!(d.ok("settings_get", json!({})), json!(null));
    d.ok("settings_save", json!({ "changes": "{\"theme\":\"dark\"}" }));
    assert_eq!(other.event("settings-changed")["from"], "main");
    other.ask("settings_save", json!({ "changes": "{\"gaps\":\"connect\"}" })).unwrap();
    let text = d.ok("settings_get", json!({}));
    let all: Value = serde_json::from_str(text.as_str().unwrap()).unwrap();
    assert_eq!(all, json!({ "theme": "dark", "gaps": "connect" }));
    assert!(d.refused("settings_save", json!({ "changes": "[1]" })).contains("JSON object"));
}

#[test]
fn a_tab_moves_to_a_window_that_holds_its_file() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let o = d.open(&csv);
    let mut other = d.connect();
    let me = other.label.clone();
    let tab = json!({ "to": me, "tab": { "name": "flight" }, "hold": [o["id"]] });
    d.ok("tab_send", tab);
    assert_eq!(d.ok("holders", json!({ "file": o["id"] })), json!([me]));
    d.ok("close", json!({ "file": o["id"] }));
    let at = json!({ "file": o["id"], "channels": [0], "t": ns(1.0) });
    assert!(other.ask("values_at", at.clone()).is_ok(), "the file stays open for the window that has it");
    other.ask("close", json!({ "file": o["id"] })).unwrap();
    assert!(other.ask("values_at", at).is_err());

    // a new window is told what it opens with, once, and holds it from the start
    let o = d.open(&csv);
    let new = d.ok(
        "window_new",
        json!({ "handoff": { "tab": 1 }, "hold": [o["id"]], "frame": { "x": 5, "y": 6, "w": 700, "h": 500 } }),
    );
    assert_eq!(d.ok("holders", json!({ "file": o["id"] })), json!([new]));
    assert_eq!(d.ok("window_take", json!({})), json!(null), "it is not this window's");
    assert!(d.ok("window_frame", json!({})).is_object());
    d.ok("window_place", json!({ "frame": { "x": 1, "y": 2, "w": 800, "h": 600 } }));
    assert_eq!(d.ok("window_at", json!({ "x": -5000, "y": -5000 })), json!(null));
    // linked time views reach the others with the sender's name
    d.ok("link_send", json!({ "view": [1, 2] }));
    let e = other.event("view-linked");
    assert_eq!((&e["from"], &e["view"]), (&json!("main"), &json!([1, 2])));
}

#[test]
fn the_cache_is_measured_limited_and_cleared() {
    let mut d = Daemon::start();
    let csv = d.write("flight.csv", flight());
    let o = d.open(&csv);
    let i = d.ok("cache_info", json!({}));
    assert_eq!(i["path"], json!(d.home().join("cache")));
    assert!(i["bytes"].as_u64().unwrap() > 0);
    d.ok("cache_limits", json!({ "capGb": 3.0, "keepNewest": false, "trim": true }));
    assert_eq!(d.ok("cache_info", json!({}))["cap"], json!(3u64 << 30));
    assert!(d.home().join("cache/limits.json").is_file(), "the command line reads the same limit");
    // an open file keeps its part of the cache; closed, it goes
    let c = d.ok("cache_clear", json!({}));
    assert_eq!((&c["entries"], &c["keptFiles"]), (&json!(0), &json!(1)));
    d.ok("close", json!({ "file": o["id"] }));
    d.until("the closed file's part goes", |d| d.ok("cache_clear", json!({}))["keptFiles"] == 0);
    assert_eq!(d.ok("cache_info", json!({}))["bytes"], 0);
    let u = d.ok("usage", json!({}));
    assert!(u["memory"].as_u64().unwrap() > 1 << 20 && u["chunkBudget"].as_u64().unwrap() > 0);
}

#[test]
fn reset_removes_only_the_kinds_picked() {
    let mut d = Daemon::start();
    d.ok("recipe_save", json!({ "recipe": { "name": "Double", "expr": "a * 2" } }));
    d.ok("check_set_save", json!({ "set": { "schema": 1, "name": "Limits", "check": [] } }));
    assert_eq!(d.refused("reset_app", json!({ "kinds": ["everything"] })), "nothing to reset called everything");
    let gone = d.ok("reset_app", json!({ "kinds": ["profiles", "recipes", "events", "alignments"] }));
    assert_eq!(gone, json!(["recipes"]), "what wasn't there isn't said to be removed");
    assert_eq!(d.ok("recipes_list", json!({})), json!([]));
    assert_eq!(d.ok("check_sets_list", json!({})).as_array().unwrap().len(), 1);
    assert_eq!(d.ok("reset_app", json!({ "kinds": ["checks"] })), json!(["checks"]));
}

#[test]
fn plugins_are_read_from_your_folder_and_the_open_ones() {
    let mut d = Daemon::start();
    assert_eq!(d.ok("plugins_list", json!({})), json!([]));
    d.write(".tlmbench/plugins/broken.wasm", "not a component");
    let folder = d.data();
    d.ok("config_use", json!({ "folder": folder }));
    // a shared plugin loads only from a folder you trust, and one that doesn't load says why
    let untrusted = d.ok("plugins_scan", json!({}));
    assert_eq!(untrusted.as_array().unwrap().len(), 1, "{untrusted}");
    let trusted = d.ok("plugins_scan", json!({ "nativeOn": [], "trusted": [folder.join(".tlmbench/plugins")] }));
    assert_ne!(trusted, untrusted);
    assert_eq!(d.ok("plugins_list", json!({})), trusted);
}

#[test]
fn a_development_build_says_what_it_lacks() {
    let mut d = Daemon::start();
    assert!(d.refused("manual_open", json!({ "online": false })).starts_with("This build has no manual"));
    assert!(d.refused("notices_open", json!({})).starts_with("This build has no notices"));
    assert_eq!(d.ok("opened_take", json!({})), json!([]));
    assert_eq!(d.ok("browser_access", json!({ "on": null })), json!(null));
    let url = d.ok("browser_access", json!({ "on": true }));
    assert!(url.as_str().unwrap().contains("/?token="));
    assert_eq!(d.ok("browser_access", json!({ "on": null })), url, "asked again, it is the same address");
}

#[test]
fn a_launch_opens_its_file_or_runs_a_gate() {
    let mut d = Daemon::start();
    assert_eq!(d.ok("launch", json!({}))["file"], json!(null));
    let manifest = d.write("m.json", "[1]");
    assert_eq!(d.ok("gate_manifest", json!({ "path": manifest })), json!([1]));
    let bad = d.write("bad.json", "[");
    assert!(d.refused("gate_manifest", json!({ "path": bad })).contains("bad.json"));
    assert!(d.refused("gate_manifest", json!({ "path": d.data().join("gone") })).contains("gone"));

    // the file named on the command line, by its whole path
    let mut d = Daemon::with(|home, c| {
        std::fs::write(home.join("flight.csv"), flight()).unwrap();
        c.arg("flight.csv");
    });
    let home = d.home();
    assert_eq!(d.ok("launch", json!({}))["file"], json!(home.join("flight.csv")));
    // each gate by its variable
    for (vars, want) in [
        (vec![("TLMBENCH_GATE", "a")], json!(["a", "1", null])),
        (vec![("TLMBENCH_GATE2", "a"), ("TLMBENCH_GATE2_MODE", "first")], json!(["a", "2", "first"])),
        (vec![("TLMBENCH_GATE3", "a"), ("TLMBENCH_GATE3_DESCRIPTOR", "d")], json!(["a", "3", "d"])),
        (vec![("TLMBENCH_GATE4", "a")], json!(["a", "4", null])),
        (vec![("TLMBENCH_SELFTEST", "a")], json!(["a", "self", null])),
        (vec![("TLMBENCH_GATEPERF", "a"), ("TLMBENCH_GATEPERF_MODE", "table")], json!(["a", "perf", "table"])),
    ] {
        let mut d = Daemon::with(|_, c| {
            c.envs(vars.clone());
        });
        let l = d.ok("launch", json!({}));
        assert_eq!(json!([l["file"], l["gate"], l["gateMode"]]), want, "{vars:?}");
    }
}

#[test]
fn a_page_of_another_site_is_refused_even_with_the_token() {
    let mut d = Daemon::start();
    assert!(d.knock("token=t", Some("https://example.com")).is_none());
    assert!(d.knock("token=t", Some("http://localhost.example.com")).is_none(), "a name that only starts like ours");
    assert!(d.knock("token=t", Some("http://127.0.0.1:5173")).is_some());
    assert!(d.knock("token=t", Some("http://localhost")).is_some());
    // a window made for a page is the one the page gets
    let new = d.ok("window_new", json!({ "handoff": { "tab": 7 } }));
    let mut page = d.knock(&format!("token=t&window={}", new.as_str().unwrap()), None).unwrap();
    assert_eq!(json!(page.label), new);
    assert_eq!(page.ask("window_take", json!({})), Ok(json!({ "tab": 7 })));
    assert_eq!(page.ask("window_take", json!({})), Ok(json!(null)), "once");
}

/// Your plugins folder, made at the start: in the data folder on Linux, in Application Support on the Mac.
fn your_plugins(d: &Daemon) -> PathBuf {
    let find = |dir: PathBuf| -> Option<PathBuf> {
        std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path().join("plugins")).find(|p| p.is_dir())
    };
    let home = d.home();
    find(home.join("data")).or_else(|| find(home.join("Library/Application Support"))).expect("a plugins folder")
}

#[test]
fn what_you_choose_for_a_plugin_is_checked_kept_and_used_at_the_next_open() {
    let mut d = Daemon::start();
    let mut other = d.connect();
    std::fs::copy(plugins::build("test-asking", "asking.wasm"), your_plugins(&d).join("asking.wasm")).unwrap();
    let found = d.ok("plugins_scan", json!({}));
    assert_eq!(
        (&found[0]["choice_key"], &found[0]["status"]["state"]),
        (&json!("asking"), &json!("loaded")),
        "{found}"
    );
    let samples = (0..100i16).flat_map(i16::to_le_bytes);
    let file = d.write("run.ask", b"ASK1".iter().copied().chain(samples).collect::<Vec<u8>>());
    d.write("run.askdef", "volts 0.5");
    let max = |d: &mut Daemon| {
        let o = d.open(&file);
        let span = json!({ "t0": o["range"][0], "t1": o["range"][1] });
        let max = d.ok("stats", json!({ "file": o["id"], "channels": [0], "span": span }))[0]["max"].as_f64().unwrap();
        d.ok("close", json!({ "file": o["id"] }));
        max
    };
    assert_eq!(max(&mut d), 49.0, "98, halved: a span leaves its end out, and 99 is there");

    // what the plugin can't take is refused and nothing is kept of it; so is a plugin or a setting there isn't
    let choose = |key: &str, settings: Value| json!({ "key": key, "choice": { "settings": settings } });
    let e = d.refused("plugin_choose", choose("asking", json!({ "gain": "2", "unit": "furlong" })));
    assert!(e.contains("furlong"), "{e}");
    let e = d.refused("plugin_choose", choose("asking", json!({ "volume": "11" })));
    assert_eq!(e, "The plugin has no such setting");
    assert_eq!(d.refused("plugin_choose", choose("nobody", json!({}))), "That plugin isn't loaded");
    assert_eq!(d.ok("plugins_list", json!({})), found);

    // what it can take is kept, every page hears of it, and the recording is decoded with it at the next open
    let list = d.ok("plugin_choose", choose("asking", json!({ "gain": "3" })));
    assert_eq!(list[0]["choice"]["settings"], json!({ "gain": "3" }));
    assert_eq!(other.event("plugin-choices")["from"], "main");
    assert_eq!(d.ok("plugins_list", json!({})), list);
    assert_eq!(max(&mut d), 147.0);
}

#[test]
fn a_plugin_changed_in_your_folder_is_read_again_and_every_page_hears() {
    let mut d = Daemon::start();
    let mut other = d.connect();
    let at = your_plugins(&d);
    std::fs::write(at.join("notes.txt"), "not a plugin's file").unwrap();
    std::fs::write(at.join("mine.wasm"), "not a component").unwrap();
    assert_eq!((d.event("plugins-changed"), other.event("plugins-changed")), (json!(1), json!(1)));
    let l = d.ok("plugins_list", json!({}));
    assert_eq!((l.as_array().unwrap().len(), &l[0]["shared"]), (1, &json!(false)));
}

#[test]
fn the_command_line_tool_beside_the_app_is_linked_where_a_shell_finds_it() {
    let mut d = Daemon::start();
    if let Err(e) = d.ask("cli_install", json!({})) {
        assert!(e.starts_with("This build has no command-line tool"), "{e}");
    }
    let mut d = Daemon::installed(|bin, _| std::fs::write(bin.join("tlmbench"), "#!").unwrap());
    let r = d.ok("cli_install", json!({}));
    let link = d.home().join(".local/bin/tlmbench");
    assert_eq!(r["at"], json!(link));
    assert!(std::fs::read_link(&link).unwrap().ends_with("bin/tlmbench"));
    assert_eq!(r["onPath"], false);
    assert!(r["pathLine"].as_str().unwrap().contains(".local/bin") && r["profile"].is_string(), "how to add it: {r}");
}
