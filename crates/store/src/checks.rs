//! Checks and rules: an expectation over a whole recording, with a verdict, and event rules that mark where a
//! condition holds. Both are written in the expression language. A check says "expect X when S": its violations are
//! the samples where S holds (after a settle time) and X doesn't, and violations shorter than the grace time are
//! ignored. A rule marks the runs where its condition holds. A check whose X is one number (`max(esc_temp) < 80`) is a
//! summary: it is evaluated over the scope alone, and its verdict is that number against the limit.
//!
//! Sets of checks are TOML files, one per set (`checks/<name>.toml` in the app cache; Share writes the same files to
//! `.tlmbench/checks/`). Results are kept in the app cache by the recording's contents and the set's version, and the
//! events they make (Check failed, and a rule's own category) are read-only: they are recomputed with the results and
//! never stored with the events you add.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tlmbench_core::datetime::{format_duration, format_time};
use tlmbench_expr::{BinOp, Env, Expr, Grid, Recipe, Series, recipe};

use crate::derived::RecEnv;
use crate::events::Event;
use crate::{Error, Opened, Result, Store};

pub const SCHEMA: u32 = 1;
/// The event category of every violation of a check.
pub const CHECK_CATEGORY: &str = "check";
/// Violations and rule events kept per check (the count says how many there were).
const KEEP_CHECK: usize = 200;
const KEEP_RULE: usize = 500;
/// Violations closer than this are one violation.
const JOIN_SECS: f64 = 0.25;
/// Values usually further apart than this (fewer than about five a second) are slow: there, bad values that follow one
/// another are one violation too.
const SLOW_SECS: f64 = 0.21;
/// How far apart they can be, in usual spacings: past one missing value, not past two.
const JOIN_SPACINGS: f64 = 2.5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    Check,
    Rule,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    #[default]
    Fail,
    Warn,
}

fn yes() -> bool {
    true
}

/// What a missing value (no sample, or one called missing) means to a check.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Missing {
    /// No data: it neither passes nor fails.
    #[default]
    Skip,
    /// It breaks the check, as a value outside its limits would (D-check-02).
    Fail,
}

impl Missing {
    fn is_skip(&self) -> bool {
        *self == Missing::Skip
    }
}

fn default_group() -> String {
    "Checks".into()
}

/// One row of a set.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Check {
    /// The row's name, shown with its result.
    pub name: String,
    /// `check` (passes or fails) or `rule` (marks where `expect` holds as events, in `category`).
    #[serde(default)]
    pub kind: Kind,
    /// A group in the set's list; results roll up by group.
    #[serde(default = "default_group")]
    pub group: String,
    /// What should hold (a rule: where to mark).
    pub expect: String,
    /// Only while this holds (an expression); out of it the check doesn't count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<String>,
    /// `fail` or `warn`: a warning is reported apart and fails `tlmbench check` only with `--fail-on warn`.
    #[serde(default)]
    pub severity: Severity,
    /// A rule's event category.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    /// Violations (or rule runs) shorter than this many seconds are ignored.
    #[serde(default)]
    pub grace: f64,
    /// Seconds after the scope starts that don't count.
    #[serde(default)]
    pub settle: f64,
    /// `missing = "fail"`: a missing value breaks the check; by default missing values are no data.
    #[serde(default, skip_serializing_if = "Missing::is_skip")]
    pub missing: Missing,
    /// `false` keeps the row in the set without running it.
    #[serde(default = "yes")]
    pub enabled: bool,
    /// A rule marks only the first stretch where its condition holds (after `grace`), not every one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub first_only: bool,
}

impl Check {
    /// How many of its stretches count: one for a rule marked First only, else all.
    fn runs_kept(&self) -> usize {
        if self.first_only && self.kind == Kind::Rule { 1 } else { usize::MAX }
    }
}

/// A named list of checks.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CheckSet {
    /// The file format's version: `1`.
    pub schema: u32,
    /// The set's name, as the app, `tlmbench check --set` and a profile's `check_sets` name it.
    pub name: String,
    /// Runs on every file that has its channels, not only where it is attached. A folder run leaves out the files
    /// where none of its rows can run.
    #[serde(default)]
    pub runs_on_any_file: bool,
    /// Only the files whose name matches one of these patterns (`flight-*.csv`: `*` is any characters, `?` one, case
    /// ignored); a pattern with a `/` matches the end of the file's path (`bench/*.csv`). Every file when empty. A file
    /// it isn't for isn't counted: not run, not "Can't run".
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// Groups that show their results but never fail the set.
    #[serde(default)]
    pub info_groups: Vec<String>,
    /// Light's raw windows around this set's violations and events, in `--detail`'s words (`3x,30s,10min`, `30s`, `0`):
    /// what an export uses for them when it isn't told otherwise.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// The set's checks and rules, in order.
    #[serde(default, rename = "check")]
    pub checks: Vec<Check>,
}

pub fn from_toml(text: &str) -> std::result::Result<CheckSet, String> {
    let s: CheckSet = toml::from_str(text).map_err(|e| e.to_string())?;
    if s.schema != SCHEMA {
        return Err(format!("check set schema {} isn't supported (this version reads {SCHEMA})", s.schema));
    }
    Ok(s)
}

pub fn to_toml(set: &CheckSet) -> String {
    toml::to_string(&CheckSet { schema: SCHEMA, ..set.clone() }).expect("check sets serialize")
}

/// What a check got on one file, worst first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Fail,
    Warn,
    /// It couldn't be evaluated (a mistake in the expression).
    Err,
    /// A channel it needs is missing.
    Cant,
    #[default]
    Pass,
    /// Its When never held.
    Na,
    /// A rule: marked events.
    Mark,
    Off,
}

impl Verdict {
    pub fn rank(self) -> u8 {
        match self {
            Verdict::Fail => 5,
            Verdict::Warn => 4,
            Verdict::Err => 3,
            Verdict::Cant => 2,
            Verdict::Pass => 1,
            Verdict::Na | Verdict::Mark | Verdict::Off => 0,
        }
    }
}

mod ns {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &i64, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&v.to_string())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
        String::deserialize(d)?.parse().map_err(serde::de::Error::custom)
    }
}

/// A violation or marked run, in nanoseconds as a recording's times are (decimal strings on the wire).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Span {
    #[serde(with = "ns")]
    pub start: i64,
    /// Equal to `start` for an instant.
    #[serde(with = "ns")]
    pub end: i64,
}

/// One check's result on one file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    pub name: String,
    pub verdict: Verdict,
    /// How many violations (or events).
    pub count: usize,
    /// Their total time, in seconds.
    pub secs: f64,
    /// The first `KEEP_*` of them.
    pub runs: Vec<Span>,
    /// The worst value of the checked quantity inside the violations, and when.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worst: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none", with = "opt_ns")]
    pub worst_t: Option<i64>,
    /// A failed summary check: where its number comes from (owner, Dec 17), so a click can go there: the earliest
    /// sample of a `max` or `min`, the gap a `longest_gap` measured, the moment of a `first_time` or `last_time`.
    /// None for a summary with no one place (a mean, a percentage).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Span>,
    /// A summary check: the number it computed, the function that made it, and the limit it was held to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub function: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<f64>,
    /// How long the scope held, in seconds (the whole recording without a When).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope_secs: Option<f64>,
    /// Why it didn't run, or didn't apply.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub message: String,
    /// The channels its expressions read.
    #[serde(default)]
    pub channels: Vec<String>,
}

mod opt_ns {
    use serde::{Deserialize, Deserializer, Serializer};
    pub fn serialize<S: Serializer>(v: &Option<i64>, s: S) -> Result<S::Ok, S::Error> {
        match v {
            Some(v) => s.serialize_str(&v.to_string()),
            None => s.serialize_none(),
        }
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
        Option::<String>::deserialize(d)?.map(|t| t.parse().map_err(serde::de::Error::custom)).transpose()
    }
}

impl Verdict {
    /// The result as every report writes it.
    pub fn word(self) -> &'static str {
        match self {
            Verdict::Fail => "Fail",
            Verdict::Warn => "Warn",
            Verdict::Err => "Error",
            Verdict::Cant => "Can't run",
            Verdict::Pass => "Pass",
            Verdict::Na => "Not applicable",
            Verdict::Mark => "Events",
            Verdict::Off => "Off",
        }
    }
}

/// A value in a result, as every report writes it: whole from 1000 up, else three decimals at most.
pub fn num(x: f64) -> String {
    if x.abs() >= 1000.0 || x == x.trunc() {
        format!("{x:.0}")
    } else {
        format!("{x:.3}").trim_end_matches('0').trim_end_matches('.').to_owned()
    }
}

impl Outcome {
    /// "Fail · 3× · 4.2 s · worst 5310 at +01:12:40", "Pass · max 16.2 (limit 20)", or why it didn't run.
    pub fn describe(&self) -> String {
        let parts = self.details(&format_time, &format_duration);
        std::iter::once(self.verdict.word().to_owned()).chain(parts).collect::<Vec<_>>().join(" · ")
    }

    /// The parts of [`Outcome::describe`] after the verdict, with times as `at` writes them and lengths as `long` does.
    pub fn details(&self, at: &dyn Fn(i64) -> String, long: &dyn Fn(i64) -> String) -> Vec<String> {
        let mut parts = Vec::new();
        match self.verdict {
            Verdict::Fail | Verdict::Warn | Verdict::Mark if self.count > 0 => {
                parts.push(format!("{}×", self.count));
                parts.push(long((self.secs * 1e9) as i64));
                if let (Some(w), Some(t)) = (self.worst, self.worst_t) {
                    parts.push(format!("worst {} at {}", num(w), at(t)));
                }
                if let Some(r) = self.runs.first() {
                    parts.push(format!("first at {}", at(r.start)));
                }
            }
            _ => {
                if let (Some(v), Some(f)) = (self.value, &self.function) {
                    let lim = self.limit.map(|l| format!(" (limit {})", num(l))).unwrap_or_default();
                    parts.push(format!("{f} {}{lim}", num(v)));
                }
                if !self.message.is_empty() {
                    parts.push(self.message.clone());
                }
            }
        }
        parts
    }
}

