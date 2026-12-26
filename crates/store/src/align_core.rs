//! The alignment methods over two recordings (see [`tlmbench_core::timemap`]): how each finds the time map that lines a
//! file up with the primary, and how well it fits. Nothing here opens a file, reads events from a cache or runs a
//! plugin: [`crate::align`] does that for the app, and the browser's core (`crates/web`) includes this file as source,
//! so a method finds the same map in both.

use serde::{Deserialize, Serialize};
use tlmbench_core::timemap::{self, Estimate, Grid, TimeMap};
use tlmbench_core::{Recording, Timestamp};

/// Why a method found no map, in a line for the Alignment section.
type Result<T> = std::result::Result<T, String>;

/// How a file is lined up with the primary.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "method", rename_all = "lowercase")]
pub enum Method {
    /// Both start at the same moment.
    Starts,
    /// The recording clocks agree (files logged in one session): no shift.
    Clock,
    /// Starts aligned, then this many seconds later (negative: earlier).
    Manual { seconds: f64 },
    /// Matching moments in the two files, `(t_file, t_shared)` in nanoseconds; piecewise follows every point.
    Sync {
        pairs: Vec<(String, String)>,
        #[serde(default)]
        piecewise: bool,
    },
    /// The same named events in both files, paired in order.
    Events { name: Option<String> },
    /// A channel both files have, matched in windows to track drift.
    Xcorr {
        channel: Option<String>,
        #[serde(default)]
        windows: Option<usize>,
    },
    /// A time channel (a GPS time of week, in seconds) both files record: `channel` in the reference, and in the target
    /// `in_target` when it is named otherwise there (owner, Dec 3), else the same name.
    TimeSource {
        channel: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        in_target: Option<String>,
    },
    /// An estimator plugin (see [`EstimatorPlugin`]) with its parameters, a JSON text the plugin understands.
    Plugin {
        name: String,
        #[serde(default)]
        params: String,
    },
}

/// A channel's samples as an estimator plugin sees them: times in nanoseconds on the clock the plugin is told, shown
/// values.
#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub name: String,
    pub t: Vec<Timestamp>,
    pub v: Vec<f64>,
}

/// What an estimator plugin returns.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginEstimate {
    /// `(t_file, t_shared)`, increasing in both.
    pub knots: Vec<(Timestamp, Timestamp)>,
    pub residuals: Vec<(Timestamp, f64)>,
    pub quality: f64,
    pub note: Option<String>,
}

/// The most samples of a channel an estimator plugin is given.
pub const PLUGIN_SAMPLES: usize = 1_000_000;

/// A map with how it was found.
#[derive(Clone, Debug, Serialize)]
pub struct Aligned {
    pub map: TimeMap,
    pub residuals: Vec<(Timestamp, f64)>,
    pub quality: f64,
    /// One line for the Alignment section (`Matched on accel_x: +1.2 s, r = 0.98`), when the method has something to say.
    pub note: Option<String>,
    /// The channel a method matched on.
    pub channel: Option<String>,
}

fn done(e: Estimate, note: Option<String>, channel: Option<String>) -> Aligned {
    Aligned { map: e.map, residuals: e.residuals, quality: e.quality, note, channel }
}

fn ns(s: &str) -> Result<i64> {
    s.parse().map_err(|_| "A time is a whole number of nanoseconds".to_string())
}

/// One file as a method sees it: its samples and, for event matching, its events by name (start times on its own clock).
pub struct Side<'a, R: Recording + ?Sized> {
    pub rec: &'a R,
    pub events: &'a dyn Fn() -> Result<Vec<(String, i64)>>,
}

