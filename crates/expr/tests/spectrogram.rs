use std::f64::consts::PI;

use tlmbench_expr::spectrogram::{Ask, HEADER, MAX_COLS, Source, Spectrogram, encode, spectrogram};

const S: i64 = 1_000_000_000;

/// Samples in memory; those in `absent` are not held.
struct Mem {
    t: Vec<i64>,
    v: Vec<f64>,
    absent: std::ops::Range<usize>,
}

impl Source for Mem {
    fn lower_bound(&self, t: i64) -> usize {
        self.t.partition_point(|&x| x < t)
    }
    fn times(&self, a: usize, b: usize) -> Vec<i64> {
        self.t[a..b].to_vec()
    }
    fn values(&self, a: usize, b: usize) -> Option<Vec<f64>> {
        (b <= self.absent.start || a >= self.absent.end || self.absent.is_empty()).then(|| self.v[a..b].to_vec())
    }
}

/// `n` samples at `rate` of `f` (the time in seconds).
fn mem(n: usize, rate: f64, f: impl Fn(f64) -> f64) -> Mem {
    let t: Vec<i64> = (0..n).map(|i| (i as f64 / rate * 1e9).round() as i64).collect();
    Mem { v: t.iter().map(|&t| f(t as f64 / 1e9)).collect(), t, absent: 0..0 }
}

fn sine(hz: f64, t: f64) -> f64 {
    (2.0 * PI * hz * t).sin()
}

fn ask(cols: usize, rows: usize) -> Ask {
    Ask { cols, rows, ..Ask::default() }
}

fn of(m: &Mem, rate: f64, span: (i64, i64), a: &Ask) -> Spectrogram {
    spectrogram(m, 1.0 / rate, span, |t| t, a).unwrap()
}

/// Column `j`'s strongest frequency (the middle of its row) and amplitude above the lowest row.
fn top(s: &Spectrogram, j: usize) -> (f64, f32) {
    let c = &s.amp[j * s.rows..(j + 1) * s.rows];
    let r = (1..s.rows).fold(1, |p, r| if c[r] > c[p] { r } else { p });
    (s.hz.0 + (r as f64 + 0.5) * (s.hz.1 - s.hz.0) / s.rows as f64, c[r])
}

fn blank(s: &Spectrogram, j: usize) -> bool {
    s.amp[j * s.rows..(j + 1) * s.rows].iter().all(|a| a.is_nan())
}

#[test]
fn a_tone_that_changes_shows_when_it_did() {
    // 60 s at 1 kHz on an offset: 50 Hz of amplitude 2, then 200 Hz of amplitude 1
    let m = mem(60_000, 1000.0, |t| 7.0 + if t < 30.0 { 2.0 * sine(50.0, t) } else { sine(200.0, t) });
    let s = of(&m, 1000.0, (0, 60 * S), &ask(300, 200));
    assert_eq!((s.cols, s.window, s.rate, s.read), (300, 512, 1000.0, 1.0));
    // 257 bins in at most 200 rows: two to a row
    assert_eq!((s.rows, s.amp.len()), (129, 300 * 129));
    let a_row = (s.hz.1 - s.hz.0) / s.rows as f64;
    for j in 0..300 {
        let (hz, a) = top(&s, j);
        let (want, amp) = if j < 150 { (50.0, 2.0) } else { (200.0, 1.0) };
        // the two columns at the change hold both
        if !(148..152).contains(&j) {
            assert!((hz - want).abs() <= a_row, "column {j}: {hz}");
            assert!((0.8 * amp..1.05 * amp).contains(&a), "column {j}, the ends of the recording too: {a}");
        }
    }
    let (t, hz, a) = s.peak.unwrap();
    assert!(t < 31 * S && (hz - 50.0).abs() < 2.0 && a > 1.7, "{t} {hz} {a}");
    // the offset is gone
    assert!(s.amp[10 * s.rows] < 0.2, "{}", s.amp[10 * s.rows]);
}

