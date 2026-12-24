//! `tlmbench check`: runs check sets (and the rules in them) on recordings, the same engine and cache as the app's
//! folder run, and writes JUnit, CSV, JSON, HTML and PDF reports.
//!
//! Exit codes (the highest that applies): 0 everything passed; 1 a check failed (a warning too with `--fail-on warn`);
//! 2 a file couldn't be read or a check couldn't run, a channel is missing (`--allow-cant-run` leaves these out);
//! 3 a configuration error: a set that isn't found, a mistake in an expression, a bad argument.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use tlmbench_core::datetime::format_time;
use tlmbench_store::checks::{self, Check, CheckSet, Kind, Outcome, Sets, Verdict, num};

use super::{Common, Fail, recipe_library, store};

#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Report {
    Junit,
    Csv,
    Json,
    Html,
    Pdf,
}

#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailOn {
    Fail,
    Warn,
}

#[derive(clap::Args, Debug)]
pub struct Args {
    /// Recordings, or folders of them (the files in the folder, in name order)
    #[arg(required = true)]
    paths: Vec<PathBuf>,
    /// The set to run, by name (repeat). Looked for in --sets-from, else the nearest `.tlmbench/checks` above the first
    /// path, else the app's own sets
    #[arg(long = "set")]
    sets: Vec<String>,
    /// A folder of set files (TOML), or one (repeat)
    #[arg(long = "sets-from")]
    sets_from: Vec<PathBuf>,
    /// Also run the sets each file's import profile names (CSV, HDF5 or MAT), so CI and the app agree
    #[arg(long)]
    sets_from_profile: bool,
    /// Reports to write into --out
    #[arg(long, value_enum, value_delimiter = ',')]
    report: Vec<Report>,
    /// Where the reports go (created if missing)
    #[arg(long)]
    out: Option<PathBuf>,
    /// With `--report html`: write an HTML export of each file with a failing check into `<out>/views/` (a Light export
    /// of the channels those checks read, with the violations marked) and link each failing cell in the report to its
    /// first violation there. The sets must be found by name in a `.tlmbench/checks` folder
    #[arg(long)]
    views: bool,
    /// Write a printable report (PDF) to this file: the result with a line to sign, every check, and a chart of each
    /// failing one. `--report pdf` writes the same to `<out>/report.pdf`
    #[arg(long, value_name = "FILE")]
    pdf: Option<PathBuf>,
    /// The PDF's page size
    #[arg(long, value_enum, default_value_t = Paper::Letter)]
    paper: Paper,
    /// The checks the PDF charts: `failing` (and warning) ones, `all` that ran, or `none`
    #[arg(long, value_enum, default_value_t = Charts::Failing)]
    charts: Charts,
    /// Files checked at once
    #[arg(long, default_value_t = 1)]
    jobs: usize,
    /// `warn` counts a warning as a failure
    #[arg(long, value_enum, default_value_t = FailOn::Fail)]
    fail_on: FailOn,
    /// A check that can't run (a channel is missing) doesn't fail the build
    #[arg(long)]
    allow_cant_run: bool,
    /// Watch the folders instead: check each new recording once it is complete (its size has held still for
    /// --settle seconds), printing its results and writing its reports to `<out>/<file name>/`; files already there are
    /// left alone. Runs until stopped; exits with the worst result seen
    #[arg(long)]
    watch: bool,
    /// With --watch: seconds a new file's size must hold still before it counts as complete
    #[arg(long, default_value_t = 2.0)]
    settle: f64,
    /// With --watch: stop after this many seconds (for scripts)
    #[arg(long)]
    stop_after: Option<f64>,
    #[command(flatten)]
    common: Common,
}

#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paper {
    Letter,
    A4,
}

#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Charts {
    Failing,
    All,
    None,
}

/// One file's results.
struct FileRes {
    path: PathBuf,
    error: Option<String>,
    sets: Vec<(CheckSet, checks::SetResult)>,
    /// The sets asked for that weren't for this file (its name, or none of their rows could run here), by name.
    not_for: Vec<String>,
    t_first: i64,
}

