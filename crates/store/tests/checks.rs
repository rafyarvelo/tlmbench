//! The check engine against a synthetic recording: scope, settle, grace, summaries, worst values, roll-up, events,
//! the library of sets and the example sets people share.

use std::collections::HashMap;
use std::ops::Range;

use tlmbench_expr::{Env, Recipe, Series};
use tlmbench_store::checks::*;

const HZ: f64 = 100.0;
const N: usize = 6000; // 60 s

struct Rec {
    ch: HashMap<&'static str, Series>,
}

impl Env for Rec {
    fn series(&self, n: &str) -> Option<Series> {
        self.ch.get(n).cloned()
    }
    fn read(&self, n: &str, r: Range<usize>) -> Option<Series> {
        self.ch.get(n).map(|s| s.slice(r))
    }
    fn samples(&self) -> Option<usize> {
        Some(N)
    }
    fn hz(&self) -> Option<f64> {
        Some(HZ)
    }
    fn label(&self, c: &str, t: &str) -> Option<f64> {
        (c == "mode" && t == "Mission").then_some(2.0)
    }
    fn limits(&self, c: &str, alarm: bool) -> Option<(Option<f64>, Option<f64>)> {
        (c == "temp" && !alarm).then_some((None, Some(70.0)))
    }
}

/// `rpm` ramps 0..6000 over the minute; `mode` is 2 from 10 s to 40 s, else 0; `armed` is 1 from 5 s to 55 s;
/// `temp` is 60 with a 3 s excursion to 75 at 20 s; `sat` has a hole of NaNs 30 s..31 s.
fn rec() -> Rec {
    let f = |g: &dyn Fn(f64) -> f64| Series::rate((0..N).map(|i| g(i as f64 / HZ)).collect(), HZ);
    let mut ch = HashMap::new();
    ch.insert("rpm", f(&|t| t * 100.0));
    ch.insert("mode", f(&|t| if (10.0..40.0).contains(&t) { 2.0 } else { 0.0 }));
    ch.insert("armed", f(&|t| if (5.0..55.0).contains(&t) { 1.0 } else { 0.0 }));
    ch.insert("temp", f(&|t| if (20.0..23.0).contains(&t) { 75.0 } else { 60.0 }));
    ch.insert("sat", f(&|t| if (30.0..31.0).contains(&t) { f64::NAN } else { 12.0 }));
    ch.insert("idle", f(&|_| 0.0));
    Rec { ch }
}

fn check(name: &str, expect: &str) -> Check {
    Check { name: name.into(), expect: expect.into(), enabled: true, group: "G".into(), ..Check::default() }
}

fn run(k: &Check) -> Outcome {
    run_check(&rec(), k, 1_000_000_000_000, &[])
}

fn secs(span: &Span) -> (f64, f64) {
    ((span.start - 1_000_000_000_000) as f64 / 1e9, (span.end - 1_000_000_000_000) as f64 / 1e9)
}

#[test]
fn a_sample_check_finds_its_violations() {
    let o = run(&check("rpm", "rpm < 5000"));
    assert_eq!(o.verdict, Verdict::Fail);
    assert_eq!((o.count, o.runs.len()), (1, 1));
    let (a, b) = secs(&o.runs[0]);
    assert!((a - 50.0).abs() < 1e-6 && (b - 60.0).abs() < 1e-6, "{a}..{b}");
    assert!((o.secs - 10.0).abs() < 1e-6);
    // the worst value is the furthest past the limit, and when
    assert_eq!(o.worst, Some(5990.0 + 9.0));
    assert!((secs(&Span { start: o.worst_t.unwrap(), end: 0 }).0 - 59.99).abs() < 1e-6);
    assert!(o.channels == ["rpm"]);
    // passing
    assert_eq!(run(&check("ok", "rpm < 7000")).verdict, Verdict::Pass);
    // a warning severity
    let mut w = check("w", "rpm < 5000");
    w.severity = Severity::Warn;
    assert_eq!(run(&w).verdict, Verdict::Warn);
}

#[test]
fn grace_ignores_short_violations_and_settle_the_start_of_the_scope() {
    // temp > 70 for 3 s at 20 s
    let mut k = check("temp", "temp < 70");
    assert_eq!(run(&k).count, 1);
    k.grace = 3.5;
    assert_eq!(run(&k).verdict, Verdict::Pass);
    k.grace = 2.9;
    assert_eq!(run(&k).verdict, Verdict::Fail);
    // the excursion starts 10 s into 'armed' (5 s..): a settle of 16 s skips the first 16 s of the scope
    let mut s = check("s", "temp < 70");
    s.when = Some("armed".into());
    assert_eq!(run(&s).verdict, Verdict::Fail);
    s.settle = 16.0; // scope starts at 21 s: the last 2 s of the excursion remain
    let o = run(&s);
    assert_eq!(o.verdict, Verdict::Fail);
    let (a, b) = secs(&o.runs[0]);
    assert!((a - 21.0).abs() < 0.02 && (b - 23.0).abs() < 1e-6, "{a}..{b}");
    s.settle = 18.0; // starts at 23 s: nothing left
    assert_eq!(run(&s).verdict, Verdict::Pass);
}

#[test]
fn violations_close_together_are_one() {
    // temp is high for 3 s; with rpm in a band the same signal is fine; two violations 0.1 s apart join
    let mut k = check("two", "!(rpm > 1000 && rpm < 1100) && !(rpm > 1110 && rpm < 1200)");
    k.grace = 0.0;
    // rpm 1000..1100 is 10 s..11 s, 1110..1200 is 11.1 s..12 s: the 0.1 s between them joins
    let o = run(&k);
    assert_eq!((o.verdict, o.count), (Verdict::Fail, 1));
}

