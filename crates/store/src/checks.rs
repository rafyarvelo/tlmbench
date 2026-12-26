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

use std::collections::HashMap;
use std::fs;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use tlmbench_expr::{Env, Grid, Recipe, Series};

pub(crate) use crate::checks_core::prepare;
pub use crate::checks_core::*;
use crate::derived::RecEnv;
use crate::{Error, Opened, Result, Store};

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
        // the whole new file before the old name's goes: a rename that fails (a full disk) loses nothing
        let tmp = self.dir.join(format!(".saving.tmp-{}", tlmbench_decode::cache::unique_suffix()));
        let saved = fs::write(&tmp, to_toml(set)).map_err(Error::io(&tmp)).and_then(|()| {
            if let Some(old) = replacing.filter(|o| *o != set.name) {
                self.delete(old)?;
            }
            let path = self.file_of(&set.name);
            fs::rename(&tmp, &path).map_err(Error::io(&path))
        });
        if saved.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        saved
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

fn result_path(root: &Path, key: &str) -> PathBuf {
    root.join("checks-results").join(format!("{key}.json"))
}

/// The recipes the checks of `set` might read: any whose name appears in one, and any whose name appears in one of those,
/// as far down as they go; in the order of `recipes`, each once (they can name each other in a circle). With them the
/// texts they were found in: the checks' and theirs.
fn recipes_used<'a>(set: &'a CheckSet, recipes: &'a [Recipe]) -> (Vec<&'a Recipe>, Vec<&'a str>) {
    let mut texts: Vec<&str> =
        set.checks.iter().flat_map(|k| [Some(&*k.expect), k.when.as_deref()]).flatten().collect();
    let mut used = vec![false; recipes.len()];
    let mut next = 0;
    while let Some(&text) = texts.get(next) {
        for (r, u) in recipes.iter().zip(&mut used) {
            if !*u && text.contains(&*r.name) {
                *u = true;
                texts.push(&r.expr);
            }
        }
        next += 1;
    }
    (recipes.iter().zip(used).filter_map(|(r, u)| u.then_some(r)).collect(), texts)
}

impl Store {
    /// Runs `set` on an opened recording, or reads the result kept for this recording's contents, this version of
    /// the set, the recipes it names and those they use, and (for expressions that use them) the value labels and
    /// limits. Nothing is written beside the recording.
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
        // what a result holds: v2 keeps a failed summary's place (`at`); in v3 `median(x)` is the whole channel's, where it
        // was the moving median up to 1.0.1; v4 joined the bad values of a slow recording; v5 doesn't let a long gap
        // stretch what one value counts for, and goes by the spacing around a value where the rate changes; in v6 a When
        // doesn't reach past the samples beside it; v7 goes by the recipes inside the recipes a check names too
        h.update(b"results v7");
        let (used, texts) = recipes_used(set, recipes);
        // function names are read in any case
        if texts.iter().any(|t| t.contains('\'') || t.to_lowercase().contains("past_")) {
            h.update(&shared.digest());
        }
        for r in used {
            for part in [&r.name, &r.expr] {
                h.update(&(part.len() as u64).to_le_bytes());
                h.update(part.as_bytes());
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
