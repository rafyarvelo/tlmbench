//! What a report says, read back out of the PDF: its text, page by page, and what it draws.

use std::io::Read;

use tlmbench_store::Store;
use tlmbench_store::checks::from_toml;

use super::*;
use crate::pdf::Face;

const MADE: Timestamp = 1_766_534_399_000_000_000; // 2025-12-23T23:59:59Z

fn set(name: &str, checks: &str) -> CheckSet {
    from_toml(&format!("schema = 1\nname = \"{name}\"\nruns_on_any_file = true\ninfo_groups = [\"Info\"]\n{checks}"))
        .unwrap()
}

fn row(name: &str, group: &str, expect: &str, more: &str) -> String {
    format!("\n[[check]]\nname = \"{name}\"\ngroup = \"{group}\"\nexpect = \"{expect}\"\n{more}\n")
}

/// 20 s at 10 Hz: `low` drops the battery to 11 V from 5 to 10 s, and the current peaks at 6 A at 15 s.
fn flight(dir: &Path, name: &str, low: bool) -> PathBuf {
    let mut t = String::from("time,battery_v [V],current_a [A]\n");
    for i in 0..200 {
        let v = if low && (50..100).contains(&i) { 11.0 } else { 13.0 };
        let a = if low && i == 150 { 6.0 } else { 2.0 };
        t += &format!("{:.1},{v},{a}\n", i as f64 / 10.0);
    }
    let p = dir.join(name);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, t).unwrap();
    p
}

fn options() -> Options {
    Options {
        paper: Paper::Letter,
        charts: Charts::Failing,
        made: MADE,
        by: "TelemetryBench test".into(),
        format: Format::Pdf,
        root: None,
        unreached: 0,
        gone: Vec::new(),
    }
}

/// Runs `sets` on `files` and writes the report.
fn report(cache: &Path, files: &[PathBuf], sets: &[CheckSet], opts: &Options, out: &Path) -> Written {
    report_with(cache, files, sets, &[], opts, out)
}

/// The same, with sets asked for that aren't for the files.
fn report_with(
    cache: &Path,
    files: &[PathBuf],
    sets: &[CheckSet],
    not_for: &[String],
    opts: &Options,
    out: &Path,
) -> Written {
    let store = Store::new(Some(cache));
    let recipe = |name: &str, expr: &str, unit: &str| tlmbench_expr::Recipe {
        name: name.into(),
        expr: expr.into(),
        unit: Some(unit.into()),
        category: None,
        decimals: None,
        automatic: false,
    };
    let recipes = vec![recipe("Power", "battery_v * current_a", "W")];
    let results: Vec<Vec<(CheckSet, SetResult)>> = files
        .iter()
        .map(|p| {
            let o = store.open(p, None).unwrap();
            sets.iter().map(|s| (s.clone(), store.run_checks(&o, s, &recipes).unwrap())).collect()
        })
        .collect();
    let files: Vec<FileResult<'_>> = files
        .iter()
        .zip(&results)
        .map(|(path, sets)| FileResult { path, error: None, sets, not_for, view: None })
        .collect();
    let mut open =
        |k: usize| Ok(Source { opened: Arc::new(store.open(files[k].path, None).unwrap()), recipes: recipes.clone() });
    write(&files, &mut open, opts, out, &mut |_, _| {}).unwrap()
}

/// Each page's drawing, unpacked: the streams that hold text or lines, in page order (they are written that way).
fn pages(pdf: &[u8]) -> Vec<String> {
    let find = |from: usize, what: &[u8]| pdf[from..].windows(what.len()).position(|w| w == what).map(|k| from + k);
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(s) = find(at, b"\nstream\n") {
        let end = find(s, b"\nendstream").unwrap();
        let mut text = Vec::new();
        flate2::read::ZlibDecoder::new(&pdf[s + 8..end]).read_to_end(&mut text).unwrap();
        if text.windows(3).any(|w| w == b"BT ") {
            out.push(String::from_utf8(text).unwrap());
        }
        at = end;
    }
    out
}

/// A page's text, a line per piece set.
fn text(page: &str) -> String {
    let mut out = String::new();
    for l in page.lines().filter(|l| l.starts_with("BT ")) {
        let font = Face::ALL[usize::from(l.contains("/F1 "))].font();
        let hex = l.split_once('<').unwrap().1.split_once('>').unwrap().0;
        for k in (0..hex.len()).step_by(4) {
            let g = u16::from_str_radix(&hex[k..k + 4], 16).unwrap();
            let c = (' '..'\u{ffff}').find(|&c| g != 0 && font.glyph(c) == g).unwrap_or('□');
            out.push(c);
        }
        out.push('\n');
    }
    out
}

