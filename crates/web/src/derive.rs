//! Derived channels and a person's adjustments (scale, offset, missing values) for a file opened in the page, as the
//! app makes them (`tlmbench_store`'s `derived.rs` and `adjust.rs`): recipes evaluated by the same expression crate,
//! missing samples found by the same rules. The page holds every sample in memory, so each change is made again from
//! the file's own values ([`Ds::plain`]); nothing is cached beside them.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use serde::Deserialize;
use serde_json::{Value, json};
use tlmbench_core::Recording;
use tlmbench_core::gaps;
use tlmbench_core::mask::Mask;
use tlmbench_core::recording::{ChannelInfo, TimeSource};
use tlmbench_core::timemap::TimeMap;
use tlmbench_expr::recipe::{self, Recipe};
use tlmbench_expr::{Env, Grid, Series};

use crate::data::{Col, Ds, Raw, State, Tm};

/// One channel's adjustments, as the app's settings state them (the app's `AdjustIn`).
#[derive(Clone, Debug, Default, Deserialize)]
pub struct AdjustIn {
    pub channel: String,
    pub scale: Option<f64>,
    pub offset: Option<f64>,
    pub values: Option<Vec<f64>>,
    pub lo: Option<f64>,
    pub hi: Option<f64>,
    pub when: Option<String>,
}

impl AdjustIn {
    fn when(&self) -> Option<&str> {
        self.when.as_deref().map(str::trim).filter(|w| !w.is_empty())
    }
    fn has_missing(&self) -> bool {
        self.values.as_ref().is_some_and(|v| !v.is_empty())
            || self.lo.is_some()
            || self.hi.is_some()
            || self.when().is_some()
    }
    fn is_identity(&self) -> bool {
        self.scale.unwrap_or(1.0) == 1.0 && self.offset.unwrap_or(0.0) == 0.0 && !self.has_missing()
    }
}

#[derive(Clone, Debug, Deserialize)]
pub struct LabelIn {
    pub channel: String,
    pub text: String,
    pub value: f64,
}

#[derive(Clone, Debug, Deserialize)]
pub struct LimitIn {
    pub channel: String,
    pub alarm: bool,
    pub lo: Option<f64>,
    pub hi: Option<f64>,
}

/// The value labels and limits expressions read (the app's `set_expr_env`).
#[derive(Clone, Debug, Default, Deserialize)]
pub struct ExprEnvIn {
    #[serde(default)]
    pub labels: Vec<LabelIn>,
    #[serde(default)]
    pub limits: Vec<LimitIn>,
}

/// A channel of another file of a tab, as a recipe of the primary names it (`Close·2`, or `MS Close` by the file's short
/// name), read through that file's map onto the tab's timeline (the app's `Foreign`).
pub(crate) struct Foreign<'a> {
    pub name: String,
    pub ds: &'a Ds,
    pub channel: usize,
    pub map: TimeMap,
}

/// A file's channels as an expression environment: channels by name over `cols` (the values to read, by channel),
/// the first `n` samples.
pub(crate) struct DsEnv<'a> {
    d: &'a Ds,
    cols: Vec<Option<&'a [f64]>>,
    idx: HashMap<&'a str, usize>,
    n: usize,
    labels: HashMap<(String, String), f64>,
    limits: HashMap<(String, bool), (Option<f64>, Option<f64>)>,
    foreign: HashMap<&'a str, &'a Foreign<'a>>,
}

impl<'a> DsEnv<'a> {
    pub(crate) fn new(d: &'a Ds, cols: Vec<Option<&'a [f64]>>) -> Self {
        let idx = d.info.channels.iter().take(cols.len()).enumerate().map(|(i, c)| (c.name.as_str(), i)).collect();
        // a text channel's own labels: `mode == 'Mission'`
        let labels = d
            .info
            .channels
            .iter()
            .flat_map(|c| c.labels.iter().enumerate().map(|(k, l)| ((c.name.clone(), l.clone()), k as f64)))
            .collect();
        Self { d, cols, idx, n: d.len, labels, limits: HashMap::new(), foreign: HashMap::new() }
    }