/// `reference` with its map `rmap` is the primary; `target` is lined up against it (generic, so a build carries only what the
/// methods read of its recordings). A plugin's method is not found here: whoever runs the
/// plugin gives it [`plugin_input`] and takes [`plugin_result`].
pub fn estimate<R: Recording + ?Sized>(
    reference: &Side<R>,
    rmap: &TimeMap,
    target: &Side<R>,
    method: &Method,
) -> Result<Aligned> {
    let (rr, tr) = (reference.rec, target.rec);
    let (Some(rf), Some(tf)) = (rr.info().t_first, tr.info().t_first) else {
        return Err("A file has no samples".into());
    };
    match method {
        Method::Starts => Ok(done(
            Estimate { map: TimeMap::offset(rmap.apply(rf) - tf), residuals: Vec::new(), quality: 1.0 },
            None,
            None,
        )),
        Method::Clock => Ok(done(Estimate { map: rmap.clone(), residuals: Vec::new(), quality: 1.0 }, None, None)),
        Method::Manual { seconds } => {
            let d = (seconds * 1e9).round() as i64;
            Ok(done(
                Estimate { map: TimeMap::offset(rmap.apply(rf) - tf + d), residuals: Vec::new(), quality: 1.0 },
                None,
                None,
            ))
        }
        Method::Sync { pairs, piecewise } => {
            let p: Result<Vec<(i64, i64)>> = pairs.iter().map(|(a, b)| Ok((ns(a)?, ns(b)?))).collect();
            let e = timemap::from_pairs(&p?, *piecewise).map_err(|e| e.to_string())?;
            Ok(done(e, None, None))
        }
        Method::Events { name } => by_events(&(reference.events)()?, rmap, &(target.events)()?, name.as_deref()),
        Method::Xcorr { channel, windows } => by_correlation(rr, rmap, tr, channel.as_deref(), *windows),
        Method::TimeSource { channel, in_target } => {
            by_time_channel(rr, rmap, tr, channel.as_deref(), in_target.as_deref())
        }
        Method::Plugin { name, .. } => Err(format!("No alignment plugin named {name} (Settings › Plugins lists them)")),
    }
}

/// What an estimator plugin reads of a file: the channels `wanted` names, thinned to [`PLUGIN_SAMPLES`] samples, their
/// times through `map` when there is one.
pub fn plugin_input<R: Recording + ?Sized>(rec: &R, map: Option<&TimeMap>, wanted: &[String]) -> Result<Vec<Series>> {
    wanted
        .iter()
        .map(|n| {
            let ch = rec
                .info()
                .channels
                .iter()
                .position(|c| &c.name == n)
                .ok_or_else(|| format!("Both files need a channel named {n}"))?;
            let (mut t, v) = thin_many(rec, ch, PLUGIN_SAMPLES);
            if let Some(m) = map {
                t.iter_mut().for_each(|x| *x = m.apply(*x));
            }
            Ok(Series { name: n.clone(), t, v })
        })
        .collect()
}

/// The starts-aligned map, a plugin's hint.
pub fn starts<R: Recording + ?Sized>(reference: &R, rmap: &TimeMap, target: &R) -> Result<TimeMap> {
    match (reference.info().t_first, target.info().t_first) {
        (Some(rf), Some(tf)) => Ok(TimeMap::offset(rmap.apply(rf) - tf)),
        _ => Err("A file has no samples".into()),
    }
}

/// What plugin `name` returned, checked: a map that isn't one is an error.
pub fn plugin_result(name: &str, e: PluginEstimate) -> Result<Aligned> {
    let note = e.note.clone();
    let est = from_plugin(e).map_err(|m| format!("{name} returned a bad map: {m}"))?;
    Ok(done(est, note, None))
}

/// A plugin's estimate as the core keeps it: knots that make a map, a quality in `0..=1` (0 when it isn't a number),
/// and only the residuals that are numbers (R6's hostile-plugin review, Nov 23: NaN went through `clamp`).
fn from_plugin(e: PluginEstimate) -> std::result::Result<Estimate, timemap::MapError> {
    let map = TimeMap::new(e.knots)?;
    let quality = if e.quality.is_finite() { e.quality.clamp(0.0, 1.0) } else { 0.0 };
    let residuals = e.residuals.into_iter().filter(|r| r.1.is_finite()).collect();
    Ok(Estimate { map, residuals, quality })
}