#[test]
fn a_file_report_says_the_result_every_check_and_charts_what_failed() {
    let dir = tempfile::tempdir().unwrap();
    let f = flight(dir.path(), "bad.csv", true);
    let s = set(
        "Acceptance",
        &[
            row("Battery above 12 V", "Power", "battery_v > 12", "grace = 0.5"),
            row("Power under 50 W", "Power", "Power < 50", "severity = \"warn\""),
            row("Peak current", "Power", "max(current_a) < 5", ""),
            row("Current flows", "Power", "current_a > 0", ""),
            row("Altitude set", "Info", "gps_alt > 0", ""),
        ]
        .concat(),
    );
    let out = dir.path().join("report.pdf");
    let w = report(&dir.path().join("cache"), &[f], &[s], &options(), &out);
    let pdf = fs::read(&out).unwrap();
    assert!(pdf.starts_with(b"%PDF-1.7\n") && pdf.ends_with(b"%%EOF\n"));
    assert_eq!((w.bytes, w.charts), (pdf.len() as u64, 3));
    let pages = pages(&pdf);
    assert_eq!(pages.len(), w.pages);
    let first = text(&pages[0]);
    for want in [
        "Check report",
        "bad.csv",
        "Failed",
        // the info-only group doesn't count
        "1 of 4 checks passed · 2 failed · 1 warning",
        "0 s to 19.9 s",
        "2025-12-23 23:59:59 UTC by TelemetryBench test",
        "Battery above 12 V",
        "battery_v > 12 · grace 0.5 s",
        "max 6 (limit 5)",
        "There's no channel called gps_alt",
        "Can't run",
        "info only",
        "Signature",
    ] {
        assert!(first.contains(want), "{want:?} isn't on the first page:\n{first}");
    }
    let all: String = pages.iter().map(|p| text(p)).collect();
    // the charts: the channel, the recipe computed with its unit, each with its limit; not the check that passed
    for want in
        ["battery_v (V)", "Power (W)", "current_a (A)", "limit 12", "limit 50", "limit 5", "Close-up at the worst"]
    {
        assert!(all.contains(want), "{want:?} isn't drawn:\n{all}");
    }
    assert!(!all.contains("Expects current_a > 0"));
    assert!(all.contains(&format!("Page {0} of {0}", w.pages)));
    // nothing else was left beside it
    let mut left: Vec<_> = fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name()).collect();
    left.sort();
    assert_eq!(left, ["bad.csv", "cache", "report.pdf"]);
}

#[test]
fn the_same_data_gives_the_same_bytes_on_any_run() {
    let dir = tempfile::tempdir().unwrap();
    let f = flight(dir.path(), "bad.csv", true);
    let s = set("Acceptance", &row("Battery above 12 V", "Power", "battery_v > 12", ""));
    let (a, b) = (dir.path().join("a.pdf"), dir.path().join("b.pdf"));
    report(&dir.path().join("cache-1"), std::slice::from_ref(&f), std::slice::from_ref(&s), &options(), &a);
    report(&dir.path().join("cache-2"), std::slice::from_ref(&f), std::slice::from_ref(&s), &options(), &b);
    assert_eq!(fs::read(&a).unwrap(), fs::read(&b).unwrap());
}

#[test]
fn a_folder_report_has_a_row_per_file_and_a_part_for_each() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("campaign");
    let files = [flight(&root, "a/good.csv", false), flight(&root, "b/bad.csv", true)];
    let s = set("Acceptance", &row("Battery above 12 V", "Power", "battery_v > 12", ""));
    let out = dir.path().join("report.pdf");
    let w = report(&dir.path().join("cache"), &files, &[s], &Options { paper: Paper::A4, ..options() }, &out);
    let pdf = fs::read(&out).unwrap();
    let raw = String::from_utf8_lossy(&pdf).into_owned();
    // files are named from the folder they share, never by a whole path
    let pages = pages(&pdf);
    let first = text(&pages[0]);
    for want in [
        "campaign",
        "1 of 2 files failed",
        "a/good.csv",
        "b/bad.csv",
        "Results by file",
        "What was checked: Acceptance",
    ] {
        assert!(first.contains(want), "{want:?}:\n{first}");
    }
    let all: String = pages.iter().map(|p| text(p)).collect();
    assert!(!all.contains(dir.path().to_str().unwrap()));
    assert!(raw.contains("/MediaBox[0 0 595.28 841.89]"));
    // a bookmark and a link for each file
    assert_eq!(raw.matches("/Subtype/Link").count(), 2);
    assert!(raw.contains("/Type/Outlines/Count 2"));
    assert_eq!(w.charts, 1);
}

#[test]
fn a_report_never_says_passed_when_something_did_not_run() {
    let dir = tempfile::tempdir().unwrap();
    let good = flight(dir.path(), "good.csv", false);
    let first = |checks: &str, charts: Charts| {
        let out = dir.path().join("r.pdf");
        let s = set("S", checks);
        let w = report(
            &dir.path().join("cache"),
            std::slice::from_ref(&good),
            &[s],
            &Options { charts, ..options() },
            &out,
        );
        (text(&pages(&fs::read(&out).unwrap())[0]), w.charts)
    };
    let ok = row("Battery", "Power", "battery_v > 12", "");
    let warn = row("Current", "Power", "current_a < 1", "severity = \"warn\"");
    let cant = row("Altitude", "GPS", "gps_alt > 0", "");
    assert!(first(&ok, Charts::Failing).0.contains("\nPassed\n"));
    assert!(first(&[ok.clone(), warn.clone()].concat(), Charts::Failing).0.contains("\nPassed with warnings\n"));
    let (t, _) = first(&[ok.clone(), warn, cant].concat(), Charts::Failing);
    assert!(t.contains("\nNot complete\n") && t.contains("1 couldn't run"), "{t}");
    let off = row("Battery", "Power", "battery_v > 12", "enabled = false");
    assert!(first(&off, Charts::Failing).0.contains("\nNothing was checked\n"));
    // the charts asked for
    assert_eq!(first(&ok, Charts::Failing).1, 0);
    assert_eq!(first(&ok, Charts::All).1, 1);
}