#[test]
fn the_window_and_the_frequencies_asked_for() {
    let m = mem(60_000, 1000.0, |t| sine(50.0, t) + sine(52.0, t));
    let span = (0, 60 * S);
    // 4096 samples tell 50 and 52 Hz apart, 256 don't
    let long = of(&m, 1000.0, span, &Ask { window: Some(5000), hz: Some((40.0, 60.0)), ..ask(100, 200) });
    assert_eq!(long.window, 4096, "the power of two in what was asked");
    assert!(long.hz.0 > 39.0 && long.hz.1 < 61.0, "{:?}", long.hz);
    let at =
        |s: &Spectrogram, hz: f64| s.amp[50 * s.rows + ((hz - s.hz.0) / (s.hz.1 - s.hz.0) * s.rows as f64) as usize];
    assert!(at(&long, 50.0) > 0.7 && at(&long, 52.0) > 0.7 && at(&long, 51.0) < 0.3);
    let short = of(&m, 1000.0, span, &Ask { window: Some(256), ..ask(100, 200) });
    assert_eq!((short.window, short.rows), (256, 129));
    // never more than the view holds, never under 16
    assert_eq!(of(&m, 1000.0, (0, S), &Ask { window: Some(16384), ..ask(100, 200) }).window, 512);
    assert_eq!(of(&m, 1000.0, (0, S), &Ask { window: Some(3), ..ask(100, 200) }).window, 16);
    // a range the wrong way round is every frequency; one past the end is the last ones
    assert_eq!(of(&m, 1000.0, span, &Ask { hz: Some((60.0, 40.0)), ..ask(100, 200) }).rows, 129);
    assert_eq!(of(&m, 1000.0, span, &Ask { hz: Some((900.0, 1000.0)), ..ask(100, 200) }).rows, 1);
    // no more columns than an eighth of a window apart, none at all asked is one
    let few = of(&m, 1000.0, (0, S), &ask(5000, 0));
    assert_eq!((few.cols, few.rows, few.window), (1000usize.div_ceil(64 / 8).min(MAX_COLS), 1, 64));
    assert_eq!(of(&m, 1000.0, span, &ask(0, 10)).cols, 1);
}

#[test]
fn a_view_under_16_samples_has_none() {
    let m = mem(1000, 100.0, |t| sine(5.0, t));
    let try_ = |t0: i64, t1: i64, step: f64| spectrogram(&m, step, (t0, t1), |t| t, &ask(10, 10));
    assert!(try_(0, S / 10, 0.01).is_none());
    assert!(try_(S, S, 0.01).is_none() && try_(2 * S, S, 0.01).is_none());
    assert!(try_(0, S, 0.0).is_none() && try_(0, S, f64::NAN).is_none());
    assert!(try_(0, S / 5, 0.01).is_some());
}

#[test]
fn gaps_and_missing_samples_are_blank() {
    // 20 s at 1 kHz with nothing from 8 to 12 s
    let mut m = mem(20_000, 1000.0, |t| sine(100.0, t));
    let keep = |t: &i64| !(8 * S..12 * S).contains(t);
    m.v = m.t.iter().zip(&m.v).filter(|(t, _)| keep(t)).map(|(_, v)| *v).collect();
    m.t.retain(keep);
    let s = of(&m, 1000.0, (0, 20 * S), &ask(200, 100));
    assert!((85..115).all(|j| blank(&s, j)), "the gap");
    // up to its edges the tone is whole: a window reads the half that is there, at its full amplitude
    for j in [0, 78, 79, 120, 121, 199] {
        let (hz, a) = top(&s, j);
        assert!((hz - 100.0).abs() < 4.0 && (0.8..1.1).contains(&a), "column {j}: {hz} Hz, {a}");
    }
    // the same where the values are missing but the samples are there, and past both ends of the recording
    let mut m = mem(20_000, 1000.0, |t| if (8.0..12.0).contains(&t) { f64::NAN } else { sine(100.0, t) });
    m.v[3] = f64::INFINITY;
    let s = of(&m, 1000.0, (-10 * S, 30 * S), &ask(400, 100));
    assert!((185..215).all(|j| blank(&s, j)) && (0..98).all(|j| blank(&s, j)) && (302..400).all(|j| blank(&s, j)));
    assert!(!blank(&s, 101) && !blank(&s, 298));
    // a channel with no value at all has no peak
    let none = of(&mem(1000, 100.0, |_| f64::NAN), 100.0, (0, 10 * S), &ask(20, 20));
    assert!(none.peak.is_none() && none.amp.iter().all(|a| a.is_nan()));
}

