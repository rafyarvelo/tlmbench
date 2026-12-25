//! What a check's chart shows: the quantity it compares with its limit, then the other channels it reads.

use tlmbench_core::gaps::DEFAULT_FACTOR;
use tlmbench_core::{Timestamp, Trace, Viewport};
use tlmbench_expr::{BinOp, Expr, Recipe, UnOp};
use tlmbench_store::checks::{Check, CheckSet, Outcome, SetResult, Span, Verdict};
use tlmbench_store::{Opened, Precision};

use super::{Charts, Source};
use crate::{Error, Result};

/// Strips in one chart, and lines in one strip: past these the report names what it leaves out.
const STRIPS: usize = 3;
const LINES: usize = 3;
/// The pixel columns a whole recording and a close-up are reduced for: two per point of their width on paper.
const FULL_PX: u32 = 720;
const DETAIL_PX: u32 = 340;
/// A quantity that isn't a channel is computed only for a recording of at most this many samples: it is kept in the
/// cache at 8 bytes a sample. Past it, the chart shows the channels the check reads.
const COMPUTE_MAX: usize = 50_000_000;
/// A quantity's expression names its line up to this many characters; what the check expects is above the chart anyway.
const NAME_MAX: usize = 48;

/// One check's chart.
#[derive(Debug)]
pub(crate) struct Chart {
    pub set: String,
    pub check: Check,
    pub result: Outcome,
    pub strips: Vec<Strip>,
    /// Channels it reads that aren't drawn.
    pub left_out: Vec<String>,
    /// The whole recording.
    pub full: (Timestamp, Timestamp),
    /// The close-up around the worst violation.
    pub detail: Option<(Timestamp, Timestamp)>,
    pub index: bool,
}

/// Lines on one scale.
#[derive(Debug)]
pub(crate) struct Strip {
    pub lines: Vec<Line>,
    pub unit: Option<String>,
    pub limits: Vec<f64>,
    /// A text channel's texts, by value.
    pub labels: Vec<String>,
}

#[derive(Debug)]
pub(crate) struct Line {
    pub name: String,
    pub full: Trace,
    pub detail: Option<Trace>,
}

/// The charts of `sets`' checks on a file.
pub(crate) fn charts(src: &Source, sets: &[(CheckSet, SetResult)], which: Charts) -> Result<Vec<Chart>> {
    let wanted = |o: &Outcome| match which {
        Charts::None => false,
        Charts::Failing => matches!(o.verdict, Verdict::Fail | Verdict::Warn),
        Charts::All => matches!(o.verdict, Verdict::Fail | Verdict::Warn | Verdict::Pass | Verdict::Mark),
    };
    let rows: Vec<_> = sets
        .iter()
        .flat_map(|(s, r)| s.checks.iter().zip(&r.outcomes).map(move |(k, o)| (s, k, o)))
        .filter(|(_, _, o)| wanted(o))
        .collect();
    let info = src.opened.recording().info();
    let (Some(t0), Some(t1)) = (info.t_first, info.t_last) else { return Ok(Vec::new()) };
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    src.opened.build(&mut |_, _| {}).map_err(|e| Error::Write(e.to_string()))?;
    // one sample still gets an axis
    let full = if t0 == t1 { (t0.saturating_sub(500_000_000), t0.saturating_add(500_000_000)) } else { (t0, t1) };
    let step =
        src.opened.median_interval_ns().unwrap_or_else(|| t1.saturating_sub(t0) / (info.samples.max(2) as i64 - 1));
    Ok(rows
        .into_iter()
        .map(|(s, k, o)| {
            let detail = close_up(o, full, step);
            let (strips, left_out) = strips(src, k, o, full, detail);
            Chart {
                set: s.name.clone(),
                check: k.clone(),
                result: o.clone(),
                strips,
                left_out,
                full,
                detail,
                index: matches!(info.time, tlmbench_core::TimeSource::Index),
            }
        })
        .collect())
}