#[test]
fn files_not_read_and_files_no_set_is_for_are_named() {
    let dir = tempfile::tempdir().unwrap();
    let (bad, other) = (dir.path().join("broken.csv"), dir.path().join("notes.csv"));
    let not_for = vec!["Flights".to_owned()];
    let files = [
        FileResult { path: &bad, error: Some("the header has no columns"), sets: &[], not_for: &[], view: None },
        FileResult { path: &other, error: None, sets: &[], not_for: &not_for, view: None },
    ];
    let out = dir.path().join("r.pdf");
    write(&files, &mut |_| panic!("neither is opened"), &options(), &out, &mut |_, _| {}).unwrap();
    let t = text(&pages(&fs::read(&out).unwrap())[0]);
    for want in ["Not complete", "1 file couldn't be read", "the header has no columns", "(1): notes.csv"] {
        assert!(t.contains(want), "{want:?}:\n{t}");
    }
}

#[test]
fn a_long_report_breaks_between_rows_and_repeats_the_table_head() {
    let dir = tempfile::tempdir().unwrap();
    let f = flight(dir.path(), "bad.csv", true);
    let many: String =
        (0..90).map(|k| row(&format!("Check {k:02}"), "Power", &format!("battery_v > {k}"), "")).collect();
    let out = dir.path().join("r.pdf");
    let w = report(
        &dir.path().join("cache"),
        &[f],
        &[set("Many", &many)],
        &Options { charts: Charts::None, ..options() },
        &out,
    );
    let pages = pages(&fs::read(&out).unwrap());
    assert!(w.pages >= 3 && w.charts == 0);
    let all: Vec<String> = pages.iter().map(|p| text(p)).collect();
    for k in 0..90 {
        assert_eq!(all.iter().filter(|p| p.contains(&format!("Check {k:02}\n"))).count(), 1, "check {k}");
    }
    assert!(all[1].contains("Details\n") && all[1].contains("bad.csv\n"));
    // nothing is set below the foot or outside the sides
    for p in &pages {
        for l in p.lines().filter(|l| l.starts_with("BT ")) {
            let v: Vec<f64> =
                l.split(" Td ").next().unwrap().split(' ').rev().take(2).map(|x| x.parse().unwrap()).collect();
            assert!((20.0..792.0).contains(&v[0]) && (40.0..612.0).contains(&v[1]), "{l}");
        }
    }
}

#[test]
fn rules_text_channels_and_many_violations_in_a_file_without_times() {
    let dir = tempfile::tempdir().unwrap();
    // no time column; `spike` is over its limit at every other sample, `mode` is text
    let mut t = String::from("mode,spike,a,b,c,d,empty\n");
    for i in 0..600 {
        let mode = ["Idle", "Climb", "Cruise"][i / 200];
        t += &format!("{mode},{},{},1,1,1,\n", i % 2, i % 7);
    }
    let f = dir.path().join("bench.csv");
    fs::write(&f, t).unwrap();
    let bench = set(
        "Bench",
        &[
            row("No spikes", "Bench", "spike < 1", "missing = \"fail\""),
            row("Small a", "Bench", "a < 3", "when = \"b > 0 && c > 0 && d > 0\""),
            row("Negated", "Bench", "-a > -100", ""),
            row("In climb", "Marks", "mode == 'Climb'", "kind = \"rule\"\nfirst_only = true"),
            row("Never", "Marks", "a > 100", "kind = \"rule\""),
        ]
        .concat(),
    );
    let out = dir.path().join("r.pdf");
    let opts = Options { charts: Charts::All, ..options() };
    let w = report_with(
        &dir.path().join("cache"),
        &[f],
        std::slice::from_ref(&bench),
        &["Flights".to_owned()],
        &opts,
        &out,
    );
    let all: String = pages(&fs::read(&out).unwrap()).iter().map(|p| text(p)).collect();
    for want in [
        "600 samples, no times",
        "spike < 1 · missing values fail",
        "mode == 'Climb' · first only",
        "a < 3 when b > 0 && c > 0 && d > 0",
        "Not for this file: Flights",
        // only so many violations are kept, and the chart says so
        "The first 200 of 300 are marked.",
        // three strips fit; the fourth channel is named
        "It also reads d.",
        // a rule marks: it neither passes nor fails, and one that marked nothing says so
        "Marks where mode == 'Climb'",
        "\nnone\n",
        "limit -100",
        // moments are sample numbers, as the axis counts them
        "300× · 300 samples · worst 1 at sample 1 · first at sample 1",
    ] {
        assert!(all.contains(want), "{want:?}:\n{all}");
    }
    assert!(!all.contains("+1 s") && !all.contains("00:0"), "{all}");
    // the text channel's axis is its texts, in the chart's own font size and place
    assert!(all.contains("\nIdle\n") && all.contains("\nCruise\n"), "{all}");
    assert_eq!(w.charts, 5);
    let html = Options { format: Format::Html, ..opts };
    report(&dir.path().join("cache"), &[dir.path().join("bench.csv")], &[bench], &html, &out);
    let page = fs::read_to_string(&out).unwrap();
    assert!(page.contains("<title>sample 1</title>") && page.contains("<title>samples 3 to 6</title>"), "{page}");
}