fn discover(paths: &[PathBuf], common: &Common) -> Result<Vec<PathBuf>, Fail> {
    let mut out = Vec::new();
    for p in paths {
        if p.is_dir() {
            let mut v: Vec<PathBuf> = std::fs::read_dir(p)
                .map_err(|e| Fail(2, format!("{}: {e}", p.display())))?
                .flatten()
                .map(|e| e.path())
                .filter(|f| f.is_file())
                .filter(|f| {
                    let name = f.file_name().and_then(|n| n.to_str()).unwrap_or("");
                    let ext = f.extension().and_then(|e| e.to_str()).map(str::to_lowercase);
                    !name.starts_with('.')
                        && match ext.as_deref() {
                            Some("csv" | "tsv" | "txt" | "tlm" | "parquet" | "h5" | "hdf5" | "hdf" | "he5" | "mat") => {
                                true
                            }
                            Some("bin" | "dat") => common.descriptor.is_some(),
                            _ => false,
                        }
                })
                .collect();
            v.sort();
            out.extend(v);
        } else if p.is_file() {
            out.push(p.clone());
        } else {
            return Err(Fail(2, format!("{}: no such file or folder", p.display())));
        }
    }
    Ok(out)
}

fn load_sets(args: &Args, first: &Path) -> Result<Vec<CheckSet>, Fail> {
    let mut found: Vec<CheckSet> = Vec::new();
    fn add(found: &mut Vec<CheckSet>, sets: Sets) {
        for s in sets.list() {
            if !found.iter().any(|f| f.name == s.name) {
                found.push(s);
            }
        }
    }
    for p in &args.sets_from {
        if p.is_dir() {
            let s = Sets::in_dir(p);
            if let Some((f, why)) = s.problems().into_iter().next() {
                return Err(Fail(3, format!("{}: {why}", f.display())));
            }
            add(&mut found, s);
        } else {
            let text = std::fs::read_to_string(p).map_err(|e| Fail(3, format!("{}: {e}", p.display())))?;
            let set = checks::from_toml(&text).map_err(|e| Fail(3, format!("{}: {e}", p.display())))?;
            if !found.iter().any(|f| f.name == set.name) {
                found.push(set);
            }
        }
    }
    // --config folders (the last given wins), else the nearest `.tlmbench/`
    for dir in tlmbench_store::config::dirs_for(first, &args.common.config).iter().rev() {
        let checks = dir.join("checks");
        if checks.is_dir() {
            add(&mut found, Sets::in_dir(&checks));
        }
    }
    add(&mut found, Sets::new(&tlmbench_decode::cache::cache_root(args.common.cache.as_deref())));
    Ok(found)
}

/// The names of the sets a CSV file's saved (or given) import profile attaches.
fn profile_sets(path: &Path, common: &Common) -> Vec<String> {
    if let Some(p) = &common.profile {
        let text = std::fs::read_to_string(p).unwrap_or_default();
        return serde_json::from_str::<tlmbench_decode::profile::ImportProfile>(&text)
            .map(|p| p.check_sets)
            .unwrap_or_default();
    }
    let Some(Ok(i)) = tlmbench_decode::inspect_for_import(path) else { return Vec::new() };
    let header: Vec<String> = i.columns.iter().map(|c| c.source.clone()).collect();
    let root = tlmbench_decode::cache::cache_root(common.cache.as_deref());
    let found = tlmbench_decode::profile::find(&root, &header).exact;
    let found = found.or_else(|| {
        tlmbench_store::config::shared_profile(&tlmbench_store::config::dirs_for(path, &common.config), &header)
    });
    found.map(|p| p.check_sets).unwrap_or_default()
}

pub fn run(args: Args) -> Result<(), Fail> {
    if args.sets.is_empty() && !args.sets_from_profile {
        return Err(Fail(3, "name a set with --set \"Flight acceptance\" (or use --sets-from-profile)".into()));
    }
    if !args.report.is_empty() && args.out.is_none() {
        return Err(Fail(3, "--report needs --out".into()));
    }
    if args.watch && args.pdf.is_some() {
        return Err(Fail(3, "--watch writes a report per file: use --report pdf --out DIR".into()));
    }
    let files = discover(&args.paths, &args.common)?;
    if files.is_empty() {
        return Err(Fail(2, "no recordings found".into()));
    }
    let known = load_sets(&args, &files[0])?;
    let lookup = |name: &str| known.iter().find(|s| s.name == name).cloned();
    for n in &args.sets {
        if lookup(n).is_none() {
            let have: Vec<&str> = known.iter().map(|s| s.name.as_str()).collect();
            return Err(Fail(3, format!("no check set called {n:?} (found: {})", have.join(", "))));
        }
    }
    let store = store(&args.common);
    if args.watch {
        return watch(&args, &store, &lookup);
    }
    let results = check_files(&files, &args, &store, &lookup)?;
    print_summary(&results);
    if let Some(out) = &args.out {
        reports(&results, out, &args, &store)?;
    }
    if let Some(p) = &args.pdf {
        pdf(&results, p, &args, &store)?;
    }
    let code = exit_code(&results, &args);
    if code == 0 { Ok(()) } else { Err(Fail(code, String::new())) }
}

