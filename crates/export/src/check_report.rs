//! The check report: a file's or a folder's check results and a chart of each failing check, as one PDF to sign, file or
//! attach, or as one HTML page (`Format`). `tlmbench check --pdf` and `--html` and the app's Save report… write through
//! here.
//!
//! The first page has the result, what was checked and a line to sign. Then, per file, every check with its result, and
//! the charts: the quantity a check compares, over the whole recording and close up around the worst violation, with its
//! limit and each violation marked. Charts are vector paths from the pyramid, so a report of a long flight is as quick
//! to make as a short one's and prints sharp. Nothing in it depends on the machine (its fonts are in the file); two runs
//! on the same data differ only in the time they were made.

mod canvas;
mod layout;
mod page;
mod plots;

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use tlmbench_core::{TimeSource, Timestamp};
use tlmbench_store::Opened;
use tlmbench_store::checks::{CheckSet, SetResult, Verdict};

use crate::{Error, Result, io_err};
use plots::Chart;

/// What a report is written as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    #[default]
    Pdf,
    /// One HTML file with everything in it: no script, no font or picture fetched.
    Html,
}

/// The size of a page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Paper {
    #[default]
    Letter,
    A4,
}

impl Paper {
    /// Width and height in points.
    fn points(self) -> (f64, f64) {
        match self {
            Paper::Letter => (612.0, 792.0),
            Paper::A4 => (595.28, 841.89),
        }
    }
}

/// Which checks get a chart.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Charts {
    /// Those that failed or warned.
    #[default]
    Failing,
    /// Every check and rule that ran.
    All,
    None,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub format: Format,
    /// The PDF's.
    pub paper: Paper,
    pub charts: Charts,
    /// When it is made, in nanoseconds since 1970 (UTC).
    pub made: Timestamp,
    /// The program that makes it: "TelemetryBench 1.0.1".
    pub by: String,
    /// The folder files are named from, for those under it (`day1/flight.csv`): the one the person chose. None: the
    /// folder they share.
    pub root: Option<PathBuf>,
    /// How many files of a stopped run it never got to: the report says so, and never "Passed".
    pub unreached: usize,
    /// The sets the run used that aren't there any more (renamed or deleted since), which the report says too.
    pub gone: Vec<String>,
}

/// One file's results, as a run found them.
#[derive(Clone, Copy, Debug)]
pub struct FileResult<'a> {
    pub path: &'a Path,
    /// Why it couldn't be read.
    pub error: Option<&'a str>,
    pub sets: &'a [(CheckSet, SetResult)],
    /// The sets asked for that aren't for this file.
    pub not_for: &'a [String],
    /// The folder of its HTML export, from the report's: failing results in the HTML link to it.
    pub view: Option<&'a str>,
}

/// What a file's charts are drawn from.
#[derive(Debug)]
pub struct Source {
    pub opened: Arc<Opened>,
    /// The recipes its checks can name.
    pub recipes: Vec<tlmbench_expr::Recipe>,
}

/// What a report came to.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Written {
    pub path: PathBuf,
    /// The PDF's; 1 for HTML.
    pub pages: usize,
    pub charts: usize,
    pub bytes: u64,
}

/// A file as the report shows it.
#[derive(Debug)]
pub(crate) struct FileData<'a> {
    pub res: FileResult<'a>,
    /// Its name, with its folders under the one every file is in.
    pub name: String,
    pub about: Option<About>,
    pub charts: Vec<Chart>,
    /// Why it couldn't be read; no path above the folder files are named from is in it.
    pub error: Option<String>,
    /// Why it has its results but not its charts: it couldn't be read a second time.
    pub uncharted: Option<String>,
}

#[derive(Debug)]
pub(crate) struct About {
    pub span: Option<(Timestamp, Timestamp)>,
    /// Times are sample numbers.
    pub index: bool,
    pub samples: usize,
    pub channels: usize,
    pub format: String,
    pub bytes: u64,
    pub blake3: String,
}

/// The time now, for [`Options::made`].
pub fn now() -> Timestamp {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as Timestamp)
}