/// A group's worst result.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GroupRoll {
    pub name: String,
    pub verdict: Verdict,
    /// Event count of its rules.
    pub events: usize,
    pub info: bool,
    /// Checks that counted (not N/A, rules or off), and how many of them failed, warned and passed.
    pub total: usize,
    pub failed: usize,
    pub warned: usize,
    pub passed: usize,
}

/// A set's roll-up: a group takes the worst of its checks, a set the worst of its groups that aren't info only.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Rollup {
    pub groups: Vec<GroupRoll>,
    pub verdict: Verdict,
    pub failed: usize,
    pub warned: usize,
    pub events: usize,
    /// Whether anything ran (a set where every check can't run doesn't apply to the file).
    pub applies: bool,
}

/// A set's results on one file.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SetResult {
    pub set: String,
    pub outcomes: Vec<Outcome>,
    pub rollup: Rollup,
}

pub fn rollup(set: &CheckSet, outcomes: &[Outcome]) -> Rollup {
    let mut groups: Vec<(String, Vec<&Outcome>)> = Vec::new();
    for (k, o) in set.checks.iter().zip(outcomes) {
        match groups.iter_mut().find(|(g, _)| *g == k.group) {
            Some((_, v)) => v.push(o),
            None => groups.push((k.group.clone(), vec![o])),
        }
    }
    let worst =
        |vs: &mut dyn Iterator<Item = Verdict>| vs.fold(Verdict::Pass, |a, b| if b.rank() > a.rank() { b } else { a });
    let rolls: Vec<GroupRoll> = groups
        .into_iter()
        .map(|(name, os)| {
            let counted: Vec<Verdict> = os
                .iter()
                .map(|o| o.verdict)
                .filter(|v| !matches!(v, Verdict::Na | Verdict::Mark | Verdict::Off))
                .collect();
            let events = os.iter().filter(|o| o.verdict == Verdict::Mark).map(|o| o.count).sum();
            let verdict = if !counted.is_empty() {
                worst(&mut counted.iter().copied())
            } else if os.iter().any(|o| o.verdict == Verdict::Mark) {
                Verdict::Mark
            } else if !os.is_empty() && os.iter().all(|o| o.verdict == Verdict::Off) {
                Verdict::Off
            } else {
                Verdict::Na
            };
            let n = |v: Verdict| os.iter().filter(|o| o.verdict == v).count();
            GroupRoll {
                info: set.info_groups.contains(&name),
                name,
                verdict,
                events,
                total: counted.len(),
                failed: n(Verdict::Fail),
                warned: n(Verdict::Warn),
                passed: n(Verdict::Pass),
            }
        })
        .collect();
    let main: Vec<&GroupRoll> =
        rolls.iter().filter(|g| !g.info && !matches!(g.verdict, Verdict::Na | Verdict::Mark | Verdict::Off)).collect();
    let verdict = if !main.is_empty() {
        worst(&mut main.iter().map(|g| g.verdict))
    } else if rolls.iter().any(|g| g.verdict == Verdict::Mark) {
        Verdict::Mark
    } else {
        Verdict::Na
    };
    Rollup {
        verdict,
        failed: outcomes.iter().filter(|o| o.verdict == Verdict::Fail).count(),
        warned: outcomes.iter().filter(|o| o.verdict == Verdict::Warn).count(),
        events: rolls.iter().map(|g| g.events).sum(),
        applies: outcomes.iter().any(|o| !matches!(o.verdict, Verdict::Cant | Verdict::Err | Verdict::Off)),
        groups: rolls,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// Running

/// The inputs of a check, read only inside the scope: samples outside it are gaps, so one-number functions see the
/// scope alone and sample checks count only samples in it.
struct Masked<'a> {
    inner: &'a dyn Env,
    /// Seconds from the recording's start, sorted and apart.
    scope: &'a [(f64, f64)],
}

impl Env for Masked<'_> {
    fn series(&self, name: &str) -> Option<Series> {
        self.read(name, 0..self.inner.samples()?)
    }
    fn read(&self, name: &str, r: Range<usize>) -> Option<Series> {
        let mut s = self.inner.read(name, r)?;
        // the first span that ends after the first sample: a read of a long recording's end doesn't walk every span
        let mut at = if s.is_empty() { 0 } else { self.scope.partition_point(|&(_, b)| b <= s.time(0)) };
        for i in 0..s.len() {
            let t = s.time(i);
            while at < self.scope.len() && self.scope[at].1 <= t {
                at += 1;
            }
            if !(at < self.scope.len() && self.scope[at].0 <= t) {
                s.v[i] = f64::NAN;
            }
        }
        Some(s)
    }
    fn samples(&self) -> Option<usize> {
        self.inner.samples()
    }
    fn hz(&self) -> Option<f64> {
        self.inner.hz()
    }
    fn label(&self, c: &str, t: &str) -> Option<f64> {
        self.inner.label(c, t)
    }
    fn limits(&self, c: &str, alarm: bool) -> Option<(Option<f64>, Option<f64>)> {
        self.inner.limits(c, alarm)
    }
    fn grid(&self, r: Range<usize>) -> Option<Grid> {
        self.inner.grid(r)
    }
    fn in_scope(&self, t: f64) -> bool {
        self.scope.get(self.scope.partition_point(|&(_, b)| b <= t)).is_some_and(|&(a, _)| a <= t)
    }
}

/// What evaluating a (sub)expression over the whole recording gave.
enum Got {
    Number(f64),
    Series,
}

fn stream(e: &Expr, env: &dyn Env, sink: &mut dyn FnMut(&Series)) -> std::result::Result<Got, String> {
    match tlmbench_expr::run(e, env, tlmbench_expr::CHUNK, &mut |_, s| sink(s)) {
        Ok(Some(x)) => Ok(Got::Number(x)),
        Ok(None) => Ok(Got::Series),
        Err(e) => Err(e.msg),
    }
}

fn truthy(x: f64) -> bool {
    !x.is_nan() && x != 0.0
}

/// A parsed check with its recipes substituted.
pub(crate) fn prepare(text: &str, recipes: &[Recipe], env: &dyn Env) -> std::result::Result<Expr, (Verdict, String)> {
    let has = |n: &str| env.read(n, 0..0).is_some();
    let mut all = vec![Recipe {
        name: "\0check".into(),
        expr: text.into(),
        unit: None,
        category: None,
        decimals: None,
        automatic: false,
    }];
    all.extend(recipes.iter().filter(|r| r.name != "\0check").cloned());
    let (mut ok, mut failed) = recipe::resolve(&all[..], &has);
    // `resolve` resolves every recipe; only the first is ours
    if let Some(pos) = ok.iter().position(|r| r.recipe.name == "\0check") {
        return Ok(ok.swap_remove(pos).expr);
    }
    let e = failed.drain(..).find(|(n, _)| n == "\0check").map(|(_, e)| e).expect("the check was resolved or not");
    Err(if e.msg.starts_with("There's no channel called") { (Verdict::Cant, e.msg) } else { (Verdict::Err, e.msg) })
}

fn ns_of(t_first: i64, secs: f64) -> i64 {
    t_first + (secs * 1e9).round() as i64
}

/// The one-number function a summary check's row names: a dropout function by its own name, though it runs as the
/// calls it stands for (`longest_gap(x)` is `max(gap(x))`).
fn function_of(e: &Expr) -> Option<String> {
    let Expr::Call { f, args, .. } = e else { return None };
    let call = |e: &Expr, name: &str| match e {
        Expr::Call { f, args, .. } if f == name && args.len() == 1 => Some(args[0].clone()),
        _ => None,
    };
    let spacing = |e: &Expr| call(e, "gap").is_some();
    let own = match (f.as_str(), args.as_slice()) {
        ("max", [a]) if spacing(a) => Some("longest_gap"),
        ("sum", [Expr::Bin { op: BinOp::Gt, a, .. }]) if spacing(a) => Some("gaps"),
        ("pct", [a]) if call(a, "present").is_some() => Some("pct_present"),
        _ => None,
    };
    Some(own.map_or_else(|| f.clone(), str::to_string))
}

/// Where a summary's number `v` comes from, in seconds from the first sample: the earliest sample where a `max` or
/// `min` reaches it (a `longest_gap`, which is `max(gap(x))`, the gap itself), or a `first_time` or `last_time`'s
/// moment. None for the others, or when `v` isn't one sample's value.
fn summary_at(l: &Expr, env: &dyn Env, v: f64) -> Option<(f64, f64)> {
    let Expr::Call { f, args, .. } = l else { return None };
    match (f.as_str(), args.as_slice()) {
        ("first_time" | "last_time", [_]) => Some((v, v)),
        ("max" | "min", [a]) => {
            let gap = matches!(a, Expr::Call { f, args, .. } if f == "gap" && args.len() == 1);
            let mut at = None;
            let _ = stream(a, env, &mut |s| {
                if at.is_some() {
                    return;
                }
                at = (0..s.len()).find(|&i| s.v[i] == v).map(|i| s.time(i));
            });
            at.map(|t| if gap { (t - v, t) } else { (t, t) })
        }
        _ => None,
    }
}