/// Checks `files` (`args.jobs` at a time) with the sets `lookup` finds.
fn check_files(
    files: &[PathBuf],
    args: &Args,
    store: &tlmbench_store::Store,
    lookup: &(dyn Fn(&str) -> Option<CheckSet> + Sync),
) -> Result<Vec<FileRes>, Fail> {
    let next = AtomicUsize::new(0);
    let slots: Vec<Mutex<Option<FileRes>>> = files.iter().map(|_| Mutex::new(None)).collect();
    let config_error = Mutex::new(None::<String>);
    std::thread::scope(|sc| {
        for _ in 0..args.jobs.clamp(1, files.len().max(1)) {
            sc.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::SeqCst);
                    let Some(path) = files.get(i) else { break };
                    let mut res =
                        FileRes { path: path.clone(), error: None, sets: Vec::new(), not_for: Vec::new(), t_first: 0 };
                    let mut names = args.sets.clone();
                    if args.sets_from_profile {
                        for n in profile_sets(path, &args.common) {
                            if !names.contains(&n) {
                                names.push(n);
                            }
                        }
                    }
                    // a file no named set is for isn't opened: listed as left out, never read (owner, Dec 17)
                    let named: Vec<_> = names.iter().filter_map(|n| lookup(n)).collect();
                    if !named.is_empty() && named.len() == names.len() && named.iter().all(|s| !s.is_for(path)) {
                        res.not_for = named.into_iter().map(|s| s.name).collect();
                        *slots[i].lock().unwrap() = Some(res);
                        continue;
                    }
                    match store.open_part(path, args.common.descriptor.as_deref(), args.common.part.as_deref()) {
                        Err(e) => res.error = Some(e.to_string()),
                        Ok(base) => {
                            res.t_first = base.recording().info().t_first.unwrap_or(0);
                            match recipe_library(path, &args.common, true, true) {
                                Err(Fail(_, m)) => res.error = Some(m),
                                Ok((recipes, _)) => {
                                    for n in &names {
                                        let Some(set) = lookup(n) else {
                                            config_error
                                                .lock()
                                                .unwrap()
                                                .get_or_insert(format!("no check set called {n:?}"));
                                            continue;
                                        };
                                        let env = tlmbench_store::config::expr_env(&tlmbench_store::config::dirs_for(
                                            path,
                                            &args.common.config,
                                        ));
                                        // a set for other files, or for any file and nothing in it runs here: not counted
                                        if !set.is_for(path) {
                                            res.not_for.push(set.name.clone());
                                            continue;
                                        }
                                        match store.run_checks_with(&base, &set, &recipes, env) {
                                            Ok(r) if !set.counts(&r) => res.not_for.push(set.name.clone()),
                                            Ok(r) => res.sets.push((set, r)),
                                            Err(e) => res.error = Some(e.to_string()),
                                        }
                                    }
                                }
                            }
                        }
                    }
                    *slots[i].lock().unwrap() = Some(res);
                }
            });
        }
    });
    if let Some(m) = config_error.into_inner().unwrap() {
        return Err(Fail(3, m));
    }
    Ok(slots.into_iter().map(|s| s.into_inner().unwrap().expect("every file was done")).collect())
}

/// Writes the reports `args` asks for into `out`.
fn reports(results: &[FileRes], out: &Path, args: &Args, store: &tlmbench_store::Store) -> Result<(), Fail> {
    std::fs::create_dir_all(out).map_err(|e| Fail(2, format!("{}: {e}", out.display())))?;
    let links =
        if args.views && args.report.contains(&Report::Html) { export_views(results, out, args)? } else { Vec::new() };
    for r in &args.report {
        let (name, text) = match r {
            Report::Junit => ("junit.xml", junit(results, args.fail_on)),
            Report::Csv => ("results.csv", csv(results)),
            Report::Json => ("results.json", json(results)),
            Report::Html => ("report.html", html(results, &links)),
            Report::Pdf => {
                pdf(results, &out.join("report.pdf"), args, store)?;
                continue;
            }
        };
        let p = out.join(name);
        std::fs::write(&p, text).map_err(|e| Fail(2, format!("{}: {e}", p.display())))?;
    }
    Ok(())
}

