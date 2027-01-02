use std::f64::consts::PI;

use tlmbench_expr::spectrogram::{Ask, HEADER, MAX_COLS, Source, Spectrogram, encode, spectrogram, spectrum_of};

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
    // the rate given counts only where the view has too few samples to say
    assert!(try_(0, S, 0.0).is_some_and(|s| s.rate == 100.0) && try_(-S, S / 10, 0.01).is_some());
    assert!(try_(-S, S / 10, 0.0).is_none() && try_(-S, S / 10, f64::NAN).is_none());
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
    assert!(s.absent && s.uneven == 0.0);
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
    assert_eq!((u(20), f(96)), (0, 0.0));
    let left = encode(Some(&Spectrogram { uneven: 0.25, absent: true, ..s }), (0, 10 * S));
    assert_eq!((left[20], &left[96..104]), (1, &0.25f64.to_le_bytes()[..]));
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

/// Samples at the times `t` of `f`.
fn at_times(t: Vec<i64>, f: impl Fn(f64) -> f64) -> Mem {
    Mem { v: t.iter().map(|&t| f(t as f64 / 1e9)).collect(), t, absent: 0..0 }
}

/// Each drawn column's strongest amplitude more than `off` Hz from `hz`, and how many columns are drawn.
fn beside(s: &Spectrogram, hz: f64, off: f64) -> (f32, usize) {
    let df = (s.hz.1 - s.hz.0) / s.rows as f64;
    let far = |r: usize| (s.hz.0 + (r as f64 + 0.5) * df - hz).abs() > off;
    let drawn: Vec<usize> = (0..s.cols).filter(|j| !blank(s, *j)).collect();
    let most = drawn.iter().flat_map(|&j| (1..s.rows).filter(|r| far(*r)).map(move |r| s.amp[j * s.rows + r]));
    (most.fold(0.0, f32::max), drawn.len())
}

#[test]
fn a_recording_at_two_rates_never_shows_a_false_frequency() {
    // 30 s at 1 kHz with a 400 Hz tone, then 30 s at 100 Hz with one of 20 Hz
    let t: Vec<i64> = (0..30_000).map(|i| i * S / 1000).chain((0..3000).map(|i| 30 * S + i * S / 100)).collect();
    let m = at_times(t, |t| if t < 30.0 { sine(400.0, t) } else { sine(20.0, t) });
    let s = of(&m, 550.0, (0, 60 * S), &ask(200, 200));
    assert!((s.rate - 1000.0).abs() < 1e-6, "{}", s.rate);
    assert!((0..98).all(|j| (top(&s, j).0 - 400.0).abs() < 8.0) && (104..200).all(|j| blank(&s, j)));
    assert!((0.48..0.52).contains(&s.uneven) && !s.absent, "{}", s.uneven);
    // zoomed in, each part is read at its own rate, whole
    for (span, rate, hz) in [((5 * S, 10 * S), 1000.0, 400.0), ((40 * S, 50 * S), 100.0, 20.0)] {
        let s = of(&m, 550.0, span, &ask(200, 200));
        let (most, drawn) = beside(&s, hz, rate / 20.0);
        assert!((s.rate - rate).abs() < 1e-6 && s.uneven == 0.0 && drawn == s.cols, "{}", s.rate);
        assert!((s.peak.unwrap().1 - hz).abs() < rate / 50.0 && most < 0.01, "{:?} {most}", s.peak);
    }
    // the slower part is most of the time, whatever its share of the samples
    let s = of(&m, 550.0, (25 * S, 60 * S), &ask(200, 200));
    assert!((s.rate - 100.0).abs() < 1e-6 && (top(&s, 100).0 - 20.0).abs() < 1.0 && blank(&s, 5));
}

