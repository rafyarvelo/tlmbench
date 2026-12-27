//! Every function in the design's table against a hand-computed reference (and the prototype's `t_derived` values).

use std::collections::HashMap;
use tlmbench_expr::{Env, Grid, Series, Val, eval_chunked, eval_str, functions, parse};

const NAN: f64 = f64::NAN;

#[derive(Default)]
struct M {
    ch: HashMap<String, Series>,
    labels: HashMap<(String, String), f64>,
    limits: HashMap<(String, bool), (Option<f64>, Option<f64>)>,
}
impl M {
    fn with(mut self, n: &str, v: &[f64], hz: f64) -> Self {
        self.ch.insert(n.into(), Series::rate(v.to_vec(), hz));
        self
    }
}
impl Env for M {
    fn series(&self, n: &str) -> Option<Series> {
        self.ch.get(n).cloned()
    }
    fn label(&self, c: &str, t: &str) -> Option<f64> {
        self.labels.get(&(c.into(), t.into())).copied()
    }
    fn limits(&self, c: &str, alarm: bool) -> Option<(Option<f64>, Option<f64>)> {
        self.limits.get(&(c.into(), alarm)).copied()
    }
}

fn same(a: f64, b: f64) -> bool {
    (a.is_nan() && b.is_nan()) || (a - b).abs() < 1e-4
}
fn ser(src: &str, m: &M) -> Vec<f64> {
    match eval_str(src, m) {
        Ok(Val::Ser(s)) => s.v,
        other => panic!("{src}: {other:?}"),
    }
}
fn num(src: &str, m: &M) -> f64 {
    match eval_str(src, m) {
        Ok(v) => v.number().unwrap_or_else(|| panic!("{src}: not a number")),
        Err(e) => panic!("{src}: {e}"),
    }
}
fn is(src: &str, m: &M, want: &[f64]) {
    let got = ser(src, m);
    assert!(got.len() == want.len() && got.iter().zip(want).all(|(a, b)| same(*a, *b)), "{src}: {got:?} != {want:?}");
}
fn err(src: &str, m: &M) -> String {
    eval_str(src, m).unwrap_err().msg
}

fn x() -> M {
    M::default().with("x", &[10.0, 11.0, NAN, 12.1, 11.0], 1.0)
}

#[test]
fn prototype_values() {
    let m = x();
    is("delta(x)", &m, &[NAN, 1.0, NAN, 1.1, -1.1]);
    is("diff(x)", &m, &[NAN, 1.0, NAN, 1.1, -1.1]);
    is("pct_change(x) * 100", &m, &[NAN, 10.0, NAN, 10.0, -9.0909]);
    is("sma(x, 2)", &m, &[NAN, 10.5, NAN, 11.55, 11.55]);
    assert!(same(num("mean(x)", &m), 11.025));
    is("max(x, 11)", &m, &[11.0, 11.0, NAN, 12.1, 11.0]);
    is("\"Adj Close\" / 2", &M::default().with("Adj Close", &[4.0, 6.0], 1.0), &[2.0, 3.0]);
    is("x × 2 − 1", &M::default().with("x", &[1.0, 2.0], 1.0), &[1.0, 3.0]);
    is(
        "median(x, 3)",
        &M::default().with("x", &[1.0, 9.0, 2.0, 3.0, 100.0, 4.0], 1.0),
        &[NAN, NAN, 2.0, 3.0, 3.0, 4.0],
    );
    assert_eq!(err("x * (2 +", &m), "The expression ends too soon");
    assert_eq!(err("foo(x)", &m), "There's no function called foo");
}