/// The span the close-up shows: the worst violation with as much again on each side, at least 40 samples and 1% of the
/// recording. None when there is nothing to look at closer, or it would show much of the recording again.
fn close_up(o: &Outcome, full: (Timestamp, Timestamp), step: i64) -> Option<(Timestamp, Timestamp)> {
    // (a damaged file's times can be further apart than a number of nanoseconds holds)
    let span = full.1.saturating_sub(full.0);
    let at: Span = o
        .worst_t
        .and_then(|t| o.runs.iter().find(|r| r.start <= t && t <= r.end).copied().or(Some(Span { start: t, end: t })))
        .or(o.at)
        .or(o.runs.first().copied())?;
    let long = at.end.saturating_sub(at.start);
    let width = long.saturating_mul(3).max(step.saturating_mul(40)).max(span / 100);
    if width as f64 > 0.4 * span as f64 {
        return None;
    }
    let middle = at.start + long / 2;
    let a = middle.saturating_sub(width / 2).clamp(full.0, full.1 - width);
    Some((a, a + width))
}

/// A quantity a check compares with a number.
#[derive(Clone, Debug, PartialEq)]
struct Compared {
    what: What,
    limits: Vec<f64>,
}

#[derive(Clone, Debug, PartialEq)]
enum What {
    /// Channels, each held to the limits (`max(a, b) < 5` holds both to 5).
    Channels(Vec<String>),
    /// Something computed.
    Quantity(Expr),
}

/// The comparisons with a number in `e`, however they are joined.
fn compared(e: &Expr, out: &mut Vec<Compared>) {
    match e {
        Expr::Un { op: UnOp::Not, a } => compared(a, out),
        Expr::Bin { op: BinOp::And | BinOp::Or, a, b } => {
            compared(a, out);
            compared(b, out);
        }
        Expr::Bin { op: BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge, a, b } => {
            let (q, limit) = match (number(a), number(b)) {
                (None, Some(v)) => (a, v),
                (Some(v), None) => (b, v),
                _ => return,
            };
            // `max(x) < 5` and `min(x) > 1` hold every sample of x to the limit
            let q = match q.as_ref() {
                Expr::Call { f, args, .. } if matches!(f.as_str(), "max" | "min") && args.len() == 1 => &args[0],
                q => q,
            };
            let name = |e: &Expr| if let Expr::Name { name, .. } = e { Some(name.clone()) } else { None };
            let c = match q {
                Expr::Name { name, .. } => Compared { what: What::Channels(vec![name.clone()]), limits: vec![limit] },
                Expr::Call { f, args, .. } if f == "abs" && name(&args[0]).is_some() => {
                    Compared { what: What::Channels(vec![name(&args[0]).unwrap()]), limits: vec![limit, -limit] }
                }
                Expr::Call { f, args, .. }
                    if matches!(f.as_str(), "max" | "min") && args.iter().all(|a| name(a).is_some()) =>
                {
                    Compared { what: What::Channels(args.iter().filter_map(name).collect()), limits: vec![limit] }
                }
                q if over_time(q) => Compared { what: What::Quantity(q.clone()), limits: vec![limit] },
                _ => return,
            };
            // `x > 1 && x < 5` is one line with two limits
            match out.iter_mut().find(|o| o.what == c.what) {
                Some(o) => o.limits.extend(c.limits),
                None => out.push(c),
            }
        }
        _ => {}
    }
}

fn number(e: &Expr) -> Option<f64> {
    match e {
        Expr::Num(v) => Some(*v),
        Expr::Dur { secs, .. } => Some(*secs),
        Expr::Un { op: UnOp::Neg, a } => number(a).map(|v| -v),
        _ => None,
    }
}

/// Whether `e` has a value per sample (a mean or a count over the file has one in all).
fn over_time(e: &Expr) -> bool {
    match e {
        Expr::Name { .. } => true,
        Expr::Un { a, .. } => over_time(a),
        Expr::Bin { a, b, .. } => over_time(a) || over_time(b),
        Expr::Call { f, args, .. } => match f.as_str() {
            "mean" | "sum" | "std" | "first" | "last" | "count" | "pct" | "duration" | "occurrences" | "first_time"
            | "last_time" => false,
            "max" | "min" | "median" if args.len() == 1 => false,
            p if tlmbench_expr::functions::percentile(p).is_some() => false,
            _ => args.iter().any(over_time),
        },
        _ => false,
    }
}