#[test]
fn a_folder_of_dated_files_says_its_whole_span_and_counts_events() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("week");
    fs::create_dir_all(&root).unwrap();
    let files = [("mon.csv", "2026-10-12", 3), ("tue.csv", "2026-10-13", 0)].map(|(name, day, shocks)| {
        let mut t = String::from("time,accel\n");
        for i in 0..60 {
            let v = if i % 10 == 5 && i / 10 < shocks { 9 } else { 1 };
            t += &format!("{day}T14:00:{i:02}Z,{v}\n");
        }
        let p = root.join(name);
        fs::write(&p, t).unwrap();
        p
    });
    let s = set(
        "Shocks",
        &[row("Shock", "Events", "accel > 5", "kind = \"rule\""), row("Sane", "Limits", "accel < 20", "")].concat(),
    );
    let out = dir.path().join("r.pdf");
    let opts = Options { charts: Charts::None, ..options() };
    report(&dir.path().join("cache"), &files, std::slice::from_ref(&s), &opts, &out);
    let first: String = pages(&fs::read(&out).unwrap()).iter().map(|p| text(p)).collect();
    for want in ["2026-10-12 14:00:00 to 2026-10-13 14:00:59 UTC", "3 events", "0 events", "Marks", "\nPassed\n"] {
        assert!(first.contains(want), "{want:?}:\n{first}");
    }
    // a file's own times are clock times, without the day it says at its top
    for want in ["2026-10-12 14:00:00 to 14:00:59 UTC", "first at 14:00:05\n"] {
        assert!(first.contains(want), "{want:?}:\n{first}");
    }
    // the HTML says the same; with two sets each file has a table for each
    let more = set("More", &row("Slow", "Limits", "accel < 30", ""));
    report(&dir.path().join("cache"), &files, &[s, more], &Options { format: Format::Html, ..opts }, &out);
    let t = read_html(&fs::read_to_string(&out).unwrap());
    for want in ["2026-10-12 14:00:00 to 2026-10-13 14:00:59 UTC", "3 events", "Results by file: More", "  More  "] {
        assert!(t.contains(want), "{want:?}:\n{t}");
    }
}

#[test]
fn a_report_of_one_file_that_does_not_read_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("broken.csv");
    let files =
        [FileResult { path: &bad, error: Some("the header has no columns"), sets: &[], not_for: &[], view: None }];
    let out = dir.path().join("r.pdf");
    let w = write(&files, &mut |_| panic!("it isn't opened"), &options(), &out, &mut |_, _| {}).unwrap();
    let t = text(&pages(&fs::read(&out).unwrap())[0]);
    assert!(t.contains("broken.csv") && t.contains("the header has no columns") && t.contains("Not complete"), "{t}");
    assert_eq!((w.pages, w.charts), (1, 0));
    let opts = Options { format: Format::Html, ..options() };
    write(&files, &mut |_| panic!("it isn't opened"), &opts, &out, &mut |_, _| {}).unwrap();
    let t = read_html(&fs::read_to_string(&out).unwrap());
    assert!(t.contains("Couldn't be read  the header has no columns") && t.contains("Not complete"), "{t}");
}

#[test]
fn a_report_that_cannot_be_written_leaves_nothing_and_says_where() {
    let dir = tempfile::tempdir().unwrap();
    let f = flight(dir.path(), "good.csv", false);
    let files = [FileResult { path: &f, error: None, sets: &[], not_for: &[], view: None }];
    let go = |out: &Path| write(&files, &mut |_| panic!(), &options(), out, &mut |_, _| {}).unwrap_err().to_string();
    assert!(go(&dir.path().join("no/such/r.pdf")).contains("r.pdf"));
    assert!(go(Path::new("/")).contains("not a file name"));
}