#[test]
fn a_tone_has_no_false_lines_beside_it() {
    // 3 kHz stamped in whole nanoseconds, windows starting anywhere between two samples; then with every 50th sample lost
    let whole = mem(60_000, 3000.0, |t| sine(700.0, t));
    let mut lost = mem(60_000, 3000.0, |t| sine(700.0, t));
    let keep: Vec<bool> = (0..60_000).map(|i| i % 50 != 7).collect();
    let mut k = keep.iter();
    lost.v.retain(|_| *k.next().unwrap());
    let mut k = keep.iter();
    lost.t.retain(|_| *k.next().unwrap());
    for (m, most) in [(&whole, 1e-3), (&lost, 0.06)] {
        for late in [0, 83_333, 166_666, 166_667, 250_000] {
            let s = of(m, 3000.0, (2 * S + late, 18 * S + late), &ask(50, 200));
            let df = (s.hz.1 - s.hz.0) / s.rows as f64;
            for (at, a) in s.amp.iter().enumerate() {
                let hz = s.hz.0 + ((at % s.rows) as f64 + 0.5) * df;
                assert!((hz - 700.0).abs() < 80.0 || *a < most, "{late} ns late: {a} at {hz} Hz");
            }
        }
    }
}

#[test]
fn a_channel_that_never_changes_shows_nothing() {
    // rounding left 1e-14 here and there, which the colours, relative to the strongest, would have drawn as a pattern
    for v in [5.0, 0.1, -1e9, 0.0] {
        let s = of(&mem(10_000, 1000.0, |_| v), 1000.0, (S, 9 * S), &ask(50, 100));
        assert!(s.peak.is_none() && s.amp.iter().all(|a| *a == 0.0), "{v}: {:?}", s.peak);
    }
    // a faint tone on a large offset is still the signal's
    let s = of(&mem(10_000, 1000.0, |t| 1e6 + 1e-6 * sine(100.0, t)), 1000.0, (S, 9 * S), &ask(50, 100));
    let (hz, a) = top(&s, 25);
    assert!((hz - 100.0).abs() < 10.0 && (0.5e-6..1.2e-6).contains(&a), "{hz} Hz, {a}");
}

#[test]
fn samples_that_are_not_held_are_never_drawn() {
    let mut m = mem(20_000, 1000.0, |t| sine(100.0, t));
    m.absent = 8_000..12_000;
    let s = of(&m, 1000.0, (0, 20 * S), &ask(200, 100));
    // a window that reads even one of them is blank
    assert!((79..121).all(|j| blank(&s, j)) && !blank(&s, 75) && !blank(&s, 125));
    // and a burst 100 times faster than the rest is not thinned out
    let mut m = mem(2_000, 100.0, |t| sine(10.0, t));
    let burst: Vec<i64> = (0..100_000).map(|i| 10 * S + i * 10_000).collect();
    let at = m.t.partition_point(|&t| t < 10 * S);
    m.t.splice(at..at + 100, burst.iter().copied());
    m.v.splice(at..at + 100, burst.iter().map(|&t| sine(10.0, t as f64 / 1e9)));
    let s = of(&m, 100.0, (0, 20 * S), &Ask { window: Some(64), ..ask(200, 100) });
    assert!(blank(&s, 105) && !blank(&s, 50) && !blank(&s, 150));
}

