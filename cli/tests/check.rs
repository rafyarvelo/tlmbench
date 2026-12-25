//! `tlmbench check`: sets from `.tlmbench/checks`, exit codes, reports, recipes by name, import-profile sets and the
//! cached results.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn run(cache: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tlmbench")).arg("check").args(args).arg("--cache").arg(cache).output().unwrap()
}

fn code(o: &Output) -> i32 {
    o.status.code().unwrap()
}

fn text(o: &Output) -> String {
    format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr))
}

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

/// good.csv passes; bad.csv has a long low-battery stretch and a peak; nogps.csv is missing nothing but gps_alt, in
/// all three (the Info group is info only).
fn folder(dir: &Path) -> PathBuf {
    let f = dir.join("flights");
    std::fs::create_dir_all(f.join(".tlmbench/checks")).unwrap();
    std::fs::create_dir_all(f.join(".tlmbench/recipes")).unwrap();
    std::fs::write(f.join(".tlmbench/checks/acceptance.toml"), SET).unwrap();
    std::fs::write(
        f.join(".tlmbench/recipes/power.toml"),
        "schema = 1\n\n[[recipe]]\nname = \"Power\"\nexpr = \"battery_v * current_a\"\nautomatic = false\n",
    )
    .unwrap();
    for (name, low) in [("good", false), ("bad", true)] {
        let mut t = String::from("time,battery_v,current_a\n");
        for i in 0..200 {
            let v = if low && (50..100).contains(&i) { 11.0 } else { 13.0 };
            let a = if low && i == 150 { 6.0 } else { 2.0 };
            t.push_str(&format!("{:.1},{v},{a}\n", i as f64 / 10.0));
        }
        std::fs::write(f.join(format!("{name}.csv")), t).unwrap();
    }
    f
}

#[test]
fn a_folder_run_reports_and_exits_by_result() {
    let (data, cache, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = folder(data.path());
    let o = run(
        cache.path(),
        &[
            f.to_str().unwrap(),
            "--set",
            "Acceptance",
            "--report",
            "junit,csv,json,html",
            "--out",
            out.path().to_str().unwrap(),
        ],
    );
    let t = text(&o);
    // bad.csv: low battery 5 s (fail), peak 6 A (fail), power 13 * 6 = 78 W (warn); gps_alt is missing everywhere
    assert_eq!(code(&o), 2, "{t}");
    assert!(t.contains("bad.csv") && t.contains("Battery above 12 V · Fail · 1× · 5 s"), "{t}");
    assert!(t.contains("Peak current · Fail"), "{t}");
    assert!(t.contains("max 6 (limit 5)"), "{t}");
    assert!(t.contains("Power under 50 W · Warn"), "{t}");
    assert!(t.contains("good.csv"), "{t}");

    let csv = std::fs::read_to_string(out.path().join("results.csv")).unwrap();
    assert!(csv.starts_with("file,set,group,check,kind,severity,verdict,count,seconds"), "{csv}");
    let line = csv.lines().find(|l| l.contains("bad.csv") && l.contains("Battery above 12 V")).unwrap();
    assert!(line.contains(",fail,1,5.000,11,"), "{line}");
    assert!(csv.lines().any(|l| l.contains("good.csv") && l.contains("Battery above 12 V") && l.contains(",pass,0,")));
    assert!(csv.lines().any(|l| l.contains("Altitude set") && l.contains(",cant,")));

    let junit = std::fs::read_to_string(out.path().join("junit.xml")).unwrap();
    assert!(junit.contains("<testsuite name=") && junit.contains("classname=\"Acceptance.Power\""), "{junit}");
    assert!(junit.contains("<failure message=\"Fail · 1× · 5 s"), "{junit}");
    assert!(
        junit.contains("<error message=\"Can&apos;t run") || junit.contains("<error message=\"Can't run"),
        "{junit}"
    );

    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.path().join("results.json")).unwrap()).unwrap();
    assert_eq!(json.as_array().unwrap().len(), 2);
    let bad = json.as_array().unwrap().iter().find(|f| f["file"].as_str().unwrap().ends_with("bad.csv")).unwrap();
    assert_eq!(bad["sets"][0]["verdict"], "fail");
    assert_eq!(bad["sets"][0]["checks"][0]["result"]["runs"][0]["start"], "5000000000");
    let html = std::fs::read_to_string(out.path().join("report.html")).unwrap();
    assert!(html.contains("Results by file") && html.contains("class=\"v fail\""), "{html}");
}