/// [`thin`], reading the whole channel at once when it has at most `m` samples.
fn thin_many<R: Recording + ?Sized>(rec: &R, ch: usize, m: usize) -> (Vec<Timestamp>, Vec<f64>) {
    let n = rec.info().samples;
    if n > m {
        return thin(rec, ch, m);
    }
    let (scale, offset) = rec.scale_offset(ch);
    (rec.read_times(0, n), rec.read(ch, 0, n).to_f64(scale, offset))
}

fn by_events(r: &[(String, i64)], rmap: &TimeMap, t: &[(String, i64)], name: Option<&str>) -> Result<Aligned> {
    // the event name both files have the most of, when none is given
    let pick = match name {
        Some(n) => n.to_string(),
        None => {
            let count = |v: &[(String, i64)], n: &str| v.iter().filter(|e| e.0 == n).count();
            r.iter()
                .map(|e| e.0.clone())
                .filter(|n| count(t, n) > 0)
                .max_by_key(|n| count(r, n).min(count(t, n)))
                .ok_or_else(|| "No event with the same name in both files".to_string())?
        }
    };
    let of = |v: &[(String, i64)]| v.iter().filter(|e| e.0 == pick).map(|e| e.1).collect::<Vec<_>>();
    let (r, t) = (of(r), of(t));
    let k = r.len().min(t.len());
    if k == 0 {
        return Err(format!("No “{pick}” events in both files"));
    }
    let pairs: Vec<(i64, i64)> = (0..k).map(|i| (t[i], rmap.apply(r[i]))).collect();
    let e = timemap::from_pairs(&pairs, false).map_err(|e| e.to_string())?;
    let note = format!("Paired {k} “{pick}” events");
    Ok(done(e, Some(note), None))
}

/// A channel's values at `m` evenly spread samples of the file: times and values.
fn thin<R: Recording + ?Sized>(rec: &R, ch: usize, m: usize) -> (Vec<Timestamp>, Vec<f64>) {
    let n = rec.info().samples;
    let (scale, offset) = rec.scale_offset(ch);
    let m = m.min(n);
    let (mut t, mut v) = (Vec::with_capacity(m), Vec::with_capacity(m));
    for k in 0..m {
        let i = if m == 1 { 0 } else { k * (n - 1) / (m - 1) };
        t.push(rec.time_at(i));
        v.push(rec.read(ch, i, i + 1).to_f64(scale, offset)[0]);
    }
    (t, v)
}

/// The channel to match on: the one asked for, else the first both files have (a channel with real variation).
fn shared_channel<R: Recording + ?Sized>(
    reference: &R,
    target: &R,
    want: Option<&str>,
) -> Result<(String, usize, usize)> {
    let (ri, ti) = (reference.info(), target.info());
    let find = |i: &tlmbench_core::RecordingInfo, n: &str| i.channels.iter().position(|c| c.name == n);
    let names: Vec<&str> = match want {
        Some(w) => vec![w],
        None => ri.channels.iter().map(|c| c.name.as_str()).collect(),
    };
    for n in names {
        if let (Some(a), Some(b)) = (find(ri, n), find(ti, n)) {
            return Ok((n.to_string(), a, b));
        }
    }
    Err(match want {
        Some(w) => format!("Both files need a channel named {w}"),
        None => "No channel with the same name in both files".to_string(),
    })
}

fn median_interval<R: Recording + ?Sized>(rec: &R) -> i64 {
    let n = rec.info().samples;
    if n < 2 {
        return 1_000_000;
    }
    let k = n.min(1000);
    let t = rec.read_times(n / 2 - k.min(n / 2), n / 2 - k.min(n / 2) + k);
    let mut d: Vec<i64> = t.windows(2).map(|w| w[1] - w[0]).filter(|&d| d > 0).collect();
    d.sort_unstable();
    d.get(d.len() / 2).copied().unwrap_or(1_000_000)
}

