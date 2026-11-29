//! What the evaluator, parser, lexer and filters do at their edges: an environment that supplies only channels,
//! arguments that are numbers where a channel is needed, odd operands, and the windows and one-number functions
//! that tests of the whole functions table don't reach.

use std::collections::HashMap;

use tlmbench_expr::filters::{Biquad, Carry, forward, zero_phase};
use tlmbench_expr::{
    Env, Expr, ExprError, Grid, Series, Val, eval, eval_chunked, eval_range, eval_str, eval_warm, eval_warm_live,
    parse, warm_rows, warm_rows_at, warm_rows_live,
};

const NAN: f64 = f64::NAN;

/// Channels at one rate and nothing else: every other part of [`Env`] is the trait's own default.
struct Plain(HashMap<String, Series>);

impl Plain {
    fn new(channels: &[(&str, &[f64])], hz: f64) -> Self {
        Self(channels.iter().map(|(n, v)| (n.to_string(), Series::rate(v.to_vec(), hz))).collect())
    }
}

impl Env for Plain {
    fn series(&self, n: &str) -> Option<Series> {
        self.0.get(n).cloned()
    }
}

fn series(src: &str, env: &dyn Env) -> Vec<f64> {
    match eval_str(src, env) {
        Ok(Val::Ser(s)) => s.v,
        other => panic!("{src}: {other:?}"),
    }
}

fn error(src: &str, env: &dyn Env) -> ExprError {
    eval_str(src, env).unwrap_err()
}

fn same(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x.is_nan() && y.is_nan()) || (x - y).abs() < 1e-9)
}

fn is(src: &str, env: &dyn Env, want: &[f64]) {
    let got = series(src, env);
    assert!(same(&got, want), "{src}: {got:?} != {want:?}");
}

fn number(src: &str, env: &dyn Env) -> f64 {
    eval_str(src, env).unwrap().number().unwrap_or_else(|| panic!("{src}: not a number"))
}

fn x() -> Plain {
    Plain::new(&[("x", &[1.0, 9.0, 2.0, 3.0, 100.0, 4.0])], 1.0)
}

#[test]
fn an_environment_with_only_channels_has_no_labels_no_limits_and_one_chunk() {
    let env = x();
    assert_eq!((env.samples(), env.hz()), (None, None));
    assert!(env.grid(0..3).is_none());
    assert_eq!(env.label("x", "flight"), None);
    assert_eq!(env.limits("x", true), None);
    assert_eq!(env.read("x", 1..3).map(|s| s.v), Some(vec![9.0, 2.0]));
    assert!(env.read("nope", 0..1).is_none());
    assert_eq!(error("x == 'flight'", &env).msg, "x has no value called 'flight'");
    assert_eq!(error("'flight' != x", &env).msg, "x has no value called 'flight'");
    assert_eq!(error("past_warn(x)", &env).msg, "x has no warn limits");
    assert_eq!(error("past_alarm(x)", &env).msg, "x has no alarm limits");
}

#[test]
fn a_value_can_be_taken_as_a_series_or_a_number_but_not_both() {
    let env = x();
    let s = eval_str("x", &env).unwrap();
    assert_eq!(s.series().map(|s| s.len()), Some(6));
    assert_eq!(s.number(), None);
    let n = eval_str("2 + 3", &env).unwrap();
    assert_eq!((n.series(), n.number()), (None, Some(5.0)));
    let d = eval_str("5s", &env).unwrap();
    assert_eq!((d.series(), d.number()), (None, Some(5.0)));
    // evaluating the whole expression gives a plain number; a range keeps the unit
    assert_eq!(eval_str("90s", &env).unwrap(), Val::Num(90.0));
    assert_eq!(eval_range(&parse("90s").unwrap(), &env, 0..1).unwrap(), Val::Dur(90.0));
}

