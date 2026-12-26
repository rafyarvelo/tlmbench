//! The app's half of `tests/agree` (its README): what `Store::run_checks` finds in those files is `expected.json`, which
//! the browser-only page's core is held to as well (`crates/web/src/checks.rs`, `app/ui/tests/t_browserchecks.js`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tlmbench_store::checks::events_of;
use tlmbench_store::{Adjust, Store, config};

fn agree() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/agree")
}

fn adjust(a: &Value) -> (String, Adjust) {
    let n = |k: &str| a[k].as_f64();
    let values = a["values"].as_array().map(|v| v.iter().filter_map(Value::as_f64).collect()).unwrap_or_default();
    (
        a["channel"].as_str().unwrap().to_owned(),
        Adjust {
            scale: n("scale").unwrap_or(1.0),
            offset: n("offset").unwrap_or(0.0),
            values,
            lo: n("lo"),
            hi: n("hi"),
            when: a["when"].as_str().map(str::to_owned),
        },
    )
}

#[test]
fn the_app_finds_what_the_page_is_held_to() {
    let cases: Value = serde_json::from_slice(&std::fs::read(agree().join("cases.json")).unwrap()).unwrap();
    let shared = [agree().join(".tlmbench")];
    let (sets, recipes) = (config::shared_sets(&shared), config::shared_recipes(&shared));
    assert_eq!(sets.len(), 4, "a set of a later schema is left out");
    // the labels and limits the page is told are the folder's
    let env = config::expr_env(&shared);
    let told = &cases["env"];
    let labels = told["labels"].as_array().unwrap();
    assert_eq!(labels.len(), env.labels.len());
    for l in labels {
        let key = (l["channel"].as_str().unwrap().to_owned(), l["text"].as_str().unwrap().to_owned());
        assert_eq!(env.labels.get(&key).copied(), l["value"].as_f64(), "{key:?}");
    }
    let limits = told["limits"].as_array().unwrap();
    assert_eq!(limits.len(), env.limits.len());
    for l in limits {
        let key = (l["channel"].as_str().unwrap().to_owned(), l["alarm"].as_bool().unwrap());
        assert_eq!(env.limits.get(&key).copied(), Some((l["lo"].as_f64(), l["hi"].as_f64())), "{key:?}");
    }

    let cache = tempfile::tempdir().unwrap();
    let mut got: BTreeMap<String, Value> = BTreeMap::new();
    for case in cases["cases"].as_array().unwrap() {
        let store =
            Store::new(Some(cache.path())).with_adjust(case["adjust"].as_array().unwrap().iter().map(adjust).collect());
        store.set_expr_env(env.clone());
        let path = agree().join(case["file"].as_str().unwrap());
        let base = store.open(&path, None).unwrap();
        let t_first = base.recording().info().t_first.unwrap_or(0).to_string();
        let runs: BTreeMap<&str, Value> = sets
            .iter()
            .filter(|s| s.is_for(&path))
            .map(|s| {
                let r = store.run_checks(&base, s, &recipes).unwrap();
                (s.name.as_str(), json!({ "result": r, "events": events_of(s, &r), "t_first": t_first }))
            })
            .collect();
        got.insert(case["name"].as_str().unwrap().to_owned(), json!(runs));
    }
    let at = agree().join("expected.json");
    if std::env::var_os("TLMBENCH_BLESS").is_some() {
        std::fs::write(&at, serde_json::to_string_pretty(&got).unwrap() + "\n").unwrap();
    }
    let want: BTreeMap<String, Value> = serde_json::from_slice(&std::fs::read(&at).unwrap()).unwrap();
    assert_eq!(got, want, "TLMBENCH_BLESS=1 writes what the app finds now");
}
