//! The command line at its edges: text output for each kind of file, queries, conversions and their refusals, derived
//! channels and recipe files, `validate`, `config export` and `record` (R6c.3).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn plain(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tlmbench")).args(args).output().unwrap()
}

fn run(cache: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tlmbench")).args(args).arg("--cache").arg(cache).output().unwrap()
}

fn out_of(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn err_of(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap()
}

/// Runs, expects success and gives stdout.
fn ok(cache: &Path, args: &[&str]) -> String {
    let o = run(cache, args);
    assert!(o.status.success(), "{args:?}: {}", err_of(&o));
    out_of(&o)
}

/// `log.csv`: 30 rows, `volts` = row % 5, a text column `mode` (A, then B), 0.1 s apart from 0 to 1.9 s, then a jump
/// to 7.0 s.
fn log(dir: &Path) -> PathBuf {
    let mut t = String::from("time,volts,mode\n");
    for i in 0..30 {
        let time = if i < 20 { i as f64 * 0.1 } else { 5.0 + i as f64 * 0.1 };
        t.push_str(&format!("{time:.1},{},{}\n", i % 5, if i < 15 { "A" } else { "B" }));
    }
    let p = dir.join("log.csv");
    std::fs::write(&p, t).unwrap();
    p
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

// info and the cache

#[test]
fn info_says_when_the_gaps_are_not_indexed_and_counts_them_once_they_are() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    let before = ok(cache.path(), &["info", s(&f)]);
    assert!(before.contains("  Time      column \"time\", +0 s → +7.9 s (7.9 s)"), "{before}");
    assert!(before.contains("  Samples   30"), "{before}");
    assert!(before.contains("  Gaps      not indexed yet (tlmbench cache build)"), "{before}");
    assert!(before.contains("    volts  f64") && before.contains("    mode   f64"), "{before}");
    let built = ok(cache.path(), &["cache", "build", "--quiet", s(&f)]);
    assert!(
        built.starts_with(&format!("{}: built in ", f.display())) && built.contains("M samples/s), key "),
        "{built}"
    );
    let after = ok(cache.path(), &["info", s(&f)]);
    assert!(after.contains("  Gaps      1 over 4 × the median interval (0.1 s)"), "{after}");
    // the JSON has the same count
    let j: serde_json::Value = serde_json::from_str(ok(cache.path(), &["info", "--json", s(&f)]).trim()).unwrap();
    assert_eq!((j["gaps"]["count"].as_u64(), j["gaps"]["median_interval_ns"].as_i64()), (Some(1), Some(100_000_000)));
}

#[test]
fn info_of_several_files_separates_them_and_shows_row_numbers_for_a_file_without_time() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    let notime = dir.path().join("notime.csv");
    std::fs::write(&notime, "a,b\n1,2\n3,4\n5,6\n").unwrap();
    let t = ok(cache.path(), &["info", s(&notime), s(&f)]);
    assert!(t.contains("  Time      row number (no time column), rows 0–2"), "{t}");
    assert!(t.contains("  Gaps      none (fixed rate)"), "{t}");
    let (first, second) = t.split_once("\n\n").expect("a blank line between files");
    assert!(first.starts_with(&format!("{}", notime.display())), "{first}");
    assert!(second.starts_with(&format!("{}", f.display())), "{second}");
}

#[test]
fn info_names_the_text_columns_left_out_and_why() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let mut t = String::from("time,v,id\n");
    for i in 0..300 {
        t.push_str(&format!("{i},{i},text number {i}\n"));
    }
    let f = dir.path().join("ids.csv");
    std::fs::write(&f, t).unwrap();
    let text = ok(cache.path(), &["info", s(&f)]);
    assert!(text.contains("  Skipped   id (text)"), "{text}");
    assert!(text.contains("  Note      ") && text.contains("\"id\" left out: more than 256 different texts"), "{text}");
}

#[test]
fn info_goes_on_after_an_expression_that_fails_and_exits_with_its_code() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    let o = run(cache.path(), &["info", s(&f), "--expr", "p=nope + 1"]);
    assert_eq!(code(&o), 3);
    assert!(err_of(&o).contains("tlmbench: --expr p: "), "{}", err_of(&o));
    assert!(out_of(&o).contains("  Samples   30"), "the file is still described: {}", out_of(&o));
    // one file that can't be read among good ones: the good ones print, the exit code is 2
    let gone = dir.path().join("gone.csv");
    let o = run(cache.path(), &["info", s(&gone), s(&f)]);
    assert_eq!(code(&o), 2);
    assert!(err_of(&o).contains("gone.csv") && out_of(&o).contains("  Samples   30"));
}

