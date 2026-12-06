//! Shared configuration on the command line: `--config`, `validate` and `config export`.

use std::path::Path;
use std::process::{Command, Output};

fn run(cache: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tlmbench")).args(args).arg("--cache").arg(cache).output().unwrap()
}

fn validate(dir: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tlmbench")).arg("validate").arg(dir).output().unwrap()
}

fn recipe(name: &str, expr: &str) -> String {
    format!("schema = 1\n\n[[recipe]]\nname = \"{name}\"\nexpr = \"{expr}\"\nautomatic = true\n")
}

fn log(dir: &Path) -> std::path::PathBuf {
    let mut text = String::from("time,battery_v,current_a\n");
    for i in 0..50 {
        text.push_str(&format!("{:.1},{},{}\n", i as f64 / 10.0, 12 + i % 3, 1 + i % 4));
    }
    std::fs::create_dir_all(dir).unwrap();
    std::fs::write(dir.join("log.csv"), text).unwrap();
    dir.join("log.csv")
}

#[test]
fn config_folders_replace_the_nearest_and_later_ones_win() {
    let (data, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let file = log(&data.path().join("runs"));
    // the nearest `.tlmbench/` says Power is a sum; two --config folders say product, then difference
    let near = data.path().join(".tlmbench/recipes");
    std::fs::create_dir_all(&near).unwrap();
    std::fs::write(near.join("p.toml"), recipe("Power", "battery_v + current_a")).unwrap();
    let (a, b) = (data.path().join("a"), data.path().join("b"));
    for (d, expr) in [(&a, "battery_v * current_a"), (&b, "battery_v - current_a")] {
        std::fs::create_dir_all(d.join("recipes")).unwrap();
        std::fs::write(d.join("recipes/p.toml"), recipe("Power", expr)).unwrap();
    }
    let f = file.to_str().unwrap();
    let first = |extra: &[&str]| {
        let mut args = vec!["query", "values", f, "--at", "0", "--derived", "-c", "Power"];
        args.extend_from_slice(extra);
        let out = run(cache.path(), &args);
        assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    let nearest = first(&[]);
    let one = first(&["--config", a.to_str().unwrap()]);
    let two = first(&["--config", a.to_str().unwrap(), "--config", b.to_str().unwrap()]);
    assert!(nearest.trim_end().ends_with(",13"), "{nearest}"); // 12 + 1
    assert!(one.trim_end().ends_with(",12"), "{one}"); // 12 * 1
    assert!(two.trim_end().ends_with(",11"), "{two}"); // 12 - 1
}

#[test]
fn validate_lints_the_folder_and_exits_3_on_problems() {
    let data = tempfile::tempdir().unwrap();
    let dir = data.path().join(".tlmbench/recipes");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("ok.toml"), recipe("Power", "battery_v * 2")).unwrap();
    let ok = validate(data.path());
    assert!(ok.status.success(), "{}", String::from_utf8_lossy(&ok.stderr));
    std::fs::write(dir.join("bad.toml"), recipe("Bad", "battery_v *")).unwrap();
    let bad = validate(data.path());
    assert_eq!(bad.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&bad.stderr).contains("bad.toml"));
}

#[test]
fn config_export_writes_the_cache_and_rewrites_nothing_when_unchanged() {
    let cache = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(cache.path().join("recipes")).unwrap();
    std::fs::write(cache.path().join("recipes/power.toml"), recipe("Power", "battery_v * current_a")).unwrap();
    let out = tempfile::tempdir().unwrap();
    let dest = out.path().join(".tlmbench");
    let first = run(cache.path(), &["config", "export", "--out", dest.to_str().unwrap()]);
    assert!(first.status.success(), "{}", String::from_utf8_lossy(&first.stderr));
    assert!(dest.join("recipes/power.toml").exists());
    let again = run(cache.path(), &["config", "export", "--out", dest.to_str().unwrap()]);
    assert!(again.stdout.is_empty(), "an unchanged export writes nothing");
    assert!(validate(&dest).status.success());
}

