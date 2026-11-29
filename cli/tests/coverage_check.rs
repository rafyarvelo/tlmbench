//! `tlmbench check` at its edges: which files a folder run takes, sets from files and folders and from import
//! profiles, files that can't be checked, every verdict in every report, and `--watch`'s refusals (R6c.3).

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn run(cache: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tlmbench")).arg("check").args(args).arg("--cache").arg(cache).output().unwrap()
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap()
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn stderr(o: &Output) -> String {
    String::from_utf8_lossy(&o.stderr).into_owned()
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

/// 30 rows: `volts` is the row number mod 5, one row every 0.1 s (a jump after the 20th).
fn log(path: &Path) {
    let mut t = String::from("time,volts\n");
    for i in 0..30 {
        let time = if i < 20 { i as f64 * 0.1 } else { 5.0 + i as f64 * 0.1 };
        t.push_str(&format!("{time:.1},{}\n", i % 5));
    }
    std::fs::write(path, t).unwrap();
}

/// A set with one check of each verdict and a rule that marks events.
const MIXED: &str = r#"schema = 1
name = "Mixed"
runs_on_any_file = true
info_groups = ["Info"]

[[check]]
name = "Never negative"
group = "Limits"
expect = "volts >= 0"

[[check]]
name = "Under 4"
group = "Limits"
expect = "volts < 4"

[[check]]
name = "Under 3 warn"
group = "Limits"
expect = "volts < 3"
severity = "warn"

[[check]]
name = "Only when high"
group = "Limits"
when = "volts > 100"
expect = "volts > 0"

[[check]]
name = "Switched off"
group = "Limits"
expect = "volts > 0"
enabled = false

[[check]]
name = "Missing channel"
group = "Limits"
expect = "nope > 1"

[[check]]
name = "Spike"
kind = "rule"
group = "Rules"
expect = "volts >= 4"
category = "spike"

[[check]]
name = "Info check"
group = "Info"
expect = "volts < 4"
"#;

const SIMPLE: &str = "schema = 1\nname = \"Simple\"\nruns_on_any_file = true\n\n[[check]]\nname = \"Non-negative\"\nexpect = \"volts >= 0\"\n";

fn folder(dir: &Path) -> PathBuf {
    let f = dir.join("runs");
    std::fs::create_dir_all(f.join(".tlmbench/checks")).unwrap();
    std::fs::write(f.join(".tlmbench/checks/simple.toml"), SIMPLE).unwrap();
    f
}

#[test]
fn a_folder_run_takes_the_recording_formats_in_name_order_and_leaves_the_rest() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = folder(dir.path());
    log(&f.join("b.csv"));
    log(&f.join("a.tsv"));
    log(&f.join(".hidden.csv"));
    std::fs::write(f.join("c.dat"), "no descriptor, no recording").unwrap();
    std::fs::write(f.join("notes.md"), "# notes").unwrap();
    std::fs::create_dir(f.join("sub.csv")).unwrap();
    let o = run(cache.path(), &[s(&f), "--set", "Simple"]);
    assert_eq!(code(&o), 0, "{}{}", stdout(&o), stderr(&o));
    let t = stdout(&o);
    let named: Vec<&str> = t.lines().filter(|l| !l.starts_with(' ') && l.contains('.')).collect();
    assert_eq!(named.len(), 2, "{t}");
    assert!(named[0].ends_with("a.tsv") && named[1].ends_with("b.csv"), "{t}");
    assert!(t.contains("2 files"), "{t}");
}

#[test]
fn arguments_that_make_no_run_are_refused_before_anything_is_checked() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = folder(dir.path());
    log(&f.join("a.csv"));
    let o = run(cache.path(), &[s(&f.join("a.csv")), "--set", "Simple", "--report", "json"]);
    assert_eq!(code(&o), 3);
    assert!(stderr(&o).contains("--report needs --out"), "{}", stderr(&o));
    // a folder with no recordings in it
    let empty = dir.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    let o = run(cache.path(), &[s(&empty), "--set", "Simple"]);
    assert_eq!(code(&o), 2);
    assert!(stderr(&o).contains("no recordings found"), "{}", stderr(&o));
    // watching a file
    let o = run(cache.path(), &[s(&f.join("a.csv")), "--set", "Simple", "--watch"]);
    assert_eq!(code(&o), 3);
    assert!(
        stderr(&o).contains("--watch takes folders: ") && stderr(&o).contains("a.csv is not one"),
        "{}",
        stderr(&o)
    );
}