    pub(crate) fn with(mut self, env: &ExprEnvIn) -> Self {
        self.labels.extend(env.labels.iter().map(|l| ((l.channel.clone(), l.text.clone()), l.value)));
        self.limits = env.limits.iter().map(|l| ((l.channel.clone(), l.alarm), (l.lo, l.hi))).collect();
        self
    }

    /// Channels of the tab's other files, to be named in expressions beside this file's own.
    fn with_foreign(mut self, foreign: &'a [Foreign<'a>]) -> Self {
        self.foreign = foreign.iter().map(|f| (f.name.as_str(), f)).collect();
        self
    }

    /// Another file's channel over the times of samples `a..b`, as the app reads it: from its last sample at or before the
    /// first, to one past the last (for interpolation), its times in seconds from this file's first sample.
    fn read_foreign(&self, f: &Foreign, a: usize, b: usize) -> Series {
        let (d, n) = (f.ds, f.ds.len);
        if a >= b || n == 0 {
            return Series::new(Vec::new(), Grid::Stamps(Vec::new().into()));
        }
        let (ta, tb) = (self.d.time_at(a), self.d.time_at(b - 1));
        let lo = d.lower_bound(f.map.inverse(ta).saturating_add(1)).saturating_sub(1);
        let hi = (d.lower_bound(f.map.inverse(tb).saturating_add(1)) + 1).min(n).max(lo + 1);
        let t0 = self.d.info.t_first.unwrap_or(0);
        let raw = &d.cols[f.channel].raw;
        let v = (lo..hi).map(|i| raw.get(i).unwrap_or(f64::NAN)).collect();
        let t: Vec<f64> = d.read_times(lo, hi).iter().map(|&t| (f.map.apply(t) - t0) as f64 / 1e9).collect();
        let mut s = Series::new(v, Grid::Stamps(t.into()));
        s.ch = Some(f.name.clone());
        s
    }

    /// The times of samples `a..b`, in seconds from the first.
    fn own_grid(&self, a: usize, b: usize) -> Grid {
        match (&self.d.info.time, &self.d.tm) {
            (TimeSource::Rate { hz }, _) => Grid::Rate { hz: *hz, t0: 0.0, start: a },
            (TimeSource::Column { .. }, Tm::Col(t)) => {
                let t0 = self.d.info.t_first.unwrap_or(0);
                Grid::Stamps(t[a..b].iter().map(|&t| (t - t0) as f64 / 1e9).collect::<Vec<_>>().into())
            }
            _ => Grid::Rate { hz: 1.0, t0: 0.0, start: a },
        }
    }
}

impl Env for DsEnv<'_> {
    fn series(&self, name: &str) -> Option<Series> {
        self.read(name, 0..self.n)
    }

    fn read(&self, name: &str, r: Range<usize>) -> Option<Series> {
        let (a, b) = (r.start.min(self.n), r.end.min(self.n));
        if let Some(f) = self.foreign.get(name) {
            return Some(self.read_foreign(f, a, b));
        }
        let c = *self.idx.get(name)?;
        // a read of nothing asks whether the file has the channel: it does, whether or not its samples are here (a checks
        // Worker is given only the channels its rows read)
        if a >= b {
            return Some(Series::new(Vec::new(), self.own_grid(a, a)));
        }
        let v = (*self.cols.get(c)?)?;
        Some(Series::new(v[a..b].to_vec(), self.own_grid(a, b)))
    }

    /// With another file's channels about, what a recipe computes is on this file's samples.
    fn grid(&self, r: Range<usize>) -> Option<Grid> {
        (!self.foreign.is_empty()).then(|| self.own_grid(r.start.min(self.n), r.end.min(self.n)))
    }

    fn samples(&self) -> Option<usize> {
        Some(self.n)
    }

    fn hz(&self) -> Option<f64> {
        let info = &self.d.info;
        Some(match (&info.time, info.t_first, info.t_last) {
            (TimeSource::Rate { hz }, ..) => *hz,
            (TimeSource::Column { .. }, Some(a), Some(b)) if b > a && info.samples > 1 => {
                (info.samples - 1) as f64 / (tlmbench_core::nanos_between(a, b) / 1e9)
            }
            _ => 1.0,
        })
    }

    /// As the app's: a long gap doesn't stretch what one sample counts for.
    fn step(&self) -> Option<f64> {
        let (d, info) = (self.d, &self.d.info);
        let without = match (&info.time, info.t_first, info.t_last) {
            (TimeSource::Column { .. }, Some(a), Some(b))
                if gaps::may_stretch(info.samples, b.saturating_sub(a), |x, y| d.read_times(x, y)) =>
            {
                d.gaps.step_without_gaps(info.samples, b.saturating_sub(a))
            }
            _ => None,
        };
        without.or_else(|| self.hz().filter(|h| *h > 0.0).map(|h| 1.0 / h))
    }

    fn label(&self, channel: &str, text: &str) -> Option<f64> {
        self.labels.get(&(channel.to_string(), text.to_string())).copied()
    }

    fn limits(&self, channel: &str, alarm: bool) -> Option<(Option<f64>, Option<f64>)> {
        self.limits.get(&(channel.to_string(), alarm)).copied()
    }
}