#[test]
fn the_cache_lists_its_entries_as_a_table_and_clears_them() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    ok(cache.path(), &["cache", "build", "--quiet", s(&f)]);
    let list = ok(cache.path(), &["cache", "list"]);
    let lines: Vec<&str> = list.lines().collect();
    assert_eq!(lines[0], cache.path().display().to_string());
    assert!(lines.iter().any(|l| l.trim_start().starts_with("pyramid") && l.ends_with(" KB")), "{list}");
    assert!(lines.last().unwrap().contains(" entries, ") && lines.last().unwrap().ends_with(" KB"), "{list}");
    let n = lines.len() - 2;
    let cleared = ok(cache.path(), &["cache", "clear"]);
    assert_eq!(cleared.trim(), format!("Removed {n} cache entries from {}", cache.path().display()));
    assert!(ok(cache.path(), &["cache", "list"]).contains("  0 entries, 0 KB"));
}

// query

#[test]
fn values_at_a_time_picks_channels_by_name_or_number_and_refuses_what_is_not_there() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    let t = ok(cache.path(), &["query", "values", s(&f), "--at", "0.3"]);
    assert_eq!(t.lines().next(), Some("channel,index,time_ns,value"));
    assert!(t.lines().any(|l| l == "volts,3,300000000,3"), "{t}");
    assert!(t.lines().any(|l| l.starts_with("mode,3,300000000,")), "{t}");
    // by number, and the same time as ISO 8601 is no time of this recording
    let one = ok(cache.path(), &["query", "values", s(&f), "--at", "0.3", "-c", "0"]);
    assert_eq!(one.lines().count(), 2);
    for (args, why) in [
        (vec!["--at", "0.3", "-c", "nope"], "no channel \"nope\" in "),
        (vec!["--at", "0.3", "-c", "9"], "no channel \"9\" in "),
        (vec!["--at", "yesterday"], "\"yesterday\" is not a time (ISO 8601, or seconds from the start)"),
    ] {
        let mut a = vec!["query", "values", s(&f)];
        a.extend(args);
        let o = run(cache.path(), &a);
        assert_eq!(code(&o), 3, "{a:?}");
        assert!(err_of(&o).contains(why), "{}", err_of(&o));
    }
}

#[test]
fn rows_are_filtered_sorted_paged_and_counted() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    let o = run(
        cache.path(),
        &[
            "query",
            "rows",
            s(&f),
            "-c",
            "volts",
            "--filter",
            "volts=> 2",
            "--sort",
            "volts:desc",
            "--offset",
            "1",
            "--limit",
            "3",
        ],
    );
    assert!(o.status.success(), "{}", err_of(&o));
    let lines: Vec<String> = out_of(&o).lines().map(str::to_owned).collect();
    assert_eq!(lines[0], "row,time_ns,volts");
    // 12 of the 30 rows have 3 or 4 volts; descending, the first six are the 4s
    assert_eq!(lines.len(), 4);
    assert!(lines[1..].iter().all(|l| l.ends_with(",4")), "{lines:?}");
    assert!(err_of(&o).contains("12 rows match"), "{}", err_of(&o));
    // the time column filters in seconds from the first sample, and sorts ascending by name or with :asc
    let o = run(cache.path(), &["query", "rows", s(&f), "-c", "volts", "--filter", "time=> 5", "--sort", "time:asc"]);
    assert!(o.status.success(), "{}", err_of(&o));
    let out = out_of(&o);
    assert_eq!(out.lines().count(), 11, "{out}");
    assert!(out.lines().nth(1).unwrap().starts_with("20,7000000000,"), "{out}");
    // a filter with nothing to filter on passes every row
    let o = run(cache.path(), &["query", "rows", s(&f), "-c", "volts", "--filter", "volts= "]);
    assert!(o.status.success() && err_of(&o).contains("30 rows match"), "{}", err_of(&o));
}

#[test]
fn rows_refuse_a_filter_or_sort_that_makes_no_sense_and_a_table_of_two_recordings() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    for (args, why) in [
        (vec!["--filter", "volts"], "--filter \"volts\": use channel=expression"),
        (vec!["--filter", "volts=> abc"], "--filter \"volts=> abc\": "),
        (vec!["--filter", "nope=> 1"], "no channel \"nope\" in "),
        (vec!["--sort", "nope:desc"], "no channel \"nope\" in "),
    ] {
        let mut a = vec!["query", "rows", s(&f)];
        a.extend(args);
        let o = run(cache.path(), &a);
        assert_eq!(code(&o), 3, "{a:?}: {}", err_of(&o));
        assert!(err_of(&o).contains(why), "{a:?}: {}", err_of(&o));
    }
    // raw and derived channels are two recordings
    let o = run(cache.path(), &["query", "rows", s(&f), "--expr", "p=volts*2"]);
    assert_eq!(code(&o), 3);
    assert!(err_of(&o).contains("a table is of one recording's channels"), "{}", err_of(&o));
}

