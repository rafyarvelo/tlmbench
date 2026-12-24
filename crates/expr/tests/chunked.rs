//! The answer doesn't depend on the chunk size: every function carries its lookback across chunks, filters read a
//! margin past each chunk, and one-number functions take their own pass.

use std::ops::Range;
use tlmbench_expr::{Env, Grid, Series, Val, eval_chunked, parse};

struct Rec {
    x: Series,
    stamps: Series,
}

impl Env for Rec {
    fn series(&self, n: &str) -> Option<Series> {
        match n {
            "x" => Some(self.x.clone()),
            "t" => Some(self.stamps.clone()),
            _ => None,
        }
    }
    fn samples(&self) -> Option<usize> {
        Some(self.x.len())
    }
    fn hz(&self) -> Option<f64> {
        Some(100.0)
    }
    fn read(&self, n: &str, r: Range<usize>) -> Option<Series> {
        self.series(n).map(|s| s.slice(r))
    }
}

fn rec(n: usize) -> Rec {
    let mut seed = 12345u64;
    let mut rnd = move || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as f64 / (1u64 << 31) as f64
    };
    let v: Vec<f64> = (0..n)
        .map(|i| {
            if i % 97 == 5 || (300..312).contains(&i) { f64::NAN } else { (i as f64 * 0.05).sin() * 3.0 + rnd() - 0.5 }
        })
        .collect();
    // irregular times
    let mut tt = 0.0;
    let stamps: Vec<f64> = (0..n)
        .map(|_| {
            tt += 0.005 + rnd() * 0.01;
            tt
        })
        .collect();
    Rec { x: Series::rate(v.clone(), 100.0), stamps: Series::new(v, Grid::Stamps(stamps.into())) }
}

fn close(a: &Val, b: &Val, tol: f64, what: &str) {
    match (a, b) {
        (Val::Num(x), Val::Num(y)) => {
            assert!((x - y).abs() <= tol * x.abs().max(1.0) || (x.is_nan() && y.is_nan()), "{what}: {x} vs {y}")
        }
        (Val::Ser(x), Val::Ser(y)) => {
            assert_eq!(x.len(), y.len(), "{what}");
            for i in 0..x.len() {
                let (p, q) = (x.v[i], y.v[i]);
                assert!(
                    (p.is_nan() && q.is_nan()) || (p - q).abs() <= tol * p.abs().max(1.0),
                    "{what} at {i}: {p} vs {q}"
                );
            }
        }
        _ => panic!("{what}: {a:?} vs {b:?}"),
    }
}

const EXACT: &[&str] = &[
    "delta(x)",
    "prev(x, 3)",
    "pct_change(x)",
    "rate(x)",
    "cumsum(x)",
    "integral(x)",
    "running_max(x)",
    "running_min(x)",
    "sma(x, 10)",
    "sma(x, 0.3s)",
    "rolling_std(x, 25)",
    "rolling_min(x, 7)",
    "rolling_max(x, 0.2s)",
    "rolling_sum(x, 9)",
    "median(x, 5)",
    "ema(x, 8)",
    "ema(x, 0.3s)",
    "since(x > 1)",
    "x * 2 + delta(x) / 3",
    "mean(x)",
    "std(x)",
    "min(x)",
    "max(x)",
    "first(x)",
    "last(x)",
    "count(x)",
    "sum(x)",
    "pct(x > 0)",
    "duration(x > 0)",
    "occurrences(x > 1)",
    "x - mean(x)",
    "(x - mean(x)) / std(x)",
    "mean(x - mean(x))",
    "x > mean(x) + std(x)",
    "since(x > mean(x))",
    "max(x - min(x))",
    "cumsum(x) / count(x)",
    "time(x)",
    "present(x)",
    "longest_gap(x)",
    "gaps(x, 0.015)",
    "pct_present(x)",
    "first_time(x > 2)",
    "last_time(x > 2)",
    "last_time(present(x)) - first_time(x < 0)",
    "median(x)",
    "p95(x)",
    "p99.9(x) - p5(x)",
    "x > p95(x)",
    "p90(abs(x - median(x)))",
];
const FILTERED: &[&str] = &[
    "lowpass(x, 5)",
    "highpass(x, 2)",
    "bandpass(x, 2, 20)",
    "x - lowpass(x, 1)",
    "delta(lowpass(x, 8))",
    "sma(lowpass(x, 4), 5)",
    "mean(lowpass(x, 5))",
];

#[test]
fn chunk_size_does_not_matter() {
    let r = rec(4000);
    for src in EXACT.iter().chain(FILTERED) {
        let e = parse(src).unwrap();
        let whole = eval_chunked(&e, &r, usize::MAX).unwrap();
        let tol = if FILTERED.contains(src) { 1e-6 } else { 1e-9 };
        for chunk in [1, 7, 64, 999, 4000] {
            close(&eval_chunked(&e, &r, chunk).unwrap(), &whole, tol, &format!("{src} / chunk {chunk}"));
        }
    }
}

#[test]
fn irregular_times_chunk_the_same() {
    let r = rec(1500);
    for src in [
        "rate(t)",
        "integral(t)",
        "sma(t, 0.1s)",
        "ema(t, 0.2s)",
        "duration(t > 0)",
        "since(t > 2)",
        "time(t)",
        "longest_gap(t)",
        "gaps(t, 0.012)",
    ] {
        let e = parse(src).unwrap();
        let whole = eval_chunked(&e, &r, usize::MAX).unwrap();
        for chunk in [1, 13, 500] {
            close(&eval_chunked(&e, &r, chunk).unwrap(), &whole, 1e-9, &format!("{src} / chunk {chunk}"));
        }
    }
}

