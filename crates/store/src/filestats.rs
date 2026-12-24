//! One row of statistics per recording, to put a folder's files side by side: the exact numbers of the Stats pane over
//! the whole file, for the channels asked for. A file is opened, summarised (its pyramid, kept in the cache as on any
//! open) and closed again, so a run over hundreds of files holds one at a time per worker.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::{Serialize, Serializer};
use tlmbench_core::{Recording, TimeSource};
use tlmbench_expr::{Recipe, recipe};

use crate::{Opened, Result, Status, Store};

/// A channel a file has, or a derived one it could have.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FileChannel {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    /// A text channel: its numbers stand for texts, so a mean of them says nothing.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub text: bool,
    /// Computed by a recipe (only when asked for).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub derived: bool,
}

/// One channel's numbers over the whole file. Times are decimal strings: JSON numbers lose nanoseconds past 2^53.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ChannelNumbers {
    pub channel: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
    pub count: u64,
    #[serde(serialize_with = "finite")]
    pub min: Option<f64>,
    pub min_t: Option<String>,
    #[serde(serialize_with = "finite")]
    pub max: Option<f64>,
    pub max_t: Option<String>,
    #[serde(serialize_with = "finite")]
    pub mean: Option<f64>,
    #[serde(serialize_with = "finite")]
    pub std: Option<f64>,
    /// Samples a person called missing (see [`crate::Adjust`]).
    pub missing: usize,
}

/// JSON has no infinity or NaN: null.
fn finite<S: Serializer>(v: &Option<f64>, s: S) -> std::result::Result<S::Ok, S::Error> {
    v.filter(|x| x.is_finite()).serialize(s)
}

/// A recording's row: a file has one, or one per packet type.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FileStats {
    pub path: PathBuf,
    /// The packet type, for a file with several.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<String>,
    pub samples: usize,
    pub t_first: Option<String>,
    pub t_last: Option<String>,
    /// Whether the samples have times (else they are numbered, one a second).
    pub timed: bool,
    /// Nanoseconds from the first sample to the last.
    pub duration: i64,
    /// The channel the times are read from, if they come from one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time: Option<String>,
    /// Every channel it has, then the derived ones the recipes given could compute on it.
    pub channels: Vec<FileChannel>,
    /// The numbers of the channels asked for that it has, in the order asked.
    pub stats: Vec<ChannelNumbers>,
}

/// The channels to give numbers for.
#[derive(Clone, Copy, Default)]
#[allow(missing_debug_implementations)] // it may hold a closure
pub enum Want<'a> {
    /// Every channel of the recording but its time column, and every recipe that applies.
    #[default]
    Every,
    /// These, in this order.
    Named(&'a [String]),
    /// The ones whose name this says yes to.
    Matching(&'a (dyn Fn(&str) -> bool + Sync)),
}

/// What to read of each file.
#[derive(Clone, Copy, Default)]
#[allow(missing_debug_implementations)] // as `Want`
pub struct Ask<'a> {
    pub descriptor: Option<&'a Path>,
    /// One packet type only (default: a row for each).
    pub part: Option<&'a str>,
    pub channels: Want<'a>,
    /// Recipes that may be asked for by name.
    pub recipes: &'a [Recipe],
}