#[test]
fn a_range_of_a_recipe_that_remembers_samples_is_refused() {
    let env = x();
    let msg = "This expression carries values from one sample to the next: it can't be computed in pieces";
    for src in ["cumsum(x)", "sma(x, 2)", "mean(x)"] {
        let e = eval_range(&parse(src).unwrap(), &env, 1..3).unwrap_err();
        assert_eq!((e.msg.as_str(), e.at), (msg, 0), "{src}");
    }
    // one that does not remember computes the range alone
    let Val::Ser(s) = eval_range(&parse("x * 2").unwrap(), &env, 1..3).unwrap() else { panic!("a series") };
    assert_eq!(s.v, vec![18.0, 4.0]);
    assert_eq!(eval_range(&parse("2 + 3").unwrap(), &env, 1..3).unwrap(), Val::Num(5.0));
    assert!(eval_range(&parse("nope").unwrap(), &env, 0..1).is_err());
}

#[test]
fn the_rows_to_replay_come_from_the_windows_and_the_rate() {
    let p = |s: &str| parse(s).unwrap();
    assert_eq!(warm_rows_at(&p("sma(x, 5)"), 100.0), Some(5));
    // a time window is that long at the recording's rate, and one sample more
    assert_eq!(warm_rows_at(&p("rolling_max(x, 0.5s)"), 100.0), Some(51));
    assert_eq!(warm_rows(&p("rolling_max(x, 0.5s)")), None, "without a rate a time window can't be counted");
    assert_eq!(warm_rows(&p("sma(x, 5) + rolling_min(x, 3)")), Some(8), "windows add up");
    // what is not only windows can't be computed from a replay
    assert_eq!(warm_rows_at(&p("cumsum(x)"), 100.0), None);
    assert_eq!(warm_rows_at(&p("x * 2"), 100.0), None, "nothing to replay");
    assert_eq!(warm_rows_at(&p("mean(x)"), 100.0), None, "a one-number function takes its own pass");
    assert_eq!(warm_rows_at(&p("sma(x, 5)"), 0.0), Some(5));
    assert_eq!(warm_rows_at(&p("sma(x, 5s)"), 0.0), None);
    // live, a filter settles within the replay; recorded, it reads past the chunk instead
    assert_eq!(warm_rows(&p("lowpass(x, 5)")), None);
    assert_eq!(warm_rows_at(&p("lowpass(x, 5)"), 100.0), None);
    let live = warm_rows_live(&p("lowpass(x, 5)"), 100.0).unwrap();
    assert!(live > 50, "{live}");
    assert!(warm_rows_live(&p("bandpass(x, 2, 5)"), 100.0).unwrap() > live);
    assert_eq!(warm_rows_live(&p("cumsum(x)"), 100.0), None);
}

#[test]
fn a_replay_of_a_constant_gives_the_constant_and_a_missing_channel_is_an_error() {
    let env = x();
    let n = parse("2 + 3").unwrap();
    assert_eq!(eval_warm(&n, &env, 3..5, 2).unwrap(), Some(Val::Num(5.0)));
    assert_eq!(eval_warm_live(&n, &env, 3..5, 2).unwrap(), Some(Val::Num(5.0)));
    let bad = parse("nope * 2").unwrap();
    assert_eq!(eval_warm(&bad, &env, 3..5, 2).unwrap_err().msg, "There's no channel called nope");
    assert!(eval_warm_live(&bad, &env, 3..5, 2).is_err());
}

#[test]
fn a_value_name_stands_only_next_to_its_channel() {
    let env = x();
    assert_eq!(
        error("'flight'", &env),
        ExprError::new("A value name in quotes goes next to the channel it belongs to", 0)
    );
    assert_eq!(error("x + 'a'", &env).at, 4);
    assert_eq!(error("3 == 'a'", &env), ExprError::new("A value name in quotes needs a channel to compare with", 5));
    assert_eq!(error("'a' != 3", &env).msg, "A value name in quotes needs a channel to compare with");
    assert_eq!(error("nope == 'a'", &env), ExprError::new("There's no channel called nope", 8));
    assert_eq!(error("-nope", &env), ExprError::new("There's no channel called nope", 1));
    assert_eq!(error("nope > 1", &env).msg, "There's no channel called nope");
}

/// A channel with value labels.
struct Labelled(Plain);

impl Env for Labelled {
    fn series(&self, n: &str) -> Option<Series> {
        self.0.series(n)
    }
    fn label(&self, c: &str, t: &str) -> Option<f64> {
        match (c, t) {
            ("state", "flight") => Some(2.0),
            ("state", "idle") => Some(0.0),
            _ => None,
        }
    }
}