#[test]
fn exit_codes_follow_the_worst_thing_that_happened() {
    let (data, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = folder(data.path());
    let good = f.join("good.csv");
    let (g, set) = (good.to_str().unwrap(), "Acceptance");
    // good.csv alone: every check passes, and the one that can't run (gps_alt) is 2 unless allowed
    let o = run(cache.path(), &[g, "--set", set]);
    assert_eq!(code(&o), 2, "{}", text(&o));
    let o = run(cache.path(), &[g, "--set", set, "--allow-cant-run"]);
    assert_eq!(code(&o), 0, "{}", text(&o));
    // the failing file is 1
    let o = run(cache.path(), &[f.join("bad.csv").to_str().unwrap(), "--set", set, "--allow-cant-run"]);
    assert_eq!(code(&o), 1, "{}", text(&o));
    // a warning alone passes, unless --fail-on warn
    let warn_only = f.join("warn.csv");
    let mut t = String::from("time,battery_v,current_a\n");
    for i in 0..100 {
        t.push_str(&format!("{:.1},13,{}\n", i as f64 / 10.0, if i == 40 { 4.5 } else { 2.0 }));
    }
    std::fs::write(&warn_only, t).unwrap(); // 13 * 4.5 = 58.5 W: only the warning
    let w = warn_only.to_str().unwrap();
    assert_eq!(code(&run(cache.path(), &[w, "--set", set, "--allow-cant-run"])), 0);
    assert_eq!(code(&run(cache.path(), &[w, "--set", set, "--allow-cant-run", "--fail-on", "warn"])), 1);
    // configuration errors are 3: no set named, a set that isn't there, a mistake in an expression
    assert_eq!(code(&run(cache.path(), &[g])), 3);
    let o = run(cache.path(), &[g, "--set", "Nope"]);
    assert_eq!(code(&o), 3);
    assert!(text(&o).contains("no check set called \"Nope\" (found: Acceptance)"), "{}", text(&o));
    let broken = data.path().join("broken.toml");
    std::fs::write(&broken, "schema = 1\nname = \"Broken\"\n[[check]]\nname = \"x\"\nexpect = \"battery_v >\"\n")
        .unwrap();
    let o = run(cache.path(), &[g, "--sets-from", broken.to_str().unwrap(), "--set", "Broken"]);
    assert_eq!(code(&o), 3, "{}", text(&o));
    // an unreadable file is 2
    assert_eq!(code(&run(cache.path(), &[data.path().join("nothing.csv").to_str().unwrap(), "--set", set])), 2);
}

#[test]
fn results_are_cached_and_follow_the_set() {
    let (data, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = folder(data.path());
    let bad = f.join("bad.csv");
    let args = [bad.to_str().unwrap(), "--set", "Acceptance", "--allow-cant-run"];
    let first = text(&run(cache.path(), &args));
    let n = std::fs::read_dir(cache.path().join("checks-results")).unwrap().count();
    assert_eq!(n, 1);
    assert_eq!(text(&run(cache.path(), &args)), first);
    assert_eq!(
        std::fs::read_dir(cache.path().join("checks-results")).unwrap().count(),
        1,
        "the second run reads the cache"
    );
    // changing the set (here, the grace that makes the low stretch count) is a new version
    std::fs::write(f.join(".tlmbench/checks/acceptance.toml"), SET.replace("grace = 0.5", "grace = 6")).unwrap();
    let again = text(&run(cache.path(), &args));
    assert!(!again.contains("Battery above 12 V"), "a 5 s stretch is inside a 6 s grace: {again}");
    assert_eq!(std::fs::read_dir(cache.path().join("checks-results")).unwrap().count(), 2);
}

/// A set names a recipe of the folder that uses another one: editing that one is a new result, not the kept one.
#[test]
fn a_kept_result_follows_a_recipe_inside_a_recipe() {
    let (data, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = folder(data.path());
    let good = f.join("good.csv");
    let recipes = |factor: u32| {
        let r =
            |name: &str, expr: &str| format!("\n[[recipe]]\nname = \"{name}\"\nexpr = \"{expr}\"\nautomatic = false\n");
        let library = format!(
            "schema = 1\n{}{}",
            r("Power", "Watts + 0"),
            r("Watts", &format!("battery_v * current_a * {factor}"))
        );
        std::fs::write(f.join(".tlmbench/recipes/power.toml"), library).unwrap();
        text(&run(cache.path(), &[good.to_str().unwrap(), "--set", "Acceptance", "--allow-cant-run"]))
    };
    let first = recipes(1); // 26 W
    assert!(!first.contains("Power under 50 W"), "{first}");
    let second = recipes(10);
    assert!(second.contains("Power under 50 W"), "260 W is over the limit: {second}");
    assert_eq!(recipes(1), first);
}

#[test]
fn a_profile_names_its_sets() {
    let (data, cache) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = folder(data.path());
    let profile = data.path().join("profile.json");
    std::fs::write(&profile, r#"{"check_sets": ["Acceptance"]}"#).unwrap();
    let o = run(
        cache.path(),
        &[
            f.join("bad.csv").to_str().unwrap(),
            "--sets-from-profile",
            "--profile",
            profile.to_str().unwrap(),
            "--allow-cant-run",
        ],
    );
    assert_eq!(code(&o), 1, "{}", text(&o));
    assert!(text(&o).contains("Battery above 12 V · Fail"), "{}", text(&o));
}

#[test]
fn twenty_files_run_in_parallel_and_report_in_name_order() {
    let (data, cache, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = folder(data.path());
    for i in 0..18 {
        std::fs::copy(f.join(if i % 3 == 0 { "bad.csv" } else { "good.csv" }), f.join(format!("f{i:02}.csv"))).unwrap();
    }
    let o = run(
        cache.path(),
        &[
            f.to_str().unwrap(),
            "--set",
            "Acceptance",
            "--jobs",
            "4",
            "--allow-cant-run",
            "--report",
            "csv",
            "--out",
            out.path().to_str().unwrap(),
        ],
    );
    assert_eq!(code(&o), 1, "{}", text(&o));
    let csv = std::fs::read_to_string(out.path().join("results.csv")).unwrap();
    let files: Vec<&str> = csv.lines().skip(1).map(|l| l.split(',').next().unwrap()).collect();
    let mut firsts: Vec<&str> = files.to_vec();
    firsts.dedup();
    assert_eq!(firsts.len(), 20);
    assert!(firsts.windows(2).all(|w| w[0] < w[1]), "name order: {firsts:?}");
    let failing = csv.lines().filter(|l| l.contains("Battery above 12 V") && l.contains(",fail,fail,")).count();
    assert_eq!(failing, 7); // bad.csv and f00, f03, f06, f09, f12, f15
}

#[test]
fn the_html_report_links_failing_cells_to_an_export_at_the_first_violation() {
    let (data, cache, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = folder(data.path());
    let o = run(
        cache.path(),
        &[
            f.to_str().unwrap(),
            "--set",
            "Acceptance",
            "--report",
            "html",
            "--views",
            "--allow-cant-run",
            "--out",
            out.path().to_str().unwrap(),
        ],
    );
    if text(&o).contains("this build has no viewer") {
        eprintln!("skipped: this build has no viewer (run `just viewer` before building; ci-linux does)");
        return;
    }
    // the run itself still exits by its result (a failure here), and writes the report
    assert_eq!(code(&o), 1, "{}", text(&o));
    let html = std::fs::read_to_string(out.path().join("report.html")).unwrap();
    // bad.csv fails from 5.0 s (sample 50); its row links to its own export, framed on that violation (ns)
    assert!(html.contains("views/01-bad/index.html#show=5000000000,"), "{html}");
    assert!(!html.contains("views/02-good"), "a file that passes has no export: {html}");
    let view = out.path().join("views/01-bad");
    assert!(view.join("index.html").exists() && view.join("export.json").exists());
    let m: serde_json::Value = serde_json::from_slice(&std::fs::read(view.join("export.json")).unwrap()).unwrap();
    // the failing checks' channels, in their own panes, with the check set's summary and its violations marked
    let names: Vec<&str> =
        m["layout"]["panes"].as_array().unwrap().iter().map(|p| p["channels"][0].as_str().unwrap()).collect();
    assert!(names.contains(&"battery_v"), "{names:?}");
    assert_eq!(m["checks"][0]["set"]["name"], "Acceptance");
    assert!(!m["checks"][0]["events"].as_array().unwrap().is_empty());
    // the layout file that made it is not left behind
    assert!(!out.path().join("views/01-bad.layout.json").exists());
    // without --views the report has no links
    let plain = tempfile::tempdir().unwrap();
    run(
        cache.path(),
        &[f.to_str().unwrap(), "--set", "Acceptance", "--report", "html", "--out", plain.path().to_str().unwrap()],
    );
    assert!(!std::fs::read_to_string(plain.path().join("report.html")).unwrap().contains("index.html#show="));
}

#[test]
fn watch_checks_each_new_recording_once_it_is_complete() {
    let (data, cache, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = folder(data.path());
    let bad = std::fs::read(f.join("bad.csv")).unwrap();
    std::fs::remove_file(f.join("bad.csv")).unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_tlmbench"))
        .args(["check", f.to_str().unwrap(), "--set", "Acceptance", "--allow-cant-run", "--watch", "--settle", "0.5"])
        .args(["--stop-after", "6", "--report", "json", "--out", out.path().to_str().unwrap(), "--cache"])
        .arg(cache.path())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    // once it watches, a new recording arrives in two writes, as a logger would write it
    use std::io::{BufRead, Read};
    let mut err = std::io::BufReader::new(child.stderr.take().unwrap());
    let mut first = String::new();
    err.read_line(&mut first).unwrap();
    assert!(first.starts_with("Watching"), "{first}");
    let half = bad.len() / 2;
    std::fs::write(f.join("new.csv"), &bad[..half]).unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));
    std::fs::write(f.join("new.csv"), &bad).unwrap();
    let o = child.wait_with_output().unwrap();
    let mut rest = String::new();
    err.read_to_string(&mut rest).unwrap();
    let t = format!("{}{rest}", text(&o));
    // only the new file was checked (good.csv was there first), once, whole: the low-battery stretch is in it
    assert_eq!(code(&o), 1, "{t}");
    assert!(t.contains("new.csv") && !t.contains("good.csv"), "{t}");
    assert_eq!(t.matches("Battery above 12 V · Fail").count(), 1, "{t}");
    let json = std::fs::read_to_string(out.path().join("new.csv").join("results.json")).unwrap();
    assert!(json.contains("\"fail\""), "{json}");
}

/// Sets for some files of a folder (owner, Dec 16): a set's `files` patterns leave the other files out (not "Can't
/// run"), and a set for any file with its channels leaves out the files where none of its rows can run.
#[test]
fn a_set_runs_only_on_the_files_it_is_for() {
    let (data, cache, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = folder(data.path());
    // a bench recording with its own channel, and none of the flights'
    let mut t = String::from("time,torque_nm\n");
    for i in 0..100 {
        t.push_str(&format!("{:.1},{}\n", i as f64 / 10.0, if i == 30 { 9.0 } else { 1.0 }));
    }
    std::fs::write(f.join("bench-1.csv"), t).unwrap();
    let flights = "schema = 1\nname = \"Flights\"\nfiles = [\"good*\", \"BAD.csv\"]\n\n[[check]]\nname = \"Battery\"\ngroup = \"Power\"\nexpect = \"battery_v > 12\"\n";
    let bench = "schema = 1\nname = \"Bench\"\nruns_on_any_file = true\n\n[[check]]\nname = \"Torque\"\ngroup = \"Rig\"\nexpect = \"torque_nm < 5\"\n";
    std::fs::write(f.join(".tlmbench/checks/flights.toml"), flights).unwrap();
    std::fs::write(f.join(".tlmbench/checks/bench.toml"), bench).unwrap();
    let o = run(
        cache.path(),
        &[
            f.to_str().unwrap(),
            "--set",
            "Flights",
            "--set",
            "Bench",
            "--report",
            "json",
            "--out",
            out.path().to_str().unwrap(),
        ],
    );
    // bad.csv fails Flights and bench-1.csv fails Bench; nothing is "Can't run", so 1, not 2
    assert_eq!(code(&o), 1, "{}", text(&o));
    let json: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(out.path().join("results.json")).unwrap()).unwrap();
    let sets = |name: &str| -> Vec<String> {
        let file = json.as_array().unwrap().iter().find(|x| x["file"].as_str().unwrap().ends_with(name)).unwrap();
        file["sets"].as_array().unwrap().iter().map(|s| s["set"].as_str().unwrap().to_string()).collect()
    };
    assert_eq!(sets("good.csv"), ["Flights"]);
    assert_eq!(sets("bad.csv"), ["Flights"], "the pattern ignores case");
    assert_eq!(sets("bench-1.csv"), ["Bench"]);
    // the summary names the sets a file was left out of, so a run where nothing applied doesn't read as a clean pass
    let t = text(&o);
    let block = |name: &str| {
        t.split('\n')
            .skip_while(|l| !l.ends_with(name))
            .skip(1)
            .take_while(|l| l.starts_with(' '))
            .collect::<Vec<_>>()
            .join("\n")
    };
    assert!(block("good.csv").contains("not for this file: Bench"), "{t}");
    assert!(block("bench-1.csv").contains("not for this file: Flights"), "{t}");
    // validate --sample notes a pattern that matches no file beside the sample, and a set for other files
    let typo = "schema = 1\nname = \"Typo\"\nfiles = [\"flihgt-*.csv\"]\n\n[[check]]\nname = \"x\"\nexpect = \"battery_v > 0\"\n";
    std::fs::write(f.join(".tlmbench/checks/typo.toml"), typo).unwrap();
    let v = Command::new(env!("CARGO_BIN_EXE_tlmbench"))
        .args(["validate", f.to_str().unwrap(), "--sample", f.join("good.csv").to_str().unwrap(), "--cache"])
        .arg(cache.path())
        .output()
        .unwrap();
    let vt = text(&v);
    assert!(vt.contains("set \"Typo\": no file beside it matches \"flihgt-*.csv\""), "{vt}");
    assert!(vt.contains("set \"Typo\" is for other files (flihgt-*.csv)"), "{vt}");
    // a file no named set is for isn't opened (owner, Dec 17: a folder run read every file): one nothing can read is
    // listed as left out, not as an error
    std::fs::write(f.join("scratch.csv"), [0xffu8, 0xfe, 0x00, 0x01, 0x02]).unwrap();
    let o = run(cache.path(), &[f.to_str().unwrap(), "--set", "Flights"]);
    let t = text(&o);
    let s = t
        .split('\n')
        .skip_while(|l| !l.ends_with("scratch.csv"))
        .skip(1)
        .take_while(|l| l.starts_with(' '))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(s.contains("not for this file: Flights") && !s.to_lowercase().contains("error"), "{t}");
}

#[test]
fn pdf_writes_the_printable_report_and_keeps_the_exit_code() {
    let (data, cache, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let f = folder(data.path());
    let (pdf, dir) = (out.path().join("report.pdf"), out.path().join("reports"));
    let (folder, pdf_arg, dir_arg) = (f.to_str().unwrap(), pdf.to_str().unwrap(), dir.to_str().unwrap());
    let o = run(cache.path(), &[folder, "--set", "Acceptance", "--allow-cant-run", "--pdf", pdf_arg]);
    assert_eq!(code(&o), 1, "{}", text(&o));
    let made = std::fs::read(&pdf).unwrap();
    assert!(made.starts_with(b"%PDF-1.7") && made.ends_with(b"%%EOF\n"));
    // two files with a bookmark each, on Letter
    let raw = String::from_utf8_lossy(&made).into_owned();
    assert!(raw.contains("/Type/Outlines/Count 2") && raw.contains("/MediaBox[0 0 612 792]"));

    // the same with the other reports, in their folder, on A4; without charts it is smaller
    let o = run(
        cache.path(),
        &[folder, "--set", "Acceptance", "--report", "json,pdf", "--out", dir_arg, "--paper", "a4", "--charts", "none"],
    );
    assert_eq!(code(&o), 2, "{}", text(&o));
    assert!(dir.join("results.json").is_file());
    let small = std::fs::read(dir.join("report.pdf")).unwrap();
    assert!(String::from_utf8_lossy(&small).contains("/MediaBox[0 0 595.28 841.89]"));
    assert!(small.len() < made.len());
    // the same report as HTML, by itself and with the others
    let (page, both) = (out.path().join("report.html"), out.path().join("both"));
    let o = run(cache.path(), &[folder, "--set", "Acceptance", "--html", page.to_str().unwrap()]);
    assert_eq!(code(&o), 2, "{}", text(&o));
    let html = std::fs::read_to_string(&page).unwrap();
    assert!(html.starts_with("<!doctype html>") && html.contains("<svg") && html.contains("limit 12"), "{html}");
    run(cache.path(), &[folder, "--set", "Acceptance", "--report", "html,pdf", "--out", both.to_str().unwrap()]);
    let other = std::fs::read_to_string(both.join("report.html")).unwrap();
    let same = |h: &str| h.split(" UTC").map(|p| p[..p.len().saturating_sub(20)].to_owned()).collect::<Vec<_>>();
    assert_eq!(same(&html), same(&other), "--html and --report html differ by the time they were made only");
    assert!(both.join("report.pdf").is_file());

    // files given by themselves are named as they were typed
    let near = Command::new(env!("CARGO_BIN_EXE_tlmbench"))
        .current_dir(f.parent().unwrap())
        .args(["check", "./flights/good.csv", "--set", "Acceptance", "--html", page.to_str().unwrap(), "--cache"])
        .arg(cache.path())
        .output()
        .unwrap();
    assert_eq!(code(&near), 2, "{}", text(&near));
    assert!(std::fs::read_to_string(&page).unwrap().contains("<p class=\"sub\">flights/good.csv</p>"));

    // with a chart of every check that ran, larger
    let all = out.path().join("all.pdf");
    let o = run(cache.path(), &[folder, "--set", "Acceptance", "--pdf", all.to_str().unwrap(), "--charts", "all"]);
    assert_eq!(code(&o), 2, "{}", text(&o));
    assert!(std::fs::metadata(&all).unwrap().len() > made.len() as u64);

    // a folder that isn't there says so, and --watch names the option that works with it
    let o = run(cache.path(), &[folder, "--set", "Acceptance", "--pdf", out.path().join("no/r.pdf").to_str().unwrap()]);
    assert!(code(&o) == 2 && text(&o).contains("r.pdf"), "{}", text(&o));
    let o = run(cache.path(), &[folder, "--set", "Acceptance", "--watch", "--pdf", pdf_arg]);
    assert!(code(&o) == 3 && text(&o).contains("--report pdf,html --out"), "{}", text(&o));
}