#[test]
fn a_long_view_reads_part_and_says_so() {
    // 20M samples: more than one reply transforms
    struct Tone;
    impl Source for Tone {
        fn lower_bound(&self, t: i64) -> usize {
            (t.max(0) as usize).div_ceil(1000).min(20_000_000)
        }
        fn times(&self, a: usize, b: usize) -> Vec<i64> {
            (a..b).map(|i| i as i64 * 1000).collect()
        }
        fn values(&self, a: usize, b: usize) -> Option<Vec<f64>> {
            Some((a..b).map(|i| sine(0.125, i as f64)).collect())
        }
    }
    let s = spectrogram(&Tone, 1e-6, (0, 20 * S), |t| t, &ask(300, 100)).unwrap();
    assert_eq!((s.cols, s.window), (300, 4096));
    assert!((0.1..0.25).contains(&s.read), "{}", s.read);
    assert!((0..300).all(|j| (top(&s, j).0 - 125_000.0).abs() < 6000.0));
}

#[test]
fn another_clock_places_each_column_by_its_own_time() {
    // the recording's clock starts 100 s before the view's and its first half runs twice as fast
    let m = mem(40_000, 1000.0, |t| if t < 20.0 { sine(50.0, t) } else { sine(200.0, t) });
    let own = |t: i64| if t < 110 * S { 2 * (t - 100 * S) } else { t - 90 * S };
    let s = spectrogram(&m, 0.001, (100 * S, 130 * S), own, &ask(300, 100)).unwrap();
    for (j, want) in [(20, 50.0), (95, 50.0), (105, 200.0), (290, 200.0)] {
        assert!((top(&s, j).0 - want).abs() < 4.0, "column {j}: {}", top(&s, j).0);
    }
    assert!((100 * S..130 * S).contains(&s.peak.unwrap().0), "the peak is on the view's clock");
}

#[test]
fn the_reply_in_bytes() {
    let m = mem(1000, 100.0, |t| 3.0 * sine(20.0, t));
    let s = of(&m, 100.0, (0, 10 * S), &ask(50, 50));
    let b = encode(Some(&s), (0, 10 * S));
    assert_eq!((&b[..4], b.len()), (&b"TLMG"[..], HEADER + 4 * s.amp.len()));
    let u = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap()) as usize;
    let f = |at: usize| f64::from_le_bytes(b[at..at + 8].try_into().unwrap());
    let i = |at: usize| i64::from_le_bytes(b[at..at + 8].try_into().unwrap());
    assert_eq!([u(4), u(8), u(12), u(16)], [s.cols, s.rows, s.window, 1]);
    assert_eq!([i(24), i(32)], [0, 10 * S]);
    assert_eq!([f(40), f(48), f(56), f(64)], [100.0, s.hz.0, s.hz.1, 1.0]);
    let (t, hz, a) = s.peak.unwrap();
    assert_eq!((i(72), f(80), f(88)), (t, hz, a));
    assert_eq!(f32::from_le_bytes(b[HEADER..HEADER + 4].try_into().unwrap()).to_bits(), s.amp[0].to_bits());
    let none = encode(None, (5, 6));
    assert_eq!((none.len(), &none[4..24]), (HEADER, &[0u8; 20][..]));
}

/// The ask as a page sends it.
#[test]
fn an_ask_reads_from_json_like_text() {
    let a: Ask = toml::from_str("cols = 300\nrows = 200").unwrap();
    assert_eq!((a.cols, a.rows, a.window, a.hz), (300, 200, None, None));
    let a: Ask = toml::from_str("cols = 1\nrows = 2\nwindow = 1024\nhz = [10.0, 50.0]").unwrap();
    assert_eq!((a.window, a.hz), (Some(1024), Some((10.0, 50.0))));
}