/// `n` points of a channel from `t0` by `step`, in the file's own clock, by linear interpolation of its samples.
fn sample<R: Recording + ?Sized>(rec: &R, ch: usize, t0: Timestamp, step: i64, n: usize) -> Option<Grid> {
    let total = rec.info().samples;
    let a = rec.lower_bound(t0).saturating_sub(2);
    let b = (rec.lower_bound(t0 + step * n as i64) + 3).min(total);
    if b < a + 4 {
        return None;
    }
    let (scale, offset) = rec.scale_offset(ch);
    let (t, v) = (rec.read_times(a, b), rec.read(ch, a, b).to_f64(scale, offset));
    Some(Grid::at(&t, &v, t0, step, n))
}

fn by_correlation<R: Recording + ?Sized>(
    reference: &R,
    rmap: &TimeMap,
    target: &R,
    channel: Option<&str>,
    windows: Option<usize>,
) -> Result<Aligned> {
    let (name, rc, tc) = shared_channel(reference, target, channel)?;
    let (rr, tr) = (reference, target);
    let (ri, ti) = (rr.info(), tr.info());
    let (Some((rf, rl)), Some((tf, tl))) = (ri.t_first.zip(ri.t_last), ti.t_first.zip(ti.t_last)) else {
        return Err("A file has no samples".to_string());
    };
    // coarse: whole spans from their starts on a common grid, any shift up to half the shorter span
    let (rspan, tspan) = (rl - rf, tl - tf);
    let coarse = (rspan.max(tspan) / 6000).max(1);
    let ng = |span: i64| (span / coarse) as usize + 1;
    let (rt, rv) = thin(rr, rc, 6000);
    let (tt, tv) = thin(tr, tc, 6000);
    let rg = Grid::at(&rt, &rv, rt[0], coarse, ng(rspan));
    let tg = Grid::at(&tt, &tv, tt[0], coarse, ng(tspan));
    let lag = rg.values.len().min(tg.values.len()) / 2;
    let (shift0, r0) = timemap::xcorr(&Grid { start_ns: 0, ..rg }, &Grid { start_ns: 0, ..tg }, lag)
        .ok_or_else(|| "Not enough samples to match".to_string())?;
    if r0 < 0.3 {
        return Err(format!("No clear match on {name} (r = {r0:.2})"));
    }
    // target own t is the reference's own t + (rf - tf) + shift0
    let guess = |t: Timestamp| t + (rf - tf) + shift0;
    // fine: windows at the files' native rate around the coarse answer
    let step = median_interval(rr).max(median_interval(tr)).max(1);
    let w = windows.unwrap_or(if tspan > 120_000_000_000 { 3 } else { 1 }).clamp(1, 8);
    let len = (tspan / w as i64).min(20_000 * step).max(step * 64);
    let margin = (2 * coarse / step).clamp(8, 4000) as usize;
    let mut pairs: Vec<(Timestamp, Timestamp)> = Vec::new();
    let mut rs = Vec::new();
    for k in 0..w {
        let centre = tf + tspan * (2 * k as i64 + 1) / (2 * w as i64);
        let a = centre - len / 2;
        let n = (len / step) as usize;
        let Some(tw) = sample(tr, tc, a, step, n) else { continue };
        let Some(rw) = sample(rr, rc, guess(a) - margin as i64 * step, step, n + 2 * margin) else { continue };
        let Some((s, r)) = timemap::xcorr(&rw, &tw, 2 * margin) else { continue };
        // the shift is the reference's own time minus the target's, for the same moment
        let own = a + len / 2;
        pairs.push((own, rmap.apply(own + s)));
        rs.push(r);
    }
    if pairs.is_empty() {
        return Err("The files don't overlap on that channel".to_string());
    }
    let rbar = rs.iter().sum::<f64>() / rs.len() as f64;
    let mut e = timemap::from_pairs(&pairs, false).map_err(|e| e.to_string())?;
    e.quality = (e.quality * rbar).clamp(0.0, 1.0);
    let off = e.map.apply(tf) - tf;
    let note = format!("Matched on {name}: {}, r = {rbar:.2}", signed(off));
    Ok(done(e, Some(note), Some(name)))
}