impl Store {
    /// The rows of the file at `path`. `stop` is asked first, and between blocks while the file is summarised: true ends
    /// it with `Ok(None)` (what was summarised so far is kept, and the next read goes on from there).
    pub fn file_stats(
        &self,
        path: &Path,
        ask: &Ask,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Result<Option<Vec<FileStats>>> {
        if stop() {
            return Ok(None);
        }
        let files = match ask.part {
            Some(_) => vec![self.open_part(path, ask.descriptor, ask.part)?],
            None => self.open_all(path, ask.descriptor)?,
        };
        let mut out = Vec::with_capacity(files.len());
        for o in files {
            match self.row(&o, ask, stop)? {
                Some(r) => out.push(r),
                None => return Ok(None),
            }
        }
        Ok(Some(out))
    }

    fn row(&self, o: &Opened, ask: &Ask, stop: &(dyn Fn() -> bool + Sync)) -> Result<Option<FileStats>> {
        let info = o.recording().info();
        // by name, not a search for each: a file can have thousands of channels
        let places = places(info.channels.iter().map(|c| c.name.as_str()));
        let own = |n: &str| places.get(n).copied();
        // a channel of the file wins a name, as everywhere
        let (applies, _) = recipe::resolve(ask.recipes, &|n| own(n).is_some());
        let derived: Vec<&Recipe> = applies.iter().map(|r| &r.recipe).filter(|r| own(&r.name).is_none()).collect();
        let channels: Vec<FileChannel> = info
            .channels
            .iter()
            .map(|c| FileChannel {
                name: c.name.clone(),
                unit: c.unit.clone(),
                text: !c.labels.is_empty(),
                derived: false,
            })
            .chain(derived.iter().map(|r| FileChannel {
                name: r.name.clone(),
                unit: r.unit.clone(),
                text: false,
                derived: true,
            }))
            .collect();
        let time = match &info.time {
            TimeSource::Column { name } => Some(name.clone()),
            _ => None,
        };
        let all = || channels.iter().map(|c| c.name.clone());
        let wanted: Vec<String> = match ask.channels {
            // the column the times come from says only when the file ran
            Want::Every => all().filter(|n| Some(n) != time.as_ref()).collect(),
            Want::Named(n) => n.to_vec(),
            Want::Matching(f) => all().filter(|n| f(n)).collect(),
        };
        let picks: Vec<usize> = wanted.iter().filter_map(|n| own(n)).collect();
        // only the recipes asked for are computed (each computes a column over the whole file)
        let compute: Vec<&str> =
            derived.iter().map(|r| r.name.as_str()).filter(|n| wanted.iter().any(|w| w == n)).collect();
        let Some(mut stats) = numbers(o, &picks, stop)? else { return Ok(None) };
        if !compute.is_empty() {
            let computed = self.open_derived(o, &with_parts(ask.recipes, &compute))?.opened;
            if let Some(d) = computed {
                // a recipe another one uses was computed with it: only the ones asked for are shown
                let chans = &d.recording().info().channels;
                let cols: Vec<usize> =
                    (0..chans.len()).filter(|&k| compute.contains(&chans[k].name.as_str())).collect();
                let Some(more) = numbers(&d, &cols, stop)? else { return Ok(None) };
                stats.extend(more);
            }
        }
        let at = self::places(wanted.iter().map(String::as_str));
        stats.sort_by_key(|s| at.get(s.channel.as_str()).copied());
        Ok(Some(FileStats {
            path: info.path.clone(),
            part: info.part.clone(),
            samples: info.samples,
            t_first: info.t_first.map(|t| t.to_string()),
            t_last: info.t_last.map(|t| t.to_string()),
            timed: info.time != TimeSource::Index,
            duration: info.t_first.zip(info.t_last).map_or(0, |(a, b)| b.saturating_sub(a)),
            time,
            channels,
            stats,
        }))
    }
}

/// Where each name is in `names`; the first place of one that is there twice.
fn places<'a>(names: impl Iterator<Item = &'a str>) -> HashMap<&'a str, usize> {
    let mut at = HashMap::new();
    for (k, n) in names.enumerate() {
        at.entry(n).or_insert(k);
    }
    at
}

/// `names` and the recipes they use, in the library's order.
fn with_parts(library: &[Recipe], names: &[&str]) -> Vec<Recipe> {
    let mut need: Vec<&Recipe> = library.iter().filter(|r| names.contains(&r.name.as_str())).collect();
    let mut k = 0;
    while k < need.len() {
        let tree = tlmbench_expr::parse(&need[k].expr).ok();
        for n in tree.iter().flat_map(|t| t.names()).flat_map(|n| n.split('|')).map(str::trim) {
            if let Some(r) = library.iter().find(|r| r.name == n).filter(|r| !need.iter().any(|x| x.name == r.name)) {
                need.push(r);
            }
        }
        k += 1;
    }
    library.iter().filter(|r| need.iter().any(|x| x.name == r.name)).cloned().collect()
}

/// The numbers of channels `chans` over all of `o`, summarised first if it isn't; None when stopped.
fn numbers(o: &Opened, chans: &[usize], stop: &(dyn Fn() -> bool + Sync)) -> Result<Option<Vec<ChannelNumbers>>> {
    if chans.is_empty() {
        return Ok(Some(Vec::new()));
    }
    if o.status() != Status::Built {
        o.build(&mut |_, _| {
            if stop() {
                o.cancel();
            }
        })?;
    }
    let rec: &dyn Recording = o.recording();
    let info = rec.info();
    let (t0, t1) = info.t_first.zip(info.t_last).map_or((0, 0), |(a, b)| (a, b.saturating_add(1)));
    let Some(all) = o.stats(chans, t0, t1) else { return Ok(None) };
    Ok(Some(
        chans
            .iter()
            .zip(all)
            .map(|(&c, s)| ChannelNumbers {
                channel: info.channels[c].name.clone(),
                unit: info.channels[c].unit.clone(),
                count: s.count,
                min: s.min.map(|m| m.0),
                min_t: s.min.map(|m| rec.time_at(m.1).to_string()),
                max: s.max.map(|m| m.0),
                max_t: s.max.map(|m| rec.time_at(m.1).to_string()),
                mean: (s.count > 0).then_some(s.mean),
                std: (s.count > 0).then_some(s.std),
                missing: rec.missing_mask(c).excluded(),
            })
            .collect(),
    ))
}
