//! Checks on slow recordings, and on channels with a value in few rows: a stretch of bad values is one violation however
//! far apart they are, so a grace doesn't let it pass; missing data isn't bridged, and faster recordings keep the
//! results they had. Each case runs whole, swept and live, and the three agree.

use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use tlmbench_expr::{Env, Grid, Series};
use tlmbench_store::checks::*;
use tlmbench_store::{ExprEnv, Store};

const NAN: f64 = f64::NAN;

/// Channels on one time column, of which only the first `n` samples are there yet.
struct Rec {
    t: Vec<f64>,
    ch: HashMap<&'static str, Vec<f64>>,
    n: Cell<usize>,
    /// Even times are given as a rate, not a column.
    rate: Cell<Option<f64>>,
}

impl Env for Rec {
    fn series(&self, n: &str) -> Option<Series> {
        self.read(n, 0..self.n.get())
    }
    fn read(&self, n: &str, r: Range<usize>) -> Option<Series> {
        let r = r.start.min(self.n.get())..r.end.min(self.n.get());
        let v = self.ch.get(n)?[r.clone()].to_vec();
        let grid = match self.rate.get() {
            Some(hz) => Grid::Rate { hz, t0: 0.0, start: r.start },
            None => Grid::Stamps(Arc::new(self.t[r].to_vec())),
        };
        Some(Series::new(v, grid))
    }
    fn samples(&self) -> Option<usize> {
        Some(self.n.get())
    }
    fn hz(&self) -> Option<f64> {
        let n = self.t.len();
        Some((n - 1) as f64 / (self.t[n - 1] - self.t[0]))
    }
    fn label(&self, _: &str, _: &str) -> Option<f64> {
        None
    }
    fn limits(&self, _: &str, _: bool) -> Option<(Option<f64>, Option<f64>)> {
        None
    }
}