/// The strips of a check's chart, and the channels it reads that they leave out.
fn strips(
    src: &Source,
    k: &Check,
    o: &Outcome,
    full: (Timestamp, Timestamp),
    detail: Option<(Timestamp, Timestamp)>,
) -> (Vec<Strip>, Vec<String>) {
    let info = src.opened.recording().info();
    let channel =
        |name: &str| name.split('|').map(str::trim).find_map(|n| info.channels.iter().position(|c| c.name == n));
    let mut parts = Vec::new();
    if let Ok(e) = tlmbench_expr::parse(&k.expect) {
        compared(&e, &mut parts);
    }
    let line = |o: &Opened, c: usize, name: &str| Line {
        name: name.to_owned(),
        full: trace(o, c, full, FULL_PX),
        detail: detail.map(|d| trace(o, c, d, DETAIL_PX)),
    };
    let mut out: Vec<Strip> = Vec::new();
    let mut drawn: Vec<usize> = Vec::new();
    for p in parts.into_iter().take(STRIPS) {
        match p.what {
            What::Channels(names) if names.iter().any(|n| channel(n).is_some()) => {
                let mut cs: Vec<usize> = names.iter().filter_map(|n| channel(n)).collect();
                cs.truncate(LINES);
                let first = &info.channels[cs[0]];
                out.push(Strip {
                    lines: cs.iter().map(|&c| line(&src.opened, c, &info.channels[c].name)).collect(),
                    unit: first.unit.clone(),
                    limits: p.limits,
                    labels: first.labels.clone(),
                });
                drawn.extend(cs);
            }
            // a recipe by its name, or an expression: computed as a derived channel is, and kept in the cache as one
            what => {
                let e = match what {
                    What::Channels(names) if names.len() == 1 => Expr::Name { name: names[0].clone(), at: 0 },
                    What::Quantity(e) => e,
                    What::Channels(_) => continue,
                };
                if let Some((opened, name, unit)) = computed(src, &e) {
                    out.push(Strip {
                        lines: vec![line(&opened, 0, &name)],
                        unit,
                        limits: p.limits,
                        labels: Vec::new(),
                    });
                }
            }
        }
    }
    let mut left_out = Vec::new();
    for c in o.channels.iter().filter_map(|n| channel(n)) {
        if drawn.contains(&c) {
            continue;
        }
        drawn.push(c);
        let ch = &info.channels[c];
        if out.len() < STRIPS {
            out.push(Strip {
                lines: vec![line(&src.opened, c, &ch.name)],
                unit: ch.unit.clone(),
                limits: Vec::new(),
                labels: ch.labels.clone(),
            });
        } else {
            left_out.push(ch.name.clone());
        }
    }
    (out, left_out)
}

/// `e` over the recording, its name and its unit. None when it can't be computed as the check did: value labels and
/// warn and alarm limits come from the folder's settings, which this doesn't have.
fn computed(src: &Source, e: &Expr) -> Option<(Opened, String, Option<String>)> {
    let info = src.opened.recording().info();
    if info.samples > COMPUTE_MAX {
        return None;
    }
    let text = e.to_string();
    let recipe = |name: &str, expr: String, unit: Option<String>| Recipe {
        name: name.into(),
        expr,
        unit,
        category: None,
        decimals: None,
        automatic: false,
    };
    // the recipes it names are written out first, so only this one channel is computed
    const MINE: &str = "\0quantity";
    let mut all = vec![recipe(MINE, text.clone(), None)];
    all.extend(src.recipes.iter().cloned());
    let (ok, _) = tlmbench_expr::recipe::resolve(&all, &|n| info.channels.iter().any(|c| c.name == n));
    let expanded = ok.into_iter().find(|r| r.recipe.name == MINE)?.expr;
    let whole = expanded.to_string();
    if !over_time(&expanded) || whole.contains('\'') || whole.contains("past_") {
        return None;
    }
    let unit = match e {
        Expr::Name { name, .. } => src.recipes.iter().find(|r| &r.name == name).and_then(|r| r.unit.clone()),
        _ => None,
    };
    let d = src.opened.store().open_derived(&src.opened, &[recipe(&text, whole, unit.clone())]).ok()?;
    let opened = d.opened?;
    opened.build(&mut |_, _| {}).ok()?;
    let name =
        if text.chars().count() > NAME_MAX { "the value checked".into() } else { text.trim_matches('"').to_owned() };
    Some((opened, name, unit))
}

