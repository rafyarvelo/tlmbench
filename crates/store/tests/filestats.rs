//! `Store::file_stats`: a file's row in the table of every file's statistics.

use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use tlmbench_expr::Recipe;
use tlmbench_store::filestats::{Ask, FileStats, Want};
use tlmbench_store::{Adjust, Store};

fn csv(dir: &Path, name: &str, head: &str, rows: impl Iterator<Item = String>) -> PathBuf {
    let mut text = format!("{head}\n");
    for r in rows {
        writeln!(text, "{r}").unwrap();
    }
    let p = dir.join(name);
    std::fs::write(&p, text).unwrap();
    p
}

/// time [s], temp [C] (0..n), volt [V] (12, and 9 at the 4th sample)
fn flight(dir: &Path, name: &str, n: usize) -> PathBuf {
    csv(
        dir,
        name,
        "time [s],temp [C],volt [V]",
        (0..n).map(|i| format!("{},{},{}", i as f64 * 0.5, i, if i == 3 { 9.0 } else { 12.0 })),
    )
}

fn recipe(name: &str, expr: &str) -> Recipe {
    Recipe {
        name: name.into(),
        expr: expr.into(),
        unit: Some("W".into()),
        category: None,
        decimals: None,
        automatic: true,
    }
}

fn names(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

fn one(store: &Store, path: &Path, ask: &Ask) -> FileStats {
    let mut rows = store.file_stats(path, ask, &|| false).unwrap().unwrap();
    assert_eq!(rows.len(), 1);
    rows.remove(0)
}

#[test]
fn a_row_has_the_channels_asked_for_over_the_whole_file() {
    let d = tempfile::tempdir().unwrap();
    let store = Store::new(Some(&d.path().join("cache")));
    let p = flight(d.path(), "a.csv", 101);
    let want = names(&["volt", "gone", "temp"]);
    let r = one(&store, &p, &Ask { channels: Want::Named(&want), ..Ask::default() });
    assert_eq!((r.samples, r.duration, r.path.as_path(), &r.part), (101, 50_000_000_000, p.as_path(), &None));
    assert_eq!(r.time.as_deref(), Some("time"));
    let have: Vec<_> = r.channels.iter().map(|c| (c.name.as_str(), c.unit.as_deref())).collect();
    assert!(have.contains(&("temp", Some("C"))) && have.contains(&("volt", Some("V"))), "{have:?}");
    // in the order asked; a channel the file lacks has no numbers
    let got: Vec<_> = r.stats.iter().map(|s| s.channel.as_str()).collect();
    assert_eq!(got, ["volt", "temp"]);
    let volt = &r.stats[0];
    assert_eq!((volt.min, volt.max, volt.count, volt.missing), (Some(9.0), Some(12.0), 101, 0));
    // where the minimum is: the 4th sample, 1.5 s in
    let at: i64 = volt.min_t.as_ref().unwrap().parse().unwrap();
    assert_eq!(at - r.t_first.as_ref().unwrap().parse::<i64>().unwrap(), 1_500_000_000);
    let temp = &r.stats[1];
    assert_eq!((temp.min, temp.max, temp.mean), (Some(0.0), Some(100.0), Some(50.0)));
    assert!((temp.std.unwrap() - 29.154_759).abs() < 1e-5, "{:?}", temp.std);
}

#[test]
fn channels_can_be_picked_by_a_test_of_their_names() {
    let d = tempfile::tempdir().unwrap();
    let store = Store::new(Some(&d.path().join("cache")));
    let p = flight(d.path(), "a.csv", 101);
    let lib = [recipe("temp_x2", "temp * 2")];
    let f = |n: &str| n.starts_with("temp");
    let r = one(&store, &p, &Ask { channels: Want::Matching(&f), recipes: &lib, ..Ask::default() });
    assert_eq!(r.stats.iter().map(|s| s.channel.as_str()).collect::<Vec<_>>(), ["temp", "temp_x2"]);
}

#[test]
fn the_numbers_are_the_stats_panes() {
    let d = tempfile::tempdir().unwrap();
    let store = Store::new(Some(&d.path().join("cache")));
    let p = flight(d.path(), "a.csv", 5000);
    let r = one(&store, &p, &Ask::default());
    let o = store.open(&p, None).unwrap();
    let info = o.recording().info();
    // no channels named: every one but the times' own column
    let all: Vec<usize> = (0..info.channels.len()).filter(|&c| info.channels[c].name != "time").collect();
    let want = o.stats(&all, info.t_first.unwrap(), info.t_last.unwrap() + 1).expect("the row left it summarised");
    assert_eq!(r.stats.len(), all.len());
    for (s, w) in r.stats.iter().zip(want) {
        assert_eq!((s.count, s.min, s.max), (w.count, w.min.map(|m| m.0), w.max.map(|m| m.0)));
        assert_eq!((s.mean, s.std), (Some(w.mean), Some(w.std)));
    }
}

#[test]
fn recipes_that_apply_are_listed_and_only_the_ones_asked_for_are_computed() {
    let d = tempfile::tempdir().unwrap();
    let cache = d.path().join("cache");
    let store = Store::new(Some(&cache));
    let p = flight(d.path(), "a.csv", 101);
    let lib = [
        recipe("doubled", "heat * 2"),
        recipe("heat", "temp * volt"),
        recipe("other", "speed + 1"),
        // the file's own channel wins this name
        recipe("volt", "temp"),
    ];
    let none = names(&[]);
    let r = one(&store, &p, &Ask { channels: Want::Named(&none), recipes: &lib, ..Ask::default() });
    let derived: Vec<_> = r.channels.iter().filter(|c| c.derived).map(|c| c.name.as_str()).collect();
    assert_eq!(derived, ["doubled", "heat"]);
    assert!(r.stats.is_empty());
    assert!(!cache.join("derived").exists(), "nothing asked for, nothing computed");

    let want = names(&["doubled", "volt"]);
    let r = one(&store, &p, &Ask { channels: Want::Named(&want), recipes: &lib, ..Ask::default() });
    let got: Vec<_> = r.stats.iter().map(|s| (s.channel.as_str(), s.max, s.unit.as_deref())).collect();
    assert_eq!(got, [("doubled", Some(2400.0), Some("W")), ("volt", Some(12.0), Some("V"))]);
}

#[test]
fn a_persons_adjustments_apply_and_missing_samples_are_counted() {
    let d = tempfile::tempdir().unwrap();
    let p = flight(d.path(), "a.csv", 101);
    let adjust = Adjust { scale: 2.0, values: vec![9.0], ..Adjust::default() };
    let store = Store::new(Some(&d.path().join("cache"))).with_adjust(vec![("volt".into(), adjust)]);
    let want = names(&["volt"]);
    let r = one(&store, &p, &Ask { channels: Want::Named(&want), ..Ask::default() });
    let v = &r.stats[0];
    assert_eq!((v.min, v.max, v.count, v.missing), (Some(24.0), Some(24.0), 100, 1));
}

#[test]
fn text_channels_say_so_and_an_empty_channel_has_no_numbers() {
    let d = tempfile::tempdir().unwrap();
    let store = Store::new(Some(&d.path().join("cache")));
    let p = csv(
        d.path(),
        "a.csv",
        "time [s],mode,late",
        (0..50).map(|i| format!("{i},{},{}", if i < 20 { "HOLD" } else { "CRUISE" }, if i < 49 { "" } else { "1" })),
    );
    let r = one(&store, &p, &Ask::default());
    assert!(r.channels.iter().any(|c| c.name == "mode" && c.text), "{:?}", r.channels);
    let late = r.stats.iter().find(|s| s.channel == "late").unwrap();
    assert_eq!((late.count, late.min, late.mean, late.std), (1, Some(1.0), Some(1.0), Some(0.0)));
}

#[test]
fn a_stop_ends_the_read_and_the_next_one_finishes_it() {
    let d = tempfile::tempdir().unwrap();
    let store = Store::new(Some(&d.path().join("cache")));
    let p = flight(d.path(), "a.csv", 3000);
    let asked = AtomicUsize::new(0);
    let stop = || {
        // not before it begins, then as soon as it is asked again
        asked.fetch_add(1, Ordering::SeqCst) > 0
    };
    // a file this small is one block: the read either stopped before it was whole or had finished it
    let first = store.file_stats(&p, &Ask::default(), &stop).unwrap();
    assert!(asked.load(Ordering::SeqCst) > 1, "asked while it was summarised");
    if let Some(rows) = &first {
        assert_eq!(rows[0].samples, 3000);
    }
    assert_eq!(one(&store, &p, &Ask::default()).samples, 3000);
    // stopped before it began: nothing is opened, not even a file kept from before
    assert!(store.file_stats(&p, &Ask::default(), &|| true).unwrap().is_none());
}

#[test]
fn a_file_that_cant_be_read_is_an_error() {
    let d = tempfile::tempdir().unwrap();
    let store = Store::new(Some(&d.path().join("cache")));
    let p = d.path().join("bad.parquet");
    std::fs::write(&p, b"PAR1 no").unwrap();
    assert!(store.file_stats(&p, &Ask::default(), &|| false).is_err());
    assert!(store.file_stats(&d.path().join("gone.csv"), &Ask::default(), &|| false).is_err());
}

#[test]
fn numbers_json_cant_hold_are_null() {
    let d = tempfile::tempdir().unwrap();
    let store = Store::new(Some(&d.path().join("cache")));
    let p = csv(d.path(), "a.csv", "time [s],x", (0..10).map(|i| format!("{i},{}", if i == 4 { "inf" } else { "1" })));
    let r = one(&store, &p, &Ask::default());
    let j = serde_json::to_value(&r).unwrap();
    let x = j["stats"].as_array().unwrap().iter().find(|s| s["channel"] == "x").unwrap();
    assert_eq!((&x["min"], &x["count"]), (&serde_json::json!(1.0), &serde_json::json!(10)));
    assert!(x["max"].is_null() && x["mean"].is_null(), "{x}");
    assert!(j["t_first"].is_string());
}