fn set(name: &str, checks: &[(&str, &str)]) -> String {
    let mut t = format!("schema = 1\nname = \"{name}\"\nruns_on_any_file = true\n");
    for (n, e) in checks {
        t.push_str(&format!(
            "\n[[check]]\nname = \"{n}\"\nkind = \"check\"\ngroup = \"G\"\nexpect = \"{e}\"\nseverity = \"fail\"\ngrace = 0\nsettle = 0\nenabled = true\n"
        ));
    }
    t
}

#[test]
fn validate_with_a_sample_tries_the_folder_on_it() {
    // design, CLI: `tlmbench validate [<config dir>]` lints "and tries them on a sample file if given" (D-cli-13)
    let (cfg, data, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let tb = cfg.path().join(".tlmbench");
    for d in ["recipes", "checks", "views"] {
        std::fs::create_dir_all(tb.join(d)).unwrap();
    }
    std::fs::write(tb.join("recipes/power.toml"), recipe("Power", "battery_v * current_a")).unwrap();
    std::fs::write(
        tb.join("checks/bench.toml"),
        set("Bench", &[("Battery", "battery_v > 5"), ("Power", "Power < 1000")]),
    )
    .unwrap();
    std::fs::write(
        tb.join("views/review.tlmview.json"),
        r#"{"schema":1,"name":"Review","panes":[{"channels":["battery_v","Power","gps_lat"],"view":"chart"}]}"#,
    )
    .unwrap();
    let sample = log(data.path());
    let go = || {
        Command::new(env!("CARGO_BIN_EXE_tlmbench"))
            .arg("validate")
            .arg(&tb)
            .arg("--sample")
            .arg(&sample)
            .arg("--cache")
            .arg(cache.path())
            .output()
            .unwrap()
    };
    let ok = go();
    let (out, err) = (String::from_utf8_lossy(&ok.stdout), String::from_utf8_lossy(&ok.stderr));
    assert!(ok.status.success(), "{out}\n{err}");
    assert!(out.contains("opens, 3 channels"), "the time column is a channel too: {out}");
    assert!(out.contains("1 of 1 recipe compute"), "{out}");
    assert!(out.contains("set \"Bench\": 2 of 2 run"), "a check on a recipe runs too: {out}");
    assert!(
        out.contains("has no gps_lat") && !out.contains("has no Power"),
        "a layout's missing channel is noted: {out}"
    );

    // a recipe and a check the sample can't compute are problems (exit 3), named
    std::fs::write(tb.join("recipes/alt.toml"), recipe("Height", "altitude * 2")).unwrap();
    std::fs::write(tb.join("checks/gps.toml"), set("GPS", &[("Fix", "gps_sats > 6")])).unwrap();
    let bad = go();
    let err = String::from_utf8_lossy(&bad.stderr);
    assert_eq!(bad.status.code(), Some(3), "{err}");
    assert!(err.contains("\"Height\" doesn't compute"), "{err}");
    assert!(err.contains("\"GPS\", \"Fix\" can't run"), "{err}");
    assert!(!err.contains("\"Bench\""), "the sets that run aren't problems: {err}");

    // a sample the configuration can't open
    std::fs::write(data.path().join("blob.bin"), [0u8, 159, 146, 150, 7, 7, 7, 7].repeat(64)).unwrap();
    let none = Command::new(env!("CARGO_BIN_EXE_tlmbench"))
        .arg("validate")
        .arg(&tb)
        .arg("--sample")
        .arg(data.path().join("blob.bin"))
        .arg("--cache")
        .arg(cache.path())
        .output()
        .unwrap();
    assert_eq!(none.status.code(), Some(3));
    assert!(String::from_utf8_lossy(&none.stderr).contains("doesn't open with this configuration"));
}
