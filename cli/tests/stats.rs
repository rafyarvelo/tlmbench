//! `tlmbench stats`: a row per file, the numbers that stand out named, files that lack a channel, have another unit or
//! can't be read, and the refusals.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn run(cache: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tlmbench")).args(args).arg("--cache").arg(cache).output().unwrap()
}

fn text(b: &[u8]) -> String {
    String::from_utf8_lossy(b).into_owned()
}

/// Runs, expects success, gives stdout's lines split at commas.
fn table(cache: &Path, args: &[&str]) -> Vec<Vec<String>> {
    let o = run(cache, args);
    assert!(o.status.success(), "{args:?}: {}", text(&o.stderr));
    rows(&o)
}

fn rows(o: &Output) -> Vec<Vec<String>> {
    text(&o.stdout).lines().map(|l| l.split(',').map(str::to_owned).collect()).collect()
}

/// `temp` climbs from 20 to `peak`, `volt` stays near 24; 100 samples, 0.1 s apart.
fn flight(dir: &Path, name: &str, peak: f64) -> PathBuf {
    write(dir, name, "time [s],temp [C],volt [V]", peak)
}

fn write(dir: &Path, name: &str, head: &str, peak: f64) -> PathBuf {
    let mut t = format!("{head}\n");
    for i in 0..100 {
        t += &format!(
            "{:.1},{},{}\n",
            i as f64 * 0.1,
            20.0 + (peak - 20.0) * i as f64 / 99.0,
            24.0 + (i % 3) as f64 * 0.1
        );
    }
    let p = dir.join(name);
    std::fs::write(&p, t).unwrap();
    p
}