/// Runs one check on a recording. Times in the result are nanoseconds on the recording's own clock (`t_first` is the
/// first sample's); `recipes` are the library, for names that aren't channels.
pub fn run_check(env: &dyn Env, k: &Check, t_first: i64, recipes: &[Recipe]) -> Outcome {
    let mark = k.kind == Kind::Rule;
    let mut out = Outcome {
        name: k.name.clone(),
        verdict: if mark { Verdict::Mark } else { Verdict::Pass },
        ..Outcome::default()
    };
    let bail = |mut out: Outcome, v: Verdict, msg: &str| {
        out.verdict = v;
        out.message = msg.to_string();
        out
    };
    if !k.enabled {
        return bail(out, Verdict::Off, "turned off");
    }
    if k.expect.trim().is_empty() {
        return bail(out, Verdict::Err, if mark { "no condition yet" } else { "nothing to expect yet" });
    }
    let expect = match prepare(&k.expect, recipes, env) {
        Ok(e) => e,
        Err((v, m)) => return bail(out, v, &m),
    };
    let when = match k.when.as_deref().filter(|w| !w.trim().is_empty()) {
        None => None,
        Some(w) => match prepare(w, recipes, env) {
            Ok(e) => Some(e),
            Err((v, m)) => return bail(out, v, &format!("When: {m}")),
        },
    };
    for e in std::iter::once(&expect).chain(&when) {
        for n in e.names() {
            let first = n.split('|').next().unwrap_or(n).trim().to_string();
            if !out.channels.contains(&first) {
                out.channels.push(first);
            }
        }
    }
    let dt = env.step().unwrap_or(1.0);

    // the scope: runs where When holds, after the settle time
    let mut scope: Vec<(f64, f64)> = Vec::new();
    if let Some(w) = &when {
        let mut held = Held::default();
        let got = stream(w, env, &mut |s| held.rows(s, k.settle, dt, |span| scope.push(span)));
        match got {
            Err(m) => return bail(out, Verdict::Err, &format!("When: {m}")),
            Ok(Got::Number(x)) if !truthy(x) => return bail(out, Verdict::Na, "When is never true"),
            Ok(Got::Number(_)) => {}
            Ok(Got::Series) => {
                scope.extend(held.open.and_then(|h| h.span(None, k.settle, dt)));
                if scope.is_empty() {
                    return bail(out, Verdict::Na, "its When never held");
                }
            }
        }
    }
    let scoped = !scope.is_empty();
    let masked = Masked { inner: env, scope: &scope };
    let env: &dyn Env = if scoped { &masked } else { env };
    if scoped {
        out.scope_secs = Some(scope.iter().map(|(a, b)| b - a).sum());
    }

    // a comparison's left side is the quantity checked: its worst value in a violation, or a summary's number
    let (lhs, rhs) = match &expect {
        Expr::Bin { op: BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge, a, b } => (Some(a.as_ref()), Some(b.as_ref())),
        _ => (None, None),
    };
    let op = if let Expr::Bin { op, .. } = &expect { Some(*op) } else { None };

    let mut in_scope = 0usize;
    let mut runs: Vec<Run> = Vec::new();
    let mut cur: Option<Run> = None;
    let mut seen = Spacing::default();
    // a missing value breaks a check that says so, inside its scope (outside it, When masks samples to missing too)
    let missing_fails = k.missing == Missing::Fail && !mark;
    // the spans are in time order and don't overlap: only the first that ends after t can hold it (a When that flips
    // often has hundreds of thousands of spans, and this runs for every masked sample)
    let in_scope_at =
        |t: f64| !scoped || scope.get(scope.partition_point(|&(_, b)| b <= t)).is_some_and(|&(a, _)| a <= t);
    // `quantity < 5` reads the quantity and compares here: a summary's number is then known from its one pass, which
    // took two (the comparison, then the number again for the row) (D-perf-03); the values are the ones the
    // expression's own comparison gives (missing stays missing)
    let direct = match (&expect, rhs) {
        (Expr::Bin { op, .. }, Some(Expr::Num(c))) => Some((*op, *c)),
        _ => None,
    };
    let cmp = |v: f64| -> f64 {
        let Some((op, c)) = direct else { return v };
        if v.is_nan() || c.is_nan() {
            return f64::NAN;
        }
        let y = match op {
            BinOp::Lt => v < c,
            BinOp::Le => v <= c,
            BinOp::Gt => v > c,
            _ => v >= c,
        };
        y as i32 as f64
    };
    let target = if direct.is_some() { lhs.expect("a comparison has a left side") } else { &expect };
    // with the quantity read here, each violation's worst value is found in the same pass (the samples between a
    // violation's own are on the right side of the limit, so they're never the worst); `up`: the larger is worse
    let up = matches!(op, Some(BinOp::Lt | BinOp::Le)) != mark;
    let got = stream(target, env, &mut |s| {
        for i in 0..s.len() {
            let raw = s.v[i];
            let v = cmp(raw);
            if v.is_nan() && !(missing_fails && in_scope_at(s.time(i))) {
                seen.missing(s, i, || scoped && !in_scope_at(s.time(i)));
                continue;
            }
            in_scope += 1;
            let bad = v.is_nan() || truthy(v) == mark;
            seen.value(s, i, in_scope, bad);
            if bad {
                let linked = seen.bad(in_scope);
                let t = s.time(i);
                let r = match &mut cur {
                    Some(r) if t - r.b <= JOIN_SECS + 1e-9 => r,
                    c => {
                        runs.extend(c.take());
                        c.insert(Run { a: t, b: t, linked, worst: None, tail: None })
                    }
                };
                r.b = t;
                seen.held = Some(runs.len());
                if direct.is_some() && worse(raw, r.worst, up) {
                    r.worst = Some((raw, t));
                }
            }
        }
        seen.end(s);
    });
    let got = match got {
        Ok(g) => g,
        Err(m) => return bail(out, Verdict::Err, &m),
    };
    runs.extend(cur);
    let sev = if k.severity == Severity::Warn { Verdict::Warn } else { Verdict::Fail };

    if let Got::Number(raw) = got {
        let x = cmp(raw);
        // a summary: one number for the scope
        if mark {
            return bail(
                out,
                Verdict::Err,
                "a rule marks where something holds over time; this gives one number (use it as a check)",
            );
        }
        if let Some(l) = lhs {
            out.value = match direct {
                Some(_) => Some(raw),
                None => match stream(l, env, &mut |_| {}) {
                    Ok(Got::Number(v)) => Some(v),
                    _ => None,
                },
            };
            out.function = function_of(l);
            out.limit = rhs.and_then(|r| if let Expr::Num(v) = r { Some(*v) } else { None });
        }
        if x.is_nan() {
            return bail(out, Verdict::Na, if scoped { "no samples in scope" } else { "no samples" });
        }
        if x == 0.0 {
            out.verdict = sev;
            if let (Some(l), Some(v)) = (lhs, out.value) {
                out.at = summary_at(l, env, v).map(|(a, b)| Span { start: ns_of(t_first, a), end: ns_of(t_first, b) });
            }
        }
        return out;
    }

    if in_scope == 0 {
        return bail(out, Verdict::Na, if when.is_some() { "its When never held" } else { "no samples" });
    }
    out.scope_secs.get_or_insert(in_scope as f64 * dt);
    let kept = violations(runs.into_iter(), &seen, in_scope, dt, k, up);
    if kept.is_empty() {
        return out;
    }
    out.verdict = if mark { Verdict::Mark } else { sev };
    out.count = kept.len();
    out.secs = kept.iter().map(|(r, one)| r.b - r.a + one).sum();
    // a rule's one-sample run is an instant
    let keep = if mark { KEEP_RULE } else { KEEP_CHECK };
    out.runs = kept
        .iter()
        .take(keep)
        .map(|(r, one)| Span { start: ns_of(t_first, r.a), end: ns_of(t_first, if mark { r.b } else { r.b + one }) })
        .collect();

    // the worst value: furthest past the limit, within the violations (the earliest of equals)
    if direct.is_some() {
        let worst = kept.iter().filter_map(|(r, _)| r.worst).reduce(|w, x| if worse(x.0, Some(w), up) { x } else { w });
        if let Some((w, t)) = worst.filter(|w| w.0.is_finite()) {
            out.worst = Some(w);
            out.worst_t = Some(ns_of(t_first, t));
        }
    } else if let (Some(l), Some(_)) = (lhs, op) {
        let (mut w, mut wt) = (if up { f64::NEG_INFINITY } else { f64::INFINITY }, None);
        let mut at = 0;
        let _ = stream(l, env, &mut |s| {
            for i in 0..s.len() {
                let t = s.time(i);
                while at < kept.len() && kept[at].0.b < t {
                    at += 1;
                }
                let v = s.v[i];
                if at < kept.len() && kept[at].0.a <= t && !v.is_nan() && (if up { v > w } else { v < w }) {
                    (w, wt) = (v, Some(t));
                }
            }
        });
        if w.is_finite() {
            out.worst = Some(w);
            out.worst_t = wt.map(|t| ns_of(t_first, t));
        }
    }
    out
}

/// The rows of a When, one after another: the run where it holds now, and the time of the row before.
#[derive(Clone, Copy, Debug, Default)]
struct Held {
    open: Option<Holds>,
    before: Option<f64>,
}

/// A run of rows where a When holds: its first and last so far, and where its scope starts, once a row is in it (the
/// settle time has passed).
#[derive(Clone, Copy, Debug)]
struct Holds {
    first: f64,
    last: f64,
    from: Option<f64>,
}

/// How far a scope reaches past a row of it: half a sample (`dt`), or half the way to the row beside it where that is
/// closer than that, as in the fast part of a recording that changes its rate. The scope never holds that row.
fn reach(dt: f64, beside: Option<f64>) -> f64 {
    beside.filter(|d| *d <= dt / 2.0).unwrap_or(dt) / 2.0
}