#[test]
fn a_label_compares_from_either_side() {
    let env = Labelled(Plain::new(&[("state", &[0.0, 2.0, 2.0, 1.0])], 1.0));
    is("state == 'flight'", &env, &[0.0, 1.0, 1.0, 0.0]);
    is("'flight' == state", &env, &[0.0, 1.0, 1.0, 0.0]);
    is("state != 'flight'", &env, &[1.0, 0.0, 0.0, 1.0]);
    is("'idle' != state", &env, &[0.0, 1.0, 1.0, 1.0]);
    // either of two channel names that is there
    is("\"nope|state\" == 'idle'", &env, &[1.0, 0.0, 0.0, 0.0]);
    assert_eq!(error("state == 'landed'", &env).msg, "state has no value called 'landed'");
}

#[test]
fn comparisons_and_a_number_on_the_left() {
    let env = x();
    is("x <= 3", &env, &[1.0, 0.0, 1.0, 1.0, 0.0, 0.0]);
    is("x >= 4", &env, &[0.0, 1.0, 0.0, 0.0, 1.0, 1.0]);
    is("x != 2", &env, &[1.0, 1.0, 0.0, 1.0, 1.0, 1.0]);
    is("10 - x", &env, &[9.0, 1.0, 8.0, 7.0, -90.0, 6.0]);
    is("2 ^ x", &Plain::new(&[("x", &[1.0, 3.0])], 1.0), &[2.0, 8.0]);
    // a number that is not a number makes every sample a gap, on whichever side it stands
    is("sqrt(0 - 1) + x", &env, &[NAN; 6]);
    is("x + sqrt(0 - 1)", &env, &[NAN; 6]);
    assert!(number("sqrt(0 - 1) + 1", &env).is_nan());
    assert_eq!(number("!0 + !5", &env), 1.0);
    assert_eq!(number("7 % 4 + 2 ^ 3", &env), 11.0);
}

#[test]
fn a_window_of_samples_or_of_time_for_the_median_and_the_spread() {
    let env = x();
    // an even window averages its two middle values
    is("median(x, 4)", &env, &[NAN, NAN, NAN, 2.5, 6.0, 3.5]);
    is("median(x, 3)", &env, &[NAN, NAN, 2.0, 3.0, 3.0, 4.0]);
    // a time window: the samples within 2 s of the newest, so one, two, then three
    is("median(x, 2s)", &env, &[1.0, 5.0, 2.0, 3.0, 3.0, 4.0]);
    is("rolling_mean(x, 2s)", &env, &[1.0, 5.0, 4.0, 14.0 / 3.0, 35.0, 107.0 / 3.0]);
    // a window shorter than the step holds one sample, which has no spread
    is("rolling_std(x, 0.5s)", &env, &[NAN; 6]);
    is("rolling_min(x, 2s)", &env, &[1.0, 1.0, 1.0, 2.0, 2.0, 3.0]);
}

#[test]
fn one_number_functions_of_a_number_a_single_sample_and_a_state_that_ends_true() {
    let env = x();
    assert_eq!(number("mean(5)", &env), 5.0);
    assert_eq!(number("max(5)", &env), 5.0);
    assert_eq!(number("count(x) + mean(5)", &env), 11.0);
    let one = Plain::new(&[("one", &[5.0]), ("c", &[0.0, 1.0, 1.0, 1.0])], 2.0);
    assert!(number("std(one)", &one).is_nan());
    // the condition holds at the last three of four samples, 0.5 s apart; each holds for the interval after it, and
    // the last one's interval is taken to be the one before it
    assert_eq!(number("duration(c)", &one), 1.5);
    assert_eq!(number("occurrences(c)", &one), 1.0);
}

#[test]
fn the_wrong_number_of_arguments_names_the_function_and_the_count() {
    let env = x();
    assert_eq!(error("abs(1, 2)", &env), ExprError::new("abs() takes 1 argument", 0));
    assert_eq!(error("pow(x)", &env).msg, "pow() takes 2 arguments");
    assert_eq!(error("round(x, 1, 2)", &env).msg, "round() takes 1 to 2 arguments");
    assert_eq!(error("clamp(x)", &env).msg, "clamp() takes 3 arguments");
    assert_eq!(error("1 + prev()", &env), ExprError::new("prev() takes 1 to 2 arguments", 4));
}