fn folder() -> tempfile::TempDir {
    let d = tempfile::tempdir().unwrap();
    for (k, peak) in [70.0, 71.0, 69.0, 70.5, 96.0, 70.2].into_iter().enumerate() {
        flight(d.path(), &format!("run-{}.csv", k + 1), peak);
    }
    d
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

#[test]
fn a_folder_is_a_row_per_file_and_the_hot_one_is_named() {
    let (d, cache) = (folder(), tempfile::tempdir().unwrap());
    let t = table(cache.path(), &["stats", s(d.path()), "-c", "temp", "--stat", "min,max", "--jobs", "3"]);
    assert_eq!(t[0], ["file", "start_ns", "duration_s", "samples", "temp min", "temp max", "stands_out", "error"]);
    assert_eq!(t.len(), 7);
    // in name order whichever finished first, with the same numbers `query stats` gives
    assert!(t[1][0].ends_with("run-1.csv") && t[6][0].ends_with("run-6.csv"), "{t:?}");
    assert_eq!(t[1][1..], ["0", "9.9", "100", "20", "70", "", ""]);
    assert_eq!(t[5][4..], ["20", "96", "temp max", ""]);
    let q = table(cache.path(), &["query", "stats", s(&d.path().join("run-5.csv")), "-c", "temp"]);
    assert_eq!((&q[1][1], &q[1][4]), (&"100".to_string(), &"96".to_string()));
}

#[test]
fn every_channel_and_number_by_default_but_the_times_own_column() {
    let (d, cache) = (folder(), tempfile::tempdir().unwrap());
    let t = table(cache.path(), &["stats", s(&d.path().join("run-1.csv")), s(&d.path().join("run-2.csv"))]);
    let numbers = ["min", "max", "mean", "std", "count", "missing"];
    let want: Vec<String> =
        ["temp", "volt"].iter().flat_map(|c| numbers.iter().map(move |n| format!("{c} {n}"))).collect();
    assert_eq!(t[0][4..16], want[..]);
    assert_eq!((t[1][8].as_str(), t[1][9].as_str()), ("100", "0"));
    // two files say nothing about what is usual
    assert_eq!(t[1][16], "");
}

#[test]
fn a_missing_channel_is_blank_another_unit_is_said_and_not_compared() {
    let (d, cache) = (folder(), tempfile::tempdir().unwrap());
    write(d.path(), "run-7.csv", "time [s],temp [K],volt [V]", 343.0);
    write(d.path(), "run-8.csv", "time [s],heat,volt [V]", 70.0);
    // no unit at all is taken as the others'
    write(d.path(), "run-9.csv", "time [s],temp,volt [V]", 70.0);
    let o = run(cache.path(), &["stats", s(d.path()), "-c", "temp", "--stat", "max"]);
    assert!(o.status.success());
    let t = rows(&o);
    assert_eq!((t[7][4].as_str(), t[7][5].as_str()), ("343", ""), "{t:?}");
    assert_eq!(t[8][4], "");
    assert_eq!(t[5][5], "temp max");
    assert_eq!(text(&o.stderr), "tlmbench: temp is in C and K in different files; those in K aren't compared\n");
}

#[test]
fn a_file_that_cant_be_read_has_a_row_that_says_why_and_exit_2() {
    let (d, cache) = (folder(), tempfile::tempdir().unwrap());
    std::fs::write(d.path().join("cut.parquet"), b"PAR1, no").unwrap();
    let o = run(cache.path(), &["stats", s(d.path()), "-c", "temp", "--stat", "max"]);
    assert_eq!(o.status.code(), Some(2));
    let t = rows(&o);
    assert_eq!(t.len(), 8);
    let bad = &t[1];
    assert!(bad[0].ends_with("cut.parquet") && bad[1..6].iter().all(String::is_empty) && bad.len() >= 7, "{bad:?}");
    assert!(!bad[6].is_empty(), "{bad:?}");

    let o = run(cache.path(), &["stats", s(d.path()), "--json"]);
    let v: Vec<serde_json::Value> = text(&o.stdout).lines().map(|l| serde_json::from_str(l).unwrap()).collect();
    assert!(v[0]["error"].is_string() && v[0]["path"].as_str().unwrap().ends_with("cut.parquet"), "{}", v[0]);
    assert_eq!(v[1]["stats"][0]["channel"], "temp");
    let hot = v[5]["stands_out"].as_array().unwrap();
    assert!(hot.iter().any(|x| x["what"] == "temp max" && x["distance"].as_f64().unwrap() > 6.0), "{hot:?}");
}

#[test]
fn a_file_with_no_time_has_no_start_or_length() {
    let (d, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let p = d.path().join("plain.csv");
    std::fs::write(&p, "a,b\n1,2\n3,4\n5,6\n").unwrap();
    let t = table(cache.path(), &["stats", s(&p), "--stat", "max"]);
    assert_eq!(t[1][1..], ["", "", "3", "5", "6", "", ""]);
}

#[test]
fn derived_channels_come_with_expr_and_patterns_pick_among_them() {
    let (d, cache) = (folder(), tempfile::tempdir().unwrap());
    let f = d.path().join("run-1.csv");
    let t = table(cache.path(), &["stats", s(&f), "--expr", "power=volt * 2", "-c", "po*", "--stat", "max"]);
    assert_eq!((t[0][4].as_str(), t[1][4].as_str()), ("power max", "48.4"));
}

#[test]
fn refusals_say_what_is_wrong() {
    let (d, cache) = (folder(), tempfile::tempdir().unwrap());
    let empty = tempfile::tempdir().unwrap();
    let f = d.path().join("run-1.csv");
    for (args, code, say) in [
        (vec!["stats", s(empty.path())], 2, "no recordings found"),
        (vec!["stats", s(&f), "-c", "nope*"], 3, "no channel matches \"nope*\" in any file"),
        (vec!["stats", s(&f), "--expr", "x=volt *"], 3, "--expr x:"),
        (vec!["stats", s(&f), "--expr", "volt"], 3, "use name=expression"),
        (vec!["stats", s(&d.path().join("gone.csv"))], 2, "no such file or folder"),
    ] {
        let o = run(cache.path(), &args);
        assert_eq!(o.status.code(), Some(code), "{args:?}: {}", text(&o.stderr));
        assert!(text(&o.stderr).contains(say), "{args:?}: {}", text(&o.stderr));
    }
}
