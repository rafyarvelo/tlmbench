//! S5.3-18: the CLI's check results are the app's. One set is run through `tlmbench check --report json` and through
//! the calls the app's `checks_run_path` command makes (`Store::open_part`, the set from the cache's library, the
//! library's recipes, `Store::run_checks`) on the same files; every verdict, count, time and span must be equal.

use std::path::Path;
use std::process::Command;

use tlmbench_expr::Recipe;
use tlmbench_store::checks::{self, Sets};
use tlmbench_store::{Library, Store};

const SET: &str = r#"schema = 1
name = "Acceptance"
runs_on_any_file = true
info_groups = ["Info"]

[[check]]
name = "Battery above 12 V"
group = "Power"
expect = "battery_v > 12"
grace = 0.5

[[check]]
name = "Power under 50 W"
group = "Power"
expect = "Power < 50"
severity = "warn"

[[check]]
name = "Peak current"
group = "Power"
expect = "max(current_a) < 5"

[[check]]
name = "Altitude set"
group = "Info"
expect = "gps_alt > 0"
"#;

fn csv(low: bool) -> String {
    let mut t = String::from("time,battery_v,current_a\n");
    for i in 0..200 {
        let v = if low && (50..100).contains(&i) { 11.0 } else { 13.0 };
        let a = if low && i == 150 { 6.0 } else { 2.0 };
        t.push_str(&format!("{:.1},{v},{a}\n", i as f64 / 10.0));
    }
    t
}

fn power() -> Recipe {
    Recipe {
        name: "Power".into(),
        expr: "battery_v * current_a".into(),
        unit: None,
        category: None,
        decimals: None,
        automatic: false,
    }
}

#[test]
fn the_cli_and_the_app_give_the_same_check_results() {
    let (data, cli_cache, app_cache, out) = (
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
        tempfile::tempdir().unwrap(),
    );
    let folder = data.path().join("flights");
    std::fs::create_dir_all(folder.join(".tlmbench/checks")).unwrap();
    std::fs::create_dir_all(folder.join(".tlmbench/recipes")).unwrap();
    std::fs::write(folder.join(".tlmbench/checks/acceptance.toml"), SET).unwrap();
    std::fs::write(
        folder.join(".tlmbench/recipes/power.toml"),
        "schema = 1\n\n[[recipe]]\nname = \"Power\"\nexpr = \"battery_v * current_a\"\nautomatic = false\n",
    )
    .unwrap();
    for (name, low) in [("good", false), ("bad", true)] {
        std::fs::write(folder.join(format!("{name}.csv")), csv(low)).unwrap();
    }

    // the CLI
    let o = Command::new(env!("CARGO_BIN_EXE_tlmbench"))
        .arg("check")
        .arg(&folder)
        .args(["--set", "Acceptance", "--report", "json", "--out"])
        .arg(out.path())
        .arg("--cache")
        .arg(cli_cache.path())
        .output()
        .unwrap();
    assert_eq!(o.status.code(), Some(2), "{}", String::from_utf8_lossy(&o.stderr));
    let cli: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.path().join("results.json")).unwrap()).unwrap();
    assert_eq!(cli.as_array().unwrap().len(), 2);

    // the app: the same set and recipe in its library, then what `checks_run_path` does for each file
    let store = Store::new(Some(app_cache.path()));
    Sets::new(store.root()).save(&checks::from_toml(SET).unwrap(), None).unwrap();
    Library::new(store.root()).save(&power(), None).unwrap();
    let set = Sets::new(store.root()).get("Acceptance").unwrap();
    let recipes = Library::new(store.root()).list();
    let mut compared = 0;
    for file in ["good.csv", "bad.csv"] {
        let path = folder.join(file);
        let base = store.clone().open_part(Path::new(&path), None, None).unwrap();
        let app = store.run_checks(&base, &set, &recipes).unwrap();
        let theirs = cli
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["file"].as_str().unwrap().ends_with(file))
            .unwrap_or_else(|| panic!("{file} in the CLI's results"));
        let theirs = &theirs["sets"][0];
        assert_eq!(theirs["set"], "Acceptance");
        assert_eq!(theirs["verdict"], serde_json::to_value(app.rollup.verdict).unwrap(), "{file}: the set's verdict");
        assert_eq!(theirs["rollup"], serde_json::to_value(&app.rollup).unwrap(), "{file}: the roll-up");
        let rows = theirs["checks"].as_array().unwrap();
        assert_eq!(rows.len(), app.outcomes.len());
        for (row, outcome) in rows.iter().zip(&app.outcomes) {
            let what = format!("{file}: {}", outcome.name);
            let got = &row["result"];
            assert_eq!(got["verdict"], serde_json::to_value(outcome.verdict).unwrap(), "{what}: verdict");
            assert_eq!(got["count"], outcome.count, "{what}: count");
            assert_eq!(got["secs"].as_f64(), Some(outcome.secs), "{what}: seconds");
            // every field, the spans (start and end times) included
            assert_eq!(got, &serde_json::to_value(outcome).unwrap(), "{what}");
            compared += 1;
        }
    }
    assert_eq!(compared, 8);
    // and the results are not all alike: bad.csv fails where good.csv passes
    let verdicts: Vec<_> = cli.as_array().unwrap().iter().map(|f| f["sets"][0]["verdict"].clone()).collect();
    assert!(verdicts.iter().any(|v| v == "fail") && verdicts.iter().any(|v| v != "fail"), "{verdicts:?}");
}
