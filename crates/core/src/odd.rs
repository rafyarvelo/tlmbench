//! Which of a column of numbers stands out from the rest: one statistic of many files, say, where one file's is off.

/// How far from the middle a value stands out, in typical distances.
const FAR: f64 = 6.0;
/// Fewer values than this say too little about what is usual.
pub const FEWEST: usize = 5;
/// A distance under this part of the values' own size is rounding, not a difference.
const ROUNDING: f64 = 1e-6;
/// Where most values are the same, how far off (as a part of their size) another has to be: a battery that reached 25.1 V
/// in one file and 25.2 V in all the others isn't odd.
const SAME: f64 = 0.01;

/// For each value how far it is from the middle one (the median), in typical distances: positive above, negative
/// below. 0 for a value that doesn't stand out, a missing one, and every value when there are fewer than [`FEWEST`].
///
/// The typical distance is the median distance from the median (scaled to a standard deviation), so the odd values don't
/// widen it, as they would a standard deviation; where over half the values are the same it is the mean distance, and
/// a value has to be a hundredth off as well.
pub fn stand_out(values: &[Option<f64>]) -> Vec<f64> {
    let real = |v: &Option<f64>| v.filter(|x| x.is_finite());
    let mut sorted: Vec<f64> = values.iter().filter_map(real).collect();
    if sorted.len() < FEWEST {
        return vec![0.0; values.len()];
    }
    let middle = median(&mut sorted);
    let mut far: Vec<f64> = sorted.iter().map(|x| (x - middle).abs()).collect();
    let mean = far.iter().sum::<f64>() / far.len() as f64;
    let (typical, least) = match median(&mut far) {
        m if m > 0.0 => (m * 1.4826, ROUNDING),
        _ => (mean * 1.2533, SAME),
    };
    values
        .iter()
        .map(|v| {
            let Some(x) = real(v) else { return 0.0 };
            let d = x - middle;
            // `typical` is over 0 where any value differs, so the division is fine whenever `d` isn't 0
            if d.abs() <= least * x.abs().max(middle.abs()) || d.abs() <= FAR * typical { 0.0 } else { d / typical }
        })
        .collect()
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n % 2 == 1 { v[n / 2] } else { v[n / 2 - 1].midpoint(v[n / 2]) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn odd(v: &[f64]) -> Vec<usize> {
        let v: Vec<_> = v.iter().map(|&x| Some(x)).collect();
        stand_out(&v).iter().enumerate().filter(|(_, s)| **s != 0.0).map(|(i, _)| i).collect()
    }

    #[test]
    fn one_file_off_stands_out_whatever_its_side() {
        assert_eq!(odd(&[70.0, 71.0, 69.5, 70.5, 96.0, 70.2]), [4]);
        assert_eq!(odd(&[70.0, 71.0, 69.5, 70.5, -12.0, 70.2]), [4]);
        let s = stand_out(&[70.0, 71.0, 69.5, 70.5, 96.0, 70.2].map(Some));
        assert!(s[4] > 6.0, "above the middle is positive: {s:?}");
        let s = stand_out(&[70.0, 71.0, 69.5, 70.5, -12.0, 70.2].map(Some));
        assert!(s[4] < -6.0, "below it is negative: {s:?}");
    }

    #[test]
    fn two_odd_files_dont_hide_each_other() {
        // a standard deviation over these is wide enough that neither would be three of them away
        assert_eq!(odd(&[10.0, 10.1, 9.9, 10.0, 10.2, 9.8, 500.0, 510.0]), [6, 7]);
    }

    #[test]
    fn a_plain_spread_has_none() {
        assert_eq!(odd(&[1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]), [0usize; 0]);
        assert_eq!(odd(&[3.0; 6]), [0usize; 0]);
    }

    #[test]
    fn most_the_same_and_one_not() {
        // the median distance is 0 here
        assert_eq!(odd(&[0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 12.0]), [7]);
        // a mean that differs in its last digits is the same number
        assert_eq!(odd(&[12.6, 12.6, 12.6, 12.6, 12.6, 12.6, 12.6, 12.600000001]), [0usize; 0]);
        assert_eq!(odd(&[1.0, 1.000000001, 0.999999999, 1.0, 1.000000002, 1.00000002]), [0usize; 0]);
        // and one a little off the rest's one value isn't odd; one well off is
        assert_eq!(odd(&[25.2, 25.2, 25.2, 25.2, 25.2, 25.2, 25.2, 25.1]), [0usize; 0]);
        assert_eq!(odd(&[25.2, 25.2, 25.2, 25.2, 25.2, 25.2, 25.2, 21.0]), [7]);
    }

    #[test]
    fn too_few_files_say_nothing_and_missing_values_are_left_out() {
        assert_eq!(odd(&[1.0, 1.0, 1.0, 900.0]), [0usize; 0]);
        let v = [Some(1.0), None, Some(1.1), Some(0.9), Some(f64::NAN), Some(1.0), Some(f64::INFINITY), Some(50.0)];
        assert_eq!(
            stand_out(&v).iter().map(|s| *s != 0.0).collect::<Vec<_>>(),
            [false, false, false, false, false, false, false, true]
        );
        // four real values among them
        let v = [Some(1.0), None, Some(1.1), Some(0.9), None, None, None, Some(50.0)];
        assert_eq!(stand_out(&v), [0.0; 8]);
        assert_eq!(stand_out(&[]), [0f64; 0]);
    }
}
