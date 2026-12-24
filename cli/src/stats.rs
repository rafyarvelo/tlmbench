//! `tlmbench stats`: every file's statistics side by side, a row per file, with the numbers that stand out from the
//! other files named (the app's File stats tab, from the same rows).

use std::collections::{HashMap, HashSet};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use tlmbench_core::odd::stand_out;
use tlmbench_store::filestats::{Ask, ChannelNumbers, FileStats, Want};
use tlmbench_store::{Store, config};

use super::{Common, Fail, check::discover, csv_field, glob, recipes_for, store};

#[derive(clap::ValueEnum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stat {
    Min,
    Max,
    Mean,
    Std,
    Count,
    Missing,
}

impl Stat {
    const ALL: [Stat; 6] = [Stat::Min, Stat::Max, Stat::Mean, Stat::Std, Stat::Count, Stat::Missing];

    fn name(self) -> &'static str {
        match self {
            Stat::Min => "min",
            Stat::Max => "max",
            Stat::Mean => "mean",
            Stat::Std => "std",
            Stat::Count => "count",
            Stat::Missing => "missing",
        }
    }

    fn of(self, n: &ChannelNumbers) -> Option<f64> {
        match self {
            Stat::Min => n.min,
            Stat::Max => n.max,
            Stat::Mean => n.mean,
            Stat::Std => n.std,
            Stat::Count => Some(n.count as f64),
            Stat::Missing => Some(n.missing as f64),
        }
    }
}

#[derive(clap::Args, Debug)]
pub struct Args {
    /// Recordings, or folders of them (the files in the folder, in name order)
    #[arg(required = true)]
    paths: Vec<PathBuf>,
    /// Channels by name, `*` matching any text (repeat, or separate with commas; default: all)
    #[arg(long = "channels", short = 'c', value_delimiter = ',')]
    channels: Vec<String>,
    /// The numbers of each channel to give (repeat, or separate with commas; default: all)
    #[arg(long = "stat", value_enum, value_delimiter = ',')]
    stats: Vec<Stat>,
    /// Files read at once
    #[arg(long, default_value_t = 1)]
    jobs: usize,
    /// One JSON object per file, one per line, instead of CSV
    #[arg(long)]
    json: bool,
    #[command(flatten)]
    common: Common,
}

/// A row: a recording's numbers, or why its file couldn't be read.
type Row = Result<FileStats, (PathBuf, String)>;
/// A number that stands out in its row, and by how many typical distances (below the middle when negative).
type Odd = (String, f64);

pub fn run(args: Args) -> Result<(), Fail> {
    let files = discover(&args.paths, &args.common)?;
    if files.is_empty() {
        return Err(Fail(2, "no recordings found".into()));
    }
    let store = store(&args.common);
    let rows = read(&files, &args, &store)?;
    let all: HashSet<&str> = rows.iter().flatten().flat_map(|r| &r.channels).map(|c| c.name.as_str()).collect();
    let has = |p: &String| all.iter().any(|c| glob(p, c));
    if let Some(p) = args.channels.iter().find(|p| !has(p)).filter(|_| rows.iter().any(|r| r.is_ok())) {
        return Err(Fail(3, format!("no channel matches {p:?} in any file")));
    }
    let stats: Vec<Stat> = if args.stats.is_empty() { Stat::ALL.to_vec() } else { args.stats.clone() };
    let (channels, mixed) = columns(&rows);
    let nums = by_name(&rows);
    let odd = odd(&rows, &nums, &channels, &mixed, &stats);
    for (c, units) in &mixed {
        eprintln!(
            "tlmbench: {c} is in {} in different files; those in {} aren't compared",
            units.join(" and "),
            units[1..].join(" and ")
        );
    }
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let text = if args.json { json(&rows, &odd) } else { csv(&rows, &nums, &odd, &channels, &stats) };
    out.write_all(text.as_bytes()).and_then(|()| out.flush()).map_err(|e| Fail(2, e.to_string()))?;
    if rows.iter().any(|r| r.is_err()) { Err(Fail(2, String::new())) } else { Ok(()) }
}

/// Reads `files`, `args.jobs` at a time, each opened and closed on its own; the rows come in the files' order.
fn read(files: &[PathBuf], args: &Args, store: &Store) -> Result<Vec<Row>, Fail> {
    let (next, done) = (AtomicUsize::new(0), AtomicUsize::new(0));
    let slots: Vec<Mutex<Vec<Row>>> = files.iter().map(|_| Mutex::default()).collect();
    let wrong = Mutex::new(None::<Fail>);
    let live = std::io::stderr().is_terminal();
    let picks = |n: &str| args.channels.iter().any(|p| glob(p, n));
    std::thread::scope(|sc| {
        for _ in 0..args.jobs.clamp(1, files.len()) {
            sc.spawn(|| {
                while let Some(path) = files.get(next.fetch_add(1, Ordering::SeqCst)) {
                    let at = files.iter().position(|f| std::ptr::eq(f, path)).expect("from the list");
                    match one(
                        path,
                        args,
                        store,
                        if args.channels.is_empty() { Want::Every } else { Want::Matching(&picks) },
                    ) {
                        Ok(rows) => *slots[at].lock().unwrap() = rows,
                        Err(e) => {
                            wrong.lock().unwrap().get_or_insert(e);
                            // a mistake in the configuration is every file's: no other is started
                            next.store(files.len(), Ordering::SeqCst);
                        }
                    }
                    let n = done.fetch_add(1, Ordering::SeqCst) + 1;
                    if live {
                        eprint!("\r{n} of {} files", files.len());
                    }
                }
            });
        }
    });
    if live {
        eprintln!();
    }
    match wrong.into_inner().unwrap() {
        Some(e) => Err(e),
        None => Ok(slots.into_iter().flat_map(|s| s.into_inner().unwrap()).collect()),
    }
}