#[test]
fn sets_come_from_files_and_folders_given_and_a_set_that_does_not_read_is_a_configuration_error() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let csv = dir.path().join("a.csv");
    log(&csv);
    let sets = dir.path().join("sets");
    std::fs::create_dir(&sets).unwrap();
    std::fs::write(sets.join("simple.toml"), SIMPLE).unwrap();
    // a folder of sets, and the same set again from a file: the first one found is the one that runs
    let again = dir.path().join("again.toml");
    std::fs::write(&again, SIMPLE.replace("volts >= 0", "volts > 100")).unwrap();
    let o = run(cache.path(), &[s(&csv), "--sets-from", s(&sets), "--sets-from", s(&again), "--set", "Simple"]);
    assert_eq!(code(&o), 0, "{}{}", stdout(&o), stderr(&o));
    let o = run(cache.path(), &[s(&csv), "--sets-from", s(&again), "--sets-from", s(&sets), "--set", "Simple"]);
    assert_eq!(code(&o), 1, "the file came first: {}", stdout(&o));
    // a folder with a file that doesn't read names the file
    std::fs::write(sets.join("broken.toml"), "this = [").unwrap();
    let o = run(cache.path(), &[s(&csv), "--sets-from", s(&sets), "--set", "Simple"]);
    assert_eq!(code(&o), 3);
    assert!(stderr(&o).contains("broken.toml"), "{}", stderr(&o));
    // a set file that isn't there, and one that isn't TOML
    let o = run(cache.path(), &[s(&csv), "--sets-from", s(&dir.path().join("none.toml")), "--set", "Simple"]);
    assert_eq!(code(&o), 3);
    assert!(stderr(&o).contains("none.toml"), "{}", stderr(&o));
    let junk = dir.path().join("junk.toml");
    std::fs::write(&junk, "this = [").unwrap();
    let o = run(cache.path(), &[s(&csv), "--sets-from", s(&junk), "--set", "Simple"]);
    assert_eq!(code(&o), 3);
    assert!(stderr(&o).contains("junk.toml"), "{}", stderr(&o));
}

#[test]
fn a_shared_import_profile_names_the_sets_a_csv_runs_and_a_name_that_is_not_there_is_refused() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = folder(dir.path());
    log(&f.join("a.csv"));
    std::fs::create_dir_all(f.join(".tlmbench/profiles")).unwrap();
    let profile =
        |sets: &str| format!("schema = 1\nheader = [\"time\", \"volts\"]\n\n[profile]\ncheck_sets = [{sets}]\n");
    std::fs::write(f.join(".tlmbench/profiles/runs.toml"), profile("\"Simple\"")).unwrap();
    let o = run(cache.path(), &[s(&f.join("a.csv")), "--sets-from-profile"]);
    assert_eq!(code(&o), 0, "{}{}", stdout(&o), stderr(&o));
    assert!(stdout(&o).contains("Simple · Pass"), "{}", stdout(&o));
    // a file that isn't a CSV has no profile
    std::fs::write(f.join("b.txt"), "x").unwrap();
    let o = run(cache.path(), &[s(&f.join("b.txt")), "--sets-from-profile", "--set", "Simple"]);
    assert!(!stdout(&o).contains("Ghost"), "{}", stdout(&o));
    // the profile names a set nobody has
    std::fs::write(f.join(".tlmbench/profiles/runs.toml"), profile("\"Simple\", \"Ghost\"")).unwrap();
    let o = run(cache.path(), &[s(&f.join("a.csv")), "--sets-from-profile"]);
    assert_eq!(code(&o), 3);
    assert!(stderr(&o).contains("no check set called \"Ghost\""), "{}", stderr(&o));
}

#[test]
fn a_file_that_cannot_be_checked_is_named_in_every_report_and_the_run_exits_2() {
    let (dir, cache, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = folder(dir.path());
    log(&f.join("a.csv"));
    std::fs::write(f.join("b.csv"), "").unwrap();
    let o = run(cache.path(), &[s(&f), "--set", "Simple", "--report", "junit,csv,json,html", "--out", s(out.path())]);
    assert_eq!(code(&o), 2, "{}{}", stdout(&o), stderr(&o));
    let t = stdout(&o);
    assert!(t.contains("b.csv\n  can't be checked: "), "{t}");
    let junit = std::fs::read_to_string(out.path().join("junit.xml")).unwrap();
    assert!(junit.contains("<testcase name=\"open\"><error message=\""), "{junit}");
    assert!(junit.contains("errors=\"1\""), "{junit}");
    let csv = std::fs::read_to_string(out.path().join("results.csv")).unwrap();
    let row = csv.lines().find(|l| l.contains("b.csv")).unwrap();
    assert!(row.contains(",,,,,,error,,,,,,,,"), "{row}");
    let html = std::fs::read_to_string(out.path().join("report.html")).unwrap();
    assert!(html.contains("<td colspan=\"3\"></td><td class=\"err\">"), "{html}");
    // the grid has a row for the file that was checked only
    assert!(html.contains("<h2>Simple</h2>") && html.contains("a.csv"), "{html}");
}

#[test]
fn recipes_that_cannot_be_read_stop_that_file_but_not_the_run() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = folder(dir.path());
    log(&f.join("a.csv"));
    let missing = dir.path().join("none.toml");
    let o = run(cache.path(), &[s(&f.join("a.csv")), "--set", "Simple", "--recipes", s(&missing)]);
    assert_eq!(code(&o), 2);
    assert!(stdout(&o).contains("can't be checked: ") && stdout(&o).contains("none.toml"), "{}", stdout(&o));
}