/// Both formats' text.
fn both(
    files: &[FileResult<'_>],
    open: &mut dyn FnMut(usize) -> Result<Source, String>,
    opts: &Options,
) -> [String; 2] {
    let dir = tempfile::tempdir().unwrap();
    [Format::Pdf, Format::Html].map(|format| {
        let out = dir.path().join("r");
        write(files, open, &Options { format, ..opts.clone() }, &out, &mut |_, _| {}).unwrap();
        let made = fs::read(&out).unwrap();
        match format {
            // lines are joined, since the PDF breaks them where they fit
            Format::Pdf => pages(&made).iter().map(|p| text(p)).collect::<String>().replace('\n', " "),
            Format::Html => read_html(&String::from_utf8(made).unwrap()),
        }
    })
}

#[test]
fn a_file_that_goes_away_before_its_charts_keeps_its_results() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (flight(dir.path(), "a.csv", true), flight(dir.path(), "b.csv", true));
    let store = Store::new(Some(&dir.path().join("cache")));
    let s = set("S", &row("Battery", "Power", "battery_v > 12", ""));
    let ran = [&a, &b].map(|p| [(s.clone(), store.run_checks(&store.open(p, None).unwrap(), &s, &[]).unwrap())]);
    let files = [(&a, &ran[0]), (&b, &ran[1])].map(|(path, sets)| FileResult {
        path,
        error: None,
        sets,
        not_for: &[],
        view: None,
    });
    let mut open = |k: usize| match k {
        0 => Ok(Source { opened: Arc::new(store.open(&a, None).unwrap()), recipes: Vec::new() }),
        _ => Err(format!("{}: No such file or directory", b.display())),
    };
    for t in both(&files, &mut open, &options()) {
        assert!(t.contains("2 of 2 files failed") && t.contains("Failed") && t.contains("worst 11"), "{t}");
        assert!(t.contains("The file couldn't be read again for them: No such file or directory"), "{t}");
        assert!(!t.contains(dir.path().to_str().unwrap()), "{t}");
    }
    // one that is open still, and gone from the disk: the same
    let mut open = |k: usize| {
        let p = [&a, &b][k];
        let opened = Arc::new(store.open(p, None).unwrap());
        fs::remove_file(p).unwrap();
        Ok(Source { opened, recipes: Vec::new() })
    };
    let out = dir.path().join("r.pdf");
    let w = write(&files, &mut open, &options(), &out, &mut |_, _| {}).unwrap();
    assert_eq!(w.charts, 0);
    let t: String = pages(&fs::read(&out).unwrap()).iter().map(|p| text(p)).collect();
    assert_eq!(t.matches("No charts").count(), 2, "{t}");
}

#[test]
fn why_a_file_was_not_read_has_no_folder_above_the_one_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Customer A/runs");
    fs::create_dir_all(root.join("day1")).unwrap();
    let bad = root.join("day1/broken.parquet");
    fs::write(&bad, "PAR1 not really").unwrap();
    let store = Store::new(Some(&dir.path().join("cache")));
    let why = store.open(&bad, None).unwrap_err().to_string();
    assert!(why.starts_with(bad.to_str().unwrap()), "{why}");
    // the settings of the folder can be what is wrong, or something kept in the home folder
    let home = std::env::home_dir().unwrap();
    let other = format!("{}: line 3; {}: full", root.join(".tlmbench/p.toml").display(), home.join("kept/x").display());
    let files = [&why, &other].map(|e| FileResult { path: &bad, error: Some(e), sets: &[], not_for: &[], view: None });
    let opts = Options { root: Some(root.clone()), ..options() };
    // in a folder's table, and in the report of one file
    for t in both(&files, &mut |_| panic!(), &opts).into_iter().chain(both(&files[..1], &mut |_| panic!(), &opts)) {
        assert!(t.contains("day1/broken.parquet") && t.contains(why.split_once(": ").unwrap().1), "{t}");
        assert!(!t.contains("Customer") && !t.contains(dir.path().to_str().unwrap()), "{t}");
        assert!(!t.contains(home.to_str().unwrap()) && !t.contains("broken.parquet: "), "{t}");
    }
    let t = &both(&files, &mut |_| panic!(), &opts)[1];
    assert!(t.contains(".tlmbench/p.toml: line 3; ~/kept/x: full"), "{t}");
    // named by hand from the folder it is in
    let here = without_folders("runs/a.csv: bad; runs/b.csv: bad", Path::new("runs/a.csv"), Path::new(""));
    assert_eq!(here, "bad; runs/b.csv: bad");
}

#[test]
fn a_stopped_run_and_a_set_that_is_gone_are_said_and_never_pass() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::new(Some(&dir.path().join("cache")));
    let (good, bad) = (flight(dir.path(), "good.csv", false), flight(dir.path(), "bad.csv", true));
    let s = set("S", &row("Battery", "Power", "battery_v > 12", ""));
    let run = |p: &Path| [(s.clone(), store.run_checks(&store.open(p, None).unwrap(), &s, &[]).unwrap())];
    let (ran, failed) = (run(&good), run(&bad));
    let file = |path, sets| FileResult { path, error: None, sets, not_for: &[], view: None };
    let mut open = |_: usize| Ok(Source { opened: Arc::new(store.open(&good, None).unwrap()), recipes: Vec::new() });
    let stopped = |unreached| Options { unreached, charts: Charts::None, ..options() };
    for t in both(&[file(&good, &ran)], &mut open, &stopped(0)) {
        assert!(t.contains("Passed") && !t.contains("stopped"), "{t}");
    }
    for t in both(&[file(&good, &ran), file(&good, &ran)], &mut open, &stopped(28)) {
        assert!(t.contains("Not complete") && !t.contains("Passed"), "{t}");
        assert!(t.contains("The run was stopped: 28 of 30 files weren't checked."), "{t}");
    }
    // a failure is one whatever else there was to check
    for t in both(&[file(&bad, &failed)], &mut open, &stopped(1)) {
        assert!(t.contains("Failed") && t.contains("1 of 2 files wasn't checked."), "{t}");
    }
    // a set renamed or deleted since: a file with no other results isn't said to have no set
    let opts = Options { gone: vec!["Bench".into()], ..stopped(0) };
    for t in both(&[file(&good, &ran), file(&bad, &[])], &mut open, &opts) {
        assert!(t.contains("Not complete") && t.contains("Not checked (1): bad.csv"), "{t}");
        assert!(t.contains("Not in this report: Bench. The set was renamed or deleted after the run."), "{t}");
    }
    let opts = Options { gone: vec!["A".into(), "B".into()], ..stopped(0) };
    for t in both(&[file(&good, &ran)], &mut open, &opts) {
        assert!(t.contains("Not in this report: A, B. These sets were"), "{t}");
    }
}