#[test]
fn stats_cover_a_span_and_a_span_must_run_forward() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    let t = ok(cache.path(), &["query", "stats", s(&f), "-c", "volts"]);
    assert_eq!(t.lines().next(), Some("channel,count,min,min_time_ns,max,max_time_ns,mean,std"));
    assert!(t.lines().nth(1).unwrap().starts_with("volts,30,0,0,4,400000000,2,"), "{t}");
    let part = ok(cache.path(), &["query", "stats", s(&f), "-c", "volts", "--from", "1", "--until", "1.5"]);
    assert!(part.lines().nth(1).unwrap().starts_with("volts,5,0,"), "{part}");
    let o = run(cache.path(), &["query", "stats", s(&f), "--from", "1", "--until", "0.5"]);
    assert_eq!(code(&o), 3);
    assert!(err_of(&o).contains("--until must be after --from"), "{}", err_of(&o));
}

#[test]
fn a_view_is_drawn_from_the_pyramid_alone_when_asked() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    ok(cache.path(), &["cache", "build", "--quiet", s(&f)]);
    let t = ok(cache.path(), &["query", "view", s(&f), "-c", "volts", "--coarse", "--connect-gaps", "--width", "50"]);
    assert_eq!(t.lines().next(), Some("channel,time_ns,value,dashed"));
    assert!(t.lines().skip(1).all(|l| l.starts_with("volts,") && (l.ends_with(",0") || l.ends_with(",1"))), "{t}");
    assert!(t.lines().skip(1).any(|l| l.ends_with(",1")), "the jump from 1.9 s to 7 s is a connected gap: {t}");
}

// convert

fn convert(cache: &Path, args: &[&str]) -> Output {
    run(cache, &[&["convert"], args].concat())
}

#[test]
fn a_rate_is_written_in_hz_or_khz_and_anything_else_is_refused() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    let out = dir.path().join("out");
    let rows = |rate: &str| -> usize {
        let o = convert(cache.path(), &[s(&f), "--to", "csv", "--out", s(&out), "--resample", rate, "--json"]);
        assert!(o.status.success(), "{rate}: {}", err_of(&o));
        let v: serde_json::Value = serde_json::from_str(out_of(&o).trim()).unwrap();
        v["rows"].as_u64().unwrap() as usize
    };
    // 7.9 s of data
    let (hz10, plain10, half, khz) = (rows("10Hz"), rows("10"), rows("0.5 Hz"), rows("0.01kHz"));
    assert_eq!(hz10, plain10);
    assert_eq!(hz10, khz);
    assert!((78..=80).contains(&hz10), "{hz10}");
    assert!((4..=5).contains(&half), "{half}");
    for bad in ["fast", "0Hz", "0", "infHz"] {
        let o = convert(cache.path(), &[s(&f), "--to", "csv", "--out", s(&out), "--resample", bad]);
        assert_eq!(code(&o), 3, "{bad}");
        assert!(
            err_of(&o).contains(&format!("{bad:?} is not a rate (100Hz, 2kHz, or a number in Hz)")),
            "{}",
            err_of(&o)
        );
    }
}

#[test]
fn channels_are_picked_by_patterns_with_stars_and_a_pattern_that_matches_nothing_is_refused() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    let out = dir.path().join("out");
    let header = |pattern: &str| -> Option<String> {
        let o = convert(cache.path(), &[s(&f), "--to", "csv", "--out", s(&out), "--channels", pattern]);
        o.status
            .success()
            .then(|| std::fs::read_to_string(out.join("log.csv")).unwrap().lines().next().unwrap().to_owned())
    };
    assert_eq!(header("volts").as_deref(), Some("time,volts"));
    assert_eq!(header("v*").as_deref(), Some("time,volts"));
    assert_eq!(header("*s").as_deref(), Some("time,volts"));
    assert_eq!(header("*o*s").as_deref(), Some("time,volts"), "a star in the middle too");
    assert_eq!(header("*o*e").as_deref(), Some("time,mode"));
    assert_eq!(header("volts,mode").as_deref(), Some("time,volts,mode"));
    // a pattern is a choice: `*` names the time column too, and it is kept; with no choice at all it is left out
    // (the time is written once)
    assert_eq!(header("*").as_deref(), Some("time,time [s],volts,mode"));
    let o = convert(cache.path(), &[s(&f), "--to", "csv", "--out", s(&out)]);
    assert!(o.status.success(), "{}", err_of(&o));
    let all = std::fs::read_to_string(out.join("log.csv")).unwrap();
    assert_eq!(all.lines().next(), Some("time,volts,mode"), "{all}");
    for bad in ["*z*s", "volts,nope", "vol*zz*", "m*d*o*e*"] {
        let o = convert(cache.path(), &[s(&f), "--to", "csv", "--out", s(&out), "--channels", bad]);
        assert_eq!(code(&o), 3, "{bad}: {}", err_of(&o));
        assert!(err_of(&o).contains("no channel matches"), "{bad}: {}", err_of(&o));
    }
}