#[test]
fn every_verdict_is_worded_in_the_summary_and_in_each_report() {
    let (dir, cache, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let csv = dir.path().join("log.csv");
    log(&csv);
    let mixed = dir.path().join("mixed.toml");
    std::fs::write(&mixed, MIXED).unwrap();
    let base = [
        s(&csv),
        "--sets-from",
        s(&mixed),
        "--set",
        "Mixed",
        "--report",
        "junit,csv,json,html",
        "--out",
        s(out.path()),
    ];
    let o = run(cache.path(), &base);
    // the worst of a failed check and a check that couldn't run
    assert_eq!(code(&o), 2, "{}", stderr(&o));
    let t = stdout(&o);
    assert!(t.contains("  Mixed · Fail\n"), "{t}");
    assert!(t.contains("    Limits · Fail\n"), "{t}");
    assert!(t.contains("      Under 4 · Fail · 6× · "), "{t}");
    assert!(t.contains("      Under 3 warn · Warn · 6× · "), "{t}");
    assert!(t.contains("      Missing channel · Can't run · There's no channel called nope\n"), "{t}");
    assert!(t.contains("    Rules · 6 events\n"), "{t}");
    assert!(t.contains("      Spike · Events · 6× · "), "{t}");
    assert!(t.contains("    Info (info only) · Fail\n"), "{t}");
    assert!(
        !t.contains("Never negative") && !t.contains("Only when high") && !t.contains("Switched off"),
        "passes, n/a and off stay out: {t}"
    );
    assert!(t.contains("1 files · 2 failed · 1 warnings · 1 couldn't run"), "{t}");

    let junit = std::fs::read_to_string(out.path().join("junit.xml")).unwrap();
    assert!(junit.contains("tests=\"8\" failures=\"2\" errors=\"1\""), "{junit}");
    // without --fail-on warn a warning is only a note
    assert!(
        junit.contains("<testcase classname=\"Mixed.Limits\" name=\"Under 3 warn\"><system-out>Warn · 6× · "),
        "{junit}"
    );
    assert!(
        junit.contains("name=\"Only when high\"><skipped message=\"Not applicable · its When never held\"/>"),
        "{junit}"
    );
    assert!(junit.contains("name=\"Switched off\"><skipped message=\"Off · turned off\"/>"), "{junit}");
    assert!(junit.contains("classname=\"Mixed.Rules\" name=\"Spike\"><system-out>Events · 6× · "), "{junit}");
    assert!(junit.contains("name=\"Never negative\"/>"), "{junit}");
    let csv_text = std::fs::read_to_string(out.path().join("results.csv")).unwrap();
    assert!(csv_text.lines().any(|l| l.contains(",Spike,rule,fail,mark,6,")), "{csv_text}");
    assert!(csv_text.lines().any(|l| l.contains(",Under 3 warn,check,warn,warn,6,")), "{csv_text}");
    assert!(
        csv_text.lines().any(|l| l.contains(",Only when high,check,fail,na,0,") && l.ends_with("its When never held")),
        "{csv_text}"
    );
    let html = std::fs::read_to_string(out.path().join("report.html")).unwrap();
    for class in ["fail", "warn", "pass", "cant", "mark", "na", "off"] {
        // every verdict has a colour; the grid and the list use the classes of the ones that happened
        assert!(html.contains(&format!(".{class}{{")) || html.contains(&format!(".{class},")), "{class}");
    }
    assert!(html.contains("<td class=\"mark\">Events</td>"), "{html}");
    assert!(
        html.contains("<td class=\"cant\">Can&apos;t run") || html.contains("<td class=\"cant\">Can't run"),
        "{html}"
    );
    // with --fail-on warn a warning is a failure in JUnit too
    let strict = tempfile::tempdir().unwrap();
    let mut args = base.to_vec();
    args[8] = s(strict.path());
    args.extend(["--fail-on", "warn"]);
    run(cache.path(), &args);
    let junit = std::fs::read_to_string(strict.path().join("junit.xml")).unwrap();
    assert!(junit.contains("<failure type=\"warning\" message=\"Warn · 6× · "), "{junit}");
    assert!(junit.contains("failures=\"3\""), "{junit}");
}

#[test]
fn a_report_folder_that_cannot_be_made_is_a_failure_to_write_with_code_2() {
    let (dir, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let csv = dir.path().join("log.csv");
    log(&csv);
    let set = dir.path().join("simple.toml");
    std::fs::write(&set, SIMPLE).unwrap();
    let file = dir.path().join("afile");
    std::fs::write(&file, "x").unwrap();
    let o =
        run(cache.path(), &[s(&csv), "--sets-from", s(&set), "--set", "Simple", "--report", "json", "--out", s(&file)]);
    assert_eq!(code(&o), 2);
    assert!(stderr(&o).contains("afile"), "{}", stderr(&o));
}

const GPS: &str = r#"
schema = 1
[packets]
sync = "EB90"
header_size = 6
length = { offset = 2, type = "u16" }
id = { offset = 4, type = "u8" }

[[packet_types]]
id = 1
name = "gps"
record_size = 4
time = { source = "rate", rate_hz = 10.0 }
fields = [ { name = "lat", type = "f32", offset = 6 } ]
"#;

#[test]
fn the_views_a_check_run_exports_get_every_option_the_run_was_given() {
    use tlmbench_decode::descriptor::Descriptor;
    use tlmbench_decode::packets::encode_packet;
    let (dir, cache, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let cfg = dir.path().join("shared/.tlmbench");
    std::fs::create_dir_all(cfg.join("checks")).unwrap();
    std::fs::write(cfg.join("checks/lat.toml"), "schema = 1\nname = \"Lat\"\nruns_on_any_file = true\n\n[[check]]\nname = \"Lat under 5\"\nexpect = \"lat < 5\"\n").unwrap();
    let recipes = dir.path().join("recipes");
    std::fs::create_dir(&recipes).unwrap();
    std::fs::write(
        recipes.join("r.toml"),
        "schema = 1\n\n[[recipe]]\nname = \"Double\"\nexpr = \"lat * 2\"\nautomatic = true\n",
    )
    .unwrap();
    let d = Descriptor::parse(GPS).unwrap();
    let p = d.packets.as_ref().unwrap();
    let mut data = Vec::new();
    for i in 0..10u32 {
        data.extend(encode_packet(p, false, &[0, 0, 0, 0, 1, 0], &(i as f32).to_le_bytes()).unwrap());
    }
    let (bin, toml) = (dir.path().join("flight.bin"), dir.path().join("flight.toml"));
    std::fs::write(&bin, data).unwrap();
    std::fs::write(&toml, GPS).unwrap();
    let viewer = dir.path().join("viewer");
    std::fs::create_dir(&viewer).unwrap();
    std::fs::write(viewer.join("index.html"), "<!doctype html>viewer").unwrap();
    let o = Command::new(env!("CARGO_BIN_EXE_tlmbench"))
        .env("TLMBENCH_VIEWER", &viewer)
        .arg("check")
        .args([s(&bin), "--descriptor", s(&toml), "--type", "gps", "--set", "Lat", "--report", "html", "--views"])
        .args(["--out", s(out.path()), "--config", s(&cfg), "--recipes", s(&recipes), "--derived"])
        .args(["--expr", "twice=lat*2", "--native-plugin", "libnone.so", "--cache", s(cache.path())])
        .output()
        .unwrap();
    // lat reaches 9: the check fails, and the failing file gets its export, made with the same options
    assert_eq!(code(&o), 1, "{}{}", stdout(&o), stderr(&o));
    let view = out.path().join("views/01-flight");
    assert_eq!(std::fs::read_to_string(view.join("index.html")).unwrap(), "<!doctype html>viewer");
    let m: serde_json::Value = serde_json::from_slice(&std::fs::read(view.join("export.json")).unwrap()).unwrap();
    assert_eq!(m["checks"][0]["set"]["name"], "Lat");
    assert_eq!(m["files"][0]["samples"], 10);
    let html = std::fs::read_to_string(out.path().join("report.html")).unwrap();
    assert!(html.contains("views/01-flight/index.html#show="), "{html}");
}