/// The printable report (`--pdf`, `--report pdf`), written by the core as the app's is.
fn pdf(results: &[FileRes], out: &Path, args: &Args, store: &tlmbench_store::Store) -> Result<(), Fail> {
    use tlmbench_export::check_report::{self as report, FileResult, Options, Source};
    let files: Vec<FileResult<'_>> = results
        .iter()
        .map(|f| FileResult { path: &f.path, error: f.error.as_deref(), sets: &f.sets, not_for: &f.not_for })
        .collect();
    let opts = Options {
        paper: match args.paper {
            Paper::Letter => report::Paper::Letter,
            Paper::A4 => report::Paper::A4,
        },
        charts: match args.charts {
            Charts::Failing => report::Charts::Failing,
            Charts::All => report::Charts::All,
            Charts::None => report::Charts::None,
        },
        made: report::now(),
        by: format!("TelemetryBench {}", env!("CARGO_PKG_VERSION")),
    };
    let mut open = |k: usize| -> Result<Source, String> {
        let path = &results[k].path;
        let opened = store
            .open_part(path, args.common.descriptor.as_deref(), args.common.part.as_deref())
            .map_err(|e| e.to_string())?;
        let (recipes, _) = recipe_library(path, &args.common, true, true).map_err(|Fail(_, m)| m)?;
        Ok(Source { opened: Arc::new(opened), recipes })
    };
    report::write(&files, &mut open, &opts, out, &mut |_, _| {}).map_err(|e| Fail(2, e.to_string()))?;
    Ok(())
}