#[test]
fn samples_stamped_many_at_a_time_are_spread() {
    // 1 kHz, a stamp for each packet of 10, 7 or 100; the tone is at the sample's own time
    for packet in [10i64, 7, 100] {
        let n = 60_000 / packet * packet;
        let mut m = mem(n as usize, 1000.0, |t| sine(130.0, t));
        m.t = (0..n).map(|i| i / packet * packet * S / 1000).collect();
        for span in [(0, 60 * S), (20 * S + 1_234_567, 31 * S)] {
            let s = of(&m, 1000.0, span, &ask(200, 200));
            let (most, drawn) = beside(&s, 130.0, 25.0);
            assert!((s.rate - 1000.0).abs() < 1.0 && s.uneven == 0.0, "{packet}: {} {}", s.rate, s.uneven);
            assert!((s.peak.unwrap().1 - 130.0).abs() < 4.0 && most < 0.06, "{packet}: {:?} {most}", s.peak);
            assert!(drawn >= s.cols - 1, "{packet}: {drawn} of {}", s.cols);
        }
    }
    // a window shorter than a packet has the samples stamped before it
    let n = 60_000i64;
    let mut m = mem(n as usize, 1000.0, |t| sine(130.0, t));
    m.t = (0..n).map(|i| i / 100 * 100 * S / 1000).collect();
    let s = of(&m, 1000.0, (10 * S, 20 * S), &Ask { window: Some(64), ..ask(300, 33) });
    let (most, drawn) = beside(&s, 130.0, 60.0);
    assert!(most < 0.1 && drawn == s.cols && s.uneven == 0.0, "{most}, {drawn} of {}", s.cols);
    // the same with 20 s lost: the gap doesn't change the pace
    let mut m = mem(60_000, 1000.0, |t| sine(130.0, t));
    m.t = (0..60_000i64).map(|i| i / 10 * 10 * S / 1000 + if i < 30_000 { 0 } else { 20 * S }).collect();
    let s = of(&m, 750.0, (0, 80 * S), &ask(200, 200));
    assert!((s.rate - 1000.0).abs() < 2.0 && (s.peak.unwrap().1 - 130.0).abs() < 4.0, "{} {:?}", s.rate, s.peak);
    // 1500 Hz in whole milliseconds: one or two to a stamp
    let m = mem(90_000, 1500.0, |t| sine(130.0, t));
    let m = Mem { t: m.t.iter().map(|t| t / 1_000_000 * 1_000_000).collect(), ..m };
    let s = of(&m, 1500.0, (5 * S, 55 * S), &ask(200, 200));
    assert!(
        (s.rate - 1500.0).abs() < 0.5 && beside(&s, 130.0, 25.0).0 < 0.06,
        "{} {:?}",
        s.rate,
        beside(&s, 130.0, 25.0)
    );
    // every sample at one time has no pace: the rate given says it, and nothing is drawn
    let m = Mem { t: vec![5 * S; 1000], v: (0..1000).map(f64::from).collect(), absent: 0..0 };
    let s = of(&m, 100.0, (0, 10 * S), &ask(50, 50));
    assert!(s.peak.is_none() && (0..s.cols).all(|j| blank(&s, j)));
}

#[test]
fn rounded_or_jittery_stamps_leave_no_stripes() {
    // what a tone shows beside itself at most, in any column: 300 and 64 Hz rounded, 1 kHz with up to 20% of jitter
    let wobble = |i: i64| (i * 7_919 % 1000 - 500) as f64 / 500.0;
    let round = |n: i64, rate: f64, to: i64| -> Vec<i64> {
        (0..n).map(|i| ((i as f64 / rate * 1e9) as i64 + to / 2) / to * to).collect()
    };
    let shaky =
        |part: f64| -> Vec<i64> { (0..60_000).map(|i| ((i as f64 + part * wobble(i)) * 1e6) as i64 + S).collect() };
    for (t, rate) in [
        (round(18_000, 300.0, 1_000_000), 300.0),
        (round(4000, 64.0, 10_000_000), 64.0),
        (shaky(0.1), 1000.0),
        (shaky(0.2), 1000.0),
    ] {
        // the values are of the even times, so that only how they are read can add to the tone
        let n = t.len();
        let m = Mem { t, ..mem(n, rate, |t| sine(rate / 5.0, t)) };
        let end = m.t[n - 1];
        for late in [0, 1, 2, 3] {
            let from = 2 * S + (late as f64 * 0.25e9 / rate) as i64;
            let s = of(&m, rate, (from, end - 2 * S), &ask(300, 200));
            let (most, drawn) = beside(&s, rate / 5.0, rate / 25.0);
            assert!(most < 0.01 && drawn == s.cols, "{rate} Hz, {late}: {most}, {drawn} of {}", s.cols);
        }
    }
}