#[test]
fn when_scopes_the_check() {
    let mut k = check("rpm in mission", "rpm < 2500");
    k.when = Some("mode == 'Mission'".into());
    let o = run(&k);
    // Mission is 10 s..40 s; rpm passes 2500 at 25 s
    assert_eq!(o.verdict, Verdict::Fail);
    let (a, b) = secs(&o.runs[0]);
    assert!((a - 25.0).abs() < 0.02 && (b - 40.0).abs() < 0.02, "{a}..{b}");
    assert!((o.scope_secs.unwrap() - 30.0).abs() < 0.02);
    // a When that never holds is Not applicable
    let mut n = check("n", "rpm < 1");
    n.when = Some("idle > 1".into());
    assert_eq!(run(&n).verdict, Verdict::Na);
    // a constant When is fine
    n.when = Some("1".into());
    assert_eq!(run(&n).verdict, Verdict::Fail);
}

#[test]
fn summary_checks_see_only_the_scope() {
    let mut k = check("max rpm", "max(rpm) < 3000");
    let o = run(&k);
    assert_eq!(
        (o.verdict, o.value, o.limit, o.function.as_deref()),
        (Verdict::Fail, Some(5999.0), Some(3000.0), Some("max"))
    );
    k.when = Some("mode == 'Mission'".into()); // 10 s..40 s: max 3999
    let o = run(&k);
    assert_eq!((o.verdict, o.value), (Verdict::Fail, Some(3999.0)));
    k.when = Some("armed == 0 && rpm < 400".into()); // 0 s..4 s
    let o = run(&k);
    assert_eq!(o.verdict, Verdict::Pass);
    assert!(o.value.unwrap() < 400.0);
    // the summary functions
    assert_eq!(run(&check("d", "duration(mode == 'Mission') > 29")).verdict, Verdict::Pass);
    assert_eq!(run(&check("d", "duration(mode == 'Mission') > 31")).verdict, Verdict::Fail);
    assert_eq!(run(&check("p", "pct(armed) >= 80")).verdict, Verdict::Pass);
    assert_eq!(run(&check("l", "last(armed) == 0")).verdict, Verdict::Pass);
    assert_eq!(run(&check("o", "occurrences(armed) == 1")).verdict, Verdict::Pass);
    assert_eq!(run(&check("m", "mean(idle) == 0")).verdict, Verdict::Pass);
    // percentiles, of the whole recording or the scope alone
    let o = run(&check("p95", "p95(rpm) < 5000"));
    assert_eq!((o.verdict, o.function.as_deref(), o.limit, o.at), (Verdict::Fail, Some("p95"), Some(5000.0), None));
    assert!((o.value.unwrap() - 5699.05).abs() < 1e-9);
    let mut k = check("median", "median(rpm) < 2500");
    assert_eq!(run(&k).verdict, Verdict::Fail);
    k.when = Some("mode == 'Mission'".into());
    assert_eq!((run(&k).verdict, run(&k).value), (Verdict::Pass, Some(2499.5)));
    // a rule can't be one number
    let mut r = check("r", "max(rpm) > 1");
    r.kind = Kind::Rule;
    assert_eq!(run(&r).verdict, Verdict::Err);
}

#[test]
fn missing_values_are_no_data_not_failures() {
    // sat has a hole 30 s..31 s of NaN; "sat >= 10" holds everywhere else
    let o = run(&check("sat", "sat >= 10"));
    assert_eq!(o.verdict, Verdict::Pass);
    assert!((o.scope_secs.unwrap() - 59.0).abs() < 0.02);
}

#[test]
fn an_option_makes_missing_values_fail() {
    // the same hole, 30 s..31 s: with missing = "fail" it is a violation of about a second
    let mut k = check("sat", "sat >= 10");
    k.missing = tlmbench_store::checks::Missing::Fail;
    let o = run(&k);
    assert_eq!((o.verdict, o.count), (Verdict::Fail, 1));
    assert!((o.secs - 1.0).abs() < 0.05, "{}", o.secs);
    assert!((o.scope_secs.unwrap() - 60.0).abs() < 0.02);
    // read from a set's TOML, and written back only when set
    let set = tlmbench_store::checks::from_toml(
        "schema = 1\nname = \"s\"\n[[check]]\nname = \"a\"\nexpect = \"sat >= 10\"\nmissing = \"fail\"\n[[check]]\nname = \"b\"\nexpect = \"sat >= 10\"\n",
    )
    .unwrap();
    assert_eq!(set.checks[0].missing, tlmbench_store::checks::Missing::Fail);
    let text = tlmbench_store::checks::to_toml(&set);
    assert_eq!(text.matches("missing").count(), 1, "{text}");
}

#[test]
fn rules_mark_where_the_condition_holds() {
    let mut r = check("hot", "past_warn(temp)");
    r.kind = Kind::Rule;
    r.category = Some("alarm".into());
    let o = run(&r);
    assert_eq!((o.verdict, o.count), (Verdict::Mark, 1));
    let (a, b) = secs(&o.runs[0]);
    assert!((a - 20.0).abs() < 1e-6 && (b - 22.99).abs() < 1e-6, "{a}..{b}");
    // grace drops short runs
    r.grace = 5.0;
    let o = run(&r);
    assert_eq!((o.verdict, o.count), (Verdict::Mark, 0));
    // a one-sample run is an instant
    let mut i = check("i", "rpm == 1234");
    i.kind = Kind::Rule;
    let o = run(&i);
    assert_eq!(o.count, 1);
    assert_eq!(o.runs[0].start, o.runs[0].end);
}