#[test]
fn functions_over_a_channel_refuse_a_number() {
    let env = x();
    for f in [
        "delta",
        "diff",
        "prev",
        "pct_change",
        "rate",
        "cumsum",
        "integral",
        "running_max",
        "running_min",
        "sma",
        "rolling_mean",
        "movavg",
        "rolling_std",
        "rolling_min",
        "rolling_max",
        "rolling_sum",
        "median",
        "interp",
        "since",
        "past_warn",
        "past_alarm",
    ] {
        let e = error(&format!("{f}(5)"), &env);
        assert_eq!(e, ExprError::new(format!("{f}() needs a channel, not a number"), 0), "{f}");
    }
    for src in ["ema(5, 3)", "lowpass(5, 1)", "highpass(5, 1)", "bandpass(5, 1, 2)"] {
        let f = src.split('(').next().unwrap();
        assert_eq!(error(src, &env).msg, format!("{f}() needs a channel, not a number"), "{src}");
    }
    // the window of an average is checked first
    assert!(error("ema(x, 0.5)", &env).msg.starts_with("ema: the window is a number of samples"));
    assert!(error("ema(x, x)", &env).msg.starts_with("ema: the window"));
    assert!(error("past_warn(x * 2)", &env).msg.contains("takes a channel"));
}