#[test]
fn a_channel_logged_less_often_is_read_at_its_own_rate() {
    // 1 kHz rows of which every 2nd, 4th or 50th has a value, the first one on an odd row
    for every in [2usize, 4, 50] {
        let hz = 1000.0 / every as f64;
        let mut m = mem(120_000, 1000.0, |t| sine(hz / 10.0, t));
        (0..120_000).filter(|i| i % every != 1).for_each(|i| m.v[i] = f64::NAN);
        let s = of(&m, 1000.0, (5 * S, 115 * S), &ask(300, 200));
        let (most, drawn) = beside(&s, hz / 10.0, hz / 20.0);
        assert!((s.rate - hz).abs() < 1e-6 && drawn == s.cols, "{every}: {} {drawn} of {}", s.rate, s.cols);
        assert!(most < 0.02 && (s.peak.unwrap().1 - hz / 10.0).abs() < hz / 50.0, "{every}: {most} {:?}", s.peak);
        // the values in view count, not the rows
        let few = Ask { window: Some(16), ..ask(10, 10) };
        let span = |values: i64| (S, S + values * every as i64 * S / 1000);
        assert!(spectrogram(&m, 0.001, span(15), |t| t, &few).is_none_or(|s| s.rate > hz), "{every}");
        assert_eq!(spectrogram(&m, 0.001, span(40), |t| t, &few).map(|s| s.window), Some(16));
    }
}

#[test]
fn what_comes_at_random_is_left_blank_and_said() {
    // as many samples as at 1 kHz, at times of no pace at all
    let (mut x, mut t) = (1u64, 0i64);
    let times = (0..60_000).map(|_| {
        x = x.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        t += (-((x >> 11) as f64 / (1u64 << 53) as f64).max(1e-12).ln() * 1e6) as i64;
        t
    });
    let m = at_times(times.collect(), |t| sine(50.0, t));
    let s = of(&m, 1000.0, (S, 50 * S), &ask(200, 100));
    assert!(s.uneven > 0.95, "{}", s.uneven);
}

/// Where a click of 5 samples at `at` seconds shows: the columns whose top row holds something.
fn click(at: f64, a: &Ask) -> (Vec<usize>, Spectrogram) {
    let m = mem(60_000, 1000.0, |t| if (at..at + 0.005).contains(&t) { 1.0 } else { 0.0 });
    let s = of(&m, 1000.0, (0, 60 * S), a);
    ((0..s.cols).filter(|j| s.amp[j * s.rows + s.rows / 8] > 1e-3).collect(), s)
}

#[test]
fn a_click_shows_in_its_own_column_wherever_it_falls() {
    // 100 columns of 0.6 s, windows of 64 samples: about 19 to a column
    let a = Ask { window: Some(64), ..ask(100, 64) };
    for k in 0..40 {
        let at = 30.0 + 0.6 * f64::from(k) / 40.0;
        let (got, s) = click(at, &a);
        // the windows half over each other: it is never where all of them are weak
        let most = s.amp[50 * s.rows..51 * s.rows].iter().fold(0.0, |p: f32, a| p.max(*a));
        assert!(most > 0.14, "{at} s: {most}");
        assert!(got.contains(&50) && got.iter().all(|j| (49..=51).contains(j)), "{at} s: {got:?}");
        // well inside the column it is in no other
        assert!(!(4..36).contains(&k) || got == [50], "{at} s: {got:?}");
    }
    // columns closer than their window is long: the strongest is the one whose middle the click is at
    for k in 0..8 {
        let at = 30.0 + 0.01 * f64::from(k);
        let (_, s) = click(at, &Ask { window: Some(512), ..ask(900, 64) });
        let row = |j: usize| s.amp[j * s.rows + 4];
        let most = (0..s.cols).fold(0, |p, j| if row(j) > row(p) { j } else { p });
        let middle = (most as f64 + 0.5) * 60.0 / s.cols as f64;
        assert!((middle - at - 0.0025).abs() <= 30.0 / s.cols as f64 + 0.001, "{at} s: {middle} s");
    }
}