#[test]
fn what_cannot_run_says_so() {
    let o = run(&check("x", "nothing_here < 3"));
    assert_eq!(o.verdict, Verdict::Cant);
    assert!(o.message.contains("nothing_here"), "{}", o.message);
    assert_eq!(run(&check("x", "rpm <")).verdict, Verdict::Err);
    assert_eq!(run(&check("x", "")).verdict, Verdict::Err);
    let mut w = check("x", "rpm < 1");
    w.when = Some("gone > 1".into());
    let o = run(&w);
    assert_eq!(o.verdict, Verdict::Cant);
    assert!(o.message.starts_with("When:"));
    let mut off = check("x", "rpm < 1");
    off.enabled = false;
    assert_eq!(run(&off).verdict, Verdict::Off);
}

#[test]
fn recipes_stand_in_for_channels() {
    let recipe = Recipe {
        name: "Half rpm".into(),
        expr: "rpm / 2".into(),
        unit: None,
        category: None,
        decimals: None,
        automatic: true,
    };
    let k = check("half", "\"Half rpm\" < 2000");
    let o = run_check(&rec(), &k, 0, &[recipe]);
    assert_eq!(o.verdict, Verdict::Fail);
    assert_eq!(run(&k).verdict, Verdict::Cant);
}

fn set(checks: Vec<Check>, info: &[&str]) -> CheckSet {
    CheckSet {
        schema: SCHEMA,
        name: "Test".into(),
        runs_on_any_file: true,
        files: Vec::new(),
        info_groups: info.iter().map(|s| s.to_string()).collect(),
        detail: None,
        checks,
    }
}

#[test]
fn groups_and_sets_take_their_worst_result() {
    let mut warn = check("warn", "rpm < 5000");
    warn.group = "A".into();
    warn.severity = Severity::Warn;
    let mut pass = check("pass", "rpm < 7000");
    pass.group = "A".into();
    let mut fail = check("fail", "rpm < 5000");
    fail.group = "B".into();
    let mut cant = check("cant", "zzz < 1");
    cant.group = "C".into();
    let mut na = check("na", "rpm < 1");
    na.group = "D".into();
    na.when = Some("idle > 1".into());
    let mut env_fail = check("info", "rpm < 5000");
    env_fail.group = "Env".into();

    let s = set(vec![warn.clone(), pass.clone(), cant.clone(), na.clone()], &[]);
    let r = run_set(&rec(), &s, 0, &[]);
    let g = |n: &str| r.rollup.groups.iter().find(|g| g.name == n).unwrap().verdict;
    assert_eq!((g("A"), g("C"), g("D")), (Verdict::Warn, Verdict::Cant, Verdict::Na));
    // Warn beats can't-run; not applicable doesn't count
    assert_eq!((r.rollup.verdict, r.rollup.warned, r.rollup.failed), (Verdict::Warn, 1, 0));
    assert!(r.rollup.applies);

    // Fail beats Warn
    let r = run_set(&rec(), &set(vec![warn, pass, fail.clone()], &[]), 0, &[]);
    assert_eq!((r.rollup.verdict, r.rollup.failed, r.rollup.warned), (Verdict::Fail, 1, 1));
    let a = r.rollup.groups.iter().find(|g| g.name == "A").unwrap();
    assert_eq!((a.total, a.passed, a.warned, a.failed), (2, 1, 1, 0));

    // info-only groups show their result but never fail the set
    let r = run_set(&rec(), &set(vec![env_fail, check("fine", "rpm < 7000")], &["Env"]), 0, &[]);
    assert_eq!(r.rollup.groups.iter().find(|g| g.name == "Env").unwrap().verdict, Verdict::Fail);
    assert_eq!(r.rollup.verdict, Verdict::Pass);

    // nothing could run: the set doesn't apply to the file
    let r = run_set(&rec(), &set(vec![cant], &[]), 0, &[]);
    assert!(!r.rollup.applies);
    assert_eq!(r.rollup.verdict, Verdict::Cant);

    // a group of rules shows events, not a verdict
    let mut rule = check("rule", "past_warn(temp)");
    rule.kind = Kind::Rule;
    rule.group = "R".into();
    let r = run_set(&rec(), &set(vec![rule, fail], &[]), 0, &[]);
    let g = r.rollup.groups.iter().find(|g| g.name == "R").unwrap();
    assert_eq!((g.verdict, g.events), (Verdict::Mark, 1));
    assert_eq!(r.rollup.events, 1);
    assert_eq!(r.rollup.verdict, Verdict::Fail);
}

#[test]
fn results_make_read_only_events() {
    let mut rule = check("Hot", "past_warn(temp)");
    rule.kind = Kind::Rule;
    rule.category = Some("alarm".into());
    let s = set(vec![check("RPM", "rpm < 5000"), rule], &[]);
    let r = run_set(&rec(), &s, 1_000_000_000_000, &[]);
    let ev = events_of(&s, &r);
    assert_eq!(ev.len(), 2);
    // sorted by start; the rule's is at 20 s
    assert_eq!((ev[0].name.as_str(), ev[0].source.as_str(), ev[0].category.as_str()), ("Hot", "rule", "alarm"));
    assert_eq!((ev[1].name.as_str(), ev[1].source.as_str(), ev[1].category.as_str()), ("RPM", "check", CHECK_CATEGORY));
    assert_eq!(ev[1].start, (1_000_000_000_000i64 + 50_000_000_000).to_string());
    assert_eq!(ev[1].channels, ["rpm"]);
    assert_eq!(events_of(&s, &r), ev, "ids are stable");
    // and the wire form keeps nanoseconds whole
    let json = serde_json::to_string(&r).unwrap();
    assert!(json.contains("\"1050000000000\""), "{json}");
    assert_eq!(serde_json::from_str::<SetResult>(&json).unwrap(), r);
}

