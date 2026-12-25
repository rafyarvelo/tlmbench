//! Checks on slow recordings, and on channels with a value in few rows: a stretch of bad values is one violation however
//! far apart they are, so a grace doesn't let it pass; missing data isn't bridged, and faster recordings keep the
//! results they had. And checks on recordings with long gaps: the gap doesn't make a bad value count for longer, so one
//! that a grace lets pass still passes. Each case runs whole, swept and live, and the three agree.

use std::cell::{Cell, OnceCell};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use tlmbench_core::gaps::GapIndex;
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
    step: OnceCell<f64>,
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
    /// As a recording's own: from its gap index.
    fn step(&self) -> Option<f64> {
        Some(*self.step.get_or_init(|| {
            let ns: Vec<i64> = self.t.iter().map(|t| (t * 1e9).round() as i64).collect();
            let gaps = GapIndex::build(ns.as_slice());
            gaps.step_without_gaps(ns.len(), ns[ns.len() - 1] - ns[0]).unwrap_or(1.0 / self.hz().unwrap())
        }))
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
    Rec { n: Cell::new(t.len()), t, ch, rate: Cell::new(None), step: OnceCell::new() }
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
    /// A recording of `n` samples about `dt` apart with stretches of bad, good and missing values, a When and, unless its
    /// times are even, holes of up to `hole` samples. `lost`: how often a value is missing.
    fn rec(&mut self, n: usize, dt: f64, even: bool, hole: f64, lost: f64) -> Rec {
        let (mut t, mut at) = (Vec::new(), if even { -dt } else { 0.0 });
        let (mut temp, mut on, mut top) = (Vec::new(), Vec::new(), Vec::new());
        let (mut kind, mut armed) = (0.0, 1.0);
        for _ in 0..n {
            at += if even {
                dt
            } else if self.next() < 0.02 {
                dt * hole * self.next()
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
            temp.push(if self.next() < lost {
                NAN
            } else if kind < 0.5 {
                81.0 + 10.0 * self.next()
            } else {
                60.0
            });
            on.push(armed);
            top.push(if self.next() < 0.05 { NAN } else { 80.0 });
        }
        Rec {
            n: Cell::new(n),
            rate: Cell::new(None),
            step: OnceCell::new(),
            t,
            ch: HashMap::from([("temp", temp), ("on", on), ("top", top)]),
        }
    }
}

#[test]
fn whole_swept_and_live_runs_agree_on_any_data() {
    let mut lots = Lots(7);
    for dt in [0.01, 0.2, 0.22, 0.3, 1.0, 17.0] {
        for i in 0..10 {
            let mut r = lots.rec(400, dt, i % 2 == 0, if i % 4 == 1 { 20.0 } else { 5000.0 }, 0.1);
            // a recording that changes its rate, now and then
            if i > 5 {
                let (mut at, mut slower) = (0.0, 1.0);
                for t in &mut r.t {
                    if lots.next() < 0.02 {
                        slower = [1.0, 10.0, 100.0][(lots.next() * 3.0) as usize];
                    }
                    at += dt * slower;
                    *t = at;
                }
            }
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

/// The rule as it was up to 1.0.1: bad values within 0.25 s of one another are one violation, whatever the rate, and
/// each counts for the mean spacing.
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
    // (where a stretch loses so many that fewer than four a second are left, it is slow there: none are lost near five)
    let mut lots = Lots(11);
    for dt in [0.0005, 0.01, 0.05, 0.1, 0.15, 0.19] {
        for _ in 0..20 {
            let r = lots.rec(1000, dt, false, 8.0, if dt < 0.15 { 0.04 } else { 0.0 });
            for grace in [0.0, 2.5 * dt, 10.0 * dt] {
                let o = run_check(&r, &check("temp < 80", grace), 0, &[]);
                assert_eq!((o.count, o.secs), before(&r, 80.0, grace), "{dt} s, grace {grace}");
            }
        }
    }
}

/// Times from `parts` one after another: how many samples, and how far apart.
fn paced(parts: &[(usize, f64)]) -> Vec<f64> {
    let mut t = vec![0.0];
    for &(n, d) in parts {
        let from = t[t.len() - 1];
        t.extend((1..=n).map(|i| from + i as f64 * d));
    }
    t
}

#[test]
fn a_recording_that_changes_its_rate_is_judged_where_the_bad_values_are() {
    // ten seconds at 100 values a second, before, after and in the middle of values once a second: over the limit for
    // five minutes of the slow part
    let slow = (600, 1.0);
    let fast = (1000, 0.01);
    for (parts, from) in [
        (&[fast, slow][..], 100.0),
        (&[slow, fast], 100.0),
        (&[slow, fast, slow], 100.0),
        (&[slow, fast, slow], 700.0),
        (&[fast, slow, fast], 9.995),
        (&[fast, slow, fast], 309.995),
        // in a slow recording, a part that is slower still
        (&[(2000, 0.3), (600, 1.0)], 700.0),
        (&[(2000, 1.0), (100, 20.0)], 2100.0),
    ] {
        let t = paced(parts);
        let bad: Vec<f64> = t.iter().copied().filter(|t| (from..from + 300.0).contains(t)).collect();
        let (a, b) = (bad[0], bad[bad.len() - 1]);
        let r = rec(t, &[("temp", &|t| if t >= a && t <= b { 90.0 } else { 20.0 })]);
        for grace in [0.0, 1.0, 5.0, 200.0] {
            let o = run(&r, &check("temp < 80", grace));
            assert_eq!((o.verdict, o.count), (Verdict::Fail, 1), "{parts:?} from {from}, grace {grace}: {o:?}");
            assert!(spans(&o)[0].0 == a && (b..=b + 20.0 + 1e-6).contains(&spans(&o)[0].1), "{o:?}");
        }
        let rule = Check { kind: Kind::Rule, ..check("temp > 80", 5.0) };
        assert_eq!(run(&r, &rule).count, 1, "{parts:?}");
        assert_eq!(run(&r, &check("temp < 80", 330.0)).verdict, Verdict::Pass, "{parts:?}");
    }
}

#[test]
fn one_bad_value_lasts_as_long_as_the_values_around_it_are_apart() {
    for parts in [&[(1000, 0.01), (600, 1.0), (1000, 0.01)][..], &[(1000, 0.01), (30, 1.0), (1000, 0.01)]] {
        let t = paced(parts);
        // the middle of each part, and the first and last slow value
        let (n, m) = (t.len(), parts[1].0);
        for (i, secs) in [(500, 0.01), (1001, 1.0), (1000 + m / 2, 1.0), (1000 + m, 1.0), (n - 500, 0.01)] {
            let at = t[i];
            let r = rec(t.clone(), &[("temp", &|t| if t == at { 90.0 } else { 20.0 })]);
            let o = run(&r, &check("temp < 80", 0.0));
            assert!(o.count == 1 && (secs..secs * 1.5).contains(&(o.secs + 1e-9)), "{parts:?}, sample {i}: {o:?}");
        }
    }
}

#[test]
fn a_gap_parts_violations_at_any_rate() {
    // two bad values with a gap between them, and a gap or two more beside them, stay two
    for dt in [0.01f64, 0.1, 1.0] {
        for gaps in [&[20][..], &[20, 21], &[19, 20, 40], &[20, 25, 30]] {
            let steps = (0..60).map(|i| if gaps.contains(&i) { 30.0 * dt.max(0.2) } else { dt });
            let t: Vec<f64> = steps.scan(0.0, |t, d| Some(std::mem::replace(t, *t + d))).collect();
            let (a, b) = (t[20], t[21]);
            let r = rec(t, &[("temp", &|t| if t == a || t == b { 90.0 } else { 20.0 })]);
            assert_eq!(run(&r, &check("temp < 80", 0.0)).count, 2, "{dt} s, gaps {gaps:?}");
            assert_eq!(run(&r, &check("temp < 80", 5.0 * dt)).verdict, Verdict::Pass, "{dt} s, gaps {gaps:?}");
        }
    }
}

/// The rule written again, the slow way: how far apart the values are around the last value of a run is the median of
/// the four spacings before it and the four after it.
#[test]
fn the_spacing_around_a_run_is_the_one_its_neighbours_have() {
    let mut lots = Lots(23);
    let mut slow = 0;
    for i in 0..60 {
        let mut t = vec![0.0];
        let mut d = 0.01;
        while t.len() < 300 {
            if lots.next() < 0.03 {
                d = [0.01, 0.1, 0.3, 1.0, 20.0][(lots.next() * 5.0) as usize];
            }
            t.push(t[t.len() - 1] + if lots.next() < 0.02 { 30.0 * d } else { d * (0.9 + 0.2 * lots.next()) });
        }
        // a bad value here and there, none beside another
        let bad: Vec<usize> = (0..300).filter(|k| k % 7 == i % 7).collect();
        let r = rec(t.clone(), &[("temp", &|x| if bad.iter().any(|&k| t[k] == x) { 90.0 } else { 20.0 })]);
        let o = run(&r, &check("temp < 80", 0.0));
        let gap = |k: usize| t[k + 1] - t[k];
        let mut all: Vec<f64> = (0..299).map(gap).collect();
        all.sort_unstable_by(f64::total_cmp);
        let base = Some(all[all.len() / 2]).filter(|u| *u > 0.21).or(r.step()).unwrap();
        // the first and last bad value of each run
        let mut want: Vec<(usize, usize)> = Vec::new();
        for &k in &bad {
            match want.last_mut() {
                Some(w) if t[k] - t[w.1] <= 0.25 => w.1 = k,
                _ => want.push((k, k)),
            }
        }
        assert_eq!(o.count, want.len());
        for (s, &(a, b)) in spans(&o).iter().zip(&want) {
            let mut near_by: Vec<f64> = (b.saturating_sub(4)..(b + 4).min(299)).map(gap).collect();
            near_by.sort_unstable_by(f64::total_cmp);
            let m = near_by[near_by.len() / 2];
            let own = (m > 0.25 && m > 2.5 * base) || 2.5 * m < base;
            let one = if own { m } else { base };
            assert!(near(s.0, t[a]) && (s.1 - t[b] - one).abs() < 0.05 * one, "{s:?}: {} and {one}", t[b]);
            slow += usize::from(own);
        }
    }
    assert!(slow > 100, "{slow} runs where the rate had changed");
}

/// 100 samples a second for ten seconds, an hour with nothing, and ten seconds more.
fn holed() -> Vec<f64> {
    even(100.0, 10.0).into_iter().chain((0..1000).map(|i| 3610.0 + i as f64 / 100.0)).collect()
}

/// Whether `t` is one of `at`.
fn one_of(at: &[f64], t: f64) -> bool {
    at.iter().any(|&a| near(a, t))
}

#[test]
fn a_long_gap_does_not_make_a_bad_value_count_for_longer() {
    // well before the gap, the last before it, the first after it, well after it, and on both sides at once
    for at in [&[5.0][..], &[9.99], &[3610.0], &[3615.0], &[9.99, 3610.0]] {
        let r = rec(holed(), &[("temp", &|t| if one_of(at, t) { 90.0 } else { 20.0 })]);
        let k = |grace| check("temp < 80", grace);
        assert_eq!(run(&r, &k(0.2)).verdict, Verdict::Pass, "bad at {at:?}");
        let o = run(&r, &k(0.0));
        assert_eq!((o.verdict, o.count), (Verdict::Fail, at.len()), "bad at {at:?}");
        assert!(near(o.secs, 0.01 * at.len() as f64), "bad at {at:?}: {o:?}");
        let ends: Vec<_> = at.iter().map(|&a| (a, a + 0.01)).collect();
        assert!(spans(&o).iter().zip(&ends).all(|(a, b)| near(a.0, b.0) && near(a.1, b.1)), "{o:?}");
        assert!(near(o.scope_secs.unwrap(), 20.0), "{o:?}");
        // a rule lets it pass and marks it alike
        let rule = |grace| Check { kind: Kind::Rule, ..check("temp > 80", grace) };
        assert_eq!((run(&r, &rule(0.2)).count, run(&r, &rule(0.0)).count), (0, at.len()));
        // so does a check on what is missing
        let lost = rec(holed(), &[("temp", &|t| if one_of(at, t) { NAN } else { 20.0 })]);
        let k = |grace| Check { missing: Missing::Fail, ..check("temp < 80", grace) };
        assert_eq!((run(&lost, &k(0.2)).verdict, run(&lost, &k(0.0)).count), (Verdict::Pass, at.len()));
    }
}

#[test]
fn a_stretch_beside_a_long_gap_still_fails_with_its_own_length() {
    for (a, b) in [(2.0, 2.3), (9.7, 10.0), (3610.0, 3610.3)] {
        let r = rec(holed(), &[("temp", &|t| if t > a - 1e-6 && t < b - 1e-6 { 90.0 } else { 20.0 })]);
        let o = run(&r, &check("temp < 80", 0.2));
        assert_eq!((o.verdict, o.count), (Verdict::Fail, 1), "{a} to {b}");
        assert!(near(o.secs, 0.3) && near(spans(&o)[0].1, b), "{o:?}");
        assert_eq!(run(&r, &check("temp < 80", 0.31)).verdict, Verdict::Pass, "{a} to {b}");
    }
}

#[test]
fn a_long_gap_does_not_widen_a_when() {
    // on for a second at each end of the gap; bad only just outside it
    let on = |t: f64| f64::from((9.0 - 1e-6..11.0).contains(&t) || (3612.0 - 1e-6..3613.0 - 1e-6).contains(&t));
    let r = rec(holed(), &[("on", &on), ("temp", &|t| if one_of(&[8.9, 3611.9, 3613.1], t) { 90.0 } else { 20.0 })]);
    let k = Check { when: Some("on > 0".into()), ..check("temp < 80", 0.0) };
    let o = run(&r, &k);
    assert_eq!(o.verdict, Verdict::Pass, "{o:?}");
    assert!(near(o.scope_secs.unwrap(), 2.0), "{o:?}");
    // its settle time leaves out what it says
    let r = rec(holed(), &[("on", &on), ("temp", &|t| if one_of(&[9.2, 9.8], t) { 90.0 } else { 20.0 })]);
    let o = run(&r, &Check { settle: 0.5, ..k });
    assert_eq!(o.count, 1);
    assert!(near(spans(&o)[0].0, 9.8) && near(o.scope_secs.unwrap(), 1.0), "{o:?}");
}

#[test]
fn a_when_never_reaches_past_the_rows_beside_it() {
    // ten seconds at 100 values a second, then 400 at one a second: the mean spacing is 0.29 s
    let t = paced(&[(1000, 0.01), (400, 1.0)]);
    let within = |t: f64, (a, b): (f64, f64)| t > a - 1e-6 && t < b + 1e-6;
    let on = |t: f64| f64::from(within(t, (3.0, 5.0)));
    let one = |bad: f64, settle| {
        let r = rec(t.clone(), &[("on", &on), ("temp", &|t| if near(t, bad) { 90.0 } else { 20.0 })]);
        run(&r, &Check { when: Some("on > 0".into()), settle, ..check("temp < 80", 0.0) })
    };
    for (bad, settle, verdict) in [
        // just outside it on both sides, and its own first and last rows
        (5.1, 0.0, Verdict::Pass),
        (5.01, 0.0, Verdict::Pass),
        (2.99, 0.0, Verdict::Pass),
        (2.9, 0.0, Verdict::Pass),
        (3.0, 0.0, Verdict::Fail),
        (5.0, 0.0, Verdict::Fail),
        // half a second to settle: the row half a second in counts, the one before it doesn't
        (3.49, 0.5, Verdict::Pass),
        (3.4, 0.5, Verdict::Pass),
        (3.5, 0.5, Verdict::Fail),
        (5.01, 0.5, Verdict::Pass),
    ] {
        let o = one(bad, settle);
        assert_eq!(o.verdict, verdict, "bad at {bad}, settle {settle}: {o:?}");
        assert!((o.scope_secs.unwrap() - (2.01 - settle)).abs() < 1e-6, "{o:?}");
    }
    // it never settles: no value is in it, however long the mean spacing
    let o = one(4.99, 2.1);
    assert_eq!((o.verdict, o.message.as_str()), (Verdict::Na, "its When never held"));
    // it starts and ends where the rate changes
    for (a, b) in [(8.0, 10.0), (10.0, 20.0), (9.0, 15.0)] {
        for bad in [a, b, a - 0.01, b + if b < 10.0 { 0.01 } else { 1.0 }] {
            let on = move |t: f64| f64::from(within(t, (a, b)));
            let r = rec(t.clone(), &[("on", &on), ("temp", &|t| if near(t, bad) { 90.0 } else { 20.0 })]);
            let o = run(&r, &Check { when: Some("on > 0".into()), ..check("temp < 80", 0.0) });
            let want = if within(bad, (a, b)) { Verdict::Fail } else { Verdict::Pass };
            assert_eq!(o.verdict, want, "on from {a} to {b}, bad at {bad}");
        }
    }
    // settled where the recording slows down: a row the settle time leaves out stays out
    let on = |t: f64| f64::from(t > 9.0 - 1e-6);
    let r = rec(t.clone(), &[("on", &on), ("temp", &|t| if near(t, 9.95) { 90.0 } else { 20.0 })]);
    let k = Check { when: Some("on > 0".into()), settle: 1.05, ..check("temp < 80", 0.0) };
    assert_eq!(run(&r, &k).verdict, Verdict::Pass);
    let o = run(&r, &Check { expect: "temp < 0".into(), ..k });
    assert!(spans(&o)[0].0 == 11.0, "{o:?}");
}

/// Where no row is closer than half a sample, a When's scope is what it was up to 1.0.1, to the last digit.
#[test]
fn a_when_at_a_steady_rate_keeps_its_scope() {
    let mut lots = Lots(31);
    for (dt, even) in [(0.01, true), (0.1, false), (1.0, true), (3.0, false)] {
        for settle in [0.0, 0.4 * dt, dt, 2.3 * dt, 7.0 * dt] {
            let r = lots.rec(500, dt, even, 3.0, 0.1);
            // (times that wander come closer than a sample, never than half of one)
            if r.t.windows(2).any(|w| w[1] - w[0] <= r.step().unwrap() / 2.0) {
                continue;
            }
            let half = r.step().unwrap() / 2.0;
            let mut secs = 0.0;
            let on = &r.ch["on"];
            let mut i = 0;
            while i < on.len() {
                let j = i + on[i..].iter().take_while(|v| **v == on[i]).count();
                let (x, y) = (r.t[i] + settle - half, r.t[j - 1] + half);
                if on[i] > 0.0 && y > x {
                    secs += y - x;
                }
                i = j;
            }
            let o = run(&r, &Check { when: Some("on > 0".into()), settle, ..check("temp < 80", 0.0) });
            assert_eq!(o.scope_secs, Some(secs).filter(|s| *s > 0.0), "{dt} s, settle {settle}");
        }
    }
}

#[test]
fn uneven_times_count_for_their_mean_with_the_long_gaps_left_out() {
    let steps = |of: &dyn Fn(usize) -> f64| -> Vec<f64> {
        (0..4000).scan(0.0, |t, i| Some(std::mem::replace(t, *t + of(i)))).collect()
    };
    let secs = |t: Vec<f64>| {
        let bad = t[1234];
        let r = rec(t, &[("temp", &|t| if t == bad { 90.0 } else { 20.0 })]);
        let o = run(&r, &check("temp < 80", 0.0));
        assert_eq!(o.count, 1);
        (o.secs, 1.0 / r.hz().unwrap())
    };
    let wander = |i: usize| 0.01 + 0.004 * (i as f64 * 1.7).sin();
    // times that wander, that alternate, and with short holes: the mean, to the last digit
    for of in [&wander as &dyn Fn(usize) -> f64, &|i| [0.002, 0.03][i % 2], &|i| if i % 20 == 0 { 0.08 } else { 0.01 }]
    {
        let (got, mean) = secs(steps(of));
        assert_eq!(got, mean);
    }
    // the same with one gap of an hour, and with many of half a second
    let (got, mean) = secs(steps(&|i| if i == 3000 { 3600.0 } else { wander(i) }));
    assert!((got - 0.01).abs() < 1e-5 && mean > 0.9, "{got} {mean}");
    let (got, mean) = secs(steps(&|i| if i % 50 == 0 { 0.5 } else { wander(i) }));
    assert!((got - 0.01).abs() < 1e-4 && mean > 0.019, "{got} {mean}");
}

#[test]
fn a_file_with_a_long_gap_gives_the_same_result_before_and_after_it_is_indexed() {
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("hole.csv");
    let row = |t: f64| format!("{t:.2},{}\n", if near(t, 5.0) { 90 } else { 20 });
    std::fs::write(&csv, "time,temp\n".to_string() + &holed().into_iter().map(row).collect::<String>()).unwrap();
    let store = Store::new(Some(&dir.path().join("cache")));
    let set = |grace| CheckSet { name: "S".into(), checks: vec![check("temp < 80", grace)], ..CheckSet::default() };
    let o = store.open(&csv, None).unwrap();
    let all = |o: &tlmbench_store::Opened| {
        let one = store.check_one(o, &set(0.0).checks[0], &[]);
        let live = store.run_checks_live(o, &set(0.0), &[], &mut LiveSet::default());
        assert_eq!(live.outcomes, std::slice::from_ref(&one));
        assert_eq!(store.check_one(o, &set(0.2).checks[0], &[]).verdict, Verdict::Pass);
        one
    };
    let first = all(&o);
    assert!(first.count == 1 && near(first.secs, 0.01), "{first:?}");
    assert_eq!(store.run_checks(&o, &set(0.2), &[]).unwrap().outcomes[0].verdict, Verdict::Pass);
    assert_eq!(store.run_checks(&o, &set(0.0), &[]).unwrap().outcomes, std::slice::from_ref(&first));
    assert!(o.median_interval_ns().is_none(), "not indexed yet");
    o.build(&mut |_, _| {}).unwrap();
    assert_eq!(o.median_interval_ns(), Some(10_000_000));
    assert_eq!(all(&o), first);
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

/// Each change to what a check finds has a mark of its own, so an answer kept under an older one is never shown.
#[test]
fn results_kept_by_earlier_builds_are_worked_out_again() {
    let dir = tempfile::tempdir().unwrap();
    let csv = dir.path().join("rate.csv");
    // once a second, over the limit all along
    std::fs::write(&csv, "time,temp\n".to_string() + &(0..100).map(|i| format!("{i},90\n")).collect::<String>())
        .unwrap();
    let store = Store::new(Some(&dir.path().join("cache")));
    let o = store.open(&csv, None).unwrap();
    let set = CheckSet { name: "S".into(), checks: vec![check("temp < 80", 5.0)], ..CheckSet::default() };
    let kept = |mark: &str| {
        let mut h = blake3::Hasher::new();
        h.update(o.fingerprint().as_bytes());
        h.update(&o.recording().layout_id());
        h.update(set.version().as_bytes());
        h.update(mark.as_bytes());
        store.root().join("checks-results").join(format!("{}.json", &h.finalize().to_hex()[..32]))
    };
    let right = store.run_checks(&o, &set, &[]).unwrap();
    assert_eq!(right.outcomes[0].verdict, Verdict::Fail);
    let now = kept("results v7");
    assert!(now.exists(), "the mark changed: name the new one here, and add this one to the older ones below");
    // the wrong answer an earlier build kept
    let mut wrong = right.clone();
    wrong.outcomes[0].verdict = Verdict::Pass;
    let wrong_text = serde_json::to_string(&wrong).unwrap();
    std::fs::remove_file(&now).unwrap();
    for mark in ["results v1", "results v2", "results v3", "results v4", "results v5", "results v6"] {
        std::fs::write(kept(mark), &wrong_text).unwrap();
    }
    assert_eq!(store.run_checks(&o, &set, &[]).unwrap(), right);
    // and one kept under today's mark is read, not worked out
    std::fs::write(&now, &wrong_text).unwrap();
    assert_eq!(store.run_checks(&o, &set, &[]).unwrap(), wrong);
}