#[test]
fn gaps_and_lost_samples_leave_the_axis_and_the_window_as_they_are() {
    // a sweep of 50 to 500 Hz over 60 s at 2 kHz, whole; without 2 s, 20 s, and five stretches of it; and with one sample
    // in 500 lost. The mean rate of each is another.
    let sweep = |t: f64| (2.0 * PI * (50.0 * t + 3.75 * t * t)).sin();
    let out: [&dyn Fn(i64) -> bool; 5] = [
        &|_| false,
        &|i| (58_000..62_000).contains(&i),
        &|i| (30_000..70_000).contains(&i),
        &|i| i % 20_000 > 17_000,
        &|i| i % 500 == 77,
    ];
    for (k, out) in out.iter().enumerate() {
        let m = at_times((0..120_000).filter(|i| !out(*i)).map(|i| i * S / 2000).collect(), sweep);
        for (t0, t1) in [(0, 60), (8, 41)] {
            let s = of(&m, 2000.0, (t0 * S, t1 * S), &Ask { window: Some(1024), ..ask(400, 300) });
            assert!((s.rate - 2000.0).abs() < 1e-6 && s.window == 1024, "{k}: {}", s.rate);
            assert!((s.hz.1 - 1000.0).abs() < 5.0 && s.uneven < 0.02, "{k}: {:?} {}", s.hz, s.uneven);
            for j in (0..s.cols).filter(|j| !blank(&s, *j)) {
                let t = t0 as f64 + (j as f64 + 0.5) * (t1 - t0) as f64 / s.cols as f64;
                // (a window that a gap cuts short tells frequencies apart less well)
                let at = (t * 2000.0) as i64;
                let whole = (at - 540..at + 540).all(|i| (0..120_000).contains(&i) && (k == 4 || !out(i)));
                let most = if whole { 0.01 } else { 0.05 };
                for r in 1..s.rows {
                    let hz = s.hz.0 + (r as f64 + 0.5) * (s.hz.1 - s.hz.0) / s.rows as f64;
                    let a = s.amp[j * s.rows + r];
                    let near = (hz - (50.0 + 7.5 * t)).abs() < 100.0;
                    assert!(near || a < most, "{k}, {t:.2} s: {a} at {hz} Hz");
                }
            }
        }
    }
    // one sample in seven lost at random is still drawn; the rate of most of the time holds, whatever a gap adds to it
    let m = at_times((0..60_000).filter(|i| i * 7_919 % 1009 > 144).map(|i| i * S / 1000).collect(), |t| sine(20.0, t));
    let s = of(&m, 850.0, (S, 59 * S), &ask(100, 100));
    assert!((s.rate - 1000.0).abs() < 1e-6 && s.uneven == 0.0 && beside(&s, 20.0, 10.0).1 == s.cols, "{}", s.uneven);
    let t = (0..10_000).map(|i| i * S / 1000).chain((0..500).map(|i| 110 * S + i * S / 100));
    let s = of(&at_times(t.collect(), |t| sine(20.0, t)), 90.0, (0, 115 * S), &ask(100, 100));
    assert!((s.rate - 1000.0).abs() < 1e-6, "{}", s.rate);
}

#[test]
fn a_window_reaches_over_a_few_lost_samples_and_no_further() {
    // 1 kHz with `lost` samples gone at the crest of a slow tone
    let of_lost = |lost: i64| {
        let there = (0..20_000).filter(|i| !(10_050..10_050 + lost).contains(i));
        let m = at_times(there.map(|i| i * S / 1000).collect(), |t| sine(5.0, t));
        of(&m, 1000.0, (5 * S, 15 * S), &Ask { window: Some(512), ..ask(150, 256) })
    };
    // places up to 4 steps from a sample take it: as nothing, they would show as a click of 0.05
    let (most, drawn) = beside(&of_lost(6), 5.0, 50.0);
    assert!(most < 0.01 && drawn == 150, "{most}, {drawn}");
    // a gap is a gap: blank from where half a window is missing, and not taken for another rate
    let s = of_lost(1000);
    let holes = (0..150).filter(|j| blank(&s, *j)).count();
    assert!((14..=16).contains(&holes) && s.uneven == 0.0, "{holes} {}", s.uneven);
}

#[test]
fn the_frequencies_at_the_edges() {
    // a tone at half the rate is one bin and has no mirror: its amplitude isn't doubled
    let n = 20_000;
    let m = Mem { v: (0..n).map(|i| if i % 2 == 0 { 1.0 } else { -1.0 }).collect(), ..mem(n, 1000.0, |_| 0.0) };
    let s = of(&m, 1000.0, (0, 20 * S), &Ask { window: Some(64), ..ask(20, 1000) });
    assert_eq!((s.window, s.rows), (64, 33));
    let last = s.amp[10 * s.rows + 32];
    assert!((last - 1.0).abs() < 1e-6, "{last}");
    // rows are centred on their frequencies: 15.625 Hz apart, so from half of one under 0 to half of one over 500
    assert!((s.hz.0 + 7.8125).abs() < 1e-9 && (s.hz.1 - 507.8125).abs() < 1e-9, "{:?}", s.hz);
    // a range ends with the frequency asked for, rows of more than one included
    let s = of(&m, 1000.0, (0, 20 * S), &Ask { window: Some(64), hz: Some((250.0, 500.0)), ..ask(20, 1000) });
    assert!((s.rows, s.hz) == (17, (242.1875, 507.8125)) && s.amp[10 * 17 + 16] > 0.99, "{} {:?}", s.rows, s.hz);
    let s = of(&m, 1000.0, (0, 20 * S), &Ask { window: Some(64), ..ask(20, 8) });
    assert!(s.rows == 7 && s.amp[10 * 7 + 6] > 0.99, "{}", s.rows);
}

