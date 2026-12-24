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
    Options { paper: Paper::Letter, charts: Charts::Failing, made: MADE, by: "TelemetryBench test".into() }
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
    let files: Vec<FileResult<'_>> =
        files.iter().zip(&results).map(|(path, sets)| FileResult { path, error: None, sets, not_for }).collect();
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
        FileResult { path: &bad, error: Some("the header has no columns"), sets: &[], not_for: &[] },
        FileResult { path: &other, error: None, sets: &[], not_for: &not_for },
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
    let s = set(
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
    let w = report_with(&dir.path().join("cache"), &[f], &[s], &["Flights".to_owned()], &opts, &out);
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
    ] {
        assert!(all.contains(want), "{want:?}:\n{all}");
    }
    // the text channel's axis is its texts, in the chart's own font size and place
    assert!(all.contains("\nIdle\n") && all.contains("\nCruise\n"), "{all}");
    assert_eq!(w.charts, 5);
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
    report(&dir.path().join("cache"), &files, &[s], &opts, &out);
    let first: String = pages(&fs::read(&out).unwrap()).iter().map(|p| text(p)).collect();
    for want in ["2026-10-12 14:00:00 to 2026-10-13 14:00:59 UTC", "3 events", "0 events", "Marks", "\nPassed\n"] {
        assert!(first.contains(want), "{want:?}:\n{first}");
    }
    // a file's own times are clock times, without the day it says at its top
    for want in ["2026-10-12 14:00:00 to 14:00:59 UTC", "first at 14:00:05\n"] {
        assert!(first.contains(want), "{want:?}:\n{first}");
    }
}

#[test]
fn a_report_of_one_file_that_does_not_read_says_why() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("broken.csv");
    let files = [FileResult { path: &bad, error: Some("the header has no columns"), sets: &[], not_for: &[] }];
    let out = dir.path().join("r.pdf");
    let w = write(&files, &mut |_| panic!("it isn't opened"), &options(), &out, &mut |_, _| {}).unwrap();
    let t = text(&pages(&fs::read(&out).unwrap())[0]);
    assert!(t.contains("broken.csv") && t.contains("the header has no columns") && t.contains("Not complete"), "{t}");
    assert_eq!((w.pages, w.charts), (1, 0));
}

#[test]
fn a_report_that_cannot_be_written_leaves_nothing_and_says_where() {
    let dir = tempfile::tempdir().unwrap();
    let f = flight(dir.path(), "good.csv", false);
    let files = [FileResult { path: &f, error: None, sets: &[], not_for: &[] }];
    let go = |out: &Path| write(&files, &mut |_| panic!(), &options(), out, &mut |_, _| {}).unwrap_err().to_string();
    assert!(go(&dir.path().join("no/such/r.pdf")).contains("r.pdf"));
    assert!(go(Path::new("/")).contains("not a file name"));
    // a file that went between its checks and its charts is named
    let ran = [(set("S", &row("Battery", "Power", "battery_v > 12", "")), SetResult::default())];
    let files = [FileResult { sets: &ran, ..files[0] }];
    let out = dir.path().join("r.pdf");
    let e = write(&files, &mut |_| Err("it is gone".into()), &options(), &out, &mut |_, _| {}).unwrap_err().to_string();
    assert!(e.contains("good.csv") && e.contains("it is gone") && !out.exists(), "{e}");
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
    let res = [0, 1].map(|k| FileResult { path: &files[k], error: None, sets: &ran[k], not_for: &[] });
    let out = dir.path().join("r.pdf");
    let mut open =
        |k: usize| Ok(Source { opened: Arc::new(store.open(&files[k], None).unwrap()), recipes: Vec::new() });
    write(&res, &mut open, &options(), &out, &mut |_, _| {}).unwrap();
    let first = text(&pages(&fs::read(&out).unwrap())[0]);
    // a column for each group of either, empty for the file whose set lacks it
    let head = &first[first.find("Results by file").unwrap()..];
    assert!(head.contains("Power\n") && head.contains("Current\n"), "{first}");
    assert!(first.contains("2 of 2 checks passed"), "{first}");
}
