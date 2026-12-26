//! What the app writes into an expression for you (`app/ui/src/derive.svelte.ts`) against the language here: the
//! functions it completes and quotes a channel's name for, and the ready-made expressions of the Derive dialog.

use tlmbench_expr::{Env, Series, Val, eval_str, functions};

fn source() -> String {
    std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../../app/ui/src/derive.svelte.ts")).unwrap()
}

/// The text of `source` between `from` and the next `to`.
fn between<'a>(source: &'a str, from: &str, to: &str) -> &'a str {
    let rest = source.split_once(from).unwrap_or_else(|| panic!("no {from:?}")).1;
    rest.split_once(to).unwrap().0
}

/// A function the app doesn't know is never completed, and a channel of the same name is written without its quotes.
#[test]
fn the_app_knows_every_function() {
    let src = source();
    let list = between(&src, "const FUNCTIONS = new Set([", "])");
    let app: Vec<&str> = list.split(',').map(|n| n.trim().trim_matches('\'')).collect();
    for (name, ..) in functions::TABLE {
        assert!(app.contains(name), "the app doesn't list {name}");
    }
    for name in app {
        assert!(functions::exists(name) || ["pi", "e"].contains(&name), "the app lists {name}, which isn't there");
    }
}

/// Two channels at 10 Hz, 40 samples.
struct Two;
const N: usize = 40;
fn a(i: usize) -> f64 {
    [4.0, 8.0, 2.0, 5.0][i % 4] + i as f64
}
fn b(i: usize) -> f64 {
    1.0 + (i % 3) as f64
}
impl Env for Two {
    fn series(&self, name: &str) -> Option<Series> {
        let f = match name {
            "X" | "A" => a,
            "B" => b,
            _ => return None,
        };
        Some(Series::rate((0..N).map(f).collect(), 10.0))
    }
}

/// Each ready-made expression computes what its label says.
#[test]
fn the_derive_dialogs_expressions_compute_what_they_say() {
    let src = source();
    let mut seen = Vec::new();
    for list in ["const TEMPLATES: Template[] = [", "const TEMPLATES2: Template[] = ["] {
        for line in between(&src, list, "\n];").lines().filter(|l| l.contains("expr: ")) {
            let (id, expr) = (between(line, "id: '", "'"), between(line, "expr: '", "'"));
            seen.push(id.to_owned());
            let got = eval_str(expr, &Two).unwrap_or_else(|e| panic!("{id}, {expr}: {}", e.msg));
            // the value at sample i, for the last twenty (what comes before a full window isn't at issue here)
            let mean =
                |f: &dyn Fn(usize) -> f64, r: std::ops::Range<usize>| r.clone().map(f).sum::<f64>() / r.len() as f64;
            let change = |i: usize| a(i) / a(i - 1) - 1.0;
            let want = |i: usize| match id {
                "delta" => a(i) - a(i - 1),
                "rate" => (a(i) - a(i - 1)) * 10.0,
                "pct" => change(i) * 100.0,
                "log" => (a(i) / a(i - 1)).ln(),
                "sma" => mean(&a, i - 19..i + 1),
                "ema" => (1..=i).fold(a(0), |e, k| e + (a(k) - e) * 2.0 / 21.0),
                "vol" => {
                    let m = mean(&change, i - 19..i + 1);
                    let squares: f64 = (i - 19..i + 1).map(|k| (change(k) - m).powi(2)).sum();
                    (squares / 19.0).sqrt() * 252f64.sqrt() * 100.0
                }
                "dd" => (a(i) / (0..=i).map(a).fold(f64::MIN, f64::max) - 1.0) * 100.0,
                "scale" | "abs" | "custom" => a(i),
                "cum" => (0..=i).map(a).sum(),
                "int" => (1..=i).map(|k| (a(k) + a(k - 1)) / 2.0 * 0.1).sum(),
                "mean" => mean(&a, 0..N),
                "diff2" => a(i) - b(i),
                "ratio" => a(i) / b(i),
                "prod" => a(i) * b(i),
                "sum2" => a(i) + b(i),
                other => panic!("{other} is new: say here what it computes"),
            };
            for i in N - 20..N {
                let got = match &got {
                    Val::Ser(s) => s.v[i],
                    Val::Num(x) => *x,
                    other => panic!("{id}: {other:?}"),
                };
                assert!(
                    (got - want(i)).abs() < 1e-9 * want(i).abs().max(1.0),
                    "{id}, {expr}, at {i}: {got}, not {}",
                    want(i)
                );
            }
        }
    }
    assert_eq!(seen.len(), 18, "{seen:?}");
}