#[test]
fn no_ask_is_answered_with_more_than_it_can_read() {
    // counts what is read, whatever is asked
    struct Counted(Mem, std::cell::Cell<usize>);
    impl Source for Counted {
        fn lower_bound(&self, t: i64) -> usize {
            self.0.lower_bound(t)
        }
        fn times(&self, a: usize, b: usize) -> Vec<i64> {
            self.0.times(a, b)
        }
        fn values(&self, a: usize, b: usize) -> Option<Vec<f64>> {
            self.1.set(self.1.get() + b - a);
            self.0.values(a, b)
        }
    }
    let read = |m: Mem, a: &Ask| {
        let m = Counted(m, 0.into());
        let end = *m.0.t.last().unwrap();
        let s = spectrogram(&m, 0.001, (0, end), |t| t, a).unwrap();
        (s, m.1.get())
    };
    let limit = 1 << 22;
    // the longest window in the most columns
    let big = || Ask { window: Some(16384), ..ask(5000, 5000) };
    let (s, n) = read(mem(3_000_000, 1000.0, |t| sine(50.0, t)), &big());
    assert!((s.cols, s.rows) == (256, 1024.min(s.rows)) && n < limit + limit / 8, "{} columns, {n}", s.cols);
    assert!(s.rows <= 1024);
    let (s, _) = read(mem(300_000, 1000.0, |t| sine(50.0, t)), &Ask { window: Some(256), ..ask(5000, 5000) });
    assert_eq!(s.cols, MAX_COLS);
    // a stretch 60 times denser than the rest is given up before it is read
    let t = (0..100_000).map(|i| i * S / 1000).chain((0..600_000).map(|i| 100 * S + i * S / 60_000)).collect();
    let (s, n) = read(at_times(t, |t| sine(50.0, t)), &Ask { window: Some(4096), ..ask(1000, 500) });
    assert!((s.rate - 1000.0).abs() < 1e-6 && s.uneven > 0.0 && n < limit + limit / 4, "{} {} {n}", s.rate, s.uneven);
    // a value in every 100th sample of 50 million: more samples to a value are read, up to four times as many in all, in
    // windows short enough for a few hundred columns
    struct Few(std::cell::Cell<usize>);
    impl Source for Few {
        fn lower_bound(&self, t: i64) -> usize {
            (t.max(0) as usize).div_ceil(1_000_000).min(50_000_000)
        }
        fn times(&self, a: usize, b: usize) -> Vec<i64> {
            (a..b).map(|i| i as i64 * 1_000_000).collect()
        }
        fn values(&self, a: usize, b: usize) -> Option<Vec<f64>> {
            self.0.set(self.0.get() + b - a);
            Some((a..b).map(|i| if i % 100 == 3 { sine(1.0, i as f64 / 1000.0) } else { f64::NAN }).collect())
        }
    }
    let few = Few(0.into());
    let s = spectrogram(&few, 0.001, (0, 50_000 * S), |t| t, &ask(1000, 500)).unwrap();
    assert!((300..400).contains(&s.cols) && s.window == 512 && few.0.get() < 5 * limit, "{} {}", s.cols, few.0.get());
    assert!((s.peak.unwrap().1 - 1.0).abs() < 0.1 && s.read < 1.0, "{:?}", s.peak);
}

/// The strongest of a spectrum and its frequency, and the strongest more than `off` Hz from there.
fn peak_of(m: &Mem, usual: f64, span: (i64, i64)) -> (f64, f64, f64, f64) {
    let s = spectrum_of(m, 1.0 / usual, span, 16384).unwrap();
    let far = |k: usize| (k as f64 * s.df - s.peak_hz).abs() > s.nyquist / 20.0;
    let rest = (1..s.mag.len()).filter(|k| far(*k)).map(|k| s.mag[k]).fold(0.0, f64::max);
    (s.nyquist, s.peak_hz, s.peak_amp, rest)
}