impl Held {
    /// Looks at the rows of `s`, and hands on each span of the scope that ends in them.
    fn rows(&mut self, s: &Series, settle: f64, dt: f64, mut span: impl FnMut((f64, f64))) {
        for i in 0..s.len() {
            if truthy(s.v[i]) {
                let t = s.time(i);
                match &mut self.open {
                    Some(h) => {
                        if h.from.is_none() {
                            h.from = Holds::start(h.first, Some(h.last), t, settle, dt);
                        }
                        h.last = t;
                    }
                    None => {
                        let before = if i > 0 { Some(s.time(i - 1)) } else { self.before };
                        self.open = Some(Holds { first: t, last: t, from: Holds::start(t, before, t, settle, dt) });
                    }
                }
            } else if let Some(x) = self.open.take().and_then(|h| h.span(Some(s.time(i)), settle, dt)) {
                span(x);
            }
        }
        if !s.is_empty() {
            self.before = Some(s.time(s.len() - 1));
        }
    }
}

impl Holds {
    /// Where the scope starts if the row at `t` is its first: `settle` after `first`, less what it reaches. None while the
    /// row is before that. The row `before` it isn't in the scope.
    fn start(first: f64, before: Option<f64>, t: f64, settle: f64, dt: f64) -> Option<f64> {
        let x = first + settle - reach(dt, before.map(|b| t - b));
        (x <= t).then(|| before.filter(|b| x <= *b).map_or(x, |b| (b + t) / 2.0))
    }

    /// The scope of the run, ended by the row at `next` (None: by the recording's end), if there is any.
    fn span(&self, next: Option<f64>, settle: f64, dt: f64) -> Option<(f64, f64)> {
        // a scope between two rows holds no value, but it was a scope
        let x = self.from.or(Some(self.first + settle - dt / 2.0).filter(|x| *x > self.last))?;
        let y = self.last + reach(dt, next.map(|n| n - self.last));
        (y > x).then_some((x, y))
    }
}

/// A check that follows a live recording (S5.3-06): each call looks only at the samples that arrived since the last
/// one, with the warm-up a rolling window or a filter needs before them (filters run forward, as live derived channels
/// do), and keeps what it found so far: When's scope, the violations and each one's worst value. For element-wise and
/// windowed expressions the outcome is the one a whole run gives; a summary (one number), a running total, or a window
/// that a gap left short runs whole, as before.
#[derive(Debug, Default)]
pub struct LiveCheck {
    /// What the state was found for (the row, the recipes, the labels and limits, the recording's start); a change
    /// starts again.
    key: String,
    plan: Option<LivePlan>,
    /// Samples looked at.
    done: usize,
    /// When's closed scope (seconds from the start) and where its rows stand.
    scope: Vec<(f64, f64)>,
    /// The closed scope's length in seconds (summed as it grows: the outcome doesn't add up every span each call).
    scope_secs: f64,
    held: Held,
    in_scope: usize,
    runs: Vec<Run>,
    cur: Option<Run>,
    seen: Spacing,
}

#[derive(Debug)]
struct LivePlan {
    expect: Expr,
    when: Option<Expr>,
    /// A comparison's left side (its worst value is kept) and whether larger is worse.
    lhs: Option<(Expr, bool)>,
    /// The row runs whole each time.
    whole: bool,
    /// Filters run forward only (a live recording). A sweep of a whole file isn't causal: it takes only element-wise
    /// rows, and the others run whole.
    causal: bool,
}

/// Bad values within [`JOIN_SECS`] of one another: a violation, or a part of one in a slow recording ([`violations`]).
#[derive(Clone, Copy, Debug)]
struct Run {
    /// The times of its first and last.
    a: f64,
    b: f64,
    /// Nothing but missing values lie between the run before and this one.
    linked: bool,
    /// The worst value in it so far, and when; and the worst of the samples after its last violation (they count only
    /// if the run goes on past them, as a whole run's span does).
    worst: Option<(f64, f64)>,
    tail: Option<(f64, f64)>,
}

/// Whether `v` is further past a check's limit than the worst so far.
fn worse(v: f64, than: Option<(f64, f64)>, up: bool) -> bool {
    !v.is_nan() && than.is_none_or(|(w, _)| if up { v > w } else { v < w })
}

/// How many spacings before a value, and after it, say how far apart the values around it are.
const SIDE: usize = 4;

/// The spacings around a run's last value: up to [`SIDE`] before it, then as many after it.
#[derive(Clone, Debug)]
struct Around {
    run: usize,
    d: [f64; 2 * SIDE],
    n: usize,
    after: usize,
}

impl Around {
    /// Their median (the longer of the middle two), so a gap or two beside the value aren't taken for its spacing, and
    /// where a recording slows down its first slow values are slow. None for too few to say.
    fn median(&self) -> Option<f64> {
        let mut d = self.d;
        d[..self.n].sort_unstable_by(f64::total_cmp);
        (self.n >= 3).then(|| d[self.n / 2])
    }
}

/// The last [`SIDE`] spacings, in no order, and how many there were in all.
#[derive(Clone, Copy, Debug, Default)]
struct Before {
    d: [f64; SIDE],
    n: usize,
}

impl Before {
    #[inline]
    fn push(&mut self, d: f64) {
        self.d[self.n % SIDE] = d;
        self.n += 1;
    }

    fn around(&self, run: usize) -> Around {
        let mut d = [0.0; 2 * SIDE];
        d[..SIDE].copy_from_slice(&self.d);
        Around { run, d, n: self.n.min(SIDE), after: 0 }
    }
}

/// How far apart the values a check reads are: usually, and around each run of bad ones, since a recording can change its
/// rate. It isn't the recording's own spacing: a channel can have a value in one row of a hundred. Every sample of every
/// check passes here, a billion in a long recording, so values side by side in a recording with a rate, whose spacing is
/// known, cost nothing: they are counted from what is left over.
#[derive(Clone, Debug, Default)]
struct Spacing {
    /// The last value's time (while `beside`, of the last one looked at).
    last: Option<f64>,
    /// The row before had a value, and the next one is known to be close: `side` seconds.
    beside: bool,
    side: f64,
    /// The scope ended since the last value, and since the last bad one.
    left: bool,
    parted: bool,
    /// Which value, counted from 1, the last bad one was, and the last one looked at.
    bad: usize,
    from: usize,
    /// How many values were not beside the one before, and came within [`SLOW_SECS`] of it.
    looked: usize,
    close: usize,
    /// The other spacings, by size (sixteen steps to a doubling): how many, and their sum.
    slow: BTreeMap<i32, (usize, f64)>,
    before: Before,
    /// The run the last value belongs to, if it was a bad one: nothing after it is known yet.
    held: Option<usize>,
    /// Runs whose last value has fewer than [`SIDE`] spacings after it, and the median around the others' (0: unknown).
    open: Vec<Around>,
    around: Vec<f64>,
}

impl Spacing {
    /// Sample `i` of `s` has no value; `out` says whether it is outside the scope.
    #[inline]
    fn missing(&mut self, s: &Series, i: usize, out: impl FnOnce() -> bool) {
        if self.beside {
            self.beside = false;
            if i > 0 {
                self.last = Some(s.time(i - 1));
            }
        }
        if !self.left && self.last.is_some() && out() {
            (self.left, self.parted) = (true, true);
        }
    }

    /// Sample `i` of `s` has the `n`th value, a bad one if `hit` (then [`Spacing::bad`] is next).
    #[inline]
    fn value(&mut self, s: &Series, i: usize, n: usize, hit: bool) {
        // beside the one before and as good or bad as it, with nothing waiting for what comes after
        if self.beside && self.held.is_some() == hit && self.open.is_empty() {
            return;
        }
        self.next(s, i, n, hit);
    }

    fn next(&mut self, s: &Series, i: usize, n: usize, hit: bool) {
        // the same, by its time: the most of a recording with a time column
        if let (Grid::Stamps(t), Some(last), false) = (&s.grid, self.last, self.left)
            && self.held.is_some() == hit
            && self.open.is_empty()
        {
            let d = t[i] - last;
            if d > 0.0 && d <= SLOW_SECS {
                (self.last, self.from) = (Some(t[i]), n);
                (self.looked, self.close) = (self.looked + 1, self.close + 1);
                self.before.push(d);
                return;
            }
        }
        self.look(s, i, n, hit);
    }

    fn look(&mut self, s: &Series, i: usize, n: usize, hit: bool) {
        let t = s.time(i);
        for _ in 0..(n - 1 - self.from).min(SIDE) {
            self.before.push(self.side);
        }
        self.from = n;
        let last = self.last.replace(t);
        let d = if self.beside {
            self.side
        } else {
            self.looked += 1;
            if std::mem::take(&mut self.left) {
                // the values out of the scope say nothing of those in it
                if let Some(run) = self.held.take() {
                    self.wait(run);
                }
                for w in std::mem::take(&mut self.open) {
                    self.done(&w);
                }
                self.before = Before::default();
                0.0
            } else {
                let d = last.map_or(0.0, |last| t - last);
                if d > SLOW_SECS {
                    let of = self.slow.entry((d.log2() * 16.0).floor() as i32).or_default();
                    *of = (of.0 + 1, of.1 + d);
                } else if d > 0.0 {
                    self.close += 1;
                }
                d
            }
        };
        if d > 0.0 {
            // (a bad value that joins the run of the one before is its last value now)
            if let Some(run) = self.held.take()
                && !(hit && d <= JOIN_SECS + 1e-9)
            {
                self.wait(run);
            }
            for w in &mut self.open {
                w.d[w.n] = d;
                (w.n, w.after) = (w.n + 1, w.after + 1);
            }
            while self.open.first().is_some_and(|w| w.after == SIDE) {
                let w = self.open.remove(0);
                self.done(&w);
            }
            self.before.push(d);
        }
        if let Grid::Rate { hz, .. } = s.grid
            && hz * SLOW_SECS >= 1.0
        {
            (self.beside, self.side) = (true, 1.0 / hz);
        }
    }

    /// The last value was `run`'s last so far: the spacings to come say how far apart the values around it are.
    fn wait(&mut self, run: usize) {
        // (only the newest run can go on past a last value that was taken for its last)
        let w = self.before.around(run);
        match self.open.last_mut().filter(|w| w.run == run) {
            Some(last) => *last = w,
            None => self.open.push(w),
        }
    }