#[test]
fn math_family() {
    let m = M::default().with("a", &[-4.0, 0.0, 9.0], 1.0).with("b", &[2.0, 3.0, 4.0], 1.0);
    is("abs(a)", &m, &[4.0, 0.0, 9.0]);
    is("sqrt(b * b)", &m, &[2.0, 3.0, 4.0]);
    is("ln(exp(b))", &m, &[2.0, 3.0, 4.0]);
    is("log(exp(b))", &m, &[2.0, 3.0, 4.0]);
    is("log10(100 * b)", &m, &[2.30103, 2.47712, 2.60206]);
    is("pow(b, 2)", &m, &[4.0, 9.0, 16.0]);
    is("b ^ 2 ^ 1", &m, &[4.0, 9.0, 16.0]);
    is("min(a, b)", &m, &[-4.0, 0.0, 4.0]);
    is("clamp(a, -1, 5)", &m, &[-1.0, 0.0, 5.0]);
    is("round(b / 3, 1)", &m, &[0.7, 1.0, 1.3]);
    is("floor(b / 3) + ceil(b / 3)", &m, &[1.0, 2.0, 3.0]);
    is("sign(a)", &m, &[-1.0, 0.0, 1.0]);
    is("deg(rad(b))", &m, &[2.0, 3.0, 4.0]);
    is("atan2(b, b) * 4 / pi", &m, &[1.0, 1.0, 1.0]);
    is("sin(0 * b) + cos(0 * b) + tan(0 * b)", &m, &[1.0, 1.0, 1.0]);
    is("asin(sin(b / 10)) + acos(cos(b / 10)) + atan(tan(b / 10))", &m, &[0.6, 0.9, 1.2]);
    is("if(a > 0, 1, -1)", &m, &[-1.0, -1.0, 1.0]);
    is("a % 3", &m, &[-1.0, 0.0, 0.0]);
    is("!(a > 0) && b < 4", &m, &[1.0, 1.0, 0.0]);
    is("a < 0 || b == 4", &m, &[1.0, 0.0, 1.0]);
    assert!(same(num("sqrt(16) + pi - pi", &m), 4.0));
    assert!(ser("sqrt(a)", &m)[0].is_nan());
}

#[test]
#[allow(clippy::approx_constant)]
fn sample_to_sample_and_rolling() {
    let m = M::default().with("v", &[1.0, 3.0, 2.0, 6.0], 2.0);
    is("prev(v)", &m, &[NAN, 1.0, 3.0, 2.0]);
    is("prev(v, 2)", &m, &[NAN, NAN, 1.0, 3.0]);
    is("rate(v)", &m, &[NAN, 4.0, -2.0, 8.0]);
    is("cumsum(v)", &m, &[1.0, 4.0, 6.0, 12.0]);
    is("integral(v)", &m, &[0.0, 1.0, 2.25, 4.25]);
    is("running_max(v)", &m, &[1.0, 3.0, 3.0, 6.0]);
    is("running_min(6 - v)", &m, &[5.0, 3.0, 3.0, 0.0]);
    is("rolling_mean(v, 2)", &m, &[NAN, 2.0, 2.5, 4.0]);
    is("rolling_sum(v, 2)", &m, &[NAN, 4.0, 5.0, 8.0]);
    is("rolling_min(v, 2)", &m, &[NAN, 1.0, 2.0, 2.0]);
    is("rolling_max(v, 2)", &m, &[NAN, 3.0, 3.0, 6.0]);
    is("rolling_std(v, 2)", &m, &[NAN, 1.41421, 0.70711, 2.82843]);
    // a time window: 1 s at 2 Hz holds samples within 1 s of each other (3 samples)
    is("rolling_sum(v, 1s)", &m, &[1.0, 4.0, 6.0, 11.0]);
    // ema over 3 samples: alpha 0.5
    is("ema(v, 3)", &m, &[1.0, 2.0, 2.0, 4.0]);
    // gaps are skipped: prev() of Monday is Friday
    let g = M::default().with("v", &[1.0, NAN, 4.0], 1.0);
    is("prev(v)", &g, &[NAN, NAN, 1.0]);
    is("integral(v)", &g, &[0.0, NAN, 5.0]);
    assert!(err("sma(v, 0.5)", &m).contains("the window is a number of samples"));
}