#[test]
fn every_format_layout_and_time_style_is_written_and_reported() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    for (to, ext) in [("csv", "csv"), ("parquet", "parquet"), ("arrow", "arrow"), ("hdf5", "h5"), ("mat", "mat")] {
        let out = dir.path().join(to);
        let o = convert(cache.path(), &[s(&f), "--to", to, "--out", s(&out), "--json"]);
        assert!(o.status.success(), "{to}: {}", err_of(&o));
        let v: serde_json::Value = serde_json::from_str(out_of(&o).trim()).unwrap();
        let written = out.join(format!("log.{ext}"));
        assert_eq!(v["output"], s(&written), "{to}");
        assert_eq!(v["rows"], 30, "{to}");
        assert_eq!(v["bytes"].as_u64(), Some(std::fs::metadata(&written).unwrap().len()), "{to}");
        assert!(Path::new(v["channels_file"].as_str().unwrap()).is_file(), "{to}");
    }
    // text: one line a file, with rows and size
    let text = out_of(&convert(cache.path(), &[s(&f), "--to", "csv", "--out", s(&dir.path().join("t"))]));
    assert!(text.contains(" → ") && text.contains("(30 rows, 0 KB)"), "{text}");
    // CSV styles
    let first_row = |extra: &[&str]| -> String {
        let out = dir.path().join("style");
        let mut a = vec![s(&f), "--to", "csv", "--out", s(&out), "--channels", "volts"];
        a.extend(extra);
        let o = convert(cache.path(), &a);
        assert!(o.status.success(), "{extra:?}: {}", err_of(&o));
        std::fs::read_to_string(out.join("log.csv")).unwrap().lines().skip(1).nth(5).unwrap().to_owned()
    };
    assert_eq!(first_row(&["--time", "seconds"]), "0.5,0");
    assert_eq!(first_row(&["--time", "ns"]), "500000000,0");
    assert_eq!(first_row(&["--delimiter", ";"]), "0.5;0");
    assert!(first_row(&["--layout", "long"]).contains("volts"), "{}", first_row(&["--layout", "long"]));
    let iso = first_row(&["--time", "iso"]);
    assert!(iso.ends_with(",0") && iso.len() > 6, "{iso}");
}

#[test]
fn a_conversion_that_would_clobber_a_file_or_cannot_be_written_is_refused() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    // writing log.csv into the folder log.csv is in
    let o = convert(cache.path(), &[s(&f), "--to", "csv", "--out", s(dir.path())]);
    assert_eq!(code(&o), 3);
    assert!(err_of(&o).contains("would overwrite its input"), "{}", err_of(&o));
    // two inputs of one name
    let other = dir.path().join("other");
    std::fs::create_dir(&other).unwrap();
    let twin = log(&other);
    let o = convert(cache.path(), &[s(&f), s(&twin), "--to", "csv", "--out", s(&dir.path().join("o"))]);
    assert_eq!(code(&o), 3);
    assert!(err_of(&o).contains("two inputs would both write "), "{}", err_of(&o));
    // a delimiter that isn't one ASCII character
    let o = convert(cache.path(), &[s(&f), "--to", "csv", "--out", s(&dir.path().join("o")), "--delimiter", "é"]);
    assert_eq!(code(&o), 3);
    assert!(err_of(&o).contains("--delimiter must be one ASCII character"), "{}", err_of(&o));
    // an output folder that is a file
    let file = dir.path().join("afile");
    std::fs::write(&file, "x").unwrap();
    let o = convert(cache.path(), &[s(&f), "--to", "csv", "--out", s(&file)]);
    assert_eq!(code(&o), 2);
    assert!(err_of(&o).contains("afile"), "{}", err_of(&o));
}

#[test]
fn files_that_cannot_be_read_do_not_stop_the_others_in_parallel() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    let gone = dir.path().join("gone.csv");
    let out = dir.path().join("out");
    let o = convert(cache.path(), &[s(&gone), s(&f), "--to", "csv", "--out", s(&out), "--jobs", "2"]);
    assert_eq!(code(&o), 2);
    assert!(err_of(&o).contains("gone.csv"), "{}", err_of(&o));
    assert!(out.join("log.csv").is_file() && !out.join("gone.csv").exists());
}

// derived channels and recipes

const POWER: &str = "schema = 1\n\n[[recipe]]\nname = \"Power\"\nexpr = \"volts * 2\"\nautomatic = true\n";