/// The samples where `expr` holds (a finite, non-zero result), as the app's `when_mask`.
fn when_mask(env: &DsEnv, expr: &str) -> Result<Mask, String> {
    let bad = |e: tlmbench_expr::ExprError| format!("Missing when: {} (at {})", e.msg, e.at);
    let e = tlmbench_expr::parse(expr).map_err(bad)?;
    let mut runs: Vec<Range<usize>> = Vec::new();
    let flat = tlmbench_expr::run(&e, env, tlmbench_expr::CHUNK, &mut |start, s| {
        for (k, v) in s.v.iter().enumerate() {
            if !(v.is_finite() && *v != 0.0) {
                continue;
            }
            let i = start + k;
            match runs.last_mut() {
                Some(r) if r.end == i => r.end = i + 1,
                _ => runs.push(i..i + 1),
            }
        }
    })
    .map_err(bad)?;
    if let Some(x) = flat
        && x.is_finite()
        && x != 0.0
    {
        runs.push(0..env.n);
    }
    Ok(Mask::from_runs(runs))
}

/// The samples a channel's values, range and condition call missing (stored values, before scale).
fn missing_of(values: &[f64], a: &AdjustIn, when: Option<&Mask>) -> Mask {
    let list = a.values.as_deref().unwrap_or_default();
    let mut runs: Vec<Range<usize>> = Vec::new();
    for (i, &v) in values.iter().enumerate() {
        if v.is_nan() {
            continue;
        }
        if !(list.contains(&v) || a.lo.is_some_and(|lo| v < lo) || a.hi.is_some_and(|hi| v > hi)) {
            continue;
        }
        match runs.last_mut() {
            Some(r) if r.end == i => r.end = i + 1,
            _ => runs.push(i..i + 1),
        }
    }
    let m = Mask::from_runs(runs);
    match when {
        Some(w) => m.union(w),
        None => m,
    }
}

/// The library's recipes a file gets (the app's `pick_recipes`): those named in `attached` in that order, then the
/// automatic ones not excluded, by name; and the attached names the library lacks.
fn pick(library: &[Recipe], attached: &[String], exclude: &[String]) -> (Vec<Recipe>, Vec<(String, String)>) {
    let mut all = library.to_vec();
    all.sort_by_key(|r| r.name.to_lowercase());
    all.dedup_by(|a, b| a.name == b.name);
    let mut out: Vec<Recipe> = Vec::new();
    for n in attached {
        if let Some(r) = all.iter().find(|r| &r.name == n).filter(|r| !out.iter().any(|x| x.name == r.name)) {
            out.push(r.clone());
        }
    }
    let rest: Vec<Recipe> = all
        .into_iter()
        .filter(|r| r.automatic && !exclude.contains(&r.name) && !out.iter().any(|x| x.name == r.name))
        .collect();
    out.extend(rest);
    let skipped = attached
        .iter()
        .filter(|n| !out.iter().any(|r| &r.name == *n))
        .map(|n| (n.clone(), "There is no recipe with that name".to_string()))
        .collect();
    (out, skipped)
}