#[test]
fn one_number_family() {
    let m = M::default().with("v", &[1.0, 3.0, 2.0, 6.0], 2.0).with("c", &[0.0, 1.0, 1.0, 0.0, 1.0, NAN], 2.0);
    assert!(same(num("mean(v)", &m), 3.0));
    assert!(same(num("std(v)", &m), 2.16025));
    assert!(same(num("min(v)", &m), 1.0) && same(num("max(v)", &m), 6.0));
    assert!(same(num("first(v)", &m), 1.0) && same(num("last(v)", &m), 6.0));
    assert!(same(num("count(v)", &m), 4.0) && same(num("sum(v)", &m), 12.0));
    assert!(same(num("pct(c)", &m), 60.0));
    assert!(same(num("duration(c)", &m), 1.5));
    assert!(same(num("occurrences(c)", &m), 2.0));
    is("since(c)", &m, &[NAN, 0.0, 0.0, 0.5, 0.0, NAN]);
    assert!(same(num("mean(v) * 2", &m), 6.0));
    // a one-number result combines with a series as a flat line
    is("v - mean(v)", &m, &[-2.0, 0.0, -1.0, 3.0]);
}

#[test]
fn names_labels_limits() {
    let mut m = M::default().with("Adj Close", &[5.0], 1.0).with("state", &[0.0, 2.0, 2.0], 1.0).with(
        "t",
        &[10.0, 90.0, 50.0],
        1.0,
    );
    m.labels.insert(("state".into(), "flight".into()), 2.0);
    m.limits.insert(("t".into(), false), (None, Some(80.0)));
    is("\"Close|Adj Close\" + 1", &m, &[6.0]);
    is("state == 'flight'", &m, &[0.0, 1.0, 1.0]);
    is("'flight' != state", &m, &[1.0, 0.0, 0.0]);
    is("past_warn(t)", &m, &[0.0, 1.0, 0.0]);
    assert_eq!(err("state == 'nope'", &m), "state has no value called 'nope'");
    assert_eq!(err("past_alarm(t)", &m), "t has no alarm limits");
    assert_eq!(err("missing + 1", &m), "There's no channel called missing");
    assert_eq!(err("past_warn(t + 1)", &m), "past_warn() takes a channel, like past_warn(esc_temp_1)");
    assert_eq!(err("sma(3)", &m), "sma() needs a channel, not a number");
    assert_eq!(err("pow(1)", &m), "pow() takes 2 arguments");
}

#[test]
fn mixed_rates_hold_or_interpolate() {
    let m = M::default().with("slow", &[0.0, 10.0], 1.0).with("fast", &[0.0; 10], 10.0);
    // held: 0 for the first second, then 10
    let held = ser("slow + fast", &m);
    assert_eq!((held.len(), held[5], held[9]), (10, 0.0, 0.0));
    let lin = ser("interp(slow) + fast", &m);
    assert!(same(lin[5], 5.0) && same(lin[0], 0.0));
    // past the last slow sample interpolation has nothing to say; holding does
    let m = M::default().with("slow", &[0.0, 10.0], 1.0).with("fast", &[0.0; 21], 10.0);
    assert_eq!(ser("slow + fast", &m)[15], 10.0);
    assert!(ser("interp(slow) + fast", &m)[15].is_nan());
}