#[test]
fn derive_wants_exactly_one_expression_and_prints_only_what_falls_in_the_span() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    for args in [vec!["derive", s(&f)], vec!["derive", s(&f), "--expr", "volts", "--expr", "volts"]] {
        let o = run(cache.path(), &args);
        assert_eq!(code(&o), 3);
        assert!(err_of(&o).contains("give one expression: --expr \"battery_v * current_a\""), "{}", err_of(&o));
    }
    // between the two stretches of data there is nothing: the header only
    let t = ok(cache.path(), &["derive", s(&f), "--expr", "volts * 2", "--from", "3", "--until", "6"]);
    assert_eq!(t, "time_ns,value\n");
    // and a window of rows
    let t = ok(cache.path(), &["derive", s(&f), "--expr", "volts * 2", "--from", "0.1", "--until", "0.4"]);
    assert_eq!(t, "time_ns,value\n100000000,2\n200000000,4\n300000000,6\n");
}

#[test]
fn a_recipe_file_or_folder_that_cannot_be_read_is_a_configuration_error_naming_it() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    let missing = dir.path().join("nothing.toml");
    let o = run(cache.path(), &["info", s(&f), "--derived", "--recipes", s(&missing)]);
    assert_eq!(code(&o), 3);
    assert!(err_of(&o).contains("nothing.toml"), "{}", err_of(&o));
    let broken = dir.path().join("broken.toml");
    std::fs::write(&broken, "this = [").unwrap();
    let o = run(cache.path(), &["info", s(&f), "--derived", "--recipes", s(&broken)]);
    assert_eq!(code(&o), 3);
    assert!(err_of(&o).contains("broken.toml: TOML parse error"), "{}", err_of(&o));
    // a recipe whose expression doesn't parse is skipped with a note, and the file is still described
    let bad_expr = dir.path().join("bad_expr.toml");
    std::fs::write(&bad_expr, "schema = 1\n[[recipe]]\nname = \"x\"\nexpr = \"volts *\"\nautomatic = true\n").unwrap();
    let o = run(cache.path(), &["info", s(&f), "--derived", "--recipes", s(&bad_expr)]);
    assert!(o.status.success(), "{}", err_of(&o));
    assert!(err_of(&o).contains("recipe \"x\" doesn't apply to "), "{}", err_of(&o));
}

#[test]
fn later_recipe_files_win_a_name_and_a_folder_of_recipes_is_read_in_name_order() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    let folder = dir.path().join("recipes");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("a.toml"), POWER).unwrap();
    std::fs::write(folder.join("b.toml"), POWER.replace("volts * 2", "volts * 3")).unwrap();
    std::fs::write(folder.join("notes.txt"), "not a recipe file").unwrap();
    let at = |recipes: &[&Path]| -> String {
        let mut a = vec!["query", "values", s(&f), "--at", "0.2", "-c", "Power", "--derived"];
        for r in recipes {
            a.extend(["--recipes", s(r)]);
        }
        ok(cache.path(), &a)
    };
    // volts at 0.2 s is 2: b.toml comes after a.toml in the folder
    assert!(at(&[&folder]).lines().any(|l| l == "Power,2,200000000,6"));
    // a file given after the folder wins over both
    let last = dir.path().join("last.toml");
    std::fs::write(&last, POWER.replace("volts * 2", "volts * 10")).unwrap();
    assert!(at(&[&folder, &last]).lines().any(|l| l == "Power,2,200000000,20"));
}

#[test]
fn a_one_off_expression_needs_a_name_and_an_equals_sign_and_must_compute() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    for (expr, why) in [
        ("volts*2", "--expr \"volts*2\": use name=expression"),
        ("=volts", "--expr \"=volts\": the channel needs a name"),
        ("p=nope+1", "--expr p: "),
    ] {
        for cmd in [vec!["query", "stats"], vec!["convert", "--to", "csv", "--out", s(&dir.path().join("o"))]] {
            let mut a = cmd.clone();
            a.extend([s(&f), "--expr", expr]);
            let o = run(cache.path(), &a);
            assert_eq!(code(&o), 3, "{a:?}");
            assert!(err_of(&o).contains(why), "{a:?}: {}", err_of(&o));
        }
    }
    // a derived channel is picked by number after the recording's own
    let t = ok(cache.path(), &["query", "values", s(&f), "--at", "0.4", "--expr", "p=volts*2", "-c", "2"]);
    assert!(t.lines().any(|l| l.starts_with("mode,")) || t.contains("p,"), "{t}");
    let t = ok(cache.path(), &["query", "values", s(&f), "--at", "0.4", "--expr", "p=volts*2", "-c", "p"]);
    assert!(t.lines().any(|l| l == "p,4,400000000,8"), "{t}");
}

// validate, config export, record