#[test]
fn sets_are_toml_files_in_the_shared_format() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples/recordings/.tlmbench/checks");
    let sets = Sets::in_dir(&dir);
    assert!(sets.problems().is_empty(), "{:?}", sets.problems());
    let all = sets.list();
    assert_eq!(
        all.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
        ["ESC bench limits", "Event rules", "Flight acceptance"]
    );
    let flight = sets.get("Flight acceptance").unwrap();
    assert_eq!(flight.checks.len(), 16);
    assert_eq!(flight.info_groups, ["Environment"]);
    assert!(flight.runs_on_any_file);
    let rules = sets.get("Event rules").unwrap();
    assert!(rules.checks.iter().all(|k| k.kind == Kind::Rule) && !rules.checks[3].enabled);
    // text round trip
    for s in &all {
        assert_eq!(&from_toml(&to_toml(s)).unwrap(), s);
    }
    // saving, renaming, deleting
    let tmp = tempfile::tempdir().unwrap();
    let lib = Sets::new(tmp.path());
    let mut s = set(vec![check("a", "rpm < 1")], &[]);
    lib.save(&s, None).unwrap();
    assert_eq!(lib.get("Test").unwrap(), s);
    let old = s.name.clone();
    s.name = "Renamed".into();
    lib.save(&s, Some(&old)).unwrap();
    assert_eq!(lib.list().iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Renamed"]);
    lib.delete("Renamed").unwrap();
    assert!(lib.list().is_empty());
    // a new version when anything that changes a result changes
    let mut t = set(vec![check("a", "rpm < 1")], &[]);
    let v = t.version();
    t.checks[0].grace = 1.0;
    assert_ne!(t.version(), v);
}

#[test]
fn redacting_a_channel_leaves_out_the_checks_that_read_it() {
    let mut a = check("rpm limit", "rpm < 5000");
    a.group = "A".into();
    let mut b = check("temp limit", "temp < 70");
    b.group = "B".into();
    let mut c = check("scoped", "temp < 70");
    c.when = Some("rpm > 100".into());
    c.group = "B".into();
    let mut d = check("needs a function", "max(rpm, 3) < 9000|x");
    d.group = "C".into();
    let s = set(vec![a.clone(), b.clone(), c.clone(), d.clone()], &[]);
    let r = run_set(&rec(), &s, 0, &[]);
    assert_eq!(r.outcomes.len(), 4);
    let (s2, r2, left) = redacted(&s, &r, &["rpm".to_owned()]);
    // a, c (its When) and d read rpm; only the temperature limit stays
    assert_eq!(left, 3);
    assert_eq!(s2.checks.iter().map(|k| k.name.as_str()).collect::<Vec<_>>(), ["temp limit"]);
    assert_eq!(r2.outcomes.len(), 1);
    assert_eq!(r2.outcomes[0].name, "temp limit");
    assert_eq!(r2.rollup.failed, 1, "the temperature excursion is the only failure left");
    assert!(r.rollup.failed > r2.rollup.failed);
    // the roll-up is made again from what is left, and the events (violation spans) come only from it
    assert_eq!(r2.rollup.groups.iter().map(|g| g.name.as_str()).collect::<Vec<_>>(), ["B"]);
    let events = events_of(&s2, &r2);
    assert!(events.iter().all(|e| e.name == "temp limit"));
    // nothing redacted: nothing changes
    let (s3, r3, none) = redacted(&s, &r, &["nothing".to_owned()]);
    assert_eq!((none, s3.checks.len(), r3.outcomes.len()), (0, 4, 4));
}

#[test]
fn a_csv_text_column_is_checked_by_its_texts() {
    // D-ingest-12: `mode == 'Mission'` reads the file's own labels
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("flight.csv");
    let mut text = String::from("t,mode,rpm\n");
    for i in 0..600 {
        let mode = if (200..400).contains(&i) { "Mission" } else { "Idle" };
        let rpm = if i == 300 || i == 500 { 9000 } else { 5000 };
        text.push_str(&format!("{},{mode},{rpm}\n", i as f64 / 10.0));
    }
    std::fs::write(&path, text).unwrap();
    let store = tlmbench_store::Store::new(Some(&dir.path().join("cache")));
    let opened = store.open(&path, None).unwrap();
    let mut k = check("rpm in Mission", "rpm < 7500");
    k.when = Some("mode == 'Mission'".into());
    let o = store.check_one(&opened, &k, &[]);
    // only the spike inside Mission counts
    assert_eq!((o.verdict, o.count), (Verdict::Fail, 1), "{}", o.message);
    assert!((o.scope_secs.unwrap() - 20.0).abs() < 0.2, "{:?}", o.scope_secs);
}

#[test]
fn a_set_keeps_its_own_light_detail_in_its_toml() {
    let text = "schema = 1\nname = \"Bench\"\ndetail = \"2x,10s,2min\"\n";
    let s = from_toml(text).unwrap();
    assert_eq!(s.detail.as_deref(), Some("2x,10s,2min"));
    assert!(to_toml(&s).contains("detail = \"2x,10s,2min\""));
    assert_eq!(from_toml("schema = 1\nname = \"B\"\n").unwrap().detail, None);
    assert!(!to_toml(&from_toml("schema = 1\nname = \"B\"\n").unwrap()).contains("detail"));
}

/// The synthetic recording as a live source sees it: its first `n` samples, counting what is read.
struct Grow {
    rec: Rec,
    n: std::cell::Cell<usize>,
    read: std::cell::Cell<usize>,
}