/// How much of each of `channels` its adjustments make missing in samples `a..b`, for those with any (the app's
/// `missing_in`): the count, and the nanoseconds they stand for (each lasts until the next sample).
fn missing_in(d: &Ds, channels: impl Iterator<Item = usize>, a: usize, b: usize) -> Vec<Value> {
    let n = d.len;
    channels
        .filter_map(|c| {
            let m = d.missing.get(&c)?;
            let (mut count, mut ns) = (0usize, 0i64);
            for r in m.runs() {
                let (s, e) = (r.start.max(a), r.end.min(b).min(n));
                if s >= e {
                    continue;
                }
                count += e - s;
                let end = if e < n { d.time_at(e) } else { d.time_at(n - 1) };
                ns += end - d.time_at(s);
            }
            (count > 0).then(|| json!({ "channel": c, "count": count, "ns": ns }))
        })
        .collect()
}

/// The missing samples of `channels` between two times (the cursors, or the view): the app's `missing_between`. In a tab of
/// several files each channel is counted in its own file, over the times in that file's clock.
pub fn missing_between(st: &State, id: u32, channels: &[usize], t0: i64, t1: i64) -> Result<Value, String> {
    let sl = crate::group::slots(st, id)?;
    let mut out = Vec::new();
    for &c in channels {
        let Some((si, own)) = crate::group::route(&sl, c) else { continue };
        let s = &sl[si];
        let (a, b) = (s.map.inverse(t0), s.map.inverse(t1).saturating_add(1));
        for mut m in missing_in(s.ds, std::iter::once(own), s.ds.lower_bound(a), s.ds.lower_bound(b)) {
            m["channel"] = json!(c);
            out.push(m);
        }
    }
    Ok(json!(out))
}

/// What [`apply`] is asked for: the adjustments and recipes the file should have now.
#[derive(Debug, Default, Deserialize)]
pub struct Wanted {
    #[serde(default)]
    pub adjust: Vec<AdjustIn>,
    /// Every recipe the page keeps (the app's library).
    #[serde(default)]
    pub library: Vec<Recipe>,
    /// The ones added to this file, in order.
    #[serde(default)]
    pub recipes: Vec<String>,
    /// The automatic ones turned off for this file.
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default)]
    pub env: ExprEnvIn,
    /// The tab's group, when the file is the primary of several: its recipes may read the other files' channels.
    #[serde(default)]
    pub group: Option<u32>,
    /// Each file's short name in slot order, so `"MS Close"` names file 2's Close as `"Close·2"` does.
    #[serde(default)]
    pub prefixes: Option<Vec<String>>,
}

/// Shows file `k` with `w`'s adjustments and recipes (the app's `adjust_apply` and `derive_apply`): its own channels
/// with their values adjusted, then a channel per recipe that applies. Replies as `open` does, with the channels
/// derived, the attached recipes that didn't apply, and the samples the adjustments made missing. A condition that
/// doesn't parse is an error, and the file keeps what it had.
pub fn apply(st: &mut State, k: u32, w: &Wanted) -> Result<Value, String> {
    // out of the list while it changes, so its recipes can read the tab's other files
    let mut d = st.files.get_mut(k as usize).and_then(Option::take).ok_or("that file is not open")?;
    let foreign = w.group.map_or_else(Vec::new, |g| crate::group::foreign(st, g, w.prefixes.as_deref().unwrap_or(&[])));
    let r = apply_to(&mut d, k, w, &foreign);
    st.files[k as usize] = Some(d);
    r
}