#[test]
fn filters() {
    let n = 400;
    let sig = |f1: f64, f2: f64| -> Vec<f64> {
        (0..n)
            .map(|i| {
                (2.0 * std::f64::consts::PI * f1 * i as f64 / 100.0).sin()
                    + (2.0 * std::f64::consts::PI * f2 * i as f64 / 100.0).sin()
            })
            .collect()
    };
    let m = M::default().with("x", &sig(1.0, 30.0), 100.0);
    let amp = |v: Vec<f64>| v[100..300].iter().fold(0.0f64, |a, b| a.max(b.abs()));
    let lo = amp(ser("lowpass(x, 5)", &m));
    let hi = amp(ser("highpass(x, 10)", &m));
    let bp = amp(ser("bandpass(x, 10, 40)", &m));
    assert!(lo > 0.8 && lo < 1.2, "{lo}");
    assert!(hi > 0.8 && hi < 1.2, "{hi}");
    assert!(bp > 0.7 && bp < 1.2, "{bp}");
    // zero phase: a slow sine passes the low-pass with no delay
    let slow = M::default().with("x", &sig(1.0, 1.0), 100.0);
    let out = ser("lowpass(x, 5)", &slow);
    let want = sig(1.0, 1.0);
    assert!((150..250).all(|i| (out[i] - want[i]).abs() < 0.1));
    assert!(err("lowpass(x, 80)", &m).contains("below half the sample rate"));
    assert!(err("lowpass(x, 0)", &m).contains("the cutoff is a frequency in Hz"));
    assert!(err("bandpass(x, 20, 10)", &m).contains("the second cutoff must be above the first"));
    is("movavg(x, 1)", &M::default().with("x", &[1.0, 2.0], 1.0), &[1.0, 2.0]);
}

#[test]
fn every_function_in_the_table_is_tested_here() {
    let src = include_str!("functions.rs");
    for (name, ..) in functions::TABLE {
        assert!(src.contains(&format!("{name}(")), "{name} has no test");
    }
}

/// One-number percentiles (owner, Dec 3): `median(x)` without a window and `pNN(x)` are of the whole channel, between two
/// samples in proportion; missing samples don't count.
#[test]
fn percentiles_of_a_whole_channel() {
    let m = M::default()
        .with("x", &[4.0, NAN, 1.0, 3.0, 2.0], 1.0)
        .with("y", &[1.0, 9.0, 2.0, 3.0, 100.0], 1.0)
        .with("none", &[NAN; 5], 1.0)
        .with("p95", &[7.0; 5], 1.0);
    let n = |e: &str| match eval_str(e, &m).unwrap() {
        Val::Num(x) => x,
        v => panic!("{e}: {v:?}"),
    };
    assert_eq!((n("median(x)"), n("p50(x)"), n("p0(x)"), n("p100(x)"), n("p25(x)")), (2.5, 2.5, 1.0, 4.0, 1.75));
    assert!((n("p95(x)") - 3.85).abs() < 1e-12 && (n("P99.9(x)") - 3.997).abs() < 1e-12, "{}", n("p99.9(x)"));
    assert!(n("p95(none)").is_nan() && n("median(none)").is_nan());
    assert_eq!((n("median(5)"), n("median(y > 2)")), (5.0, 1.0), "a number, and a condition's 0s and 1s");
    // inside other expressions, and one inside another: the middle distance from the median
    is("y - median(y)", &m, &[-2.0, 6.0, -1.0, 0.0, 97.0]);
    assert_eq!(n("median(abs(y - median(y)))"), 2.0);
    // with a window it is still the moving one, and a channel may be called p95
    is("median(y, 3)", &m, &[NAN, NAN, 2.0, 3.0, 3.0]);
    is("p95 + 1", &m, &[8.0; 5]);
    assert_eq!(err("p101(x)", &m), "There's no function called p101");
    assert_eq!(err("p95(x, 3)", &m), "p95() takes 1 argument");
}