#[test]
fn a_filter_of_a_series_with_stamps_takes_its_rate_from_them() {
    // 2 samples a second on irregular stamps: a cutoff of 0.2 Hz is fine, one of 1 Hz is not below half the rate
    let env = Stamps(Series::new(
        vec![1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
        Grid::Stamps(vec![0.0, 0.5, 1.0, 1.5, 2.0, 2.5].into()),
    ));
    assert_eq!(series("lowpass(s, 0.2)", &env).len(), 6);
    assert_eq!(error("lowpass(s, 1)", &env).msg, "The cutoff (1 Hz) must be below half the sample rate (1 Hz)");
    // one sample has no rate: a second per sample
    let one = Stamps(Series::new(vec![5.0], Grid::Stamps(vec![3.0].into())));
    assert_eq!(series("lowpass(s, 0.2)", &one), vec![5.0]);
    assert_eq!(error("highpass(s, 0.5)", &one).msg, "The cutoff (0.5 Hz) must be below half the sample rate (0.5 Hz)");
    assert_eq!(
        error("bandpass(s, 0.3, 0.1)", &one).msg,
        "bandpass(x, low Hz, high Hz): the second cutoff must be above the first"
    );
    assert_eq!(
        error("lowpass(s, 0)", &one).msg,
        "lowpass(x, Hz): the cutoff is a frequency in Hz, like lowpass(accel_x, 5)"
    );
}

/// A channel `s` on its own grid.
struct Stamps(Series);

impl Env for Stamps {
    fn series(&self, n: &str) -> Option<Series> {
        (n == "s").then(|| self.0.clone())
    }
}

#[test]
fn a_gap_between_chunks_does_not_change_since() {
    // since() reads past the end of a chunk (the filter's margin) from a copy of its state
    struct Rec(Series);
    impl Env for Rec {
        fn series(&self, n: &str) -> Option<Series> {
            (n == "x").then(|| self.0.clone())
        }
        fn samples(&self) -> Option<usize> {
            Some(self.0.len())
        }
        fn hz(&self) -> Option<f64> {
            Some(100.0)
        }
    }
    let v: Vec<f64> = (0..400).map(|i| if i % 53 == 7 { NAN } else { (i as f64 * 0.13).sin() }).collect();
    let env = Rec(Series::rate(v, 100.0));
    let e = parse("since(lowpass(x, 5) > 0.2)").unwrap();
    let Val::Ser(s) = eval(&e, &env).unwrap() else { panic!("a series") };
    for chunk in [64, 7] {
        let Val::Ser(c) = eval_chunked(&e, &env, chunk).unwrap() else { panic!("a series") };
        assert!(same(&c.v, &s.v), "chunks of {chunk}");
    }
    assert!(s.v.iter().any(|x| x.is_nan()) && s.v.iter().any(|x| *x > 0.0));
}

#[test]
fn an_empty_series_held_onto_a_grid_is_all_gaps() {
    let g = Grid::Rate { hz: 1.0, t0: 0.0, start: 0 };
    let s = Series::rate(vec![], 1.0);
    assert!(s.is_empty());
    assert!(s.onto(&g, 3).iter().all(|x| x.is_nan()));
    // the same grid and length: the values themselves
    assert_eq!(Series::rate(vec![1.0, 2.0], 1.0).onto(&g, 2), vec![1.0, 2.0]);
}

fn parsed(src: &str) -> Expr {
    parse(src).unwrap()
}

#[test]
fn numbers_in_every_spelling_and_every_unit() {
    assert_eq!(parsed(".5"), Expr::Num(0.5));
    assert_eq!(parsed("1e+3"), Expr::Num(1000.0));
    assert_eq!(parsed("2.5E-1"), Expr::Num(0.25));
    assert_eq!(parsed("1.5e3"), Expr::Num(1500.0));
    assert!(matches!(parsed("1.5h"), Expr::Dur { secs, .. } if secs == 5400.0));
    assert!(matches!(parsed("2min"), Expr::Dur { secs, .. } if secs == 120.0));
    assert!(matches!(parsed("1wk"), Expr::Dur { secs, .. } if secs == 604_800.0));
    assert!(matches!(parsed("2d"), Expr::Dur { secs, .. } if secs == 172_800.0));
    assert!(matches!(parsed("1e2s"), Expr::Dur { secs, .. } if secs == 100.0));
    // an exponent with no digits is not part of the number
    assert_eq!(parse("1e").unwrap_err(), ExprError::new("Unexpected name or number", 1));
    assert_eq!(parse("1e+").unwrap_err().at, 1);
    // a unit that is the start of a longer word is a name, not a unit
    assert_eq!(parse("5sx").unwrap_err().at, 1);
    assert_eq!(parse("5_s").unwrap_err().at, 1);
    assert_eq!(parsed("pi"), Expr::Num(std::f64::consts::PI));
    assert_eq!(parsed("e"), Expr::Num(std::f64::consts::E));
}

#[test]
fn quoted_names_and_the_spellings_of_the_operators() {
    assert_eq!(parsed("`Adj Close`"), parsed("\"Adj Close\""));
    assert_eq!(parse("\"open").unwrap_err(), ExprError::new("A name in quotes is missing its closing quote", 0));
    assert_eq!(parse("1 + `open").unwrap_err().at, 4);
    assert_eq!(parsed("x ÷ 2"), parsed("x / 2"));
    assert_eq!(parsed("x × 2 − 1"), parsed("x * 2 - 1"));
    assert_eq!(parsed("a.b_c + x1").names(), ["a.b_c", "x1"]);
    assert!(matches!(parsed("ABS (x)"), Expr::Call { ref f, .. } if f == "abs"), "names of functions ignore case");
    assert_eq!(parse("a $ b").unwrap_err(), ExprError::new("\"$\" isn't something an expression can use", 2));
    assert_eq!(parse("a & b").unwrap_err().at, 2);
    assert_eq!(parse("a = b").unwrap_err().at, 2);
}

#[test]
fn unary_operators_and_what_is_left_over() {
    use tlmbench_expr::{BinOp, UnOp};
    assert!(matches!(parsed("+x"), Expr::Name { at: 1, .. }), "a plus sign does nothing");
    let Expr::Bin { op: BinOp::Eq, a, .. } = parsed("!x == 1") else { panic!("not binds tighter than ==") };
    assert!(matches!(*a, Expr::Un { op: UnOp::Not, .. }));
    assert!(matches!(parsed("-x + 1"), Expr::Bin { op: BinOp::Add, .. }), "so does minus");
    assert_eq!(parse("-").unwrap_err(), ExprError::new("The expression ends too soon", 1));
    assert_eq!(parse("!").unwrap_err().msg, "The expression ends too soon");
    assert_eq!(parse("+").unwrap_err().msg, "The expression ends too soon");
    assert_eq!(parse(")").unwrap_err(), ExprError::new("Unexpected \")\"", 0));
    assert_eq!(parse("* 2").unwrap_err().msg, "Unexpected \"*\"");
    assert_eq!(parse("x )").unwrap_err(), ExprError::new("Unexpected \")\"", 2));
    assert_eq!(parse("x ,").unwrap_err().msg, "Unexpected \",\"");
    assert_eq!(parse("x 2").unwrap_err(), ExprError::new("Unexpected name or number", 2));
}

#[test]
fn a_call_that_is_cut_short_says_where() {
    assert_eq!(parse("abs(").unwrap_err(), ExprError::new("The expression ends too soon", 4));
    assert_eq!(parse("abs(x").unwrap_err(), ExprError::new("Expected \")\"", 5));
    assert_eq!(parse("sma(x 5)").unwrap_err(), ExprError::new("Expected \")\"", 6));
    assert_eq!(parse("clamp(x, , 3)").unwrap_err().msg, "Unexpected \",\"");
    assert_eq!(parse("abs(1 +)").unwrap_err().msg, "Unexpected \")\"");
    assert!(matches!(parsed("abs()"), Expr::Call { ref args, .. } if args.is_empty()));
    assert!(matches!(parsed("min(1, 2, 3)"), Expr::Call { ref args, .. } if args.len() == 3));
}

fn lowpass_5() -> Biquad {
    Biquad::new(true, 5.0, 100.0).unwrap()
}

#[test]
fn a_filter_needs_a_cutoff_below_half_the_rate() {
    assert!(Biquad::new(true, 0.0, 100.0).is_none());
    assert!(Biquad::new(true, -1.0, 100.0).is_none());
    assert!(Biquad::new(false, 50.0, 100.0).is_none());
    assert!(Biquad::new(false, f64::NAN, 100.0).is_none());
    assert!(Biquad::new(false, 49.9, 100.0).is_some());
}

#[test]
fn filtering_nothing_gives_nothing() {
    let bq = lowpass_5();
    let mut carry = Carry::default();
    assert!(zero_phase(&bq, &mut carry, &[], 0).is_empty());
    assert!(forward(&bq, &mut carry, &[], 0).is_empty());
    assert!(!carry.started, "nothing was read, so nothing started");
}

#[test]
fn a_run_of_fewer_than_three_samples_passes_through_zero_phase_unfiltered() {
    let bq = lowpass_5();
    let mut carry = Carry::default();
    assert_eq!(zero_phase(&bq, &mut carry, &[3.0, 4.0], 2), vec![3.0, 4.0]);
    assert!(!carry.started, "the filter starts with the first run long enough");
    assert_eq!(zero_phase(&bq, &mut carry, &[5.0], 1), vec![5.0]);
    let out = zero_phase(&bq, &mut carry, &[1.0; 10], 10);
    assert!(carry.started);
    assert!(out.iter().all(|y| (y - 1.0).abs() < 1e-9), "a constant stays constant: {out:?}");
}

#[test]
fn a_causal_filter_leaves_the_margin_out_of_what_it_carries() {
    let bq = lowpass_5();
    let v: Vec<f64> = (0..40).map(|i| if i < 20 { 0.0 } else { 1.0 }).collect();
    let mut whole = Carry::default();
    let all = forward(&bq, &mut whole, &v, v.len());
    // the first 30 samples committed, the last 10 only a margin
    let mut carry = Carry::default();
    let out = forward(&bq, &mut carry, &v, 30);
    assert_eq!(out, all, "the margin is filtered from where the committed part left off");
    let mut head = Carry::default();
    forward(&bq, &mut head, &v[..30], 30);
    assert_eq!(carry.state, head.state, "the margin did not change what is carried");
    // the next chunk carries on from there
    let mut next = Carry { state: carry.state, started: true };
    assert_eq!(forward(&bq, &mut next, &v[30..], 10), all[30..].to_vec());
    // a causal filter lags a step, a zero-phase one does not
    let mut z = Carry::default();
    let zp = zero_phase(&bq, &mut z, &v, v.len());
    assert!(all[22] < zp[22]);
}