#[test]
fn a_spectrum_is_read_at_the_pace_of_its_window() {
    // 120 Hz at 2 kHz with 2 s lost, in the window or beside it: no false lines, and the axis ends at half the rate
    let m = at_times((0..120_000).filter(|i| !(58_000..62_000).contains(i)).map(|i| i * S / 2000).collect(), |t| {
        sine(120.0, t)
    });
    for span in [(0, 60 * S), (8 * S, 33 * S), (29 * S, 60 * S), (40 * S, 50 * S)] {
        let (top, hz, a, rest) = peak_of(&m, 1933.3, span);
        assert!((top - 1000.0).abs() < 1e-6 && (hz - 120.0).abs() < 0.2, "{top} {hz}");
        assert!((0.3..1.01).contains(&a) && rest < 0.005, "{a} {rest}");
    }
    // a gap of 2.5 s and more in the middle leaves under half of a window of 16,384 samples at 4 kHz: none
    let m = at_times((0..80_000).filter(|i| !(30_000..50_000).contains(i)).map(|i| i * S / 4000).collect(), |t| {
        sine(120.0, t)
    });
    assert!(spectrum_of(&m, 1.0 / 3000.0, (0, 20 * S), 16384).is_none());
    // 1 kHz, then 100 Hz for longer: the window is in the slow part, in the fast one, or over both
    let t = (0..30_000).map(|i| i * S / 1000).chain((0..30_000).map(|i| 30 * S + i * S / 100)).collect();
    let m = at_times(t, |t| if t < 30.0 { sine(400.0, t) } else { sine(20.0, t) });
    for (span, rate, hz) in [((0, 330 * S), 100.0, 20.0), ((2 * S, 20 * S), 1000.0, 400.0)] {
        let (top, got, a, rest) = peak_of(&m, 181.8, span);
        assert!(
            (top - rate / 2.0).abs() < 1e-6 && (got - hz).abs() < 0.2 && a > 0.8 && rest < 0.005,
            "{top} {got} {a} {rest}"
        );
    }
    assert!(spectrum_of(&m, 1.0 / 181.8, (20 * S, 42 * S), 16384).is_none(), "half at ten times the rate of the rest");
    // the pace of the window counts, not the one of most of the view
    let parts = [(0, 1000i64, 100), (10, 11_000, 1000), (21, 1000, 100)];
    let t = parts.iter().flat_map(|&(from, n, rate)| (0..n).map(move |i| from * S + i * S / rate)).collect();
    let (top, hz, ..) = peak_of(&at_times(t, |t| sine(400.0, t)), 400.0, (0, 31 * S));
    assert!((top - 500.0).abs() < 1e-6 && (hz - 400.0).abs() < 0.2, "{top} {hz}");
    // stamps shared by 10, and a value in every 4th row
    let mut shared = mem(60_000, 1000.0, |t| sine(130.0, t));
    shared.t = (0..60_000).map(|i| i / 10 * 10 * S / 1000).collect();
    let mut few = mem(60_000, 1000.0, |t| sine(30.0, t));
    (0..60_000).filter(|i| i % 4 != 1).for_each(|i| few.v[i] = f64::NAN);
    for (m, top, hz) in [(&shared, 500.0, 130.0), (&few, 125.0, 30.0)] {
        let (got_top, got, a, rest) = peak_of(m, 1000.0, (0, 60 * S));
        assert!(
            (got_top - top).abs() < 0.5 && (got - hz).abs() < 0.3 && a > 0.8 && rest < 0.01,
            "{got_top} {got} {a} {rest}"
        );
    }
    // under 16 samples, none at all, the wrong way round, and samples that aren't held
    let mut m = mem(20_000, 1000.0, |t| sine(100.0, t));
    for span in [(0, S / 100), (30 * S, 40 * S), (10 * S, 5 * S), (5 * S, 5 * S)] {
        assert!(spectrum_of(&m, 0.001, span, 16384).is_none(), "{span:?}");
    }
    assert!(spectrum_of(&m, f64::NAN, (30 * S, 40 * S), 16384).is_none());
    m.absent = 8_000..12_000;
    assert!(spectrum_of(&m, 0.001, (0, 20 * S), 16384).is_none() && spectrum_of(&m, 0.001, (0, 8 * S), 4096).is_some());
}