    fn done(&mut self, w: &Around) {
        if self.around.len() <= w.run {
            self.around.resize(w.run + 1, 0.0);
        }
        self.around[w.run] = w.median().unwrap_or(0.0);
    }

    /// The `n`th value is a bad one: whether nothing but missing values came since the last bad one.
    fn bad(&mut self, n: usize) -> bool {
        let next = std::mem::replace(&mut self.bad, n) + 1 == n;
        !std::mem::take(&mut self.parted) && next
    }

    /// The samples of `s` have been seen; the next ones are in another.
    fn end(&mut self, s: &Series) {
        if self.beside && !s.is_empty() {
            self.last = Some(s.time(s.len() - 1));
        }
    }

    /// The median spacing of the `n` values; None when they aren't slow.
    fn usual(&self, n: usize) -> Option<f64> {
        let close = self.close + (n - self.looked);
        let mut before = close;
        let half = (close + self.slow.values().map(|s| s.0).sum::<usize>()) / 2;
        self.slow
            .values()
            .find(|s| {
                before += s.0;
                before > half
            })
            .filter(|_| close <= half)
            .map(|s| s.1 / s.0 as f64)
    }

    /// The median spacing around the last value of run `run`, of the `n` values so far.
    fn around(&self, run: usize, n: usize) -> Option<f64> {
        if self.held == Some(run) {
            let mut before = self.before;
            for _ in 0..(n - self.from).min(SIDE) {
                before.push(self.side);
            }
            return before.around(run).median();
        }
        match self.open.iter().find(|w| w.run == run) {
            Some(w) => w.median(),
            None => self.around.get(run).copied().filter(|d| *d > 0.0),
        }
    }
}

/// The violations `runs` make of the `n` values `seen`, those shorter than the grace left out, each with how long its last
/// value counts for. Among slow values, runs with nothing but a missing value between them are one violation: each would
/// last one value, and a grace would let any number of them pass. What is slow, and how long a value counts for, goes by
/// the values around it where they are far from what is usual. `dt`: the recording's own spacing.
fn violations(
    runs: impl Iterator<Item = Run>,
    seen: &Spacing,
    n: usize,
    dt: f64,
    k: &Check,
    up: bool,
) -> Vec<(Run, f64)> {
    let usual = seen.usual(n);
    let base = usual.unwrap_or(dt);
    let slow = |around: Option<f64>| around.filter(|d| *d > JOIN_SECS + 1e-9);
    let lasts = |around: Option<f64>| {
        around
            .filter(|d| d * JOIN_SPACINGS < base || *d > base * JOIN_SPACINGS && slow(around).is_some())
            .unwrap_or(base)
    };
    let near = |around: Option<f64>| JOIN_SPACINGS * slow(around).unwrap_or(0.0).max(usual.unwrap_or(0.0));
    let mut kept: Vec<(Run, f64)> = Vec::new();
    let mut cur: Option<(Run, Option<f64>)> = None;
    let long = |(r, around): (Run, Option<f64>)| {
        let one = lasts(around);
        (r.b - r.a + one + 1e-6 >= k.grace).then_some((r, one))
    };
    for (i, r) in runs.enumerate() {
        let around = seen.around(i, n);
        match &mut cur {
            Some((c, last)) if r.linked && r.a - c.b <= near(*last) => {
                for (v, t) in c.tail.into_iter().chain(r.worst) {
                    if worse(v, c.worst, up) {
                        c.worst = Some((v, t));
                    }
                }
                (c.b, c.tail, *last) = (r.b, r.tail, around);
            }
            c => {
                kept.extend(c.replace((r, around)).and_then(long));
                if kept.len() >= k.runs_kept() {
                    return kept;
                }
            }
        }
    }
    kept.extend(cur.and_then(long));
    kept
}

/// Samples `r` of `e` alone: element by element, or after its warm-up. `None` when it needs the whole recording, is
/// one number, or a gap left a window short.
fn live_range(e: &Expr, env: &dyn Env, r: Range<usize>, causal: bool) -> std::result::Result<Option<Series>, String> {
    let hz = env.hz().unwrap_or(1.0);
    let got = if tlmbench_expr::is_stateless(e) {
        tlmbench_expr::eval_range(e, env, r).map(Some)
    } else if !causal {
        return Ok(None);
    } else {
        match tlmbench_expr::warm_rows_live(e, hz) {
            Some(warm) => tlmbench_expr::eval_warm_live(e, env, r, warm),
            None => return Ok(None),
        }
    };
    match got {
        Ok(Some(tlmbench_expr::Val::Ser(s))) => Ok(Some(s)),
        Ok(_) => Ok(None),
        Err(e) => Err(e.msg),
    }
}

impl LiveCheck {
    /// The row's outcome on `env` (a live recording as it is now), looking only at what is new since the last call.
    /// `key` names what the state depends on besides the row (recipes, labels and limits); `t_first` is the
    /// recording's first sample time.
    pub fn advance(&mut self, env: &dyn Env, k: &Check, t_first: i64, recipes: &[Recipe], key: &str) -> Outcome {
        let key = format!("{}\u{0}{key}\u{0}{t_first}\u{0}{:?}", serde_json::to_string(k).unwrap_or_default(), recipes);
        let n = env.samples().unwrap_or(0);
        if key != self.key || n < self.done {
            *self = LiveCheck { key, ..LiveCheck::default() };
        }
        if self.plan.is_none() {
            self.plan = Some(Self::plan(env, k, recipes, true));
        }
        let plan = self.plan.as_ref().expect("planned");
        if plan.whole {
            return run_check(env, k, t_first, recipes);
        }
        match self.step(env, k, n) {
            Ok(true) => self.outcome(env, k, t_first),
            // a window fell short, or the row needs the whole recording after all: run it whole this time
            Ok(false) => run_check(env, k, t_first, recipes),
            Err(_) => {
                self.plan.as_mut().expect("planned").whole = true;
                run_check(env, k, t_first, recipes)
            }
        }
    }

    fn plan(env: &dyn Env, k: &Check, recipes: &[Recipe], causal: bool) -> LivePlan {
        let whole = |e: Expr| LivePlan { expect: e, when: None, lhs: None, whole: true, causal };
        if !k.enabled || k.expect.trim().is_empty() {
            return whole(Expr::Num(0.0));
        }
        let Ok(expect) = prepare(&k.expect, recipes, env) else { return whole(Expr::Num(0.0)) };
        let when = match k.when.as_deref().filter(|w| !w.trim().is_empty()) {
            None => None,
            Some(w) => match prepare(w, recipes, env) {
                Ok(e) => Some(e),
                Err(_) => return whole(expect),
            },
        };
        let mark = k.kind == Kind::Rule;
        let lhs = match &expect {
            Expr::Bin { op: op @ (BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge), a, .. } => {
                Some((a.as_ref().clone(), matches!(op, BinOp::Lt | BinOp::Le) != mark))
            }
            _ => None,
        };
        let hz = env.hz().unwrap_or(1.0);
        // a sweep of a whole file takes element-wise rows only: a window or filter there would restart from its warm-up
        // each step, where the whole run carries its sums along, and a value's last digits could differ
        let follows =
            |e: &Expr| tlmbench_expr::is_stateless(e) || (causal && tlmbench_expr::warm_rows_live(e, hz).is_some());
        let ok = follows(&expect) && when.as_ref().is_none_or(follows) && lhs.as_ref().is_none_or(|(l, _)| follows(l));
        LivePlan { expect, when, lhs, whole: !ok, causal }
    }

    /// Looks at samples `done..n`; false when they can't be looked at alone this time, and then nothing it kept
    /// changes.
    fn step(&mut self, env: &dyn Env, k: &Check, n: usize) -> std::result::Result<bool, String> {
        let (spans, secs, held) = (self.scope.len(), self.scope_secs, self.held);
        let got = self.step_new(env, k, n);
        if !matches!(got, Ok(true)) {
            self.scope.truncate(spans);
            self.scope_secs = secs;
            self.held = held;
        }
        got
    }

    /// [`LiveCheck::step`]'s work: When's new spans go straight onto the scope (a step doesn't copy it: a When that
    /// flips often has millions of spans over a long recording), and the caller takes them back if it stops short.
    fn step_new(&mut self, env: &dyn Env, k: &Check, n: usize) -> std::result::Result<bool, String> {
        let (a, plan) = (self.done, self.plan.as_ref().expect("planned"));
        if n <= a {
            return Ok(true);
        }
        let dt = env.step().unwrap_or(1.0);
        let mark = k.kind == Kind::Rule;
        // When first: the scope of the new samples is then known
        let scope = &mut self.scope;
        if let Some(w) = &plan.when {
            let Some(s) = live_range(w, env, a..n, plan.causal)? else { return Ok(false) };
            self.held.rows(&s, k.settle, dt, |(x, y)| {
                scope.push((x, y));
                self.scope_secs += y - x;
            });
        }
        // the mask: the scope, and the run of When that is still open (taken off again below)
        let opened = self.held.open.and_then(|h| h.from).map(|x| (x, f64::INFINITY));
        scope.extend(opened);
        let got = self.mask_step(env, k, n, a, mark);
        if opened.is_some() {
            self.scope.pop();
        }
        got
    }