#[test]
fn a_condition_longer_than_a_page_goes_on_over_the_next() {
    let dir = tempfile::tempdir().unwrap();
    let f = flight(dir.path(), "bad.csv", true);
    let expect: Vec<String> = (0..200)
        .map(|k| format!("battery_v > -{}.00000000000000000000", 1000 + k))
        .chain(["battery_v > 12".into()])
        .collect();
    let s = set(
        "Long",
        &[row("First", "Power", "battery_v > 1", ""), row("Many", "Power", &expect.join(" && "), "")].concat(),
    );
    let out = dir.path().join("r.pdf");
    // (its folder's table of conditions, and its own table with them)
    let g = flight(dir.path(), "good.csv", false);
    for files in [vec![f.clone()], vec![f, g]] {
        let w = report(&dir.path().join("cache"), &files, std::slice::from_ref(&s), &options(), &out);
        let pages = pages(&fs::read(&out).unwrap());
        assert!(pages.len() == w.pages && w.charts == 1);
        let all: String = pages.iter().map(|p| text(p)).collect::<String>();
        // in the table and over the chart
        for k in 0..200 {
            assert!(all.matches(&format!("-{}", 1000 + k)).count() >= 2, "{k}");
        }
        for (n, p) in pages.iter().enumerate() {
            assert!(text(p).lines().count() > 4, "page {} is empty", n + 1);
            for l in p.lines().filter(|l| l.starts_with("BT ")) {
                let y: f64 = l.split(" Td ").next().unwrap().rsplit(' ').next().unwrap().parse().unwrap();
                assert!((20.0..792.0).contains(&y), "page {}: {l}", n + 1);
            }
        }
    }
}

#[test]
fn a_check_with_nothing_to_draw_says_so_and_one_on_labels_draws_its_channels() {
    let dir = tempfile::tempdir().unwrap();
    let t: String =
        (0..200).map(|i| format!("{:.1},{},{}\n", i as f64 / 10.0, ["Idle", "Climb"][i / 100], i % 9)).collect();
    let f = dir.path().join("a.csv");
    fs::write(&f, format!("time,mode,a\n{t}")).unwrap();
    let s = set(
        "S",
        &[
            row("Sums add up", "Any", "1 + 1 < 1", ""),
            // the label's meaning comes from the folder's settings, so the value isn't computed again: its channels are
            row("Low in climb", "Any", "a * (mode == 'Climb') < 5", ""),
        ]
        .concat(),
    );
    let out = dir.path().join("r.pdf");
    let w = report(&dir.path().join("cache"), &[f], &[s], &options(), &out);
    let all: String = pages(&fs::read(&out).unwrap()).iter().map(|p| text(p)).collect();
    assert!(all.contains("Nothing to draw: it reads no channel of this recording."), "{all}");
    assert!(all.contains("\na\n") && all.contains("\nmode\n") && !all.contains("limit 5"), "{all}");
    assert_eq!(w.charts, 2);
}

#[test]
fn a_packet_file_is_named_with_its_type_and_an_empty_file_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let decoders = dir.path().join(".tlmbench/decoders");
    fs::create_dir_all(&decoders).unwrap();
    fs::write(
        decoders.join("bench.toml"),
        "schema = 1\nname = \"Bench\"\nfiles = [\"*.pkt\"]\nendian = \"little\"\n[packets]\nsync = \"A55A\"\nheader_size = 5\n\
         length = { offset = 2, type = \"u16\" }\nid = { offset = 4, type = \"u8\" }\n[[packet_types]]\nid = 1\nname = \"env\"\nrecord_size = 6\n\
         time = { source = \"field\", field = \"t_ms\", unit = \"ms\", channel = false }\n\
         fields = [{ name = \"t_ms\", type = \"u32\", offset = 5 }, { name = \"temp\", type = \"i16\", offset = 9 }]\n",
    )
    .unwrap();
    let mut b = Vec::new();
    for i in 0..50u32 {
        b.extend([0xa5, 0x5a, 6, 0, 1]);
        b.extend((i * 100).to_le_bytes());
        b.extend((20 + i as i16).to_le_bytes());
    }
    let pkt = dir.path().join("run.pkt");
    fs::write(&pkt, b).unwrap();
    let empty = dir.path().join("empty.csv");
    fs::write(&empty, "time,temp\n").unwrap();
    let s = set("S", &row("Cool", "Temps", "temp < 60", ""));
    let out = dir.path().join("r.pdf");
    report(&dir.path().join("cache"), &[pkt, empty], &[s], &options(), &out);
    let all: String = pages(&fs::read(&out).unwrap()).iter().map(|p| text(p)).collect();
    for want in ["run.pkt · env", "empty.csv", "no samples", "limit 60"] {
        assert!(all.contains(want), "{want:?}:\n{all}");
    }
}