#[test]
fn validate_finds_the_folder_here_or_above_and_counts_its_problems() {
    let dir = tempfile::tempdir().unwrap();
    let o = plain(&["validate", s(dir.path())]);
    assert_eq!(code(&o), 3);
    assert!(err_of(&o).contains("no .tlmbench/ folder"), "{}", err_of(&o));
    let tl = dir.path().join(".tlmbench");
    std::fs::create_dir_all(tl.join("recipes")).unwrap();
    std::fs::write(tl.join("recipes/ok.toml"), POWER).unwrap();
    // no argument: the folder holding a .tlmbench/, which is the current directory here
    let o = Command::new(env!("CARGO_BIN_EXE_tlmbench")).arg("validate").current_dir(dir.path()).output().unwrap();
    assert!(o.status.success(), "{}", err_of(&o));
    assert!(out_of(&o).trim().ends_with(".tlmbench: ok"), "{}", out_of(&o));
    // one problem is "1 problem", two are "2 problems"
    std::fs::write(tl.join("recipes/bad.toml"), "schema = 1\n[[recipe]]\nname = \"x\"\nexpr = \"volts *\"\n").unwrap();
    let o = plain(&["validate", s(&tl)]);
    assert_eq!(code(&o), 3);
    // a path as the system writes it (recipes\bad.toml on Windows)
    assert!(err_of(&o).contains("bad.toml") && err_of(&o).contains("1 problem in "), "{}", err_of(&o));
    assert!(!err_of(&o).contains("1 problems"), "{}", err_of(&o));
    std::fs::write(tl.join("recipes/bad2.toml"), "this is = not toml [").unwrap();
    let o = plain(&["validate", s(dir.path())]);
    assert_eq!(code(&o), 3);
    assert!(err_of(&o).contains("2 problems in "), "{}", err_of(&o));
}

#[test]
fn config_export_of_an_empty_cache_writes_nothing_and_says_so() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let out = dir.path().join("shared");
    let o = run(cache.path(), &["config", "export", "--out", s(&out)]);
    assert!(o.status.success(), "{}", err_of(&o));
    assert_eq!(out_of(&o), "");
    assert!(err_of(&o).contains(&format!("0 files written to {}", out.display())), "{}", err_of(&o));
}

#[test]
fn record_follows_a_file_to_its_end_and_reports_the_stream_health() {
    let (dir, sessions) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    let url = format!("file://{}", f.display());
    let o = plain(&["record", &url, "--out", s(sessions.path()), "--idle-end", "0.3", "--seconds", "20", "--json"]);
    assert!(o.status.success(), "{}", err_of(&o));
    let v: serde_json::Value = serde_json::from_str(out_of(&o).trim()).unwrap();
    assert_eq!(v["health"]["records_written"], 30);
    assert_eq!(v["health"]["records_dropped"], 0);
    let file = PathBuf::from(v["file"].as_str().unwrap());
    assert!(file.is_file() && file.starts_with(s(sessions.path())), "{file:?}");
    assert!(Path::new(v["session"].as_str().unwrap()).join("session.json").is_file());
    // the text form: the file, then one line of health
    let o =
        plain(&["record", &url, "--out", s(sessions.path()), "--idle-end", "0.3", "--seconds", "20", "--ring-mb", "1"]);
    assert!(o.status.success(), "{}", err_of(&o));
    let t = out_of(&o);
    assert!(t.lines().count() >= 2, "{t}");
    assert!(
        t.contains("30 records in ")
            && t.contains(" · 0 dropped · 0 missing, 0 repeated by sequence · ring high water "),
        "{t}"
    );
}

#[test]
fn record_refuses_a_descriptor_it_cannot_read_a_source_it_cannot_use_and_a_folder_that_is_a_file() {
    let (dir, sessions) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    let url = format!("file://{}", f.display());
    let missing = dir.path().join("none.toml");
    let o = plain(&["record", &url, "--out", s(sessions.path()), "--descriptor", s(&missing)]);
    assert_eq!(code(&o), 3);
    assert!(err_of(&o).contains("none.toml"), "{}", err_of(&o));
    let bad = dir.path().join("bad.toml");
    std::fs::write(&bad, "schema = 1\nrecord_size = 0\n").unwrap();
    let o = plain(&["record", &url, "--out", s(sessions.path()), "--descriptor", s(&bad)]);
    assert_eq!(code(&o), 3);
    assert!(err_of(&o).contains("bad.toml"), "{}", err_of(&o));
    // a socket needs a descriptor
    let o = plain(&["record", "tcp://127.0.0.1:9", "--out", s(sessions.path())]);
    assert_eq!(code(&o), 3, "{}", err_of(&o));
    // the session folder can't be made inside a file
    let file = dir.path().join("afile");
    std::fs::write(&file, "x").unwrap();
    let o = plain(&["record", &url, "--out", s(&file)]);
    assert_eq!(code(&o), 2);
    assert!(err_of(&o).contains("afile"), "{}", err_of(&o));
}