impl Env for Grow {
    fn series(&self, n: &str) -> Option<Series> {
        self.read(n, 0..self.n.get())
    }
    fn read(&self, n: &str, r: Range<usize>) -> Option<Series> {
        let r = r.start.min(self.n.get())..r.end.min(self.n.get());
        self.read.set(self.read.get() + r.len());
        self.rec.read(n, r)
    }
    fn samples(&self) -> Option<usize> {
        Some(self.n.get())
    }
    fn hz(&self) -> Option<f64> {
        Some(HZ)
    }
    fn label(&self, c: &str, t: &str) -> Option<f64> {
        self.rec.label(c, t)
    }
    fn limits(&self, c: &str, alarm: bool) -> Option<(Option<f64>, Option<f64>)> {
        self.rec.limits(c, alarm)
    }
}

/// Live checks look only at what is new (S5.3-06): at every step of a recording that grows, each row's outcome is
/// the one a whole run gives on the same samples, and for element-wise and windowed rows the samples read stay near
/// the recording's length instead of growing with every run.
#[test]
fn a_live_check_follows_a_growing_recording_and_reads_only_what_is_new() {
    let mut grace = check("temp", "temp < 70");
    grace.grace = 2.0;
    let mut scoped = check("scoped", "rpm < 2500");
    scoped.when = Some("mode == 'Mission'".into());
    scoped.settle = 1.5;
    let mut warn = check("warned", "past_warn(temp) == 0");
    warn.severity = Severity::Warn;
    let mut gaps = check("sat", "sat > 11");
    gaps.missing = Missing::Fail;
    let mut rule = check("high", "temp > 70");
    rule.kind = Kind::Rule;
    let mut armed = check("armed rpm", "rpm < 5200");
    armed.when = Some("armed > 0".into());
    let rows = vec![
        check("rpm", "rpm < 5000"),
        grace,
        scoped,
        warn,
        gaps,
        rule,
        armed,
        check("smooth", "rolling_mean(temp, 50) < 66"),
        check("summary", "max(temp) < 70"),
        check("never", "idle > 0"),
        scoped_row("dropout", "longest_gap(sat) < 0.5", "armed > 0"),
        scoped_row("present", "pct_present(sat) > 99", "armed > 0"),
    ];
    let all = set(rows.clone(), &[]);
    let g = Grow { rec: rec(), n: std::cell::Cell::new(0), read: std::cell::Cell::new(0) };
    let mut state = LiveSet::default();
    let t0 = 1_000_000_000_000;
    let mut n = 0;
    for step in [1, 40, 333, 777, 1000, 1001, 1500, 2007, 2300, 2900, 3001, 4100, 5000, 5555, 6000] {
        n = step;
        g.n.set(n);
        let live = run_set_live(&g, &all, t0, &[], &mut state, "");
        let whole = run_set(&g, &all, t0, &[]);
        for (a, b) in live.outcomes.iter().zip(&whole.outcomes) {
            assert_eq!(a, b, "{} at {n} samples", a.name);
        }
        assert_eq!(live.rollup, whole.rollup);
    }
    assert_eq!(n, N);

    // reads: element-wise and windowed rows look at each sample about once (plus warm-ups), not at every run
    let follow = set(rows[..8].to_vec(), &[]);
    let g = Grow { rec: rec(), n: std::cell::Cell::new(0), read: std::cell::Cell::new(0) };
    let mut state = LiveSet::default();
    let steps = 60;
    for k in 1..=steps {
        g.n.set(N * k / steps);
        run_set_live(&g, &follow, t0, &[], &mut state, "");
    }
    let per_row = g.read.get() / 8;
    assert!(
        per_row < 4 * N,
        "read {per_row} samples a row over {steps} runs (a whole run each time reads ~{})",
        N * steps / 2
    );

    // a changed row, or labels and limits, start again from the beginning
    let mut changed = follow.clone();
    changed.checks[0].expect = "rpm < 4000".into();
    let live = run_set_live(&g, &changed, t0, &[], &mut state, "");
    assert_eq!(live.outcomes[0], run_check(&g, &changed.checks[0], t0, &[]));
    let again = run_set_live(&g, &changed, t0, &[], &mut state, "limits changed");
    assert_eq!(again.outcomes, run_set(&g, &changed, t0, &[]).outcomes);
}

/// A recording three of the evaluator's chunks long, so rows running together cross chunks at their own pace.
struct Long {
    ch: HashMap<&'static str, Series>,
    n: usize,
}

impl Env for Long {
    fn series(&self, n: &str) -> Option<Series> {
        self.ch.get(n).cloned()
    }
    fn read(&self, n: &str, r: Range<usize>) -> Option<Series> {
        self.ch.get(n).map(|s| s.slice(r.start.min(self.n)..r.end.min(self.n)))
    }
    fn samples(&self) -> Option<usize> {
        Some(self.n)
    }
    fn hz(&self) -> Option<f64> {
        Some(HZ)
    }
}