fn signed(ns: i64) -> String {
    let s = ns as f64 / 1e9;
    format!("{}{}", if s < 0.0 { '−' } else { '+' }, fmt_dur(s.abs()))
}

fn fmt_dur(s: f64) -> String {
    if s >= 3600.0 {
        format!("{:.2} h", s / 3600.0)
    } else if s >= 60.0 {
        format!("{:.2} min", s / 60.0)
    } else if s >= 1.0 {
        format!("{s:.2} s")
    } else {
        format!("{:.1} ms", s * 1e3)
    }
}

/// Both files record a time channel (seconds, say a GPS time of week): the moment the target's sample says is the
/// moment the reference's channel reaches the same value.
fn by_time_channel<R: Recording + ?Sized>(
    reference: &R,
    rmap: &TimeMap,
    target: &R,
    channel: Option<&str>,
    in_target: Option<&str>,
) -> Result<Aligned> {
    let (name, rc, tc, label) = match (channel, in_target) {
        // each file names its time channel itself
        (Some(r), Some(t)) if r != t => {
            let find = |o: &R, n: &str| o.info().channels.iter().position(|c| c.name == n);
            match (find(reference, r), find(target, t)) {
                (Some(a), Some(b)) => (r.to_string(), a, b, format!("{r} and {t}")),
                (None, _) => return Err(format!("File 1 has no channel named {r}")),
                (_, None) => return Err(format!("This file has no channel named {t}")),
            }
        }
        _ => {
            let (n, a, b) = shared_channel(reference, target, channel)?;
            (n.clone(), a, b, n)
        }
    };
    let (rr, tr) = (reference, target);
    let (rt, rv) = thin(rr, rc, 4000);
    let (tt, tv) = thin(tr, tc, 4000);
    // the reference's own time at a time-source value, by interpolation (the channel only rises)
    let at = |v: f64| -> Option<f64> {
        let j = rv.partition_point(|&x| x < v);
        if j == 0 || j >= rv.len() {
            return None;
        }
        let (a, b) = (rv[j - 1], rv[j]);
        (b > a).then(|| rt[j - 1] as f64 + (rt[j] - rt[j - 1]) as f64 * (v - a) / (b - a))
    };
    let mut pairs = Vec::new();
    for (&t, &v) in tt.iter().zip(&tv) {
        if let Some(own) = at(v) {
            let p = (t, rmap.apply(own.round() as i64));
            if pairs.last().is_none_or(|l: &(i64, i64)| p.0 > l.0 && p.1 > l.1) {
                pairs.push(p);
            }
        }
    }
    if pairs.len() < 2 {
        return Err(format!("The files' {label} values don't overlap"));
    }
    let e = timemap::from_pairs(&pairs, false).map_err(|e| e.to_string())?;
    let off = e.map.apply(pairs[0].0) - pairs[0].0;
    let note = format!("{label}: {}", signed(off));
    Ok(done(e, Some(note), Some(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_plugins_estimate_that_is_not_a_number_is_kept_in_range() {
        let e = PluginEstimate {
            knots: vec![(i64::MIN, i64::MIN), (i64::MAX, i64::MAX)],
            residuals: vec![(0, f64::NAN), (1, 2.0), (2, f64::INFINITY)],
            quality: f64::NAN,
            note: None,
        };
        let est = from_plugin(e).unwrap();
        assert_eq!(est.quality, 0.0);
        assert_eq!(est.residuals, vec![(1, 2.0)]);
        // the extreme knots make a map that answers without overflowing
        assert_eq!(est.map.apply(0), 0);
        let bad = PluginEstimate { knots: vec![(5, 0), (1, 1)], residuals: vec![], quality: 2.0, note: None };
        assert!(from_plugin(bad).is_err());
    }
}
