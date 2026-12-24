//! The function table: names and argument counts (min, max). Evaluation arrives with the evaluator.

/// (name, fewest arguments, most arguments)
pub const TABLE: &[(&str, usize, usize)] = &[
    // math
    ("abs", 1, 1),
    ("sqrt", 1, 1),
    ("ln", 1, 1),
    ("log", 1, 1),
    ("log10", 1, 1),
    ("exp", 1, 1),
    ("pow", 2, 2),
    ("floor", 1, 1),
    ("ceil", 1, 1),
    ("sign", 1, 1),
    ("round", 1, 2),
    ("clamp", 3, 3),
    ("sin", 1, 1),
    ("cos", 1, 1),
    ("tan", 1, 1),
    ("asin", 1, 1),
    ("acos", 1, 1),
    ("atan", 1, 1),
    ("atan2", 2, 2),
    ("deg", 1, 1),
    ("rad", 1, 1),
    ("if", 3, 3),
    ("min", 1, 9),
    ("max", 1, 9),
    // sample to sample
    ("delta", 1, 1),
    ("diff", 1, 1),
    ("prev", 1, 2),
    ("pct_change", 1, 1),
    ("rate", 1, 1),
    ("cumsum", 1, 1),
    ("integral", 1, 1),
    ("running_max", 1, 1),
    ("running_min", 1, 1),
    // rolling
    ("sma", 1, 2),
    ("rolling_mean", 1, 2),
    ("rolling_std", 1, 2),
    ("rolling_min", 1, 2),
    ("rolling_max", 1, 2),
    ("rolling_sum", 1, 2),
    ("ema", 1, 2),
    // filters
    ("movavg", 1, 2),
    ("median", 1, 2),
    ("lowpass", 2, 2),
    ("highpass", 2, 2),
    ("bandpass", 3, 3),
    ("interp", 1, 1),
    // one number
    ("mean", 1, 1),
    ("sum", 1, 1),
    ("std", 1, 1),
    ("first", 1, 1),
    ("last", 1, 1),
    ("count", 1, 1),
    ("pct", 1, 1),
    ("duration", 1, 1),
    ("occurrences", 1, 1),
    ("since", 1, 1),
    ("first_time", 1, 1),
    ("last_time", 1, 1),
    // dropouts: a sample's time, whether it has a value, and the gaps between those that do
    ("time", 1, 1),
    ("present", 1, 1),
    ("gap", 1, 1),
    ("longest_gap", 1, 1),
    ("gaps", 2, 2),
    ("pct_present", 1, 1),
    // limits
    ("past_warn", 1, 1),
    ("past_alarm", 1, 1),
];

/// The percentile functions, which are too many to list: `p95(x)`, `p99.9(x)`, `p5(x)`, from `p0` to `p100`. The answer is
/// the fraction (0.95).
pub fn percentile(name: &str) -> Option<f64> {
    let digits = name.strip_prefix('p')?;
    let whole = digits.starts_with(|c: char| c.is_ascii_digit()) && digits.ends_with(|c: char| c.is_ascii_digit());
    let plain = digits.bytes().all(|b| b.is_ascii_digit() || b == b'.');
    let p: f64 = (whole && plain).then(|| digits.parse().ok()).flatten()?;
    (p <= 100.0).then_some(p / 100.0)
}

pub fn exists(name: &str) -> bool {
    TABLE.iter().any(|(n, ..)| *n == name) || percentile(name).is_some()
}

pub fn arity(name: &str) -> Option<(usize, usize)> {
    let listed = TABLE.iter().find(|(n, ..)| *n == name).map(|&(_, lo, hi)| (lo, hi));
    listed.or_else(|| percentile(name).map(|_| (1, 1)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_names() {
        assert_eq!((percentile("p95"), percentile("p0"), percentile("p100")), (Some(0.95), Some(0.0), Some(1.0)));
        assert_eq!((percentile("p99.9"), percentile("p2.5")), (Some(99.9 / 100.0), Some(0.025)));
        for no in ["p101", "p", "p.5", "p5.", "p9.9.9", "pct", "p-5", "p1e1", "P95", "95", "pressure"] {
            assert_eq!(percentile(no), None, "{no}");
        }
        assert!(exists("p95") && !exists("p101"));
        assert_eq!((arity("p95"), arity("median"), arity("p101")), (Some((1, 1)), Some((1, 2)), None));
    }
}