fn rec(t: Vec<f64>, ch: &[(&'static str, &dyn Fn(f64) -> f64)]) -> Rec {
    let ch = ch.iter().map(|(n, f)| (*n, t.iter().map(|&t| f(t)).collect())).collect();
    Rec { n: Cell::new(t.len()), t, ch, rate: Cell::new(None) }
}

fn even(hz: f64, secs: f64) -> Vec<f64> {
    (0..(hz * secs) as usize).map(|i| i as f64 / hz).collect()
}

fn check(expect: &str, grace: f64) -> Check {
    Check { name: "c".into(), expect: expect.into(), grace, enabled: true, group: "G".into(), ..Check::default() }
}

/// The outcome of `k`, the same run whole, swept, and live as the recording grows; and, for even times, when they are a
/// rate and when they are a column.
fn run(r: &Rec, k: &Check) -> Outcome {
    let hz = 1.0 / (r.t[1] - r.t[0]);
    let hz = if near(hz, (hz * 10.0).round() / 10.0) { (hz * 10.0).round() / 10.0 } else { hz };
    let o = ways(r, k);
    if r.t.iter().enumerate().all(|(i, &t)| near(t, i as f64 / hz)) {
        r.rate.set(Some(hz));
        let rate = ways(r, k);
        r.rate.set(None);
        let of = |o: &Outcome| (o.verdict, o.count, o.worst, o.worst_t.map(|t| t / 1000));
        assert!(of(&o) == of(&rate) && near(o.secs, rate.secs), "{o:?}\n{rate:?}");
        assert!(spans(&o).iter().zip(spans(&rate)).all(|(a, b)| near(a.0, b.0) && near(a.1, b.1)));
    }
    o
}

fn ways(r: &Rec, k: &Check) -> Outcome {
    // where missing values fail, a sweep and a whole run name another worst value when all the bad ones are missing
    let of = |o: Outcome| if k.missing == Missing::Fail { Outcome { worst: None, worst_t: None, ..o } } else { o };
    let n = r.t.len();
    let whole = of(run_check(r, k, 0, &[]));
    // (step by step is for the short recordings: each step tells the whole outcome)
    let small = if n > 1000 { [997, 4001] } else { [1, 7] };
    for step in [small[0], small[1], 64 * small[0], 100_000] {
        assert_eq!(of(run_check_swept(r, k, 0, &[], step)), whole, "swept by {step}");
        let mut live = LiveCheck::default();
        let mut m = 0;
        while m < n {
            m = (m + step).min(n);
            r.n.set(m);
            let got = live.advance(r, k, 0, &[], "");
            if m == n || step == small[1] {
                assert_eq!(of(got), of(run_check(r, k, 0, &[])), "live, {m} samples in steps of {step}");
            }
        }
    }
    whole
}

fn spans(o: &Outcome) -> Vec<(f64, f64)> {
    o.runs.iter().map(|r| (r.start as f64 / 1e9, r.end as f64 / 1e9)).collect()
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1e-6
}

/// Over 80 from 60 s to 360 s, the worst at 200 s.
fn hot(t: f64) -> f64 {
    if (60.0..360.0).contains(&t) { 100.0 - (t - 200.0).abs() / 100.0 } else { 20.0 }
}

#[test]
fn five_minutes_over_a_limit_fail_at_any_rate() {
    for hz in [0.1, 0.5, 1.0, 2.0, 3.9, 4.0, 4.9, 5.0, 10.0, 100.0] {
        let r = rec(even(hz, 600.0), &[("temp", &hot)]);
        for grace in [0.0, 1.0, 5.0, 30.0, 290.0] {
            let o = run(&r, &check("temp < 80", grace));
            assert_eq!((o.verdict, o.count), (Verdict::Fail, 1), "{hz} Hz, grace {grace}: {o:?}");
            assert!((o.secs - 300.0).abs() <= 1.01 / hz, "{hz} Hz: {}", o.secs);
            assert!((o.worst_t.unwrap() as f64 / 1e9 - 200.0).abs() <= 0.51 / hz && o.worst.unwrap() > 99.8);
        }
        // a grace it is shorter than still lets it pass
        assert_eq!(run(&r, &check("temp < 80", 320.0)).verdict, Verdict::Pass, "{hz} Hz");
    }
}

#[test]
fn a_channel_with_a_value_in_few_rows_is_as_slow_as_its_values() {
    // 100 rows a second, a value in one of them
    let sparse = |t: f64| if near(t, t.round()) { hot(t) } else { NAN };
    let r = rec(even(100.0, 600.0), &[("temp", &sparse), ("full", &hot), ("on", &|t| f64::from(t >= 100.0))]);
    let o = run(&r, &check("temp < 80", 5.0));
    assert_eq!((o.verdict, spans(&o)), (Verdict::Fail, vec![(60.0, 360.0)]));
    assert!(near(o.secs, 300.0) && o.worst == Some(100.0));
    // as one second of the same values a second would
    assert_eq!(spans(&run(&rec(even(1.0, 600.0), &[("temp", &hot)]), &check("temp < 80", 5.0))), spans(&o));
    // the channel beside it is as fast as it was
    assert_eq!(spans(&run(&r, &check("full < 80", 5.0))), [(60.0, 360.0)]);
    // inside a When
    let k = Check { when: Some("on > 0".into()), ..check("temp < 80", 5.0) };
    assert_eq!(spans(&run(&r, &k)), [(100.0, 360.0)]);
    // where a missing value fails, every row counts
    let k = Check { missing: Missing::Fail, ..check("temp > 0", 5.0) };
    let o = run(&r, &k);
    assert_eq!((o.verdict, spans(&o)), (Verdict::Fail, vec![(0.01, 600.0)]));
}

#[test]
fn missing_data_and_a_good_value_part_violations() {
    // once a second, all bad, with holes: `lost` seconds from 100 s on have no row
    let holed = |lost: usize| even(1.0, 200.0).into_iter().filter(move |t| !(100..100 + lost).contains(&(*t as usize)));
    let at = |lost: usize, grace| run(&rec(holed(lost).collect(), &[("temp", &|_| 90.0)]), &check("temp < 80", grace));
    assert_eq!(spans(&at(0, 5.0)), [(0.0, 200.0)]);
    // one value lost doesn't end a violation; more do, and the hole isn't in it
    assert_eq!(spans(&at(1, 5.0)), [(0.0, 200.0)]);
    assert_eq!(spans(&at(2, 5.0)), [(0.0, 100.0), (102.0, 200.0)]);
    let o = at(29, 5.0);
    assert_eq!((spans(&o), o.secs), (vec![(0.0, 100.0), (129.0, 200.0)], 171.0));
    assert_eq!(at(29, 110.0).verdict, Verdict::Pass);
    // two bad values with a long hole between are two moments
    let r = rec(
        even(1.0, 100.0),
        &[("temp", &|t| {
            if t == 40.0 || t == 69.0 {
                90.0
            } else if t > 40.0 && t < 69.0 {
                NAN
            } else {
                20.0
            }
        })],
    );
    assert_eq!(run(&r, &check("temp < 80", 5.0)).verdict, Verdict::Pass);
    assert_eq!(spans(&run(&r, &check("temp < 80", 0.0))), [(40.0, 41.0), (69.0, 70.0)]);
    // every other value bad: each is its own, as before
    let r = rec(even(1.0, 100.0), &[("temp", &|t| if t % 2.0 == 1.0 { 90.0 } else { 20.0 })]);
    assert_eq!(run(&r, &check("temp < 80", 0.0)).count, 50);
    assert_eq!(run(&r, &check("temp < 80", 2.0)).verdict, Verdict::Pass);
    // a good value just between two bad ones parts them, though they are closer than one lost value would leave them
    let r = rec(
        (0..200).map(|i| (i / 2) as f64 * 2.0 + (i % 2) as f64 * 0.9).collect(),
        &[("temp", &|t| if t % 2.0 == 0.0 { 90.0 } else { 20.0 })],
    );
    assert_eq!(run(&r, &check("temp < 80", 0.0)).count, 100);
}

#[test]
fn times_that_wander_make_one_violation_and_a_hole_changes_no_length() {
    // about once a second, up to 0.4 s early or late
    let t: Vec<f64> = (0..600).map(|i| i as f64 + 0.4 * (i as f64 * 1.7).sin()).collect();
    let o = run(&rec(t, &[("temp", &hot)]), &check("temp < 80", 200.0));
    assert_eq!((o.verdict, o.count), (Verdict::Fail, 1));
    // an hour with nothing makes the average spacing 12 s: one bad value still counts for its second
    let t = even(1.0, 300.0).into_iter().chain((0..30).map(|i| 3900.0 + i as f64)).collect();
    let r = rec(t, &[("temp", &|t| if t == 50.0 { 90.0 } else { 20.0 })]);
    assert_eq!(run(&r, &check("temp < 80", 5.0)).verdict, Verdict::Pass);
    let o = run(&r, &check("temp < 80", 0.0));
    assert!(o.count == 1 && near(o.secs, 1.0), "{o:?}");
}

#[test]
fn the_end_of_its_when_ends_a_violation() {
    let hot = |_: f64| 90.0;
    // once a second; When off for one second in ten
    let k = |grace| Check { when: Some("on > 0".into()), ..check("temp < 80", grace) };
    let r = rec(even(1.0, 100.0), &[("temp", &hot), ("on", &|t| f64::from(t % 10.0 != 9.0))]);
    let o = run(&r, &k(5.0));
    assert_eq!((o.count, o.secs), (10, 90.0));
    assert_eq!(run(&r, &k(9.5)).verdict, Verdict::Pass);
    // on for a single value at a time, ten seconds apart: that isn't how far apart the values are
    let r = rec(even(1.0, 100.0), &[("temp", &hot), ("on", &|t| f64::from(t % 10.0 == 0.0))]);
    assert_eq!(run(&r, &k(5.0)).verdict, Verdict::Pass);
    assert_eq!(run(&r, &k(0.0)).count, 10);
}

#[test]
fn a_rule_marks_a_stretch_of_a_slow_recording_once() {
    let r = rec(even(1.0, 600.0), &[("temp", &|t| if (10.0..20.0).contains(&t) || t > 500.0 { 90.0 } else { 20.0 })]);
    let rule = Check { kind: Kind::Rule, ..check("temp > 80", 5.0) };
    assert_eq!(spans(&run(&r, &rule)), [(10.0, 19.0), (501.0, 599.0)]);
    let first = Check { first_only: true, ..rule.clone() };
    assert_eq!(spans(&run(&r, &first)), [(10.0, 19.0)]);
    assert_eq!(spans(&run(&r, &Check { grace: 50.0, ..first })), [(501.0, 599.0)]);
}

#[test]
fn the_worst_value_counts_what_is_between_the_parts() {
    // the limit is missing where the value is highest: the check skips that row, and the violation spans it
    let temp = |t: f64| {
        if t == 50.0 {
            99.0
        } else if (40.0..60.0).contains(&t) {
            90.0
        } else {
            20.0
        }
    };
    let r = rec(even(1.0, 100.0), &[("temp", &temp), ("top", &|t| if t == 50.0 { NAN } else { 80.0 })]);
    let o = run(&r, &check("temp < top", 5.0));
    assert_eq!((spans(&o), o.worst, o.worst_t), (vec![(40.0, 60.0)], Some(99.0), Some(50_000_000_000)));
}

/// Numbers that look random and are the same each run.
struct Lots(u64);

impl Lots {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (self.0 >> 40) as f64 / (1u64 << 24) as f64
    }
    /// A recording of `n` samples about `dt` apart with stretches of bad, good and missing values, a When and holes.
    fn rec(&mut self, n: usize, dt: f64, even: bool) -> Rec {
        let (mut t, mut at) = (Vec::new(), if even { -dt } else { 0.0 });
        let (mut temp, mut on, mut top) = (Vec::new(), Vec::new(), Vec::new());
        let (mut kind, mut armed) = (0.0, 1.0);
        for _ in 0..n {
            at += if even {
                dt
            } else if self.next() < 0.02 {
                dt * 20.0 * self.next()
            } else {
                dt * (0.8 + 0.4 * self.next())
            };
            if self.next() < 0.2 {
                kind = self.next();
            }
            if self.next() < 0.05 {
                armed = 1.0 - armed;
            }
            t.push(at);
            temp.push(if self.next() < 0.1 {
                NAN
            } else if kind < 0.5 {
                81.0 + 10.0 * self.next()
            } else {
                60.0
            });
            on.push(armed);
            top.push(if self.next() < 0.05 { NAN } else { 80.0 });
        }
        Rec { n: Cell::new(n), rate: Cell::new(None), t, ch: HashMap::from([("temp", temp), ("on", on), ("top", top)]) }
    }
}

#[test]
fn whole_swept_and_live_runs_agree_on_any_data() {
    let mut lots = Lots(7);
    for dt in [0.01, 0.2, 0.22, 0.3, 1.0, 17.0] {
        for i in 0..8 {
            let r = lots.rec(400, dt, i % 2 == 0);
            for grace in [0.0, 3.0 * dt] {
                for k in [
                    check("temp < 80", grace),
                    check("temp < top", grace),
                    Check { when: Some("on > 0".into()), settle: dt, ..check("temp < top", grace) },
                    Check { missing: Missing::Fail, when: Some("on > 0".into()), ..check("temp < 80", grace) },
                    Check { kind: Kind::Rule, ..check("temp > 80", grace) },
                ] {
                    run(&r, &k);
                }
            }
        }
    }
}

/// The rule as it was up to 1.0.1: bad values within 0.25 s of one another are one violation, whatever the rate.
fn before(r: &Rec, limit: f64, grace: f64) -> (usize, f64) {
    let dt = 1.0 / r.hz().unwrap();
    let mut runs: Vec<(f64, f64)> = Vec::new();
    for (&t, &v) in r.t.iter().zip(&r.ch["temp"]) {
        if v >= limit {
            match runs.last_mut() {
                Some(l) if t - l.1 <= 0.25 + 1e-9 => l.1 = t,
                _ => runs.push((t, t)),
            }
        }
    }
    runs.retain(|(a, b)| b - a + dt + 1e-6 >= grace);
    (runs.len(), runs.iter().map(|(a, b)| b - a + dt).sum())
}

#[test]
fn recordings_of_five_values_a_second_and_more_keep_their_results() {
    let mut lots = Lots(11);
    for dt in [0.0005, 0.01, 0.05, 0.1, 0.15, 0.19] {
        for _ in 0..20 {
            let r = lots.rec(1000, dt, false);
            for grace in [0.0, 2.5 * dt, 10.0 * dt] {
                let o = run_check(&r, &check("temp < 80", grace), 0, &[]);
                assert_eq!((o.count, o.secs), before(&r, 80.0, grace), "{dt} s, grace {grace}");
            }
        }
    }
}

#[test]
fn a_file_with_a_channel_once_a_second_fails_and_its_kept_result_is_the_new_one() {
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("mixed.csv");
    let mut text = String::from("time,volts,temp\n");
    for i in 0..12_000 {
        let t = i as f64 / 100.0;
        let temp = if i % 100 != 0 {
            String::new()
        } else if t >= 30.0 {
            "90".into()
        } else {
            "20".into()
        };
        text += &format!("{t:.2},12,{temp}\n");
    }
    std::fs::write(&csv, text).unwrap();
    let store = Store::new(Some(&dir.path().join("cache")));
    let o = store.open(&csv, None).unwrap();
    let set = CheckSet { name: "S".into(), checks: vec![check("temp < 80", 5.0)], ..CheckSet::default() };
    for _ in 0..2 {
        let got = store.run_checks_with(&o, &set, &[], ExprEnv::default()).unwrap();
        assert_eq!(got.outcomes[0].verdict, Verdict::Fail);
        assert_eq!(spans(&got.outcomes[0]), [(30.0, 120.0)]);
    }
    assert_eq!(std::fs::read_dir(store.root().join("checks-results")).unwrap().count(), 1);
}