fn apply_to(d: &mut Ds, k: u32, w: &Wanted, foreign: &[Foreign]) -> Result<Value, String> {
    let n = d.len;
    // the file's own values, before any adjustment
    let plain: Vec<Option<&[f64]>> =
        (0..d.base).map(|c| d.plain.get(&c).map(Vec::as_slice).or_else(|| d.cols[c].raw.slice(n))).collect();
    // each adjusted channel's new values, worked out before anything changes
    let mut changed: Vec<(usize, Vec<f64>, Mask)> = Vec::new();
    {
        let env = DsEnv::new(d, plain.clone());
        for a in &w.adjust {
            let Some(c) = d.info.channels[..d.base].iter().position(|ch| ch.name == a.channel) else { continue };
            if a.is_identity() || changed.iter().any(|(x, ..)| *x == c) {
                continue;
            }
            let Some(v) = plain[c] else { continue };
            let when = a.when().map(|e| when_mask(&env, e)).transpose()?;
            let m = if a.has_missing() { missing_of(v, a, when.as_ref()) } else { Mask::default() };
            let (s, o) = (a.scale.unwrap_or(1.0), a.offset.unwrap_or(0.0));
            let mut out: Vec<f64> = v.iter().map(|x| x * s + o).collect();
            for r in m.runs() {
                out[r.start.min(n)..r.end.min(n)].fill(f64::NAN);
            }
            changed.push((c, out, m));
        }
    }
    // the file's own values back, then the new ones (keeping the own ones aside)
    let mut rebuild: HashSet<usize> = HashSet::new();
    for (c, v) in std::mem::take(&mut d.plain) {
        d.cols[c] = Col { raw: Raw::whole(v), ..Col::default() };
        rebuild.insert(c);
    }
    d.info.channels.truncate(d.base);
    d.cols.truncate(d.base);
    d.missing.clear();
    for (c, v, m) in changed {
        let own = std::mem::replace(&mut d.cols[c], Col { raw: Raw::whole(v), ..Col::default() });
        if let Some(own) = own.raw.into_whole(n) {
            d.plain.insert(c, own);
        }
        rebuild.insert(c);
        if !m.is_empty() {
            d.missing.insert(c, m);
        }
    }
    let missing = missing_in(d, 0..d.base, 0, n);
    // the recipes, over the values as they are now
    let (recipes, mut skipped) = pick(&w.library, &w.recipes, &w.exclude);
    let has: HashSet<&str> =
        d.info.channels.iter().map(|c| c.name.as_str()).chain(foreign.iter().map(|f| f.name.as_str())).collect();
    let (ok, failed) = recipe::resolve(&recipes, &|name| has.contains(name));
    // an automatic recipe that needs channels the file lacks just doesn't apply; one the person attached is reported
    skipped.extend(failed.into_iter().filter(|(name, _)| w.recipes.contains(name)).map(|(name, e)| (name, e.msg)));
    let mut computed: Vec<(Recipe, Vec<f64>)> = Vec::new();
    {
        let cols: Vec<Option<&[f64]>> = d.cols.iter().map(|c| c.raw.slice(n)).collect();
        let env = DsEnv::new(d, cols).with(&w.env).with_foreign(foreign);
        for r in &ok {
            let mut v: Vec<f64> = Vec::with_capacity(n);
            let number = tlmbench_expr::run(&r.expr, &env, tlmbench_expr::CHUNK, &mut |_, s| v.extend_from_slice(&s.v));
            match number {
                Ok(Some(x)) => computed.push((r.recipe.clone(), vec![x; n])),
                Ok(None) if v.len() == n => computed.push((r.recipe.clone(), v)),
                Ok(None) => skipped.push((r.recipe.name.clone(), format!("computed {} samples for {n}", v.len()))),
                Err(e) => skipped.push((r.recipe.name.clone(), e.msg)),
            }
        }
    }
    let mut derived: Vec<Value> = Vec::new();
    for (r, v) in computed {
        derived.push(json!({ "channel": d.cols.len(), "name": r.name, "expr": r.expr, "automatic": r.automatic }));
        rebuild.insert(d.cols.len());
        d.info.channels.push(ChannelInfo {
            name: r.name,
            unit: r.unit,
            dtype: "f64",
            category: r.category,
            labels: Vec::new(),
        });
        d.cols.push(Col { raw: Raw::whole(v), ..Col::default() });
    }
    for c in rebuild {
        d.build_pyramid(c);
    }
    let mut reply = crate::ops::opened(d, k);
    reply["derived"] = json!(derived);
    reply["skipped"] =
        json!(skipped.into_iter().map(|(name, why)| json!({ "name": name, "why": why })).collect::<Vec<_>>());
    reply["missing"] = json!(missing);
    Ok(reply)
}