/// One file's rows. `Err` is a configuration error, a file that can't be read a row that says so.
fn one(path: &Path, args: &Args, store: &Store, channels: Want) -> Result<Vec<Row>, Fail> {
    let common = &args.common;
    let recipes = if common.derived || !common.exprs.is_empty() {
        store.set_expr_env(config::expr_env(&config::dirs_for(path, &common.config)));
        let (recipes, library) = recipes_for(path, common)?;
        // a channel only some files have is usual here; an expression that doesn't read is a mistake
        for r in &recipes[library..] {
            tlmbench_expr::parse(&r.expr)
                .map_err(|e| Fail(3, format!("--expr {}: {} (at {})", r.name, e.msg, e.at)))?;
        }
        recipes
    } else {
        Vec::new()
    };
    let ask =
        Ask { descriptor: common.descriptor.as_deref(), part: common.part.as_deref(), channels, recipes: &recipes };
    Ok(match store.file_stats(path, &ask, &|| false) {
        Ok(rows) => rows.into_iter().flatten().map(Ok).collect(),
        Err(e) => vec![Err((path.to_owned(), e.to_string()))],
    })
}

/// Channel → the units it has across the files, the most common first.
type Units = Vec<(String, Vec<String>)>;

/// Every channel with numbers in some file, in the order met, and the ones whose unit differs between files.
fn columns(rows: &[Row]) -> (Vec<String>, Units) {
    let mut names: Vec<String> = Vec::new();
    let mut met: HashSet<&str> = HashSet::new();
    let mut units: HashMap<&str, Vec<(&str, usize)>> = HashMap::new();
    for s in rows.iter().flatten().flat_map(|r| &r.stats) {
        if met.insert(&s.channel) {
            names.push(s.channel.clone());
        }
        // a file that gives none is taken to have the others'
        let Some(unit) = s.unit.as_deref() else { continue };
        let u = units.entry(&s.channel).or_default();
        match u.iter_mut().find(|(x, _)| *x == unit) {
            Some((_, n)) => *n += 1,
            None => u.push((unit, 1)),
        }
    }
    let mixed = names
        .iter()
        .filter_map(|c| {
            let u = units.get_mut(c.as_str()).filter(|u| u.len() > 1)?;
            u.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
            Some((c.clone(), u.iter().map(|(x, _)| (*x).to_owned()).collect()))
        })
        .collect();
    (names, mixed)
}

/// Each row's numbers by channel: a name looked up in a list, for every file and channel, takes the square of the channels.
type Numbers<'a> = Vec<HashMap<&'a str, &'a ChannelNumbers>>;

fn by_name(rows: &[Row]) -> Numbers<'_> {
    rows.iter().map(|r| r.iter().flat_map(|r| &r.stats).map(|s| (s.channel.as_str(), s)).collect()).collect()
}

/// The numbers of each row that stand out from the other rows'. A file with another unit than most isn't compared.
fn odd(rows: &[Row], nums: &Numbers, channels: &[String], mixed: &Units, stats: &[Stat]) -> Vec<Vec<Odd>> {
    let mut out: Vec<Vec<Odd>> = vec![Vec::new(); rows.len()];
    let mut column = |name: String, values: Vec<Option<f64>>| {
        for (row, s) in out.iter_mut().zip(stand_out(&values)) {
            if s != 0.0 {
                row.push((name.clone(), s));
            }
        }
    };
    column(
        "duration".into(),
        rows.iter().map(|r| r.as_ref().ok().filter(|r| r.timed).map(|r| r.duration as f64)).collect(),
    );
    let units: HashMap<&str, &str> = mixed.iter().map(|(n, u)| (n.as_str(), u[0].as_str())).collect();
    for c in channels {
        let unit = units.get(c.as_str()).copied();
        let found: Vec<Option<&ChannelNumbers>> = nums
            .iter()
            .map(|n| {
                let n = *n.get(c.as_str())?;
                unit.is_none_or(|u| n.unit.as_deref().is_none_or(|x| x == u)).then_some(n)
            })
            .collect();
        for &s in stats {
            column(format!("{c} {}", s.name()), found.iter().map(|n| n.and_then(|n| s.of(n))).collect());
        }
    }
    out
}