fn trace(o: &Opened, channel: usize, span: (Timestamp, Timestamp), width_px: u32) -> Trace {
    let vp = Viewport { t0: span.0, t1: span.1.saturating_add(1), width_px, raw_max: 0 };
    o.view(channel, vp, DEFAULT_FACTOR, Precision::Exact).trace
}

#[cfg(test)]
mod tests {
    use super::*;

    fn of(text: &str) -> Vec<Compared> {
        let mut out = Vec::new();
        compared(&tlmbench_expr::parse(text).unwrap(), &mut out);
        out
    }

    fn channels(names: &[&str], limits: &[f64]) -> Compared {
        Compared { what: What::Channels(names.iter().map(|n| n.to_string()).collect()), limits: limits.to_vec() }
    }

    #[test]
    fn the_quantity_a_check_compares_and_its_limits() {
        assert_eq!(of("battery_v > 12"), [channels(&["battery_v"], &[12.0])]);
        assert_eq!(of("12 < battery_v"), [channels(&["battery_v"], &[12.0])]);
        assert_eq!(of("max(temp) < 80"), [channels(&["temp"], &[80.0])]);
        assert_eq!(of("max(esc_1, esc_2) < 75"), [channels(&["esc_1", "esc_2"], &[75.0])]);
        assert_eq!(of("abs(roll) < 30"), [channels(&["roll"], &[30.0, -30.0])]);
        assert_eq!(of("t > -5 && t < 40"), [channels(&["t"], &[-5.0, 40.0])]);
        for whole in ["median(v) < 5", "p95(v) < 5", "p99.9(v) < 5", "mean(v) < 5"] {
            assert!(of(whole).is_empty(), "{whole}");
        }
        assert!(matches!(&of("median(v, 5) < 5")[..], [Compared { what: What::Quantity(_), .. }]));
        assert_eq!(of("!(a > 1) || b < 2"), [channels(&["a"], &[1.0]), channels(&["b"], &[2.0])]);
        // something computed keeps its expression; a number over the file has no line to draw
        let q = of("sqrt(x^2 + y^2) < 3");
        assert!(matches!(&q[..], [Compared { what: What::Quantity(e), .. }] if e.to_string() == "sqrt(x^2 + y^2)"));
        assert_eq!(of("pct(gps_sats >= 10) >= 95"), []);
        assert_eq!(of("mean(temp) < 40"), []);
        assert_eq!(of("armed"), []);
        // no number to hold anything to, or no one line to hold to it
        assert_eq!(of("a < b"), []);
        assert_eq!(of("abs(-2) < 3"), []);
        assert_eq!(of("-(mean(temp)) > 3"), []);
        assert!(matches!(&of("gap(alt) < 200ms")[..], [Compared { limits, .. }] if limits == &[0.2]));
        // a dropout check's quantity is the gap itself
        assert!(
            matches!(&of("longest_gap(alt) < 0.5")[..], [Compared { what: What::Quantity(e), .. }] if e.to_string() == "gap(alt)")
        );
    }

    #[test]
    fn a_close_up_shows_the_worst_violation_and_not_most_of_the_recording() {
        let s = 1_000_000_000;
        let run = |a: i64, b: i64| Span { start: a * s, end: b * s };
        let mut o = Outcome { runs: vec![run(10, 11), run(500, 504)], worst_t: Some(502 * s), ..Outcome::default() };
        // four seconds, three times as wide, around the second violation
        assert_eq!(close_up(&o, (0, 1000 * s), s / 10), Some((496 * s, 508 * s)));
        // at the end it slides back inside
        o.worst_t = Some(10 * s);
        o.runs = vec![run(0, 4)];
        o.worst_t = Some(0);
        assert_eq!(close_up(&o, (0, 1000 * s), s / 10), Some((0, 12 * s)));
        o.runs = vec![run(100, 400)];
        o.worst_t = Some(200 * s);
        assert_eq!(close_up(&o, (0, 1000 * s), s / 10), None);
        assert_eq!(close_up(&Outcome::default(), (0, 1000 * s), s), None);
    }
}