/// The most samples the Derive dialog's check reads (the app's `PREVIEW_SAMPLES`).
const PREVIEW_SAMPLES: usize = 1 << 20;

/// The Derive dialog's check (the app's `derive_check`): what an expression gives over the start of file `k`, or the
/// mistake and the character it is at. `k` may be a tab of several files: its primary, whose recipes may name the
/// others' channels.
pub fn check(st: &State, k: u32, expr: &str, env: &ExprEnvIn, prefixes: &[String]) -> Result<Value, String> {
    let foreign = crate::group::foreign(st, k, prefixes);
    let k = st.groups.get(&k).map_or(k, |g| g.members[0].0);
    let d = st.files.get(k as usize).and_then(|f| f.as_ref()).ok_or("that file is not open")?;
    let err = |e: tlmbench_expr::ExprError| json!({ "preview": null, "error": { "msg": e.msg, "at": e.at } });
    let tree = match tlmbench_expr::parse(expr) {
        Ok(t) => t,
        Err(e) => return Ok(err(e)),
    };
    let cols: Vec<Option<&[f64]>> = d.cols.iter().map(|c| c.raw.slice(d.len)).collect();
    let mut env = DsEnv::new(d, cols).with(env).with_foreign(&foreign);
    env.n = d.len.min(PREVIEW_SAMPLES);
    let n = env.n;
    let (mut values, mut min, mut max, mut sum) = (0usize, f64::INFINITY, f64::NEG_INFINITY, 0.0);
    let number = tlmbench_expr::run(&tree, &env, tlmbench_expr::CHUNK, &mut |_, s| {
        for &x in s.v.iter().filter(|x| !x.is_nan()) {
            values += 1;
            (min, max, sum) = (min.min(x), max.max(x), sum + x);
        }
    });
    let preview = match number {
        Err(e) => return Ok(err(e)),
        Ok(Some(x)) => json!({ "samples": n, "values": n, "min": x, "max": x, "mean": x, "number": x }),
        Ok(None) if values == 0 => {
            json!({ "samples": n, "values": 0, "min": null, "max": null, "mean": null, "number": null })
        }
        Ok(None) => {
            json!({ "samples": n, "values": values, "min": min, "max": max, "mean": sum / values as f64, "number": null })
        }
    };
    Ok(json!({ "preview": preview, "error": null }))
}

/// A recipe as the page keeps it, checked as the app's `recipe_save` does: it has a name and its expression parses.
pub fn recipe_check(r: &Value) -> Result<Recipe, String> {
    let r: Recipe = serde_json::from_value(r.clone()).map_err(|e| e.to_string())?;
    if r.name.trim().is_empty() {
        return Err("a recipe needs a name".into());
    }
    tlmbench_expr::parse(&r.expr).map_err(|e| format!("{} (at {})", e.msg, e.at))?;
    Ok(r)
}

/// The recipes in a recipe file's text (Import…), each checked.
pub fn recipes_from_toml(text: &str) -> Result<Vec<Recipe>, String> {
    let rs = recipe::from_toml(text)?;
    for r in &rs {
        recipe_check(&json!(r))?;
    }
    Ok(rs)
}

/// The recipes in a folder's `.tlmbench/recipes/`, by the texts of its files in name order (a later file wins a name);
/// one that doesn't read is left out.
pub fn shared_recipes(texts: impl Iterator<Item = String>) -> Vec<Recipe> {
    let mut out: Vec<Recipe> = Vec::new();
    for r in texts.filter_map(|t| recipe::from_toml(&t).ok()).flatten() {
        match out.iter_mut().find(|o| o.name == r.name) {
            Some(o) => *o = r,
            None => out.push(r),
        }
    }
    out
}