const FLIGHT: &str = r#"
    schema = 1
    name = "flight"
    [packets]
    sync = "EB90"
    header_size = 8
    length = { offset = 2, type = "u16" }
    id = { offset = 4, type = "u8" }
    [[packet_types]]
    id = 1
    name = "gps"
    record_size = 12
    time = { source = "field", field = "t", unit = "ms" }
    fields = [ { name = "t", type = "u64", offset = 8 }, { name = "lat", type = "f32", offset = 16 } ]
    [[packet_types]]
    id = 2
    name = "imu"
    record_size = 4
    time = { source = "rate", rate_hz = 100.0 }
    fields = [ { name = "ax", type = "i16", offset = 8 }, { name = "ay", type = "i16", offset = 10 } ]
"#;

/// Serves 30 gps and 30 imu packets on a port and hangs up; the descriptor's path.
fn serve_flight(dir: &Path) -> (u16, PathBuf, std::thread::JoinHandle<()>) {
    use std::io::Write;
    use tlmbench_decode::descriptor::Descriptor;
    use tlmbench_decode::packets::encode_packet;
    let d = Descriptor::parse(FLIGHT).unwrap();
    let p = d.packets.as_ref().unwrap();
    let mut data = Vec::new();
    for i in 0..30u64 {
        let mut header = vec![0u8; 8];
        header[4] = 1;
        let mut gps = (i * 100).to_le_bytes().to_vec();
        gps.extend((i as f32).to_le_bytes());
        data.extend(encode_packet(p, false, &header, &gps).unwrap());
        header[4] = 2;
        data.extend(encode_packet(p, false, &header, &[i as u8, 0, 0, 0]).unwrap());
    }
    let toml = dir.join("flight.toml");
    std::fs::write(&toml, FLIGHT).unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = std::thread::spawn(move || {
        let (mut conn, _) = listener.accept().unwrap();
        conn.write_all(&data).unwrap();
    });
    (port, toml, server)
}

#[test]
fn record_of_a_packet_stream_reports_each_packet_type_as_its_own_source() {
    let (dir, sessions) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (port, toml, server) = serve_flight(dir.path());
    let url = format!("tcp://127.0.0.1:{port}");
    let o = plain(&[
        "record",
        &url,
        "--descriptor",
        s(&toml),
        "--out",
        s(sessions.path()),
        "--seconds",
        "30",
        "--ext",
        "pkt",
        "--json",
    ]);
    server.join().unwrap();
    assert!(o.status.success(), "{}", err_of(&o));
    let v: serde_json::Value = serde_json::from_str(out_of(&o).trim()).unwrap();
    // recorded raw (owner, Dec 1): one file for the connection, under the extension asked for
    for x in v["sources"].as_array().unwrap() {
        assert!(x["file"].as_str().unwrap().ends_with("source-1.pkt"), "{v}");
    }
    let sources = v["sources"].as_array().expect("one entry per packet type");
    let mut types: Vec<(&str, u64)> = sources
        .iter()
        .map(|x| (x["type"].as_str().unwrap(), x["health"]["records_written"].as_u64().unwrap()))
        .collect();
    types.sort();
    assert_eq!(types, [("gps", 30), ("imu", 30)]);
    assert!(sources.iter().all(|x| Path::new(x["file"].as_str().unwrap()).is_file()), "{v}");
}

#[test]
fn record_of_a_packet_stream_in_text_names_each_type_before_its_numbers() {
    let (dir, sessions) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (port, toml, server) = serve_flight(dir.path());
    let url = format!("tcp://127.0.0.1:{port}");
    let o = plain(&["record", &url, "--descriptor", s(&toml), "--out", s(sessions.path()), "--seconds", "30"]);
    server.join().unwrap();
    assert!(o.status.success(), "{}", err_of(&o));
    let t = out_of(&o);
    assert!(t.lines().any(|l| l.starts_with("gps: 30 records in ")), "{t}");
    assert!(t.lines().any(|l| l.starts_with("imu: 30 records in ")), "{t}");
    // the types share one raw file: listed once, first
    let files: Vec<&str> = t.lines().filter(|l| l.starts_with(s(sessions.path()))).collect();
    assert_eq!(files.len(), 1, "{t}");
    assert!(t.starts_with(files[0]) && files[0].ends_with("source-1.bin"), "{t}");
}