    /// The expectation and its left side over samples `a..n`, masked to the scope `self.scope` holds now.
    fn mask_step(
        &mut self,
        env: &dyn Env,
        k: &Check,
        n: usize,
        a: usize,
        mark: bool,
    ) -> std::result::Result<bool, String> {
        let plan = self.plan.as_ref().expect("planned");
        let mask = &self.scope;
        let masked = Masked { inner: env, scope: mask };
        let env: &dyn Env = if plan.when.is_some() { &masked } else { env };
        let Some(s) = live_range(&plan.expect, env, a..n, plan.causal)? else { return Ok(false) };
        let lhs = match &plan.lhs {
            Some((l, _)) => match live_range(l, env, a..n, plan.causal)? {
                Some(v) => Some(v),
                None => return Ok(false),
            },
            None => None,
        };
        let up = plan.lhs.as_ref().is_some_and(|(_, up)| *up);
        let better = |v: f64, w: Option<(f64, f64)>| worse(v, w, up);
        let missing_fails = k.missing == Missing::Fail && !mark;
        let scoped = plan.when.is_some();
        // the spans are in time order and don't overlap: the one that ends after t is the only one that can hold it
        let in_scope_at =
            |t: f64| !scoped || mask.get(mask.partition_point(|&(_, y)| y <= t)).is_some_and(|&(x, _)| x <= t);
        let (mut in_scope, mut runs, mut cur) = (self.in_scope, std::mem::take(&mut self.runs), self.cur.take());
        let mut seen = std::mem::take(&mut self.seen);
        for i in 0..s.len() {
            let (t, v) = (s.time(i), s.v[i]);
            let l = lhs.as_ref().map_or(f64::NAN, |x| x.v[i]);
            let counted = !(v.is_nan() && !(missing_fails && in_scope_at(t)));
            let hit = counted && (v.is_nan() || truthy(v) == mark);
            if counted {
                in_scope += 1;
                seen.value(&s, i, in_scope, hit);
            } else {
                seen.missing(&s, i, || scoped && !in_scope_at(t));
            }
            if hit {
                let linked = seen.bad(in_scope);
                match &mut cur {
                    Some(r) if t - r.b <= JOIN_SECS + 1e-9 => {
                        // the samples between its last violation and this one are inside it now
                        if let Some((x, xt)) = r.tail.take()
                            && better(x, r.worst)
                        {
                            r.worst = Some((x, xt));
                        }
                        r.b = t;
                        if better(l, r.worst) {
                            r.worst = Some((l, t));
                        }
                    }
                    c => {
                        runs.extend(c.take());
                        *c = Some(Run { a: t, b: t, linked, worst: (!l.is_nan()).then_some((l, t)), tail: None });
                    }
                }
                seen.held = Some(runs.len());
            } else if let Some(r) = &mut cur
                && better(l, r.tail)
            {
                r.tail = Some((l, t));
            }
        }
        seen.end(&s);
        (self.in_scope, self.runs, self.cur, self.seen, self.done) = (in_scope, runs, cur, seen, n);
        Ok(true)
    }

    /// The outcome of what has been seen, as [`run_check`] would give it on the same samples.
    fn outcome(&self, env: &dyn Env, k: &Check, t_first: i64) -> Outcome {
        let plan = self.plan.as_ref().expect("planned");
        let mark = k.kind == Kind::Rule;
        let mut out = Outcome {
            name: k.name.clone(),
            verdict: if mark { Verdict::Mark } else { Verdict::Pass },
            ..Outcome::default()
        };
        for e in std::iter::once(&plan.expect).chain(&plan.when) {
            for n in e.names() {
                let first = n.split('|').next().unwrap_or(n).trim().to_string();
                if !out.channels.contains(&first) {
                    out.channels.push(first);
                }
            }
        }
        let dt = env.step().unwrap_or(1.0);
        let na = |mut out: Outcome, msg: &str| {
            out.verdict = Verdict::Na;
            out.message = msg.into();
            out
        };
        let open = self.held.open.and_then(|h| h.span(None, k.settle, dt)).map(|(x, y)| y - x);
        if plan.when.is_some() {
            if self.scope.is_empty() && open.is_none() {
                return na(out, "its When never held");
            }
            out.scope_secs = Some(self.scope_secs + open.unwrap_or(0.0));
        }
        if self.in_scope == 0 {
            return na(out, if plan.when.is_some() { "its When never held" } else { "no samples" });
        }
        out.scope_secs.get_or_insert(self.in_scope as f64 * dt);
        let up = plan.lhs.as_ref().is_some_and(|(_, up)| *up);
        let kept = violations(self.runs.iter().chain(&self.cur).copied(), &self.seen, self.in_scope, dt, k, up);
        if kept.is_empty() {
            return out;
        }
        out.verdict = if mark {
            Verdict::Mark
        } else if k.severity == Severity::Warn {
            Verdict::Warn
        } else {
            Verdict::Fail
        };
        out.count = kept.len();
        out.secs = kept.iter().map(|(r, one)| r.b - r.a + one).sum();
        let keep = if mark { KEEP_RULE } else { KEEP_CHECK };
        out.runs = kept
            .iter()
            .take(keep)
            .map(|(r, one)| Span {
                start: ns_of(t_first, r.a),
                end: ns_of(t_first, if mark { r.b } else { r.b + one }),
            })
            .collect();
        if plan.lhs.is_some() {
            let worst =
                kept.iter().filter_map(|(r, _)| r.worst).reduce(|w, x| if worse(x.0, Some(w), up) { x } else { w });
            if let Some((v, t)) = worst {
                out.worst = Some(v);
                out.worst_t = Some(ns_of(t_first, t));
            }
        }
        out
    }
}

/// The live state of a set's rows (S5.3-06): kept by the caller between runs on one live recording.
#[derive(Debug, Default)]
pub struct LiveSet {
    rows: Vec<LiveCheck>,
}

/// Runs every row of `set` on a recording and rolls the results up.
pub fn run_set(env: &dyn Env, set: &CheckSet, t_first: i64, recipes: &[Recipe]) -> SetResult {
    let outcomes: Vec<Outcome> = set.checks.iter().map(|k| run_check(env, k, t_first, recipes)).collect();
    SetResult { set: set.name.clone(), rollup: rollup(set, &outcomes), outcomes }
}

/// [`run_set`] with the rows run at once, one worker a core, sweeping the recording together (D-perf-03): each row
/// reads the file front to back (When, then the check, then its worst value), and a file larger than memory read
/// once per row costs a disk pass each. A [`Lockstep`] holds a worker back while it is more than a few chunks ahead
/// of the slowest one on the same sweep, so a stretch read from disk serves every row from the page cache. The
/// outcomes are the ones [`run_set`] gives: only the order of the reads changes.
pub fn run_set_together(env: &(dyn Env + Sync), set: &CheckSet, t_first: i64, recipes: &[Recipe]) -> SetResult {
    let cores = std::thread::available_parallelism().map_or(1, |n| n.get());
    run_set_workers(env, set, t_first, recipes, cores, 4 * tlmbench_expr::CHUNK, tlmbench_expr::CHUNK)
}

/// [`run_set_together`] with `workers` at most, a worker held back past `window` samples ahead, and each row swept
/// `sweep` samples a step ([`run_check_swept`]; 0 runs each row whole, as [`run_set`]) (for tests).
#[doc(hidden)]
pub fn run_set_workers(
    env: &(dyn Env + Sync),
    set: &CheckSet,
    t_first: i64,
    recipes: &[Recipe],
    workers: usize,
    window: usize,
    sweep: usize,
) -> SetResult {
    let rows = set.checks.len();
    let workers = workers.min(rows);
    if workers <= 1 {
        let outcomes: Vec<Outcome> =
            set.checks.iter().map(|k| run_check_swept(env, k, t_first, recipes, sweep)).collect();
        return SetResult { set: set.name.clone(), rollup: rollup(set, &outcomes), outcomes };
    }
    let gate = Lockstep::new(workers, window);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let found: Vec<Mutex<Option<Outcome>>> = (0..rows).map(|_| Mutex::new(None)).collect();
    std::thread::scope(|sc| {
        for id in 0..workers {
            let (gate, next, found) = (&gate, &next, &found);
            sc.spawn(move || {
                let gated = Gated { inner: env, gate, id };
                loop {
                    let i = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    if i >= rows {
                        break;
                    }
                    let out = run_check_swept(&gated, &set.checks[i], t_first, recipes, sweep);
                    *found[i].lock().unwrap() = Some(out);
                }
                gate.done(id);
            });
        }
    });
    let outcomes: Vec<Outcome> = found.into_iter().map(|o| o.into_inner().unwrap().expect("every row ran")).collect();
    SetResult { set: set.name.clone(), rollup: rollup(set, &outcomes), outcomes }
}

/// [`run_check`] in one sweep of the recording, `step` samples at a time: When, the expectation and its worst value
/// read each stretch while it is decoded, instead of a pass over the file each (D-cli-04). The row is followed as a
/// live one is ([`LiveCheck`]). Only element-wise rows are swept, so every value is the one a whole run computes; a
/// row with a window, a filter, a summary or a running total, one that fails while it runs, a recording on several
/// grids, or a `step` of 0, runs whole. The outcome is the one [`run_check`] gives.
#[doc(hidden)]
pub fn run_check_swept(env: &dyn Env, k: &Check, t_first: i64, recipes: &[Recipe], step: usize) -> Outcome {
    let whole = || run_check(env, k, t_first, recipes);
    let Some(n) = env.samples().filter(|n| *n > 0 && step > 0) else { return whole() };
    if env.grid(0..n).is_some() {
        return whole();
    }
    let plan = LiveCheck::plan(env, k, recipes, false);
    if plan.whole {
        return whole();
    }
    let mut live = LiveCheck { plan: Some(plan), ..LiveCheck::default() };
    let upto = Upto { inner: env, n: std::cell::Cell::new(0) };
    let mut m = 0;
    while m < n {
        m = (m + step).min(n);
        upto.n.set(m);
        if !matches!(live.step(&upto, k, m), Ok(true)) {
            return whole();
        }
    }
    live.outcome(env, k, t_first)
}

/// A recording's first `n` samples: what a sweep has reached (a window's warm-up reads before it, never past it).
struct Upto<'a> {
    inner: &'a dyn Env,
    n: std::cell::Cell<usize>,
}