/// More samples than a percentile holds: its pass runs twice, the other functions beside it aren't added twice, and
/// what waits for it (one function inside another) still gets its number.
#[test]
fn percentiles_of_more_samples_than_fit() {
    struct Long(usize);
    impl Long {
        fn at(i: usize) -> f64 {
            ((i as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 44) as f64
        }
    }
    impl Env for Long {
        fn series(&self, name: &str) -> Option<Series> {
            self.read(name, 0..self.0)
        }
        fn read(&self, name: &str, r: std::ops::Range<usize>) -> Option<Series> {
            let grid = Grid::Rate { hz: 1000.0, t0: 0.0, start: r.start };
            (name == "x").then(|| Series::new(r.map(Long::at).collect(), grid))
        }
        fn samples(&self) -> Option<usize> {
            Some(self.0)
        }
    }
    let env = Long(tlmbench_core::quantile::KEPT + 1001);
    let mut v: Vec<f64> = (0..env.0).map(Long::at).collect();
    v.sort_by(f64::total_cmp);
    let h = (v.len() - 1) as f64 * 0.95;
    let p95 = v[h as usize] + (v[h as usize + 1] - v[h as usize]) * h.fract();
    let n = |e: &str| match eval_chunked(&parse(e).unwrap(), &env, 1 << 20).unwrap() {
        Val::Num(x) => x,
        v => panic!("{e}: {v:?}"),
    };
    assert_eq!(n("p95(x) + count(x)"), p95 + env.0 as f64);
    let over = v.iter().filter(|x| **x > p95).count() as f64;
    assert_eq!(n("sum(x > p95(x))"), over);
}

/// Dropouts (owner, Dec 15): a sample's time in any format, whether it has a value, and the gaps between samples
/// that have one; a channel named `time` is still a channel.
#[test]
fn dropout_functions() {
    // 10 Hz with a missing stretch of 3 samples (0.4 s from the sample before it to the one after) and one more
    let m = M::default().with("x", &[1.0, 2.0, NAN, NAN, NAN, 3.0, 4.0, NAN, 5.0, 6.0], 10.0);
    is("time(x)", &m, &[0.0, 0.1, NAN, NAN, NAN, 0.5, 0.6, NAN, 0.8, 0.9]);
    is("present(x)", &m, &[1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 0.0, 1.0, 1.0]);
    assert!(same(num("longest_gap(x)", &m), 0.4));
    assert_eq!(num("gaps(x, 0.15)", &m), 2.0);
    assert_eq!(num("gaps(x, 0.3)", &m), 1.0);
    assert!(same(num("pct_present(x)", &m), 60.0));
    assert!(same(num("longest_gap(x)", &m), num("max(delta(time(x)))", &m)));
    // timestamps with a hole and no missing values: the hole is the gap
    let mut s = M::default();
    s.ch.insert(
        "y".into(),
        Series::new(vec![1.0; 5], tlmbench_expr::Grid::Stamps(vec![0.0, 0.01, 0.02, 0.5, 0.51].into())),
    );
    assert!(same(num("longest_gap(y)", &s), 0.48));
    assert_eq!(num("gaps(y, 0.05)", &s), 1.0);
    assert!(same(num("pct_present(y)", &s), 100.0));
    // `time` without parentheses is a channel
    let t = M::default().with("time", &[0.0, 0.1, 0.3], 10.0);
    assert!(same(num("max(delta(time))", &t), 0.2));
    assert!(err("gaps(x)", &m).contains("takes 2 arguments"), "{}", err("gaps(x)", &m));
}

/// The ends of a condition, or of a channel (owner, Dec 16): when it first and last held, in seconds from the start;
/// a gap when it never did.
#[test]
fn first_time_and_last_time() {
    let m = M::default().with("x", &[0.0, NAN, 3.0, 0.0, 5.0, 1.0, NAN, 0.0], 10.0);
    assert!(same(num("first_time(x > 2)", &m), 0.2));
    assert!(same(num("last_time(x > 2)", &m), 0.4));
    assert!(same(num("first_time(x)", &m), 0.2), "0 is false");
    assert!(same(num("last_time(x)", &m), 0.5));
    assert!(same(num("first_time(present(x))", &m), 0.0), "a channel's own ends: where it has a value");
    assert!(same(num("last_time(present(x))", &m), 0.7));
    assert!(num("first_time(x > 9)", &m).is_nan());
    assert!(same(num("last_time(x > 2) - first_time(x > 2)", &m), 0.2));
}

/// A change from 0 has no percentage: no value there, rather than an infinite one that would set a chart's scale.
#[test]
fn a_change_from_zero_has_no_percentage() {
    let m = M::default().with("x", &[0.0, 5.0, 10.0, 0.0, 0.0], 10.0);
    is("pct_change(x)", &m, &[NAN, NAN, 1.0, -1.0, NAN]);
    assert!(same(num("max(pct_change(x))", &m), 1.0));
}