/// A recipe file's text (Export, and what Share writes).
pub fn recipes_to_toml(rs: &[Recipe]) -> String {
    recipe::to_toml(rs)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CSV: &[u8] = b"t,v,gps,mode\n0,1,3,a\n1,-9999,3,b\n2,3,1,a\n3,4,3,a\n4,100,3,b\n";

    fn opened() -> State {
        let mut st = State::default();
        crate::import::import_file(&mut st, 0, "run.csv", CSV, None).unwrap();
        st
    }

    fn values(st: &State, c: usize) -> Vec<f64> {
        let d = st.files[0].as_ref().unwrap();
        (0..d.len).map(|i| d.cols[c].raw.get(i).unwrap()).collect()
    }

    /// Values with NaN as None, to compare.
    fn shown(st: &State, c: usize) -> Vec<Option<f64>> {
        values(st, c).into_iter().map(|v| (!v.is_nan()).then_some(v)).collect()
    }

    fn names(st: &State) -> Vec<String> {
        st.files[0].as_ref().unwrap().info.channels.iter().map(|c| c.name.clone()).collect()
    }

    fn adjust(channel: &str) -> AdjustIn {
        AdjustIn { channel: channel.into(), ..Default::default() }
    }

    fn recipe(name: &str, expr: &str, automatic: bool) -> Recipe {
        Recipe { name: name.into(), expr: expr.into(), unit: None, category: None, decimals: None, automatic }
    }

    #[test]
    fn scale_offset_and_missing_values_are_applied_from_the_files_own_values() {
        let mut st = opened();
        let a = AdjustIn {
            scale: Some(2.0),
            offset: Some(1.0),
            values: Some(vec![-9999.0]),
            hi: Some(50.0),
            when: Some("gps < 3".into()),
            ..adjust("v")
        };
        let r = apply(&mut st, 0, &Wanted { adjust: vec![a], ..Default::default() }).unwrap();
        // the sentinel, the condition and the range use the stored numbers, before scale
        assert_eq!(shown(&st, 1), [Some(3.0), None, None, Some(9.0), None]);
        assert_eq!(r["missing"], json!([{ "channel": 1, "count": 3, "ns": 2_000_000_000i64 }]));
        // (the last sample stands for no time: it lasts until the next); between two times, the ones there
        let between = missing_between(&st, 0, &[1, 2], 0, 2_000_000_000).unwrap();
        assert_eq!(between, json!([{ "channel": 1, "count": 2, "ns": 2_000_000_000i64 }]));
        // the pyramid is made again for the new values
        let top = st.files[0].as_ref().unwrap().cols[1].levels.last().unwrap().clone();
        assert_eq!(top.iter().map(|s| s.max).fold(f64::MIN, f64::max), 9.0);
        // a condition that doesn't parse is an error, and the file keeps what it had
        let bad = AdjustIn { when: Some("gps <".into()), ..adjust("v") };
        let e = apply(&mut st, 0, &Wanted { adjust: vec![bad], ..Default::default() }).unwrap_err();
        assert!(e.starts_with("Missing when: "), "{e}");
        assert_eq!(shown(&st, 1), [Some(3.0), None, None, Some(9.0), None]);
        // another change starts from the file's own values, not the adjusted ones
        let a = AdjustIn { scale: Some(10.0), ..adjust("v") };
        apply(&mut st, 0, &Wanted { adjust: vec![a], ..Default::default() }).unwrap();
        assert_eq!(values(&st, 1), [10.0, -99990.0, 30.0, 40.0, 1000.0]);
        // and what the page keeps of the file is its own values
        let (meta, bin) = crate::import::dump(&st, 0).unwrap();
        crate::import::load(&mut st, 1, "run.csv", &meta, &bin).unwrap();
        let again = st.files[1].as_ref().unwrap();
        assert_eq!(
            (0..5).map(|i| again.cols[1].raw.get(i).unwrap()).collect::<Vec<_>>(),
            [1.0, -9999.0, 3.0, 4.0, 100.0]
        );
        // no adjustments: the file as it is
        let r = apply(&mut st, 0, &Wanted::default()).unwrap();
        assert_eq!(values(&st, 1), [1.0, -9999.0, 3.0, 4.0, 100.0]);
        assert_eq!(r["missing"], json!([]));
        assert!(st.files[0].as_ref().unwrap().plain.is_empty());
    }

    #[test]
    fn recipes_add_channels_after_the_files_own_as_the_app_picks_them() {
        let mut st = opened();
        let library = vec![
            recipe("P", "v * 2", true),
            recipe("Q", "P + 1", false),
            recipe("Bad", "nope + 1", false),
            recipe("Lab", "mode == 'b'", true),
            recipe("Lim", "past_warn(v)", true),
            recipe("Mean", "mean(gps)", true),
            recipe("Off", "v", false),
        ];
        let env = ExprEnvIn {
            labels: vec![],
            limits: vec![LimitIn { channel: "v".into(), alarm: false, lo: None, hi: Some(3.0) }],
        };
        let w = Wanted {
            library: library.clone(),
            recipes: vec!["Q".into(), "Bad".into(), "Gone".into()],
            env: env.clone(),
            ..Default::default()
        };
        let r = apply(&mut st, 0, &w).unwrap();
        // the attached ones in their order, then the automatic ones by name; a recipe can use another
        assert_eq!(names(&st), ["t", "v", "gps", "mode", "Q", "Lab", "Lim", "Mean", "P"]);
        assert_eq!(values(&st, 4), [3.0, -19997.0, 7.0, 9.0, 201.0]);
        assert_eq!(values(&st, 5), [0.0, 1.0, 0.0, 0.0, 1.0]);
        assert_eq!(values(&st, 6), [0.0, 0.0, 1.0, 1.0, 1.0]);
        // a one-number recipe is a flat line
        assert_eq!(values(&st, 7), [2.6; 5]);
        assert_eq!(r["derived"][0], json!({ "channel": 4, "name": "Q", "expr": "P + 1", "automatic": false }));
        let why: Vec<(&str, &str)> = r["skipped"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| (s["name"].as_str().unwrap(), s["why"].as_str().unwrap()))
            .collect();
        assert_eq!(why, [("Gone", "There is no recipe with that name"), ("Bad", "There's no channel called nope")]);
        assert!(st.files[0].as_ref().unwrap().pyramid(8).is_some());
        // recipes read the adjusted values; one turned off for the file isn't shown
        let w = Wanted {
            adjust: vec![AdjustIn { scale: Some(2.0), ..adjust("v") }],
            library,
            exclude: vec!["Lab".into(), "Lim".into(), "Mean".into()],
            env,
            ..Default::default()
        };
        apply(&mut st, 0, &w).unwrap();
        assert_eq!(names(&st), ["t", "v", "gps", "mode", "P"]);
        assert_eq!(values(&st, 4), [4.0, -39996.0, 12.0, 16.0, 400.0]);
        // the page keeps only the file's own channels
        let (meta, _) = crate::import::dump(&st, 0).unwrap();
        assert_eq!(meta["channels"].as_array().unwrap().len(), 4);
    }

    #[test]
    fn the_derive_dialogs_check_previews_or_names_the_mistake() {
        let st = opened();
        let env = ExprEnvIn::default();
        let ok = check(&st, 0, "gps * 2", &env, &[]).unwrap();
        assert_eq!(
            ok["preview"],
            json!({ "samples": 5, "values": 5, "min": 2.0, "max": 6.0, "mean": 5.2, "number": null })
        );
        let bad = check(&st, 0, "gps *", &env, &[]).unwrap();
        assert_eq!(bad["error"], json!({ "msg": "The expression ends too soon", "at": 5 }));
        assert_eq!(check(&st, 0, "nope", &env, &[]).unwrap()["error"]["msg"], "There's no channel called nope");
    }

    #[test]
    fn recipes_are_checked_and_read_from_and_written_to_a_recipe_file() {
        assert!(recipe_check(&json!({ "name": " ", "expr": "1" })).is_err());
        assert_eq!(
            recipe_check(&json!({ "name": "A", "expr": "x *" })).unwrap_err(),
            "The expression ends too soon (at 3)"
        );
        let r = recipe_check(&json!({ "name": "A", "expr": "x * 2", "unit": "V" })).unwrap();
        assert!(r.automatic);
        let text = recipes_to_toml(std::slice::from_ref(&r));
        assert_eq!(recipes_from_toml(&text).unwrap(), [r]);
        assert!(recipes_from_toml("schema = 1\n[[recipe]]\nname = \"B\"\nexpr = \"(\"\n").is_err());
    }
}