#[test]
fn files_whose_folders_have_different_sets_of_one_name_share_a_table() {
    let dir = tempfile::tempdir().unwrap();
    let files = [flight(dir.path(), "a/one.csv", false), flight(dir.path(), "b/two.csv", false)];
    let store = Store::new(Some(&dir.path().join("cache")));
    let ran = [("Power", "battery_v > 12"), ("Current", "current_a < 5")].map(|(group, expect)| {
        let k = usize::from(group == "Current");
        let s = set("Limits", &row(group, group, expect, ""));
        let r = store.run_checks(&store.open(&files[k], None).unwrap(), &s, &[]).unwrap();
        [(s, r)]
    });
    let res = [0, 1].map(|k| FileResult { path: &files[k], error: None, sets: &ran[k], not_for: &[], view: None });
    let out = dir.path().join("r.pdf");
    let mut open =
        |k: usize| Ok(Source { opened: Arc::new(store.open(&files[k], None).unwrap()), recipes: Vec::new() });
    write(&res, &mut open, &options(), &out, &mut |_, _| {}).unwrap();
    let first = text(&pages(&fs::read(&out).unwrap())[0]);
    // a column for each group of either, empty for the file whose set lacks it
    let head = &first[first.find("Results by file").unwrap()..first.find("a/one.csv").unwrap()];
    assert!(head.contains("Power\n") && head.contains("Current\n"), "{first}");
    assert!(first.contains("2 of 2 checks passed"), "{first}");
    // and what each of the two sets checks
    assert!(first.contains("battery_v > 12") && first.contains("current_a < 5"), "{first}");
    write(&res, &mut open, &Options { format: Format::Html, ..options() }, &out, &mut |_, _| {}).unwrap();
    let page = fs::read_to_string(&out).unwrap();
    let blank = page.matches("<td></td></tr>").count() + page.matches("<td></td><td class").count();
    assert!(page.contains("<th>Power</th><th>Current</th>") && blank >= 2, "{page}");
}

/// Tags closed in the order they were opened, and what the page's text says (its marks gone, a space for each).
fn read_html(page: &str) -> String {
    let (mut open, mut out) = (Vec::new(), String::new());
    let body = &page[page.find("</style>").unwrap() + 8..];
    for part in body.split('<').skip(1) {
        let (tag, text) = part.split_once('>').unwrap();
        let name = tag.trim_start_matches('/').split([' ', '/']).next().unwrap();
        if tag.starts_with('/') {
            if !["head", "html"].contains(&name) {
                assert_eq!(open.pop(), Some(name), "</{name}>");
            }
        } else if !tag.ends_with('/') {
            open.push(name);
        }
        out.push(' ');
        out.push_str(text);
    }
    assert_eq!(open, Vec::<&str>::new());
    out.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&amp;", "&")
}

#[test]
fn the_html_report_says_what_the_pdf_says_and_needs_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("campaign");
    let files = [flight(&root, "day1/run.csv", false), flight(&root, "day2/run.csv", true)];
    let s = set(
        "Limits <all>",
        &[
            row("Battery above 12 V", "Power", "battery_v > 12", "grace = 0.5"),
            row("Power under 50 W", "Power", "Power < 50", "severity = \"warn\""),
            row("Altitude set", "Info", "gps_alt > 0", ""),
            row("Peaks", "Events", "current_a > 5", "kind = \"rule\""),
        ]
        .concat(),
    );
    let out = dir.path().join("report.html");
    let opts = Options { format: Format::Html, root: Some(root.clone()), ..options() };
    let w = report_with(&dir.path().join("cache"), &files, &[s], &["Bench".to_owned()], &opts, &out);
    let page = fs::read_to_string(&out).unwrap();
    assert_eq!((w.pages, w.charts, w.bytes), (1, 2, page.len() as u64));
    let t = read_html(&page);
    for want in [
        "campaign",
        "Failed",
        "1 of 2 files failed · 2 of 4 checks passed · 1 failed · 1 warning",
        "Limits <all>",
        "Results by file",
        "Info (info only)",
        "1 event",
        "What was checked: Limits <all>",
        "battery_v > 12 · grace 0.5 s",
        "day1/run.csv",
        "day2/run.csv",
        "There's no channel called gps_alt",
        "Not for this file: Bench",
        "Expects battery_v > 12",
        "limit 12",
        "Close-up at the worst",
        "Power (W)",
        "Signature",
        // what the pointer reads over a violation
        "+5 s to +10 s (5 s)",
        "2025-12-23 23:59:59 UTC · TelemetryBench test",
    ] {
        assert!(t.contains(want), "{want:?}:\n{t}");
    }
    // the grid goes to each file's part
    assert!(page.contains("href=\"#f1\"") && page.contains("id=\"f1\""));
    // one file: no script, nothing fetched, no path of this machine
    for never in ["<script", "src=", "url(", "http", "@import", dir.path().to_str().unwrap()] {
        assert!(!page.contains(never), "{never:?} is in the page");
    }
    // every colour a chart uses has a value in both schemes
    let (light, dark) = page.split_once("prefers-color-scheme:dark").unwrap();
    for (k, _) in page.match_indices("var(--") {
        let name = page[k + 4..].split(')').next().unwrap();
        assert!(light.contains(&format!("{name}:#")) && dark.contains(&format!("{name}:#")), "{name}");
    }
}