impl Env for Upto<'_> {
    fn series(&self, name: &str) -> Option<Series> {
        self.read(name, 0..self.n.get())
    }
    fn read(&self, name: &str, r: Range<usize>) -> Option<Series> {
        let n = self.n.get();
        self.inner.read(name, r.start.min(n)..r.end.min(n))
    }
    fn samples(&self) -> Option<usize> {
        Some(self.n.get())
    }
    fn hz(&self) -> Option<f64> {
        self.inner.hz()
    }
    fn step(&self) -> Option<f64> {
        self.inner.step()
    }
    fn label(&self, c: &str, t: &str) -> Option<f64> {
        self.inner.label(c, t)
    }
    fn limits(&self, c: &str, alarm: bool) -> Option<(Option<f64>, Option<f64>)> {
        self.inner.limits(c, alarm)
    }
}

/// Where each worker of [`run_set_together`] reads: its sweep over the recording and the sample it is at. A read
/// more than `window` samples before the last starts a new sweep. A worker waits while another is on an earlier
/// sweep, or on the same one more than `window` behind it. The worker furthest behind never waits, so they can't
/// all wait; a sweep taken for a new one only costs sharing.
struct Lockstep {
    at: Mutex<Vec<Option<(usize, usize)>>>,
    moved: std::sync::Condvar,
    window: usize,
}

impl Lockstep {
    fn new(workers: usize, window: usize) -> Self {
        Self { at: Mutex::new(vec![Some((0, 0)); workers]), moved: std::sync::Condvar::new(), window }
    }

    fn wait(&self, id: usize, pos: usize) {
        let mut at = self.at.lock().unwrap();
        let (sweep, last) = at[id].expect("a worker reads until it is done");
        at[id] = Some((if pos + self.window < last { sweep + 1 } else { sweep }, pos));
        self.moved.notify_all();
        let ahead = |at: &[Option<(usize, usize)>]| {
            let (s, p) = at[id].unwrap();
            at.iter().flatten().any(|&(os, op)| os < s || (os == s && op + self.window < p))
        };
        while ahead(&at) {
            at = self.moved.wait(at).unwrap();
        }
    }

    fn done(&self, id: usize) {
        self.at.lock().unwrap()[id] = None;
        self.moved.notify_all();
    }
}

/// An environment that waits its turn at the [`Lockstep`] before each read.
struct Gated<'a> {
    inner: &'a (dyn Env + Sync),
    gate: &'a Lockstep,
    id: usize,
}

impl Env for Gated<'_> {
    fn series(&self, name: &str) -> Option<Series> {
        self.read(name, 0..self.inner.samples()?)
    }
    fn read(&self, name: &str, r: Range<usize>) -> Option<Series> {
        if !r.is_empty() {
            self.gate.wait(self.id, r.start);
        }
        self.inner.read(name, r)
    }
    fn grid(&self, r: Range<usize>) -> Option<Grid> {
        self.inner.grid(r)
    }
    fn samples(&self) -> Option<usize> {
        self.inner.samples()
    }
    fn hz(&self) -> Option<f64> {
        self.inner.hz()
    }
    fn step(&self) -> Option<f64> {
        self.inner.step()
    }
    fn label(&self, c: &str, t: &str) -> Option<f64> {
        self.inner.label(c, t)
    }
    fn limits(&self, c: &str, alarm: bool) -> Option<(Option<f64>, Option<f64>)> {
        self.inner.limits(c, alarm)
    }
}

/// [`run_set`] on a live recording, each row following it with its [`LiveCheck`] in `state`; `key` names what else
/// the rows depend on (the labels and limits).
pub fn run_set_live(
    env: &dyn Env,
    set: &CheckSet,
    t_first: i64,
    recipes: &[Recipe],
    state: &mut LiveSet,
    key: &str,
) -> SetResult {
    state.rows.resize_with(set.checks.len(), LiveCheck::default);
    let outcomes: Vec<Outcome> =
        set.checks.iter().zip(&mut state.rows).map(|(k, live)| live.advance(env, k, t_first, recipes, key)).collect();
    SetResult { set: set.name.clone(), rollup: rollup(set, &outcomes), outcomes }
}

/// The events a set's results make, read-only: a check's violations in [`CHECK_CATEGORY`], a rule's in its own
/// category. Ids are stable, so an event keeps its identity while the data and the set stay as they are.
pub fn events_of(set: &CheckSet, res: &SetResult) -> Vec<Event> {
    let mut out = Vec::new();
    for (k, o) in set.checks.iter().zip(&res.outcomes) {
        let rule = k.kind == Kind::Rule;
        for (n, s) in o.runs.iter().enumerate() {
            out.push(Event {
                id: format!(
                    "{}:{}:{n}",
                    if rule { "rule" } else { "check" },
                    blake3::hash(format!("{}\0{}", set.name, k.name).as_bytes()).to_hex()[..12].to_owned()
                ),
                name: k.name.clone(),
                start: s.start.to_string(),
                duration: (s.end - s.start).to_string(),
                category: if rule { k.category.clone().unwrap_or_default() } else { CHECK_CATEGORY.into() },
                source: if rule { "rule" } else { "check" }.into(),
                channels: o.channels.clone(),
                by: None,
            });
        }
    }
    out.sort_by_key(|e| e.start.parse::<i64>().unwrap_or(0));
    out
}

// ---------------------------------------------------------------------------------------------------------------
// The library of sets, and cached results

/// The sets the app keeps, in a folder.
#[derive(Clone, Debug)]
pub struct Sets {
    dir: PathBuf,
    /// Also lists the sets of the shared `.tlmbench/` folder the app has open (a name you have wins).
    overlay: bool,
}

fn slug(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    let s = s.split('-').filter(|p| !p.is_empty()).collect::<Vec<_>>().join("-");
    if s.is_empty() { "set".into() } else { s }
}

impl Sets {
    /// The sets under the cache root `root`.
    pub fn new(root: &Path) -> Self {
        Self { dir: root.join("checks"), overlay: true }
    }

    /// Sets kept in an arbitrary folder (`.tlmbench/checks/`, or a folder given to the CLI).
    pub fn in_dir(dir: &Path) -> Self {
        Self { dir: dir.to_owned(), overlay: false }
    }

    fn files(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = fs::read_dir(&self.dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "toml"))
            .collect();
        v.sort();
        v
    }

    /// Every set, by name. A file that doesn't read is skipped (see [`Sets::problems`]).
    pub fn list(&self) -> Vec<CheckSet> {
        let mut v: Vec<CheckSet> =
            self.files().iter().filter_map(|f| fs::read_to_string(f).ok()).filter_map(|t| from_toml(&t).ok()).collect();
        #[cfg(feature = "native")]
        if self.overlay {
            for s in crate::config::shared_sets(&crate::config::overlay()) {
                if !v.iter().any(|o| o.name == s.name) {
                    v.push(s);
                }
            }
        }
        v.sort_by_key(|s| s.name.to_lowercase());
        v.dedup_by(|a, b| a.name == b.name);
        v
    }

    pub fn problems(&self) -> Vec<(PathBuf, String)> {
        self.files()
            .into_iter()
            .filter_map(|f| {
                let r = fs::read_to_string(&f).map_err(|e| e.to_string()).and_then(|t| from_toml(&t));
                r.err().map(|e| (f, e))
            })
            .collect()
    }

    pub fn get(&self, name: &str) -> Option<CheckSet> {
        self.list().into_iter().find(|s| s.name == name)
    }

    /// Saves `set`; `replacing` is the name it had when it was edited (a rename removes the old file).
    pub fn save(&self, set: &CheckSet, replacing: Option<&str>) -> Result<()> {
        if set.name.trim().is_empty() {
            return Err(Error::Invalid("A check set needs a name".into()));
        }
        fs::create_dir_all(&self.dir).map_err(Error::io(&self.dir))?;
        if let Some(old) = replacing.filter(|o| *o != set.name) {
            self.delete(old)?;
        }
        let path = self.file_of(&set.name);
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, to_toml(set)).map_err(Error::io(&tmp))?;
        fs::rename(&tmp, &path).map_err(Error::io(&path))
    }

    fn file_of(&self, name: &str) -> PathBuf {
        // a file whose set has this name keeps it; another set with the same slug gets a number
        let mut n = 1;
        loop {
            let p =
                self.dir.join(if n == 1 { format!("{}.toml", slug(name)) } else { format!("{}-{n}.toml", slug(name)) });
            match fs::read_to_string(&p) {
                Ok(t) if from_toml(&t).is_ok_and(|s| s.name != name) => n += 1,
                _ => return p,
            }
        }
    }

    pub fn delete(&self, name: &str) -> Result<()> {
        for f in self.files() {
            if fs::read_to_string(&f).ok().and_then(|t| from_toml(&t).ok()).is_some_and(|s| s.name == name) {
                fs::remove_file(&f).map_err(Error::io(&f))?;
            }
        }
        Ok(())
    }
}

impl CheckSet {
    /// Whether the set is for the file at `path`: it names no files, or one of its patterns matches the file's name
    /// (a pattern with a `/`, the end of its path).
    pub fn is_for(&self, path: &Path) -> bool {
        if self.files.iter().all(|p| p.trim().is_empty()) {
            return true;
        }
        let parts: Vec<String> = path
            .components()
            .filter_map(|c| match c {
                std::path::Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
                _ => None,
            })
            .collect();
        self.files.iter().any(|p| {
            let p = p.trim().replace('\\', "/");
            let segs: Vec<&str> = p.trim_matches('/').split('/').collect();
            !p.is_empty()
                && segs.len() <= parts.len()
                && segs.iter().zip(&parts[parts.len() - segs.len()..]).all(|(s, t)| glob(s, t))
        })
    }