/// D-perf-03: the rows of a set run together (each worker held within a window of the slowest on its sweep) give
/// what they give one after another, for each kind of row: When with a settle time, grace, a rule, a summary, a
/// nested summary (two sweeps), missing values that fail, a row turned off and one naming no channel. More rows than
/// workers, so a worker takes a second row.
#[test]
fn rows_run_together_give_what_they_give_one_after_another() {
    let n = 2 * tlmbench_expr::CHUNK + tlmbench_expr::CHUNK / 5;
    let f = |g: &dyn Fn(usize) -> f64| Series::rate((0..n).map(g).collect(), HZ);
    let mut ch = HashMap::new();
    ch.insert("wave", f(&|i| (i as f64 / 997.0).sin() * 10.0));
    ch.insert("mode", f(&|i| if (i / 50_000) % 3 == 1 { 2.0 } else { 0.0 }));
    ch.insert("temp", f(&|i| if i % 400_000 < 1_000 { 80.0 } else { 60.0 + (i % 13) as f64 }));
    ch.insert("gappy", f(&|i| if (i / 7_000) % 9 == 0 { f64::NAN } else { 1.0 }));
    let env = Long { ch, n };
    let mut rows = vec![
        check("wave in range", "wave < 9.9"),
        Check { when: Some("mode == 2".into()), settle: 5.0, ..check("temp when mode 2", "temp < 70") },
        Check { grace: 3.0, ..check("temp with grace", "temp < 75") },
        Check { kind: Kind::Rule, ..check("peaks", "abs(wave) > 9.99") },
        Check { kind: Kind::Rule, first_only: true, grace: 0.002, ..check("first peak", "abs(wave) > 9.99") },
        check("mean temp", "mean(temp) < 70"),
        check("above its mean", "max(wave - mean(wave)) < 20"),
        Check { missing: Missing::Fail, ..check("gappy present", "gappy > 0") },
        Check { enabled: false, ..check("off", "wave < 0") },
        check("no such channel", "nothing < 1"),
    ];
    rows.push(Check { severity: Severity::Warn, ..check("wave warn", "wave > -9.9") });
    let s = set(rows, &[]);
    let one_by_one = run_set(&env, &s, 0, &[]);
    let together = run_set_workers(&env, &s, 0, &[], 3, tlmbench_expr::CHUNK / 3, 0);
    assert_eq!(together, one_by_one);
    // and each row swept a stretch at a time (the merged pass), by several workers and by one
    for sweep in [tlmbench_expr::CHUNK / 7, tlmbench_expr::CHUNK] {
        assert_eq!(run_set_workers(&env, &s, 0, &[], 3, tlmbench_expr::CHUNK / 3, sweep), one_by_one, "{sweep}");
        assert_eq!(run_set_workers(&env, &s, 0, &[], 1, tlmbench_expr::CHUNK / 3, sweep), one_by_one, "{sweep}");
    }
    assert!(one_by_one.outcomes.iter().any(|o| o.verdict == Verdict::Fail && o.count > 1), "{one_by_one:?}");
    assert_eq!(run_set_together(&env, &s, 0, &[]), one_by_one);
}

/// The first `n` samples of a [`Long`] recording, as a live source sees it.
struct Prefix<'a> {
    inner: &'a Long,
    n: std::cell::Cell<usize>,
}

impl Env for Prefix<'_> {
    fn series(&self, n: &str) -> Option<Series> {
        self.read(n, 0..self.n.get())
    }
    fn read(&self, n: &str, r: Range<usize>) -> Option<Series> {
        self.inner.read(n, r.start.min(self.n.get())..r.end.min(self.n.get()))
    }
    fn samples(&self) -> Option<usize> {
        Some(self.n.get())
    }
    fn hz(&self) -> Option<f64> {
        Some(HZ)
    }
}

/// A When that flips every few samples over a long recording has hundreds of thousands of spans: live outcomes stay
/// the ones a whole run gives, and a step's time doesn't grow with the scope gathered before it (a step copied the
/// scope, and a missing value that fails looked through every span).
#[test]
fn a_when_that_flips_often_keeps_live_steps_short_and_outcomes_whole() {
    let n = 2 * tlmbench_expr::CHUNK;
    let f = |g: &dyn Fn(usize) -> f64| Series::rate((0..n).map(g).collect(), HZ);
    let mut ch = HashMap::new();
    ch.insert("flip", f(&|i| ((i / 3) % 2) as f64));
    ch.insert("wave", f(&|i| (i as f64 / 997.0).sin() * 10.0));
    ch.insert("gappy", f(&|i| if i % 5 == 0 { f64::NAN } else { (i % 11) as f64 }));
    let long = Long { ch, n };
    let rows = vec![
        Check { when: Some("flip > 0".into()), ..check("wave when flip", "wave < 9.9") },
        Check { when: Some("flip > 0".into()), missing: Missing::Fail, ..check("gappy when flip", "gappy < 10") },
        Check { when: Some("flip > 0".into()), kind: Kind::Rule, ..check("peaks when flip", "abs(wave) > 9.99") },
        Check {
            when: Some("flip > 0".into()),
            kind: Kind::Rule,
            first_only: true,
            ..check("first peak when flip", "abs(wave) > 9.99")
        },
    ];
    let s = set(rows, &[]);
    let g = Prefix { inner: &long, n: std::cell::Cell::new(0) };
    let mut state = LiveSet::default();
    let steps = 400;
    let mut times = Vec::with_capacity(steps);
    for k in 1..=steps {
        g.n.set(n * k / steps);
        let t = std::time::Instant::now();
        let live = run_set_live(&g, &s, 0, &[], &mut state, "");
        times.push(t.elapsed().as_secs_f64());
        if k % 100 == 0 || k == 1 || k == 7 {
            let whole = run_set(&g, &s, 0, &[]);
            assert_eq!(live, whole, "at {} samples", g.n.get());
        }
    }
    // the outcome itself sums the scope once a call; the steps' own work stays flat
    let mean = |x: &[f64]| x.iter().sum::<f64>() / x.len() as f64;
    let (early, late) = (mean(&times[10..60]), mean(&times[steps - 50..]));
    assert!(late < 4.0 * early + 0.002, "a step took {early:.4} s early and {late:.4} s late");
}