#[test]
fn an_html_report_of_one_file_has_its_checks_first_and_links_to_its_export() {
    let dir = tempfile::tempdir().unwrap();
    let f = flight(&dir.path().join("day1"), "bad.csv", true);
    let store = Store::new(Some(&dir.path().join("cache")));
    let checks = [
        row("Battery above 12 V", "Power", "battery_v > 12", ""),
        row("Sums add up", "Any", "1 + 1 < 1", ""),
        row("Off", "Any", "battery_v > 1", "enabled = false"),
    ];
    let (one, two) = (set("One", &checks.concat()), set("Two", &row("Current", "Power", "current_a < 9", "")));
    let sets = [one, two].map(|s| {
        let r = store.run_checks(&store.open(&f, None).unwrap(), &s, &[]).unwrap();
        (s, r)
    });
    let page = |view: Option<&str>, root: Option<PathBuf>| {
        let out = dir.path().join("r.html");
        let res = [FileResult { path: &f, error: None, sets: &sets, not_for: &[], view }];
        let mut open = |_| Ok(Source { opened: Arc::new(store.open(&f, None).unwrap()), recipes: Vec::new() });
        write(&res, &mut open, &Options { format: Format::Html, root, ..options() }, &out, &mut |_, _| {}).unwrap();
        fs::read_to_string(&out).unwrap()
    };
    let p = page(Some("views/01-bad"), Some(dir.path().to_owned()));
    let t = read_html(&p);
    for want in [
        "day1/bad.csv",
        "Results: One",
        "Results: Two",
        "One › Power",
        "Nothing to draw: it reads no channel of this recording.",
        "Folder",
    ] {
        assert!(t.contains(want), "{want:?}:\n{t}");
    }
    assert!(p.contains("<a href=\"views/01-bad/index.html#show=5000000000,10000000000\">Fail</a>"), "{p}");
    // with no export there is no link, and with no folder chosen the file is its name
    let p = page(None, None);
    assert!(!p.contains("index.html") && p.contains("<p class=\"sub\">bad.csv</p>"));
}

#[test]
fn files_are_named_from_the_folder_chosen() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("campaign");
    // both in one sub-folder: the folder they share would leave it out
    let files = [flight(&root, "day1/a.csv", false), flight(&root, "day1/b.csv", false)];
    let s = [set("S", &row("Battery", "Power", "battery_v > 12", ""))];
    let out = dir.path().join("r.pdf");
    let first = |files: &[PathBuf], root: Option<&Path>| {
        let opts = Options { root: root.map(Path::to_owned), charts: Charts::None, ..options() };
        report(&dir.path().join("cache"), files, &s, &opts, &out);
        text(&pages(&fs::read(&out).unwrap())[0])
    };
    let t = first(&files, Some(&root));
    assert!(t.contains("campaign\n") && t.contains("day1/a.csv") && t.contains("day1/b.csv"), "{t}");
    let t = first(&files, None);
    assert!(t.contains("day1\n") && t.contains("\na.csv") && !t.contains("day1/a.csv"), "{t}");
    // one file says its sub-folder and the folder that is in
    let t = first(&files[..1], Some(&root));
    assert!(t.contains("\nday1/a.csv\n") && t.contains("\ncampaign\n"), "{t}");
    // a file from elsewhere: every name starts at the folder they share
    let mut far = files.to_vec();
    far.push(flight(dir.path(), "other/c.csv", false));
    let t = first(&far, Some(&root));
    assert!(t.contains("campaign/day1/a.csv") && t.contains("other/c.csv"), "{t}");
}

/// Two sets on two files: each table says which set it is of, a set with more groups than fit side by side goes on in a
/// second table with the rest, and a check that is off reads so.
#[test]
fn a_folder_report_of_two_sets_says_which_each_table_is_of() {
    let dir = tempfile::tempdir().unwrap();
    let files = [flight(dir.path(), "good.csv", false), flight(dir.path(), "low.csv", true)];
    let many: String =
        (1..=7).map(|k| row(&format!("Check {k}"), &format!("Group {k}"), "battery_v > 0", "")).collect();
    let wide = set("Wide", &(many + &row("Not now", "Group 1", "battery_v > 99", "enabled = false")));
    let power = set("Power", &row("Battery above 12 V", "Supply", "battery_v > 12", ""));
    let out = dir.path().join("report.pdf");
    report(&dir.path().join("cache"), &files, &[wide, power], &options(), &out);
    let page: String = pages(&fs::read(&out).unwrap()).iter().map(|p| text(p)).collect();
    let after = |from: &str, to: &str| {
        let rest = page.split_once(from).unwrap_or_else(|| panic!("no {from:?} in {page}")).1;
        rest.split_once(to).unwrap_or_else(|| panic!("no {to:?} after {from:?}")).0.to_owned()
    };
    let first = after("Results by file: Wide\n", "Results by file: Wide (more groups)\n");
    assert!(first.contains("Group 6\n") && !first.contains("Group 7\n"), "{first}");
    let rest = after("Results by file: Wide (more groups)\n", "Results by file: Power\n");
    assert!(rest.contains("Group 7\n") && !rest.contains("Group 6\n"), "{rest}");
    assert!([&first, &rest].iter().all(|t| t.contains("good.csv\n") && t.contains("low.csv\n")), "{first}{rest}");
    assert!(after("Not now\n", "Battery above").contains("Turned off\n"), "{page}");
}