/// Writes the report of `files` to `out`. `open` opens one, by its place in `files`, for its charts (a file with an
/// error, or no set for it, isn't opened; one that has gone since keeps its results, and the report says why it has no
/// charts); `progress` hears how many files are done.
pub fn write(
    files: &[FileResult<'_>],
    open: &mut dyn FnMut(usize) -> std::result::Result<Source, String>,
    opts: &Options,
    out: &Path,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Written> {
    // (a file elsewhere, such as another in the tab, moves every name to the folder they share, so that no two differ in
    // what they start from)
    let base = match &opts.root {
        Some(r) if files.iter().all(|f| f.path.starts_with(r)) => r.clone(),
        _ => common_folder(files),
    };
    let mut data = Vec::with_capacity(files.len());
    for (k, &res) in files.iter().enumerate() {
        progress(k, files.len());
        let path = res.path.strip_prefix(&base).ok().filter(|p| !p.as_os_str().is_empty()).unwrap_or(res.path);
        let path: PathBuf = path.components().filter(|c| *c != Component::CurDir).collect();
        let mut name = path.to_string_lossy().replace('\\', "/");
        let (mut about, mut charts, mut uncharted) = (None, Vec::new(), None);
        if res.error.is_none() && !res.sets.is_empty() {
            let mut read = || -> std::result::Result<(), String> {
                let src = open(k)?;
                let info = src.opened.recording().info();
                // a packet file's types are recordings of their own
                if let Some(part) = &info.part {
                    name = format!("{name} · {part}");
                }
                let (bytes, blake3) = crate::html::file_hash(res.path).map_err(|e| e.to_string())?;
                about = Some(About {
                    span: info.t_first.zip(info.t_last),
                    index: matches!(info.time, TimeSource::Index),
                    samples: info.samples,
                    channels: info.channels.len(),
                    format: info.format.clone(),
                    bytes,
                    blake3,
                });
                charts = plots::charts(&src, res.sets, opts.charts).map_err(|e| e.to_string())?;
                Ok(())
            };
            uncharted = read().err().map(|e| without_folders(&e, res.path, &base));
        }
        let error = res.error.map(|e| without_folders(e, res.path, &base));
        data.push(FileData { res, name, about, charts, error, uncharted });
    }
    // (`tlmbench check .` still names the folder)
    let here = if base.as_os_str().is_empty() { Path::new(".") } else { &base };
    let base = fs::canonicalize(here).unwrap_or(base);
    let folder = base.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (made, pages) = match opts.format {
        Format::Pdf => layout::draw(&data, &folder, opts),
        Format::Html => (page::draw(&data, &folder, opts).into_bytes(), 1),
    };
    progress(files.len(), files.len());

    // under a temporary name first, so a report that fails leaves nothing, and an old one is replaced whole
    let name = out.file_name().ok_or_else(|| Error::Write(format!("{}: not a file name", out.display())))?;
    let tmp = out.with_file_name(format!(".{}.tmp-{}", name.to_string_lossy(), std::process::id()));
    if let Err(e) = fs::write(&tmp, &made).and_then(|()| fs::rename(&tmp, out)) {
        let _ = fs::remove_file(&tmp);
        return Err(io_err(out)(e));
    }
    Ok(Written {
        path: out.to_owned(),
        pages,
        charts: data.iter().map(|f| f.charts.len()).sum(),
        bytes: made.len() as u64,
    })
}

/// `why` as a report may say it: a report is sent to others, so the folders above `base` aren't in it. The file's own
/// path at its start goes (the report names the file beside it), and any other path is written from `base`, or from the
/// home folder.
fn without_folders(why: &str, file: &Path, base: &Path) -> String {
    // (an error can have a path as it was given or as the system resolves it)
    let ways = |p: &Path| {
        let p = if p.as_os_str().is_empty() { Path::new(".") } else { p };
        let given = p.to_string_lossy().into_owned();
        let real = fs::canonicalize(p).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        // the longer first: one can end with the other
        let mut ways = vec![given, real];
        ways.sort_by_key(|w| std::cmp::Reverse(w.len()));
        ways.into_iter().filter(|w| w.len() > 1)
    };
    let mut why = why.to_owned();
    for p in ways(file) {
        why = why.strip_prefix(&format!("{p}: ")).map(str::to_owned).unwrap_or(why);
    }
    let home = std::env::home_dir().unwrap_or_default();
    for (dir, by) in [(base, ""), (&home, "~/")] {
        for p in ways(dir) {
            why = why.replace(&format!("{p}{}", std::path::MAIN_SEPARATOR), by);
        }
    }
    why
}

/// The deepest folder every file is in.
fn common_folder(files: &[FileResult<'_>]) -> PathBuf {
    let mut dirs = files.iter().map(|f| f.path.parent().unwrap_or(Path::new("")));
    let mut common: Vec<Component<'_>> = dirs.next().map(|d| d.components().collect()).unwrap_or_default();
    for d in dirs {
        let same = common.iter().zip(d.components()).take_while(|(a, b)| **a == *b).count();
        common.truncate(same);
    }
    common.iter().collect()
}

/// How a verdict counts in a report's result: whether its group counts toward the set's (an "info only" one doesn't).
pub(crate) fn counted<'a>(res: &FileResult<'a>) -> impl Iterator<Item = Verdict> + use<'a> {
    res.sets.iter().flat_map(|(set, r)| {
        set.checks.iter().zip(&r.outcomes).filter(|(k, _)| !set.info_groups.contains(&k.group)).map(|(_, o)| o.verdict)
    })
}

#[cfg(test)]
mod tests;