/// The exit code results come to: 0 all pass, 1 a check failed, 2 a file or check couldn't run, 3 a configuration error.
fn exit_code(results: &[FileRes], args: &Args) -> u8 {
    let mut code = 0u8;
    for f in results {
        if f.error.is_some() {
            code = code.max(2);
        }
        for (_, r) in &f.sets {
            for o in &r.outcomes {
                code = code.max(match o.verdict {
                    Verdict::Fail => 1,
                    Verdict::Warn if args.fail_on == FailOn::Warn => 1,
                    Verdict::Cant if !args.allow_cant_run => 2,
                    Verdict::Err => 3,
                    _ => 0,
                });
            }
        }
    }
    code
}
/// `--watch`: checks each new recording in the folders once its size has held still for `--settle` seconds.
fn watch(
    args: &Args,
    store: &tlmbench_store::Store,
    lookup: &(dyn Fn(&str) -> Option<CheckSet> + Sync),
) -> Result<(), Fail> {
    use std::collections::HashMap;
    use std::time::{Duration, Instant};
    if let Some(p) = args.paths.iter().find(|p| !p.is_dir()) {
        return Err(Fail(3, format!("--watch takes folders: {} is not one", p.display())));
    }
    let started = Instant::now();
    let settle = Duration::from_secs_f64(args.settle.max(0.0));
    // what is there already is left alone
    let mut done: std::collections::HashSet<PathBuf> = discover(&args.paths, &args.common)?.into_iter().collect();
    let mut growing: HashMap<PathBuf, (u64, Instant)> = HashMap::new();
    let mut worst = 0u8;
    eprintln!(
        "Watching {} for new recordings (Ctrl-C stops)",
        args.paths.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(", ")
    );
    while args.stop_after.is_none_or(|s| started.elapsed().as_secs_f64() < s) {
        for f in discover(&args.paths, &args.common)? {
            if done.contains(&f) {
                continue;
            }
            let size = std::fs::metadata(&f).map(|m| m.len()).unwrap_or(0);
            let e = growing.entry(f.clone()).or_insert((size, Instant::now()));
            if e.0 != size {
                *e = (size, Instant::now());
                continue;
            }
            if e.1.elapsed() < settle || size == 0 {
                continue;
            }
            growing.remove(&f);
            done.insert(f.clone());
            let results = check_files(std::slice::from_ref(&f), args, store, lookup)?;
            print_summary(&results);
            if let Some(out) = &args.out {
                let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                reports(&results, &out.join(name), args, store)?;
            }
            worst = worst.max(exit_code(&results, args));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    if worst == 0 { Ok(()) } else { Err(Fail(worst, String::new())) }
}

// ---------------------------------------------------------------------------------------------------------------
// Words

fn rows(f: &FileRes) -> impl Iterator<Item = (&CheckSet, &Check, &Outcome)> {
    f.sets.iter().flat_map(|(s, r)| s.checks.iter().zip(&r.outcomes).map(move |(k, o)| (s, k, o)))
}

fn print_summary(results: &[FileRes]) {
    for f in results {
        println!("{}", f.path.display());
        if let Some(e) = &f.error {
            println!("  can't be checked: {e}");
        }
        if !f.not_for.is_empty() {
            println!("  not for this file: {}", f.not_for.join(", "));
        }
        for (s, r) in &f.sets {
            println!("  {} · {}", s.name, r.rollup.verdict.word());
            for g in &r.rollup.groups {
                let what = if g.verdict == Verdict::Mark {
                    format!("{} events", g.events)
                } else {
                    g.verdict.word().to_owned()
                };
                println!("    {}{} · {what}", g.name, if g.info { " (info only)" } else { "" });
                for (k, o) in s.checks.iter().zip(&r.outcomes).filter(|(k, _)| k.group == g.name) {
                    if !matches!(o.verdict, Verdict::Pass | Verdict::Na | Verdict::Off) {
                        println!("      {} · {}", k.name, o.describe());
                    }
                }
            }
        }
    }
    let (mut fail, mut warn, mut cant) = (0, 0, 0);
    for f in results {
        for (_, _, o) in rows(f) {
            match o.verdict {
                Verdict::Fail => fail += 1,
                Verdict::Warn => warn += 1,
                Verdict::Cant | Verdict::Err => cant += 1,
                _ => {}
            }
        }
    }
    println!("{} files · {fail} failed · {warn} warnings · {cant} couldn't run", results.len());
}

// ---------------------------------------------------------------------------------------------------------------
// Reports

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn junit(results: &[FileRes], fail_on: FailOn) -> String {
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<testsuites>\n");
    for f in results {
        let cases: Vec<_> = rows(f).collect();
        let failures = cases
            .iter()
            .filter(|(_, _, o)| o.verdict == Verdict::Fail || (o.verdict == Verdict::Warn && fail_on == FailOn::Warn))
            .count();
        let errors = cases.iter().filter(|(_, _, o)| matches!(o.verdict, Verdict::Cant | Verdict::Err)).count()
            + f.error.is_some() as usize;
        x += &format!(
            "  <testsuite name=\"{}\" tests=\"{}\" failures=\"{failures}\" errors=\"{errors}\">\n",
            esc(&f.path.display().to_string()),
            cases.len() + f.error.is_some() as usize
        );
        if let Some(e) = &f.error {
            x += &format!("    <testcase name=\"open\"><error message=\"{}\"/></testcase>\n", esc(e));
        }
        for (s, k, o) in cases {
            let d = esc(&o.describe());
            x += &format!("    <testcase classname=\"{}.{}\" name=\"{}\"", esc(&s.name), esc(&k.group), esc(&k.name));
            x += &match o.verdict {
                Verdict::Fail => format!("><failure message=\"{d}\"/></testcase>\n"),
                Verdict::Warn if fail_on == FailOn::Warn => {
                    format!("><failure type=\"warning\" message=\"{d}\"/></testcase>\n")
                }
                Verdict::Warn => format!("><system-out>{d}</system-out></testcase>\n"),
                Verdict::Cant | Verdict::Err => format!("><error message=\"{d}\"/></testcase>\n"),
                Verdict::Na | Verdict::Off => format!("><skipped message=\"{d}\"/></testcase>\n"),
                Verdict::Mark => format!("><system-out>{d}</system-out></testcase>\n"),
                Verdict::Pass => "/>\n".to_owned(),
            };
        }
        x += "  </testsuite>\n";
    }
    x + "</testsuites>\n"
}

fn field(s: &str) -> String {
    if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_owned() }
}

fn csv(results: &[FileRes]) -> String {
    let mut x = String::from(
        "file,set,group,check,kind,severity,verdict,count,seconds,worst,worst_time,value,limit,first,message\n",
    );
    for f in results {
        let file = f.path.display().to_string();
        if let Some(e) = &f.error {
            x += &format!("{},,,,,,error,,,,,,,,{}\n", field(&file), field(e));
        }
        for (s, k, o) in rows(f) {
            let opt = |v: Option<f64>| v.map(num).unwrap_or_default();
            x += &[
                field(&file),
                field(&s.name),
                field(&k.group),
                field(&k.name),
                if k.kind == Kind::Rule { "rule" } else { "check" }.into(),
                format!("{:?}", k.severity).to_lowercase(),
                format!("{:?}", o.verdict).to_lowercase(),
                o.count.to_string(),
                format!("{:.3}", o.secs),
                opt(o.worst),
                o.worst_t.map(format_time).unwrap_or_default(),
                opt(o.value),
                opt(o.limit),
                o.runs.first().map(|r| format_time(r.start)).unwrap_or_default(),
                field(&o.message),
            ]
            .join(",");
            x.push('\n');
        }
    }
    x
}

fn json(results: &[FileRes]) -> String {
    let v: Vec<serde_json::Value> = results
        .iter()
        .map(|f| {
            serde_json::json!({
                "file": f.path.display().to_string(),
                "error": f.error,
                "sets": f.sets.iter().map(|(s, r)| serde_json::json!({
                    "set": s.name,
                    "verdict": r.rollup.verdict,
                    "rollup": r.rollup,
                    "checks": s.checks.iter().zip(&r.outcomes).map(|(k, o)| serde_json::json!({
                        "group": k.group, "kind": k.kind, "severity": k.severity, "result": o,
                    })).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    serde_json::to_string_pretty(&v).expect("results serialize") + "\n"
}

/// Per file, the folder (relative to the report) of its export, when it has a failing or warning check.
type Links = Vec<Option<String>>;

/// The link to file `i`'s export at the first violation of `o`: the viewer shows that span (`#show=start,end`).
fn link(links: &Links, i: usize, o: &Outcome) -> Option<String> {
    let dir = links.get(i)?.as_ref()?;
    let r = o.runs.first()?;
    Some(format!("{dir}/index.html#show={},{}", r.start, r.end))
}

/// `--views`: an HTML export per file with a failing or warning check, into `<out>/views/<n>-<name>`.
fn export_views(results: &[FileRes], out: &Path, args: &Args) -> Result<Links, Fail> {
    let mut links: Links = Vec::new();
    for (i, f) in results.iter().enumerate() {
        let bad: Vec<(&CheckSet, &Check, &Outcome)> = rows(f)
            .filter(|(_, _, o)| matches!(o.verdict, Verdict::Fail | Verdict::Warn) && !o.runs.is_empty())
            .collect();
        if bad.is_empty() {
            links.push(None);
            continue;
        }
        // one pane per channel the failing checks read, in the order they are met
        let mut channels: Vec<&str> = Vec::new();
        for (_, _, o) in &bad {
            for c in &o.channels {
                if !channels.contains(&c.as_str()) {
                    channels.push(c);
                }
            }
        }
        let stem: String = f
            .path
            .file_stem()
            .map_or_else(|| "file".into(), |s| s.to_string_lossy().into_owned())
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' })
            .collect();
        let dir = format!("views/{:02}-{stem}", i + 1);
        let layout = out.join(format!("{dir}.layout.json"));
        std::fs::create_dir_all(out.join("views")).map_err(|e| Fail(2, format!("{}: {e}", out.display())))?;
        let panes: Vec<serde_json::Value> =
            channels.iter().map(|c| serde_json::json!({ "channels": [c], "view": "chart" })).collect();
        std::fs::write(
            &layout,
            serde_json::json!({ "schema": 1, "name": "Failing checks", "panes": panes }).to_string(),
        )
        .map_err(|e| Fail(2, format!("{}: {e}", layout.display())))?;
        let mut argv = vec![
            f.path.display().to_string(),
            "--out".into(),
            out.join(&dir).display().to_string(),
            "--layout".into(),
            layout.display().to_string(),
            "--mode".into(),
            "light".into(),
        ];
        let mut names: Vec<&str> = bad.iter().map(|(s, _, _)| s.name.as_str()).collect();
        names.dedup();
        for n in names {
            argv.extend(["--checks".to_owned(), n.to_owned()]);
        }
        argv.extend(super::common_flags(&args.common));
        let r = super::run_export_html(argv);
        let _ = std::fs::remove_file(&layout);
        r.map_err(|Fail(c, m)| Fail(c, format!("the export of {}: {m}", f.path.display())))?;
        links.push(Some(dir));
    }
    Ok(links)
}

fn html(results: &[FileRes], links: &Links) -> String {
    let class = |v: Verdict| format!("{v:?}").to_lowercase();
    let mut x = String::from(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\">\
<title>Check report</title><style>\
body{font:13px/1.4 system-ui,sans-serif;margin:24px;color:#1b1f24;background:#fff}h1{font-size:15px}h2{font-size:13px;margin:24px 0 8px}\
table{border-collapse:collapse}td,th{border:1px solid #d0d7de;padding:4px 8px;text-align:left;vertical-align:top}\
.fail{background:#ffd7d5}.warn{background:#fff1c2}.pass{background:#d3f5dc}.err,.cant{background:#e6e8eb}.na,.off{color:#6e7781}.mark{background:#dbeafe}\
@media (prefers-color-scheme:dark){body{background:#0d1117;color:#e6edf3}td,th{border-color:#30363d}.fail{background:#5b1d1d}.warn{background:#4d3b00}.pass{background:#12351f}.err,.cant{background:#262c34}.mark{background:#10294d}}\
</style></head><body><h1>Check report</h1>",
    );
    // the grid: files × groups, one per set
    let mut sets: Vec<&str> = Vec::new();
    for f in results {
        for (s, _) in &f.sets {
            if !sets.contains(&s.name.as_str()) {
                sets.push(&s.name);
            }
        }
    }
    for name in sets {
        let mut groups: Vec<&str> = Vec::new();
        for f in results {
            for (s, r) in &f.sets {
                if s.name == name {
                    for g in &r.rollup.groups {
                        if !groups.contains(&g.name.as_str()) {
                            groups.push(&g.name);
                        }
                    }
                }
            }
        }
        x += &format!("<h2>{}</h2><table><tr><th>File</th><th>Result</th>", esc(name));
        for g in &groups {
            x += &format!("<th>{}</th>", esc(g));
        }
        x += "</tr>";
        for (i, f) in results.iter().enumerate() {
            let Some((set, r)) = f.sets.iter().find(|(s, _)| s.name == name) else { continue };
            // a failing cell links to the export at the first violation (of the file, or of the group's first failing check)
            let first = |group: Option<&str>| {
                set.checks.iter().zip(&r.outcomes).find_map(|(k, o)| {
                    (group.is_none_or(|g| k.group == g) && matches!(o.verdict, Verdict::Fail | Verdict::Warn))
                        .then(|| link(links, i, o))
                        .flatten()
                })
            };
            let cell = |class: String, text: &str, href: Option<String>| match href {
                Some(h) => format!("<td class=\"{class}\"><a href=\"{}\">{text}</a></td>", esc(&h)),
                None => format!("<td class=\"{class}\">{text}</td>"),
            };
            x += &format!("<tr><td>{}</td>", esc(&f.path.display().to_string()));
            x += &cell(class(r.rollup.verdict), r.rollup.verdict.word(), first(None));
            for g in &groups {
                match r.rollup.groups.iter().find(|x| x.name == *g) {
                    Some(gr) => x += &cell(class(gr.verdict), gr.verdict.word(), first(Some(g))),
                    None => x += "<td></td>",
                }
            }
            x += "</tr>";
        }
        x += "</table>";
    }
    x += "<h2>Checks that didn't pass</h2><table><tr><th>File</th><th>Set</th><th>Group</th><th>Check</th><th>Result</th></tr>";
    for (i, f) in results.iter().enumerate() {
        if let Some(e) = &f.error {
            x += &format!(
                "<tr><td>{}</td><td colspan=\"3\"></td><td class=\"err\">{}</td></tr>",
                esc(&f.path.display().to_string()),
                esc(e)
            );
        }
        for (s, k, o) in rows(f) {
            if !matches!(o.verdict, Verdict::Pass | Verdict::Na | Verdict::Off) {
                let text = esc(&o.describe());
                let text = match link(links, i, o) {
                    Some(h) => format!("<a href=\"{}\">{text}</a>", esc(&h)),
                    None => text,
                };
                x += &format!(
                    "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td class=\"{}\">{}</td></tr>",
                    esc(&f.path.display().to_string()),
                    esc(&s.name),
                    esc(&k.group),
                    esc(&k.name),
                    class(o.verdict),
                    text
                );
            }
        }
    }
    x + "</table></body></html>\n"
}