/// First only (owner, Dec 15): a rule marks the first stretch where its condition holds, after grace, as the
/// `cond && cumsum(cond && !prev(cond)) <= 1` workaround did; a check ignores it; the key is written only when on.
#[test]
fn a_rule_marked_first_only_marks_its_first_stretch() {
    let n = 50_000;
    let mut ch = HashMap::new();
    // three stretches of `hot`: 2 samples (shorter than the grace), then 50, then 50
    ch.insert(
        "hot",
        Series::rate(
            (0..n)
                .map(|i| {
                    if (100..102).contains(&i) || (1_000..1_050).contains(&i) || (9_000..9_050).contains(&i) {
                        1.0
                    } else {
                        0.0
                    }
                })
                .collect(),
            HZ,
        ),
    );
    let env = Long { ch, n };
    let rule = Check { kind: Kind::Rule, grace: 0.05, ..check("hot", "hot > 0") };
    let every = run_set(&env, &set(vec![rule.clone()], &[]), 0, &[]).outcomes.remove(0);
    let first = run_set(&env, &set(vec![Check { first_only: true, ..rule.clone() }], &[]), 0, &[]).outcomes.remove(0);
    assert_eq!(every.count, 2, "{every:?}");
    assert_eq!((first.count, first.runs.len(), first.verdict), (1, 1, Verdict::Mark), "{first:?}");
    assert_eq!(first.runs[0], every.runs[0], "the first stretch the grace keeps");
    assert!(first.secs < every.secs);
    // the same with the workaround expression
    let by_hand =
        Check { expect: "hot > 0 && cumsum(hot > 0 && !prev(hot > 0)) <= 1".into(), grace: 0.0, ..rule.clone() };
    let hand = run_set(&env, &set(vec![by_hand], &[]), 0, &[]).outcomes.remove(0);
    let no_grace = run_set(&env, &set(vec![Check { first_only: true, grace: 0.0, ..rule.clone() }], &[]), 0, &[])
        .outcomes
        .remove(0);
    assert_eq!(hand.runs, no_grace.runs);
    // a check is unchanged by it
    let chk = check("cool", "hot < 1");
    let a = run_set(&env, &set(vec![chk.clone()], &[]), 0, &[]).outcomes.remove(0);
    let b = run_set(&env, &set(vec![Check { first_only: true, ..chk }], &[]), 0, &[]).outcomes.remove(0);
    assert_eq!((a.count, b.count), (3, 3));
    // TOML: `first_only = true` reads, and is left out when off
    let s = set(vec![Check { first_only: true, ..rule.clone() }, rule], &[]);
    let text = to_toml(&s);
    assert_eq!(text.matches("first_only = true").count(), 1, "{text}");
    assert_eq!(from_toml(&text).unwrap(), CheckSet { schema: s.schema, ..s });
}

/// A dropout check's row names its own function and the number (owner, Dec 15), on any time grid.
#[test]
fn a_dropout_check_names_its_function() {
    let n = 1_000;
    let mut ch = HashMap::new();
    ch.insert("x", Series::rate((0..n).map(|i| if (400..440).contains(&i) { f64::NAN } else { 1.0 }).collect(), HZ));
    let env = Long { ch, n };
    let rows = vec![
        check("gap", "longest_gap(x) < 0.05"),
        check("count", "gaps(x, 0.05) < 1"),
        check("pct", "pct_present(x) > 99"),
    ];
    let r = run_set(&env, &set(rows, &[]), 0, &[]);
    let got: Vec<_> = r.outcomes.iter().map(|o| (o.function.clone().unwrap_or_default(), o.verdict)).collect();
    assert_eq!(got[0].0, "longest_gap");
    assert_eq!(got[1].0, "gaps");
    assert_eq!(got[2].0, "pct_present");
    assert!(got.iter().all(|(_, v)| *v == Verdict::Fail), "{r:?}");
    assert!((r.outcomes[0].value.unwrap() - 0.41).abs() < 1e-9, "{:?}", r.outcomes[0].value);
    assert_eq!(r.outcomes[1].value, Some(1.0));
    assert!((r.outcomes[2].value.unwrap() - 96.0).abs() < 1e-9);
}

fn scoped_row(name: &str, expect: &str, when: &str) -> Check {
    let mut k = check(name, expect);
    k.when = Some(when.into());
    k
}

/// A When's hole isn't a dropout: the dropout functions count gaps and missing samples within the check's scope only,
/// and a real gap inside it still counts.
#[test]
fn a_dropout_check_looks_only_inside_its_when() {
    let n = 3_000; // 30 s at 100 Hz
    let mut ch = HashMap::new();
    // armed 0..10 s and 20..30 s; x has every sample, y drops out for 0.4 s at 25 s (in scope)
    ch.insert("armed", Series::rate((0..n).map(|i| if (1000..2000).contains(&i) { 0.0 } else { 1.0 }).collect(), HZ));
    ch.insert("x", Series::rate(vec![1.0; n], HZ));
    ch.insert("y", Series::rate((0..n).map(|i| if (2500..2540).contains(&i) { f64::NAN } else { 1.0 }).collect(), HZ));
    let env = Long { ch, n };
    let rows = vec![
        scoped_row("gap", "longest_gap(x) < 0.05", "armed > 0"),
        scoped_row("count", "gaps(x, 0.05) < 1", "armed > 0"),
        scoped_row("pct", "pct_present(x) > 99", "armed > 0"),
        scoped_row("real gap", "longest_gap(y) < 0.05", "armed > 0"),
        scoped_row("real pct", "pct_present(y) > 99", "armed > 0"),
    ];
    let r = run_set(&env, &set(rows, &[]), 0, &[]);
    let v: Vec<_> = r.outcomes.iter().map(|o| (o.verdict, o.value)).collect();
    assert_eq!(v[0].0, Verdict::Pass, "{r:?}");
    assert!((v[0].1.unwrap() - 0.01).abs() < 1e-9, "{v:?}");
    assert_eq!(v[1], (Verdict::Pass, Some(0.0)));
    assert_eq!(v[2], (Verdict::Pass, Some(100.0)));
    assert_eq!(v[3].0, Verdict::Fail);
    assert!((v[3].1.unwrap() - 0.41).abs() < 1e-9, "{v:?}");
    assert!((v[4].1.unwrap() - 98.0).abs() < 1e-9, "{v:?}");
}