    /// Whether a result on a file counts in a folder run: not where the set runs on every file with its channels and
    /// none of its rows could run there (the panel leaves those out too).
    pub fn counts(&self, res: &SetResult) -> bool {
        !(self.runs_on_any_file && !res.rollup.applies && res.rollup.events == 0)
    }

    /// 32 hex digits that change when anything that changes a result changes.
    pub fn version(&self) -> String {
        let text = format!("{:?}", (&self.checks, &self.info_groups));
        blake3::hash(text.as_bytes()).to_hex()[..32].to_owned()
    }
}

/// A file name pattern: `*` any characters, `?` one, case ignored.
fn glob(pat: &str, text: &str) -> bool {
    let (p, t): (Vec<char>, Vec<char>) = (pat.to_lowercase().chars().collect(), text.to_lowercase().chars().collect());
    let (mut i, mut j, mut star, mut mark) = (0, 0, None, 0);
    while j < t.len() {
        if i < p.len() && (p[i] == '?' || p[i] == t[j]) {
            (i, j) = (i + 1, j + 1);
        } else if i < p.len() && p[i] == '*' {
            (star, mark, i) = (Some(i), j, i + 1);
        } else if let Some(s) = star {
            (i, mark) = (s + 1, mark + 1);
            j = mark;
        } else {
            return false;
        }
    }
    p[i..].iter().all(|c| *c == '*')
}

fn result_path(root: &Path, key: &str) -> PathBuf {
    root.join("checks-results").join(format!("{key}.json"))
}

impl Store {
    /// Runs `set` on an opened recording, or reads the result kept for this recording's contents, this version of
    /// the set, the recipes it names and (for expressions that use them) the value labels and limits. Nothing is
    /// written beside the recording.
    pub fn run_checks(&self, base: &Opened, set: &CheckSet, recipes: &[Recipe]) -> Result<SetResult> {
        let shared = self.expr_env.read().unwrap().clone();
        self.run_checks_with(base, set, recipes, shared)
    }

    /// [`Store::run_checks`] with these value labels and limits rather than the store's (the CLI's files can come
    /// from several folders, each with its own `channels.toml`).
    pub fn run_checks_with(
        &self,
        base: &Opened,
        set: &CheckSet,
        recipes: &[Recipe],
        shared: crate::ExprEnv,
    ) -> Result<SetResult> {
        let rec = base.recording();
        let mut h = blake3::Hasher::new();
        h.update(base.fingerprint().as_bytes());
        h.update(&rec.layout_id());
        h.update(set.version().as_bytes());
        // what a result holds: v2 keeps a failed summary's place (`at`); v4 joined the
        // bad values of a slow recording (v3 is the table summaries branch's, for `median`); v5 doesn't let a long gap
        // stretch what one value counts for, and goes by the spacing around a value where the rate changes; in v6 a When
        // doesn't reach past the samples beside it
        h.update(b"results v6");
        let uses_env = set.checks.iter().any(|k| {
            let t = format!("{}{}", k.expect, k.when.as_deref().unwrap_or(""));
            t.contains('\'')
                || t.contains("past_")
                || recipes.iter().any(|r| r.expr.contains('\'') || r.expr.contains("past_"))
        });
        if uses_env {
            h.update(&shared.digest());
        }
        // recipes a check might name: any whose name appears in it
        for r in recipes {
            if set
                .checks
                .iter()
                .any(|k| k.expect.contains(&r.name) || k.when.as_deref().is_some_and(|w| w.contains(&r.name)))
            {
                h.update(r.name.as_bytes());
                h.update(r.expr.as_bytes());
            }
        }
        let key = h.finalize().to_hex()[..32].to_owned();
        let path = result_path(self.root(), &key);
        if let Some(r) = fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<SetResult>(&t).ok()) {
            return Ok(r);
        }
        let env = RecEnv::of(base).with_labels(shared.labels).with_limits(shared.limits);
        let res = run_set_together(&env, set, rec.info().t_first.unwrap_or(0), recipes);
        let dir = path.parent().expect("a file in checks-results/");
        fs::create_dir_all(dir).map_err(Error::io(dir))?;
        // files with the same contents share a key, and may be checked at the same moment: each writes its own
        // temporary file
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let tmp = path.with_extension(format!(
            "{}-{}.tmp",
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        fs::write(&tmp, serde_json::to_string(&res).expect("results serialize")).map_err(Error::io(&tmp))?;
        fs::rename(&tmp, &path).map_err(Error::io(&path))?;
        Ok(res)
    }
}

impl Store {
    /// Runs `set` on a recording that is still growing (a live snapshot): not cached, since the recording's contents
    /// are different the next time. The app asks every couple of seconds; `state` keeps what earlier runs found, so
    /// each run looks only at the samples that arrived since (S5.3-06).
    pub fn run_checks_live(&self, live: &Opened, set: &CheckSet, recipes: &[Recipe], state: &mut LiveSet) -> SetResult {
        let rec = live.recording();
        let shared = self.expr_env.read().unwrap().clone();
        let key = String::from_utf8_lossy(&shared.digest()).into_owned();
        let env = RecEnv::of(live).with_labels(shared.labels).with_limits(shared.limits);
        run_set_live(&env, set, rec.info().t_first.unwrap_or(0), recipes, state, &key)
    }
}

impl Store {
    /// One row on an opened recording, not kept: the editor's live preview.
    pub fn check_one(&self, base: &Opened, k: &Check, recipes: &[Recipe]) -> Outcome {
        let rec = base.recording();
        let shared = self.expr_env.read().unwrap().clone();
        let env = RecEnv::of(base).with_labels(shared.labels).with_limits(shared.limits);
        run_check(&env, k, rec.info().t_first.unwrap_or(0), recipes)
    }
}

/// `set` and its `res` without the checks that read a redacted channel (in what they expect, when they apply, or
/// the channels they report), with the rollup made again: a check can't lose a channel and still mean what it says, so
/// it leaves the export. Returns them with how many checks were left out.
pub fn redacted(set: &CheckSet, res: &SetResult, channels: &[String]) -> (CheckSet, SetResult, usize) {
    let reads = |text: &str| match tlmbench_expr::parse(text) {
        Ok(e) => e.names().iter().any(|n| channels.iter().any(|c| c == n.split('|').next().unwrap_or(n).trim())),
        // text that doesn't parse: leave it out if it so much as mentions a redacted name
        Err(_) => channels.iter().any(|c| text.contains(c.as_str())),
    };
    let keep: Vec<bool> = set
        .checks
        .iter()
        .zip(&res.outcomes)
        .map(|(k, o)| {
            !(reads(&k.expect)
                || k.when.as_deref().is_some_and(reads)
                || o.channels.iter().any(|c| channels.contains(c)))
        })
        .collect();
    let mut out = set.clone();
    out.checks = set.checks.iter().zip(&keep).filter(|(_, k)| **k).map(|(c, _)| c.clone()).collect();
    let outcomes: Vec<Outcome> = res.outcomes.iter().zip(&keep).filter(|(_, k)| **k).map(|(o, _)| o.clone()).collect();
    let rollup = rollup(&out, &outcomes);
    let left = keep.iter().filter(|k| !**k).count();
    (out, SetResult { set: res.set.clone(), outcomes, rollup }, left)
}

/// Which channels fail checks (Fail beats Warn) of every check of the results fall in a map of channel → failing (for badges).
pub fn failing_channels(set: &CheckSet, res: &SetResult) -> HashMap<String, Verdict> {
    let mut m: HashMap<String, Verdict> = HashMap::new();
    for (k, o) in set.checks.iter().zip(&res.outcomes) {
        if k.kind == Kind::Check && matches!(o.verdict, Verdict::Fail | Verdict::Warn) {
            for c in &o.channels {
                let e = m.entry(c.clone()).or_insert(o.verdict);
                if o.verdict.rank() > e.rank() {
                    *e = o.verdict;
                }
            }
        }
    }
    m
}

#[cfg(test)]
mod lockstep {
    use super::Lockstep;
    use std::sync::Mutex;

    /// Workers sweeping at their own pace, some twice and some with a step back inside a sweep: none waits forever,
    /// and none is ever more than the window ahead of another on its sweep.
    #[test]
    fn workers_keep_within_the_window_of_the_slowest_and_all_finish() {
        const WINDOW: usize = 100;
        const STEP_BACK: usize = 20;
        let gate = Lockstep::new(4, WINDOW);
        let seen: Mutex<Vec<Option<(usize, usize)>>> = Mutex::new(vec![Some((0, 0)); 4]);
        let worst = Mutex::new(0usize);
        std::thread::scope(|sc| {
            for id in 0..4 {
                let (gate, seen, worst) = (&gate, &seen, &worst);
                sc.spawn(move || {
                    for sweep in 0..=(id % 2) {
                        for pos in (0usize..2000).step_by(7 + id * 5) {
                            let pos = if pos % 91 == 0 { pos.saturating_sub(STEP_BACK) } else { pos };
                            gate.wait(id, pos);
                            let mut s = seen.lock().unwrap();
                            s[id] = Some((sweep, pos));
                            for &(os, op) in s.iter().flatten() {
                                if os == sweep && pos > op {
                                    let mut w = worst.lock().unwrap();
                                    *w = (*w).max(pos - op);
                                }
                            }
                            drop(s);
                            std::thread::yield_now();
                        }
                    }
                    seen.lock().unwrap()[id] = None;
                    gate.done(id);
                });
            }
        });
        // A worker records its place just after the gate lets it on, so the gate may already hold it one step further:
        // its longest stride (22), or a stride and the 20 a step back took off the place it recorded. Windows CI on
        // 726d490 saw 132, a stride of 12 after a step back; the limit was a stride's worth only.
        let longest_stride = 7 + 3 * 5;
        let w = *worst.lock().unwrap();
        assert!(w <= WINDOW + longest_stride + STEP_BACK, "a worker ran {w} samples ahead");
    }
}