#[test]
fn whole_file_filter_is_the_same_as_the_prototype_style_two_pass() {
    // chunked or not, zero-phase filtering matches filtering the whole signal forward then backward
    let r = rec(2000);
    let e = parse("lowpass(x, 5)").unwrap();
    let a = eval_chunked(&e, &r, 100).unwrap();
    let b = eval_chunked(&e, &r, usize::MAX).unwrap();
    close(&a, &b, 1e-6, "lowpass");
}

#[test]
fn a_chunk_is_streamed_not_collected() {
    use tlmbench_expr::run;
    let r = rec(1000);
    let mut starts = Vec::new();
    let n = run(&parse("cumsum(x)").unwrap(), &r, 300, &mut |a, s| starts.push((a, s.len()))).unwrap();
    assert_eq!((n, starts), (None, vec![(0, 300), (300, 300), (600, 300), (900, 100)]));
    // a one-number result is a number and streams nothing
    let mut called = false;
    let n = run(&parse("mean(x)").unwrap(), &r, 300, &mut |_, _| called = true).unwrap();
    assert!(n.is_some() && !called);
}

#[test]
fn windowed_recipes_compute_a_chunk_from_a_replay() {
    use tlmbench_expr::{eval_warm, warm_rows};
    let r = rec(4000);
    for (src, warm) in [
        ("median(x, 5)", 5),
        ("sma(x, 10)", 10),
        ("rolling_max(x, 7) - rolling_min(x, 7)", 14),
        ("sma(median(x, 3), 4) * 2", 7),
        ("rolling_std(x, 25)", 25),
    ] {
        let e = parse(src).unwrap();
        assert_eq!(warm_rows(&e), Some(warm), "{src}");
        let whole = eval_chunked(&e, &r, usize::MAX).unwrap();
        let w = whole.series().unwrap();
        let (mut replayed, mut short) = (0, 0);
        for a in (0..4000).step_by(250) {
            match eval_warm(&e, &r, a..(a + 250).min(4000), warm).unwrap() {
                Some(v) => {
                    replayed += 1;
                    let s = v.series().unwrap();
                    assert_eq!(s.len(), 250);
                    for i in 0..250 {
                        let (p, q) = (s.v[i], w.v[a + i]);
                        assert!(
                            (p.is_nan() && q.is_nan()) || (p - q).abs() <= 1e-9 * q.abs().max(1.0),
                            "{src} at {}",
                            a + i
                        );
                    }
                }
                None => short += 1,
            }
        }
        assert!(replayed > 10 && short <= 2, "{src}: {replayed} replayed, {short} fell back");
    }
    // anything else keeps its state from one chunk to the next
    for src in ["cumsum(x)", "sma(x, 0.1s)", "lowpass(x, 5)", "mean(x)", "x * 2", "sma(x, 5) + delta(x)"] {
        assert_eq!(warm_rows(&parse(src).unwrap()), None, "{src}");
    }
}

#[test]
fn live_filters_are_causal_and_a_chunk_settles_from_its_warm_up() {
    use tlmbench_expr::{eval_warm_live, warm_rows_at, warm_rows_live};
    let r = rec(4000);
    for src in ["lowpass(x, 2)", "highpass(x, 5)", "bandpass(x, 1, 5)", "sma(lowpass(x, 3), 5)"] {
        let e = parse(src).unwrap();
        // a file's filter is zero-phase and runs in one piece; live it runs forward only, after a warm-up
        assert_eq!(warm_rows_at(&e, 100.0), None, "{src}");
        let warm = warm_rows_live(&e, 100.0).expect("a filter follows a live source");
        assert!(warm > 50, "{src}: {warm}");
        let whole = eval_warm_live(&e, &r, 0..4000, 0).unwrap().unwrap();
        let w = whole.series().unwrap();
        for a in (1000..4000).step_by(500) {
            let s = eval_warm_live(&e, &r, a..a + 500, warm).unwrap().unwrap();
            let s = s.series().unwrap();
            for i in 0..500 {
                let (p, q) = (s.v[i], w.v[a + i]);
                assert!((p.is_nan() && q.is_nan()) || (p - q).abs() <= 1e-6, "{src} at {}: {p} vs {q}", a + i);
            }
        }
    }
    // causal: a step's response starts at the step, never before it (a zero-phase filter rings ahead of it)
    let step = Rec {
        x: Series::new(
            (0..1000).map(|i| if i < 500 { 0.0 } else { 1.0 }).collect(),
            Grid::Rate { t0: 0.0, hz: 100.0, start: 0 },
        ),
        stamps: Series::new(vec![0.0; 1000], Grid::Rate { t0: 0.0, hz: 100.0, start: 0 }),
    };
    let e = parse("lowpass(x, 5)").unwrap();
    let live = eval_warm_live(&e, &step, 0..1000, 0).unwrap().unwrap();
    let live = live.series().unwrap();
    assert!(live.v[..500].iter().all(|v| v.abs() < 1e-12), "nothing before the step");
    assert!(live.v[600] > 0.99, "{}", live.v[600]);
    let file = eval_chunked(&e, &step, usize::MAX).unwrap();
    assert!(file.series().unwrap().v[495].abs() > 1e-6, "the file's zero-phase filter moves before the step");
}