/// A failed summary check keeps where its number comes from (owner, Dec 17), so a click goes there: a max's or min's
/// earliest sample, a longest gap's gap, a first or last time's moment; a mean has no one place, and a pass keeps none.
#[test]
fn a_failed_summary_check_says_where() {
    let n = 3_000; // 30 s at 100 Hz
    let mut ch = HashMap::new();
    // z peaks at 9 at 15 s and again at 20 s; y drops out from 25.00 s to 25.39 s
    ch.insert("z", Series::rate((0..n).map(|i| if i == 1500 || i == 2000 { 9.0 } else { 1.0 }).collect(), HZ));
    ch.insert("y", Series::rate((0..n).map(|i| if (2500..2540).contains(&i) { f64::NAN } else { 1.0 }).collect(), HZ));
    let env = Long { ch, n };
    let rows = vec![
        check("max", "max(z) < 5"),
        check("min", "min(z) > 0"),
        check("gap", "longest_gap(y) < 0.1"),
        check("first", "first_time(z > 5) > 20"),
        check("last", "last_time(z > 5) < 18"),
        check("mean", "mean(z) < 1"),
    ];
    let r = run_set(&env, &set(rows, &[]), 0, &[]);
    let at: Vec<_> =
        r.outcomes.iter().map(|o| (o.verdict, o.at.map(|s| (s.start as f64 / 1e9, s.end as f64 / 1e9)))).collect();
    let near = |got: Option<(f64, f64)>, a: f64, b: f64| {
        got.is_some_and(|(x, y)| (x - a).abs() < 1e-6 && (y - b).abs() < 1e-6)
    };
    assert!(at[0].0 == Verdict::Fail && near(at[0].1, 15.0, 15.0), "max: the earliest peak {at:?}");
    assert_eq!(at[1], (Verdict::Pass, None), "a pass keeps no place");
    assert!(at[2].0 == Verdict::Fail && near(at[2].1, 24.99, 25.40), "the gap, from the last sample before it {at:?}");
    assert!(at[3].0 == Verdict::Fail && near(at[3].1, 15.0, 15.0), "{at:?}");
    assert!(at[4].0 == Verdict::Fail && near(at[4].1, 20.0, 20.0), "{at:?}");
    assert_eq!(at[5].0, Verdict::Fail);
    assert_eq!(at[5].1, None, "a mean has no one place");
}

/// Sets for some files of a folder (owner, Dec 16): a set names its files with patterns on the name, or on the end
/// of the path when a pattern has a `/`; with none it is for every file.
#[test]
fn a_set_names_the_files_it_is_for() {
    use std::path::Path;
    let mut s = set(vec![], &[]);
    assert!(s.is_for(Path::new("/data/anything.bin")), "no patterns: every file");
    s.files = vec!["flight-*.csv".into(), "bench-??".into(), "rig/*.tlm".into()];
    for yes in
        ["/data/flight-01.csv", "C:/data/FLIGHT-7.CSV", "flight-.csv", "/x/bench-ab", "/data/rig/run.tlm", "rig/a.tlm"]
    {
        assert!(s.is_for(Path::new(yes)), "{yes}");
    }
    for no in [
        "/data/flight-01.csv.bak",
        "/data/xflight-01.csv",
        "/x/bench-abc",
        "/data/run.tlm",
        "/rig/sub/run.tlm",
        "/data/rigs/run.tlm",
    ] {
        assert!(!s.is_for(Path::new(no)), "{no}");
    }
    s.files = vec!["*".into()];
    assert!(s.is_for(Path::new("/a/b.c")));
    s.files = vec!["a*b*c".into()];
    assert!(s.is_for(Path::new("aXbYbZc")) && !s.is_for(Path::new("aXbYcZ")));
    // in a set's file: written only when there are some
    s.files = vec!["flight-*.csv".into()];
    let text = to_toml(&s);
    assert!(text.contains("files = [\"flight-*.csv\"]"), "{text}");
    assert_eq!(from_toml(&text).unwrap().files, s.files);
    assert!(!to_toml(&set(vec![], &[])).contains("files"));
}

/// A set that runs on every file with its channels doesn't count on a file where none of its rows can run.
#[test]
fn a_set_for_any_file_counts_only_where_it_can_run() {
    let n = 100;
    let mut ch = HashMap::new();
    ch.insert("x", Series::rate(vec![1.0; n], HZ));
    let env = Long { ch, n };
    let mut s = set(vec![check("needs y", "y < 1"), check("needs z", "z < 1")], &[]);
    let r = run_set(&env, &s, 0, &[]);
    assert!(!s.counts(&r), "{r:?}");
    s.runs_on_any_file = false;
    assert!(s.counts(&r), "attached by hand: its Can't run is shown");
    s.runs_on_any_file = true;
    s.checks.push(check("x", "x < 2"));
    assert!(s.counts(&run_set(&env, &s, 0, &[])), "one row can run");
}