#[test]
fn a_profile_in_toml_is_read_like_the_apps_json_and_one_that_does_not_read_is_refused() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = log(dir.path());
    let profile = dir.path().join("p.toml");
    std::fs::write(
        &profile,
        "schema = 1\nheader = [\"time\", \"volts\", \"mode\"]\n\n[profile.rate]\ntype = \"assume\"\nhz = 50\n",
    )
    .unwrap();
    let t = ok(cache.path(), &["info", s(&f), "--profile", s(&profile)]);
    assert!(t.contains("  Time      50 Hz, +0 s → +0.58 s (0.58 s)"), "{t}");
    let bad = dir.path().join("bad.toml");
    std::fs::write(&bad, "{").unwrap();
    let o = run(cache.path(), &["info", s(&f), "--profile", s(&bad)]);
    assert_eq!(code(&o), 3);
    assert!(err_of(&o).contains("bad.toml: not an import profile: TOML parse error"), "{}", err_of(&o));
    let o = run(cache.path(), &["info", s(&f), "--profile", s(&dir.path().join("none.toml"))]);
    assert_eq!(code(&o), 3);
    assert!(err_of(&o).contains("none.toml: "), "{}", err_of(&o));
}

#[test]
fn info_of_a_file_with_a_header_and_no_rows_says_so() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = dir.path().join("h.csv");
    std::fs::write(&f, "time,v\n").unwrap();
    let t = ok(cache.path(), &["info", s(&f)]);
    assert!(t.contains("  Time      row number (no time column), no samples"), "{t}");
    assert!(t.contains("  Samples   0") && t.contains("  Channels  2"), "{t}");
}

#[test]
fn record_of_a_source_that_cannot_connect_ends_with_its_error_and_code_2() {
    let (dir, sessions) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let toml = dir.path().join("flight.toml");
    std::fs::write(&toml, FLIGHT).unwrap();
    // a port nobody listens on
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let url = format!("tcp://127.0.0.1:{port}");
    let o = plain(&["record", &url, "--descriptor", s(&toml), "--out", s(sessions.path()), "--seconds", "30"]);
    assert_eq!(code(&o), 2, "{}{}", out_of(&o), err_of(&o));
    assert!(err_of(&o).starts_with("tlmbench: "), "{}", err_of(&o));
    // in plain words, whichever the system's are ("refused" on macOS and Linux, "timed out" on Windows: CI, Nov 29)
    assert!(err_of(&o).contains(&format!("nothing is listening at 127.0.0.1:{port}")), "{}", err_of(&o));
}

/// A MAT variable: its name, class, rows, columns, data element type and bytes.
type MatVar<'a> = (&'a str, u32, usize, usize, u32, Vec<u8>);

/// A MAT v5 file (little-endian, uncompressed) of these variables.
fn mat5(vars: &[MatVar]) -> Vec<u8> {
    let mut out = b"MATLAB 5.0 MAT-file, Platform: test".to_vec();
    out.resize(116, b' ');
    out.extend([0u8; 8]);
    out.extend(0x0100u16.to_le_bytes());
    out.extend(b"IM");
    let el = |t: u32, d: &[u8]| {
        let mut e = t.to_le_bytes().to_vec();
        e.extend((d.len() as u32).to_le_bytes());
        e.extend(d);
        e.resize(8 + d.len().div_ceil(8) * 8, 0);
        e
    };
    for (name, class, r, c, ty, data) in vars {
        let mut m = el(6, &[class.to_le_bytes(), 0u32.to_le_bytes()].concat());
        m.extend(el(5, &[(*r as i32).to_le_bytes(), (*c as i32).to_le_bytes()].concat()));
        m.extend(el(1, name.as_bytes()));
        m.extend(el(*ty, data));
        out.extend(el(14, &m));
    }
    out
}

#[test]
fn info_on_a_mat_file_gives_each_left_out_array_its_own_reason() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let doubles = |v: &[f64]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let t: Vec<f64> = (0..600).map(|i| i as f64 / 100.0).collect();
    let v: Vec<f64> = (0..600).map(|i| (i as f64).sin()).collect();
    let pilot: Vec<u8> = "Ada".encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let f = dir.path().join("run.mat");
    std::fs::write(
        &f,
        mat5(&[
            ("t", 6, 600, 1, 9, doubles(&t)),
            ("v", 6, 600, 1, 9, doubles(&v)),
            ("gain", 6, 1, 1, 9, doubles(&[2.5])),
            ("pilot", 4, 1, 3, 4, pilot),
        ]),
    )
    .unwrap();
    let text = ok(cache.path(), &["info", s(&f)]);
    let line = text.lines().find(|l| l.starts_with("  Skipped")).unwrap_or_else(|| panic!("{text}"));
    // each array says why, once: no "(text)" after the list, and one value in the singular
    assert!(line.contains("pilot (text)") && line.contains("gain (1 value, not 600)"), "{line}");
    assert!(!line.contains("(text) (text)") && !line.ends_with(") (text)") && !line.contains("1 values"), "{line}");
}