/// A file's name in the table, with its packet type when it has several.
fn label(r: &FileStats) -> String {
    let p = r.path.display();
    r.part.as_ref().map_or_else(|| p.to_string(), |t| format!("{p} · {t}"))
}

fn csv(rows: &[Row], nums: &Numbers, odd: &[Vec<Odd>], channels: &[String], stats: &[Stat]) -> String {
    let mut head: Vec<String> = ["file", "start_ns", "duration_s", "samples"].map(String::from).to_vec();
    head.extend(channels.iter().flat_map(|c| stats.iter().map(move |s| csv_field(&format!("{c} {}", s.name())))));
    head.extend(["stands_out".into(), "error".into()]);
    let mut out = head.join(",") + "\n";
    for ((r, nums), odd) in rows.iter().zip(nums).zip(odd) {
        let mut v: Vec<String> = Vec::with_capacity(head.len());
        match r {
            Ok(r) => {
                v.push(csv_field(&label(r)));
                // a file with no time numbers its samples: it has no start or length
                let timed = |x: String| if r.timed { x } else { String::new() };
                v.push(timed(r.t_first.clone().unwrap_or_default()));
                v.push(timed((r.duration as f64 / 1e9).to_string()));
                v.push(r.samples.to_string());
                for c in channels {
                    let n = nums.get(c.as_str());
                    v.extend(stats.iter().map(|s| n.and_then(|n| s.of(n)).map_or(String::new(), |x| x.to_string())));
                }
                v.push(csv_field(&odd.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join("; ")));
                v.push(String::new());
            }
            Err((path, e)) => {
                v.push(csv_field(&path.display().to_string()));
                v.resize(head.len() - 1, String::new());
                v.push(csv_field(e));
            }
        }
        out += &(v.join(",") + "\n");
    }
    out
}

fn json(rows: &[Row], odd: &[Vec<Odd>]) -> String {
    let mut out = String::new();
    for (r, odd) in rows.iter().zip(odd) {
        let v = match r {
            Ok(r) => {
                let mut v = serde_json::to_value(r).expect("plain data");
                v["stands_out"] = odd.iter().map(|(n, s)| serde_json::json!({ "what": n, "distance": s })).collect();
                v
            }
            Err((path, e)) => serde_json::json!({ "path": path, "error": e }),
        };
        out += &format!("{v}\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use tlmbench_store::filestats::FileChannel;

    /// Files of thousands of channels: each was looked up by searching a list, for every file and number, so twice the
    /// channels took four times as long (review, Dec 24). It takes 2 s in a debug build now; the limit leaves room for a
    /// slow machine, not for the square.
    #[test]
    fn thousands_of_channels_dont_take_the_square_of_them() {
        const CHANNELS: usize = 6000;
        let row = |f: usize| -> Row {
            let names: Vec<String> = (0..CHANNELS).map(|c| format!("board.sensor.channel_{c}")).collect();
            let peak = |c: usize| (c + f) as f64 / 1000.0 + if f == 9 && c == CHANNELS - 1 { 500.0 } else { 0.0 };
            let stats = names.iter().enumerate().map(|(c, n)| ChannelNumbers {
                channel: n.clone(),
                // every other channel of one file in another unit
                unit: Some(if f == 3 && c % 2 == 0 { "K" } else { "C" }.into()),
                count: 10,
                min: Some(0.0),
                min_t: Some("0".into()),
                max: Some(peak(c)),
                max_t: Some("1".into()),
                mean: Some(0.5),
                std: Some(0.1),
                missing: 0,
            });
            Ok(FileStats {
                path: format!("run-{f:02}.tlm").into(),
                part: None,
                samples: 10,
                t_first: Some("0".into()),
                t_last: Some("9".into()),
                timed: true,
                duration: 9,
                time: None,
                stats: stats.collect(),
                channels: names
                    .into_iter()
                    .map(|name| FileChannel { name, unit: None, text: false, derived: false })
                    .collect(),
            })
        };
        let rows: Vec<Row> = (0..30).map(row).collect();
        let started = std::time::Instant::now();
        let (channels, mixed) = columns(&rows);
        let nums = by_name(&rows);
        let odd = odd(&rows, &nums, &channels, &mixed, &[Stat::Max]);
        let text = csv(&rows, &nums, &odd, &channels, &[Stat::Max]);
        let took = started.elapsed();
        assert_eq!((channels.len(), mixed.len()), (CHANNELS, CHANNELS / 2));
        let named: Vec<(usize, &str)> =
            odd.iter().enumerate().flat_map(|(k, o)| o.iter().map(move |(n, _)| (k, n.as_str()))).collect();
        assert_eq!(named, [(9, "board.sensor.channel_5999 max")]);
        let last: Vec<&str> = text.lines().nth(10).unwrap().split(',').collect();
        assert_eq!(last.len(), CHANNELS + 6);
        assert_eq!((last[4], last[CHANNELS + 3]), ("0.009", "506.008"));
        assert!(took.as_secs() < 15, "{took:?}");
    }
}
