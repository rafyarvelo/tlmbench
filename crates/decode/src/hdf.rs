//! HDF5 and MATLAB files (MAT v5/v7, and v7.3, which is HDF5), decoded once into the columnar cache (see
//! [`crate::cache`]) and read through maps after that. Which arrays become channels, and the time, follow
//! [`crate::arrays`]. The app and the command line have the HDF5 library read a file in a process of its own
//! ([`crate::reader`]); this is what runs there.
//!
//! HDF5: every numeric dataset in the file, groups walked in order, named by its path (`imu/ax`); a vector, or a
//! matrix of up to 64 columns read as one channel per column (`name_1`…). A `unit` or `units` attribute gives the
//! unit. MAT v7.3 is read the same way with MATLAB's names (`data.rpm`; `#refs#` and text, cells and empty arrays
//! left out), its matrices column-major. MAT v5/v7 is read by the pure-Rust reader the browser's build also uses.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

use crate::arrays::{self, Array, MAX_COLUMNS};
use crate::cache::{self, CachedRecording, MANIFEST_VERSION, Manifest, ManifestChannel, ManifestRate, Source};
use crate::csv::Inspection;
use crate::descriptor::DType;
use crate::error::{Result, format_err, io_err};
use crate::profile::ImportProfile;
use crate::reader;
use crate::sources::{Lost, Sources};

/// Opens an HDF5 file, or a MAT v7.3 one, through the cache under `root`, with an import profile's choices (keyed by
/// the names of its arrays; see [`inspect_file`]).
pub fn open_hdf5(path: &Path, root: &Path, mat: bool, profile: Option<&ImportProfile>) -> Result<CachedRecording> {
    let source = Source::open(path)?;
    let dir = root.join("hdf5").join(cache::profiled_key(source.fingerprint()?, profile));
    let format = if mat { "MAT" } else { "HDF5" };
    cache::open_with_outside(path, &dir, format, |tmp| reader::build(&source, tmp, mat, profile))
}

/// Opens a MAT v5/v7 file through the cache under `root`, with an import profile's choices.
pub fn open_mat5(path: &Path, root: &Path, profile: Option<&ImportProfile>) -> Result<CachedRecording> {
    let source = Source::open(path)?;
    let dir = root.join("mat").join(cache::profiled_key(source.fingerprint()?, profile));
    let manifest = match cache::read_manifest(&dir) {
        Some(m) => m,
        None => cache::build_entry(&dir, |tmp| {
            let bytes = std::fs::read(path).map_err(io_err(path))?;
            let (vars, mut skipped) = arrays::read_mat5(&bytes).map_err(|e| format_err(path, format!("MAT: {e}")))?;
            let cols = arrays::columns_of(vars, &mut skipped);
            let list: Vec<Array> = cols.iter().map(|c| c.0.clone()).collect();
            // the time is read twice: as the time and as a channel
            let values: Vec<Vec<f64>> = cols.into_iter().map(|c| c.1).collect();
            write(&source, tmp, &list, skipped, profile, |i| Ok(values[i].clone()), |_| Ok(None))
        })?,
    };
    cache::load(path, &dir, manifest, "MAT")
}

/// What the import dialog shows of an HDF5 or MAT file: its arrays, the detected time and the first values (see
/// [`arrays::inspect`]). The arrays' names are the key its import profile is saved by.
pub fn inspect_file(path: &Path) -> Result<Inspection> {
    // as much as opening reads: a MAT v7.3 file's HDF5 signature is at 512, after a user block (up to 2048)
    let head = crate::bytes::read_head(path, 4096)?;
    let head = &head[..];
    if arrays::looks_like_mat5(head) {
        let bytes = std::fs::read(path).map_err(io_err(path))?;
        let (vars, mut skipped) = arrays::read_mat5(&bytes).map_err(|e| format_err(path, format!("MAT: {e}")))?;
        let cols = arrays::columns_of(vars, &mut skipped);
        let list: Vec<Array> = cols.iter().map(|c| c.0.clone()).collect();
        let first: Vec<Vec<f64>> = cols.iter().map(|c| c.1.iter().take(SHOWN).copied().collect()).collect();
        return Ok(arrays::inspect(&list, &first, "MAT"));
    }
    if !arrays::looks_like_hdf5(head) {
        return Err(format_err(path, "not an HDF5 or MAT file"));
    }
    let mat = arrays::looks_like_mat73(head);
    let (list, first) = reader::heads(path, mat)?;
    Ok(arrays::inspect(&list, &first, if mat { "MAT" } else { "HDF5" }))
}

/// How many values of each array the import dialog shows.
const SHOWN: usize = 8;

/// A file's arrays, with the first values of each.
pub(crate) type Heads = (Vec<Array>, Vec<Vec<f64>>);

/// Opens the file by its whole path. By one from the current folder the library asks for that folder, and macOS 15 doesn't
/// tell a confined reader one that is out of its reach (see [`cache::keep_here`]): a link wouldn't open, and a debug build
/// of the library stops.
fn open(path: &Path) -> hdf5::Result<hdf5::File> {
    hdf5::File::open(cache::whole(path).as_deref().unwrap_or(path))
}

/// The arrays of an HDF5 (or MAT v7.3) file and the first values of each, read by the library in this process.
pub(crate) fn read_heads(path: &Path, mat: bool) -> Result<Heads> {
    let bad = |e: &dyn std::fmt::Display| format_err(path, format!("{}: {e}", if mat { "MAT" } else { "HDF5" }));
    let file = open(path).map_err(|e| bad(&e))?;
    let Walk { found, .. } = Walk::over(&file, path, mat).map_err(|e| bad(&e))?;
    let first: Vec<Vec<f64>> = found
        .iter()
        .map(|(a, loc)| {
            let m = if loc.missing.is_some() { 0 } else { a.len.min(SHOWN) };
            let Ok(ds) = file.dataset(&loc.path) else { return Vec::new() };
            let shape = ds.shape();
            let read = match (loc.col, shape.as_slice()) {
                (None, [_]) => ds.read_slice::<f64, _, ndarray::Ix1>(ndarray::s![0..m]).map(|v| v.to_vec()),
                (None, [1, _]) => {
                    ds.read_slice::<f64, _, ndarray::Ix2>(ndarray::s![0..1, 0..m]).map(|v| v.iter().copied().collect())
                }
                (None, [_, 1]) => {
                    ds.read_slice::<f64, _, ndarray::Ix2>(ndarray::s![0..m, 0..1]).map(|v| v.iter().copied().collect())
                }
                (Some((j, _)), [_, _]) if loc.rows => ds
                    .read_slice::<f64, _, ndarray::Ix2>(ndarray::s![j..j + 1, 0..m])
                    .map(|v| v.iter().copied().collect()),
                (Some((j, _)), [_, _]) => ds
                    .read_slice::<f64, _, ndarray::Ix2>(ndarray::s![0..m, j..j + 1])
                    .map(|v| v.iter().copied().collect()),
                _ => ds.read_raw::<f64>().map(|v| v.into_iter().take(m).collect()),
            };
            read.unwrap_or_default()
        })
        .collect();
    Ok((found.into_iter().map(|f| f.0).collect(), first))
}

/// Where an array's values are: a dataset, and for a matrix the column (or, MATLAB's being column-major, the row).
struct Loc {
    path: String,
    col: Option<(usize, usize)>,
    /// MATLAB's layout: an n×k matrix is (k, n) in HDF5, column `j` its row `j`.
    rows: bool,
    /// Why the values can't be had, when they are in another file (see [`Sources::missing`]).
    missing: Option<String>,
}

/// Decodes the file into the cache entry `tmp`, read by the library in this process.
pub(crate) fn build_hdf5(source: &Source, tmp: &Path, mat: bool, profile: Option<&ImportProfile>) -> Result<Manifest> {
    let path = source.path.as_path();
    let bad = |e: &dyn std::fmt::Display| format_err(path, format!("{}: {e}", if mat { "MAT" } else { "HDF5" }));
    let file = open(path).map_err(|e| bad(&e))?;
    let Walk { found, skipped, sources, .. } = Walk::over(&file, path, mat).map_err(|e| bad(&e))?;
    let list: Vec<Array> = found.iter().map(|f| f.0.clone()).collect();
    // an array whose values are in a file that can't be read is an error and not zeros. It isn't left out quietly
    // either: the entry would be kept, and be wrong once the file is there
    let whole = |i: usize| match &found[i] {
        (a, Loc { missing: Some(why), .. }) => {
            Err(bad(&format!("{} {why}. To open the rest, skip it in the import settings.", a.name)))
        }
        (_, loc) => Ok(loc),
    };
    let manifest = write(
        source,
        tmp,
        &list,
        skipped,
        profile,
        |i| {
            let loc = whole(i)?;
            let ds = file.dataset(&loc.path).map_err(|e| bad(&e))?;
            let all: Vec<f64> = ds.read_raw::<f64>().map_err(|e| {
                // a compression the library was built without, and that no plugin may add (see `reader`)
                if e.to_string().contains("filter plugins disabled") {
                    let name = &found[i].0.name;
                    return bad(&format!(
                        "{name} is compressed in a way TelemetryBench doesn't read. Save it with gzip."
                    ));
                }
                bad(&e)
            })?;
            Ok(match loc.col {
                None => all,
                Some((j, k)) if loc.rows => {
                    all.chunks(all.len() / k.max(1)).nth(j).map(<[f64]>::to_vec).unwrap_or_default()
                }
                Some((j, k)) => all.iter().skip(j).step_by(k).copied().collect(),
            })
        },
        |i| {
            // an integer time (nanoseconds since 1970 need all 64 bits) is read as it is, not through f64
            use hdf5::types::TypeDescriptor as T;
            let loc = whole(i)?;
            let ds = file.dataset(&loc.path).map_err(|e| bad(&e))?;
            let int = matches!(ds.dtype().and_then(|t| t.to_descriptor()), Ok(T::Integer(_) | T::Unsigned(_)));
            if !int || loc.col.is_some() {
                return Ok(None);
            }
            ds.read_raw::<i64>().map(Some).map_err(|e| bad(&e))
        },
    )?;
    Ok(Manifest { outside: Some(sources.outside), ..manifest })
}

/// The most links followed in a file. Groups that link to each other can be reached in more ways than any time allows
/// (40 of them, two links each: a million million); a real file has as many as it has arrays and groups.
const MOST_LINKS: usize = 1_000_000;

/// A walk over a file's groups: every numeric array in order, and what is left out, with why.
struct Walk {
    mat: bool,
    found: Vec<(Array, Loc)>,
    skipped: Vec<String>,
    /// The groups the walk is in: a link in a group can lead back to one of them, and is left alone.
    inside: Vec<(u64, hdf5::LocationToken)>,
    links: usize,
    sources: Sources,
}

impl Walk {
    fn over(file: &hdf5::File, path: &Path, mat: bool) -> std::result::Result<Self, String> {
        let mut w = Self {
            mat,
            found: Vec::new(),
            skipped: Vec::new(),
            inside: Vec::new(),
            links: 0,
            sources: Sources::of(path),
        };
        w.group(file, "", "")?;
        Ok(w)
    }

    /// Everything in `g`, whose name is shown as `prefix` and which the file has at `place` (its own name may be the one
    /// it has in another file, that a link led to).
    fn group(&mut self, g: &hdf5::Group, prefix: &str, place: &str) -> std::result::Result<(), String> {
        let Ok(here) = g.loc_info().map(|i| (i.fileno, i.token)) else { return Ok(()) };
        if self.inside.contains(&here) {
            return Ok(());
        }
        self.inside.push(here);
        let sep = if self.mat { "." } else { "/" };
        for n in g.member_names().unwrap_or_default() {
            // MATLAB's own: the targets of cell references, its subsystem data
            if self.mat && n.starts_with('#') {
                continue;
            }
            self.links += 1;
            if self.links > MOST_LINKS {
                return Err("it has more than a million links between its groups, so it is probably damaged".into());
            }
            let shown = if prefix.is_empty() { n.clone() } else { format!("{prefix}{sep}{n}") };
            let at = format!("{place}/{n}");
            // a link that leads nowhere in the file itself is left alone
            let (holder, name) = match self.sources.follow(g, &n) {
                Ok(place) => place,
                Err(Lost::Gone) => continue,
                Err(Lost::Because(why)) => {
                    self.skipped.push(format!("{shown} ({why})"));
                    continue;
                }
            };
            if let Ok(sub) = holder.group(&name) {
                self.group(&sub, &shown, &at)?;
            } else if let Ok(ds) = holder.dataset(&name) {
                self.array(&ds, shown, at);
            }
        }
        self.inside.pop();
        Ok(())
    }

    /// The array `ds`, shown as `shown` and in the file at `place`, as a channel or one per column.
    fn array(&mut self, ds: &hdf5::Dataset, shown: String, place: String) {
        let class = text_attr(ds, "MATLAB_class");
        if ds.attr("MATLAB_empty").is_ok() {
            return;
        }
        if self.mat && matches!(class.as_deref(), Some("char" | "cell" | "function_handle" | "string")) {
            self.skipped.push(format!("{shown} ({})", class.unwrap_or_default()));
            return;
        }
        use hdf5::types::TypeDescriptor as T;
        let numeric =
            matches!(ds.dtype().and_then(|t| t.to_descriptor()), Ok(T::Integer(_) | T::Unsigned(_) | T::Float(_)));
        if !numeric {
            self.skipped.push(format!("{shown} (not numbers)"));
            return;
        }
        let unit = text_attr(ds, "unit").or_else(|| text_attr(ds, "units"));
        let (name, unit) = arrays::name_and_unit(&shown, unit);
        let missing = self.sources.missing(ds);
        // one that grows with its sources has no size when one of them can't be read
        let Ok(shape) = ds.space().map(|s| s.shape()) else {
            let why = missing.unwrap_or_else(|| "its size can't be read".into());
            self.skipped.push(format!("{shown} ({why})"));
            return;
        };
        let vector = shape.iter().filter(|&&d| d > 1).count() <= 1;
        if vector {
            let len = shape.iter().product();
            // or has no values at all without the first
            if let (0, Some(why)) = (len, &missing) {
                self.skipped.push(format!("{shown} ({why})"));
                return;
            }
            self.found.push((
                Array { name, unit, len },
                Loc { path: place, col: None, rows: self.mat, missing: missing.clone() },
            ));
            return;
        }
        // a matrix: samples along MATLAB's rows (HDF5's last axis for MAT, its first otherwise)
        let (n, k) = match (shape.as_slice(), self.mat) {
            ([k, n], true) | ([n, k], false) => (*n, *k),
            _ => {
                self.skipped.push(format!("{shown} ({} dimensions)", shape.len()));
                return;
            }
        };
        if k > MAX_COLUMNS || n <= k {
            self.skipped.push(format!("{shown} (a {}×{} matrix)", shape[0], shape[1]));
            return;
        }
        for j in 0..k {
            self.found.push((
                Array { name: format!("{name}_{}", j + 1), unit: unit.clone(), len: n },
                Loc { path: place.clone(), col: Some((j, k)), rows: self.mat, missing: missing.clone() },
            ));
        }
    }
}

/// A string attribute, however it was written (variable or fixed length, ASCII or UTF-8).
fn text_attr(ds: &hdf5::Dataset, name: &str) -> Option<String> {
    use hdf5::types::{FixedAscii, FixedUnicode, VarLenAscii, VarLenUnicode};
    let a = ds.attr(name).ok()?;
    a.read_scalar::<VarLenUnicode>()
        .map(|s| s.as_str().to_owned())
        .or_else(|_| a.read_scalar::<VarLenAscii>().map(|s| s.as_str().to_owned()))
        .or_else(|_| a.read_scalar::<FixedAscii<255>>().map(|s| s.as_str().to_owned()))
        .or_else(|_| a.read_scalar::<FixedUnicode<255>>().map(|s| s.as_str().to_owned()))
        .ok()
        .map(|s| s.trim_end_matches('\0').trim().to_owned())
        .filter(|s| !s.is_empty())
}

/// Writes the arrays [`arrays::pick`] chooses into the cache entry `tmp`, reading each with `read` (one at a time).
fn write(
    source: &Source,
    tmp: &Path,
    list: &[Array],
    mut skipped: Vec<String>,
    profile: Option<&ImportProfile>,
    mut read: impl FnMut(usize) -> Result<Vec<f64>>,
    mut read_int: impl FnMut(usize) -> Result<Option<Vec<i64>>>,
) -> Result<Manifest> {
    let pick = arrays::pick_with(list, profile);
    skipped.extend(pick.skipped.iter().cloned());
    let create = |name: &str| {
        let p = tmp.join(name);
        File::create(&p).map(|f| BufWriter::with_capacity(1 << 20, f)).map_err(io_err(p))
    };
    let (mut t_first, mut t_last) = (None, None::<i64>);
    let mut backwards = cache::Backwards::default();
    if let Some((i, unit_ns)) = pick.time {
        let mut t = match read_int(i)? {
            Some(v) => v.into_iter().map(|x| x.saturating_mul(unit_ns)).collect(),
            None => arrays::times(&read(i)?, unit_ns),
        };
        cache::clamp_backwards(&mut t, &mut t_last, 1, &mut backwards);
        t_first = t.first().copied();
        let mut w = create("t.i64")?;
        w.write_all(bytemuck::cast_slice(&t)).map_err(io_err(tmp))?;
        w.flush().map_err(io_err(tmp))?;
    }
    let mut channels = Vec::new();
    for (k, &i) in pick.channels.iter().enumerate() {
        let v = read(i)?;
        if v.len() != pick.len {
            return Err(format_err(&source.path, format!("{} has {} values, not {}", list[i].name, v.len(), pick.len)));
        }
        let file = format!("c{k}.f64");
        let mut w = create(&file)?;
        w.write_all(bytemuck::cast_slice(&v)).map_err(io_err(tmp))?;
        w.flush().map_err(io_err(tmp))?;
        let choice = profile.and_then(|p| p.column(&list[i].name));
        let typed = |v: Option<&Option<String>>| v.and_then(|x| x.clone()).filter(|x| !x.trim().is_empty());
        channels.push(ManifestChannel {
            name: typed(choice.map(|c| &c.name)).unwrap_or_else(|| list[i].name.clone()),
            unit: typed(choice.map(|c| &c.unit)).or_else(|| list[i].unit.clone()),
            category: typed(choice.map(|c| &c.category)),
            file,
            dtype: DType::F64,
            labels: Vec::new(),
        });
    }
    let manifest = Manifest {
        version: MANIFEST_VERSION,
        source_size: source.len,
        rows: pick.len,
        skipped_rows: 0,
        time: pick.time.map(|(i, _)| list[i].name.clone()),
        channels,
        skipped_columns: skipped.clone(),
        t_first,
        t_last,
        rate: pick.rate.map(|hz| ManifestRate { t0: 0, hz }),
        backwards,
        notes: arrays::left_out_note(&skipped).into_iter().collect(),
        outside: None,
        mark: None,
    };
    match pick.resample {
        Some(hz) => cache::resample(manifest, hz, tmp, &source.path),
        None => Ok(manifest),
    }
}

#[cfg(test)]
mod tests {
    use std::ffi::CStr;

    use tlmbench_core::Recording;
    use tlmbench_core::chunks::Held;

    use super::*;

    fn unit(ds: &hdf5::Dataset, u: &str) {
        let v: hdf5::types::VarLenUnicode = u.parse().unwrap();
        ds.new_attr::<hdf5::types::VarLenUnicode>().create("unit").unwrap().write_scalar(&v).unwrap();
    }

    /// A group's equal-length datasets are the recording, `time` its time (in its unit) and a channel too; a matrix
    /// gives a channel per column; another length, text and a 3-D array are listed as left out.
    #[test]
    fn an_hdf5_files_datasets_open_as_channels_with_their_time_and_units() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("run.h5");
        {
            let f = hdf5::File::create(&path).unwrap();
            let g = f.create_group("imu").unwrap();
            let t: Vec<f64> = (0..100).map(|i| i as f64 * 10.0).collect();
            let ds = g.new_dataset_builder().with_data(&t).create("time").unwrap();
            unit(&ds, "ms");
            let ax: Vec<f32> = (0..100).map(|i| i as f32 * 0.5).collect();
            let ds = g.new_dataset_builder().with_data(&ax).create("ax").unwrap();
            unit(&ds, "m/s²");
            let m = ndarray::Array2::from_shape_fn((100, 2), |(i, j)| (i * 10 + j) as i16);
            g.new_dataset_builder().with_data(&m).create("pair").unwrap();
            f.new_dataset_builder().with_data(&[1.0f64, 2.0]).create("gain").unwrap();
            f.new_dataset_builder().with_data(&ndarray::Array3::<u8>::zeros((2, 2, 2))).create("cube").unwrap();
        }
        assert!(arrays::looks_like_hdf5(&std::fs::read(&path).unwrap()[..8]));
        let rec = open_hdf5(&path, &tmp.path().join("cache"), false, None).unwrap();
        let info = rec.info();
        let names: Vec<_> = info.channels.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["imu/time", "imu/ax", "imu/pair_1", "imu/pair_2"]);
        assert_eq!(info.channels[1].unit.as_deref(), Some("m/s²"));
        assert_eq!((info.samples, info.format.as_str()), (100, "HDF5"));
        assert_eq!(rec.time_at(7), 70_000_000);
        let h = Held::default();
        assert_eq!((rec.value_at(1, 7, &h), rec.value_at(3, 7, &h)), (3.5, 71.0));
        assert!(info.skipped.iter().any(|s| s.starts_with("gain (2 values")), "{:?}", info.skipped);
        assert!(info.skipped.iter().any(|s| s.starts_with("cube (3 dimensions")), "{:?}", info.skipped);
        assert!(info.notes.iter().any(|n| n.starts_with("left out: ") && n.contains("gain")), "{:?}", info.notes);
    }

    /// Links can make a group part of itself, directly or through others: each group is read once on the way down, and
    /// one that is linked from two places is read at both.
    #[test]
    fn a_group_linked_into_itself_is_read_once() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("round.h5");
        {
            let f = hdf5::File::create(&path).unwrap();
            let run = f.create_group("run").unwrap();
            run.new_dataset_builder().with_data(&[1.0f64, 2.0]).create("v").unwrap();
            run.link_hard("/run", "itself").unwrap();
            run.link_soft("/", "top").unwrap();
            f.link_soft("/run", "latest").unwrap();
        }
        let i = inspect_file(&path).unwrap();
        let mut names: Vec<_> = i.columns.iter().map(|c| c.source.as_str()).collect();
        names.sort();
        assert_eq!(names, ["latest/v", "run/v"]);
        assert_eq!(open_hdf5(&path, &tmp.path().join("cache"), false, None).unwrap().info().channels.len(), 2);
    }

    /// A file of arrays named `v`, `t`, … of `n` values, each `i` times its place in the list.
    fn plain(path: &Path, names: &[&str], n: usize) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let f = hdf5::File::create(path).unwrap();
        for (k, name) in names.iter().enumerate() {
            let v: Vec<f64> = (0..n).map(|i| (i * (k + 1)) as f64).collect();
            f.new_dataset_builder().with_data(&v).create(*name).unwrap();
        }
    }

    /// `name` in `f`: a virtual array over the first `n` values of `array` in the file `from`.
    fn virtually(f: &hdf5::Group, name: &str, from: &str, array: &str, n: usize) {
        let b = f.new_dataset_builder().empty::<f64>().shape(n);
        b.virtual_map(from, array, n, 0..n, n, 0..n).create(name).unwrap();
    }

    /// `name` in `f`: a virtual array of as many blocks of `n` values as there are files `from` (`%b` is the block's
    /// number), `array` in each. The crate has no unlimited selection, so the library's own calls.
    fn numbered(f: &hdf5::File, name: &CStr, from: &CStr, array: &CStr, n: u64) {
        use hdf5_sys::{h5d::*, h5p::*, h5s::*, h5t::H5T_NATIVE_DOUBLE};
        use std::ptr::null;
        hdf5::sync::sync(|| {
            // SAFETY: one dimension throughout, so each size passed points at one value; every name ends in NUL.
            unsafe {
                let whole = H5Screate_simple(1, &0, &H5S_UNLIMITED);
                assert!(H5Sselect_hyperslab(whole, H5S_SELECT_SET, &0, &n, &H5S_UNLIMITED, &n) >= 0);
                let (block, plan) = (H5Screate_simple(1, &n, null()), H5Pcreate(*H5P_CLS_DATASET_CREATE));
                assert!(H5Pset_virtual(plan, whole, from.as_ptr(), array.as_ptr(), block) >= 0);
                let ds = H5Dcreate2(f.id(), name.as_ptr(), *H5T_NATIVE_DOUBLE, whole, 0, plan, 0);
                assert!(ds >= 0);
                H5Dclose(ds);
                H5Pclose(plan);
                H5Sclose(block);
                H5Sclose(whole);
            }
        });
    }

    /// A virtual array whose values can't be had is an error that says where they are, whatever keeps them away, and never
    /// the zeros that the library gives; nothing is kept in the cache, so the file opens once they are there.
    #[test]
    fn a_virtual_array_without_its_values_is_an_error_not_zeros() {
        let tmp = tempfile::tempdir().unwrap();
        let (dir, cache) = (tmp.path().join("run"), tmp.path().join("cache"));
        plain(&dir.join("raw.h5"), &["v"], 10);
        std::fs::write(dir.join("notes.h5"), "words").unwrap();
        {
            // a source whose own values are elsewhere
            let f = hdf5::File::create(dir.join("middle.h5")).unwrap();
            virtually(&f, "v", "gone.h5", "v", 10);
            virtually(&f, "round", "middle.h5", "round", 10);
            f.link_external("gone.h5", "/v", "linked").unwrap();
            f.link_external("raw.h5", "/w", "way").unwrap();
            f.link_soft("/loop", "loop").unwrap();
            f.create_group("group").unwrap();
        }
        // a whole path with something there: `raw.h5` beside the recording is another file, and not to be taken for it
        std::fs::create_dir(tmp.path().join("taken")).unwrap();
        std::fs::write(tmp.path().join("taken/raw.h5"), "words").unwrap();
        let taken = tmp.path().join("taken/raw.h5").to_string_lossy().into_owned();
        let away = tmp.path().join("run/gone.h5").to_string_lossy().into_owned();
        for (from, array, why) in [
            ("gone.h5", "v", "gone.h5, which isn't there"),
            (away.as_str(), "v", "gone.h5, which isn't there"),
            ("raw.h5", "w", "w in raw.h5, which isn't there"),
            (".", "w", "w in this file, which isn't there"),
            ("notes.h5", "v", "notes.h5, which isn't an HDF5 file that can be read"),
            ("middle.h5", "round", "itself, through other files"),
            ("middle.h5", "linked", "linked in middle.h5, a link to gone.h5, which isn't there"),
            ("middle.h5", "way", "way in middle.h5, a link to /w in raw.h5, which isn't there"),
            ("middle.h5", "group", "group in middle.h5, which isn't there"),
            ("middle.h5", "loop", "loop in middle.h5, which isn't there"),
            (taken.as_str(), "v", "taken/raw.h5, which isn't an HDF5 file that can be read"),
            ("middle.h5", "v", "gone.h5, which isn't there"),
        ] {
            let path = dir.join("main.h5");
            {
                let f = hdf5::File::create(&path).unwrap();
                f.new_dataset_builder().with_data(&[0.0f64; 10]).create("time").unwrap();
                virtually(&f, "far", from, array, 10);
            }
            let e = open_hdf5(&path, &cache, false, None).unwrap_err().to_string();
            assert!(e.contains("main.h5: HDF5: far takes its values from ") && e.contains(why), "{from}: {e}");
            assert!(e.ends_with("To open the rest, skip it in the import settings."), "{e}");
            assert_eq!(std::fs::read_dir(cache.join("hdf5")).unwrap().count(), 0, "{from}");
            // the import dialog lists it, with no first values
            let i = inspect_file(&path).unwrap();
            let far = i.columns.iter().position(|c| c.source == "far").unwrap();
            assert!(i.columns[far].len == Some(10) && i.preview.iter().all(|r| r[far].is_empty()), "{:?}", i.preview);
        }
        // skipped, as the message says, the rest opens
        use crate::profile::{ColumnChoice, ColumnKind};
        let skip = ColumnChoice { source: "far".into(), kind: Some(ColumnKind::Skip), ..Default::default() };
        let p = ImportProfile { columns: vec![skip], ..Default::default() };
        let rec = open_hdf5(&dir.join("main.h5"), &cache, false, Some(&p)).unwrap();
        assert_eq!(rec.info().channels.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["time"]);
        // and all of it, once the last source is there
        plain(&dir.join("gone.h5"), &["v"], 10);
        let rec = open_hdf5(&dir.join("main.h5"), &cache, false, None).unwrap();
        let far = rec.info().channels.iter().position(|c| c.name == "far").unwrap();
        assert_eq!(rec.value_at(far, 7, &Held::default()), 7.0);
    }

    /// Virtual arrays with their sources where the library looks for them read as they did: beside the file, in the file
    /// itself, by a whole path, by a whole path that has moved here, and numbered.
    #[test]
    fn a_virtual_array_with_its_values_reads_them() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("run");
        plain(&dir.join("raw.h5"), &["v"], 10);
        plain(&dir.join("part-0.h5"), &["v"], 5);
        plain(&dir.join("part-1.h5"), &["v"], 5);
        let whole = dir.join("raw.h5").to_string_lossy().into_owned();
        let moved = if cfg!(windows) { r"C:\long\gone\raw.h5" } else { "/long/gone/raw.h5" };
        let path = dir.join("main.h5");
        {
            let f = hdf5::File::create(&path).unwrap();
            f.new_dataset_builder().with_data(&[2.0f64; 10]).create("own").unwrap();
            for (name, from, array) in
                [("beside", "raw.h5", "v"), ("whole", &whole, "v"), ("moved", moved, "v"), ("here", ".", "own")]
            {
                virtually(&f, name, from, array, 10);
            }
            numbered(&f, c"numbered", c"part-%b.h5", c"v", 5);
        }
        let rec = open_hdf5(&path, &tmp.path().join("cache"), false, None).unwrap();
        let at = |name: &str, i: usize| {
            let c = rec.info().channels.iter().position(|c| c.name == name).unwrap_or_else(|| panic!("no {name}"));
            rec.value_at(c, i, &Held::default())
        };
        assert_eq!([at("beside", 9), at("whole", 9), at("moved", 9), at("here", 9)], [9.0, 9.0, 9.0, 2.0]);
        assert_eq!([at("numbered", 4), at("numbered", 9)], [4.0, 4.0]);

        // one there and unreadable would end the array too soon
        std::fs::write(dir.join("part-2.h5"), "words").unwrap();
        let rec = open_hdf5(&path, &tmp.path().join("third"), false, None).unwrap();
        let why = "numbered (takes its values from part-2.h5, which isn't an HDF5 file that can be read)";
        assert!(rec.info().skipped.iter().any(|s| s == why), "{:?}", rec.info().skipped);
        std::fs::remove_file(dir.join("part-2.h5")).unwrap();

        // the first of the numbered ones gone: the array has no length, and the note says why
        std::fs::remove_file(dir.join("part-0.h5")).unwrap();
        let rec = open_hdf5(&path, &tmp.path().join("other"), false, None).unwrap();
        let why = "numbered (takes its values from part-0.h5, which isn't there)";
        assert!(rec.info().skipped.iter().any(|s| s == why), "{:?}", rec.info().skipped);
    }

    /// Links to arrays and groups of another file are read there, also where this file has an array by the same name; one
    /// that leads nowhere is listed with why.
    #[test]
    fn links_to_another_file_are_followed_or_listed() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("run");
        plain(&dir.join("other.h5"), &["a", "b"], 10);
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        {
            let f = hdf5::File::create(dir.join("sub/deep.h5")).unwrap();
            let g = f.create_group("imu").unwrap();
            g.new_dataset_builder().with_data(&[5.0f64; 10]).create("ax").unwrap();
        }
        let path = dir.join("main.h5");
        {
            let f = hdf5::File::create(&path).unwrap();
            let g = f.create_group("imu").unwrap();
            g.new_dataset_builder().with_data(&[1.0f64; 10]).create("ax").unwrap();
            f.link_external("other.h5", "/b", "b").unwrap();
            f.link_external("sub/deep.h5", "/imu", "other").unwrap();
            f.link_soft("/other/ax", "through").unwrap();
            f.link_soft("no_file/x", "through_none").unwrap();
            f.link_soft("nothing", "dangling").unwrap();
            f.link_external("other.h5", "/c", "no_array").unwrap();
            f.link_external("gone.h5", "/a", "no_file").unwrap();
        }
        let rec = open_hdf5(&path, &tmp.path().join("cache"), false, None).unwrap();
        let info = rec.info();
        let at = |name: &str| {
            let c = info.channels.iter().position(|c| c.name == name).unwrap_or_else(|| panic!("no {name}"));
            rec.value_at(c, 9, &Held::default())
        };
        assert_eq!([at("b"), at("imu/ax"), at("other/ax"), at("through")], [18.0, 1.0, 5.0, 5.0]);
        let mut left = info.skipped.clone();
        left.sort();
        let why = [
            "no_array (a link to /c in other.h5, which isn't there)",
            "no_file (a link to gone.h5, which isn't there)",
            "through_none (a link to gone.h5, which isn't there)",
        ];
        assert_eq!(left, why);
        assert!(info.notes.iter().any(|n| n.contains("no_file (a link to gone.h5")), "{:?}", info.notes);
    }

    /// An array can be the bytes of plain files, a part in each: one that ends too soon is an error, where the library gives
    /// zeros, and nothing else changes.
    #[test]
    fn bytes_in_a_file_cut_short_are_an_error_not_zeros() {
        let tmp = tempfile::tempdir().unwrap();
        let bytes: Vec<u8> = (0..60).flat_map(|i| f64::from(i).to_ne_bytes()).collect();
        let part = |name: &str, b: &[u8]| {
            std::fs::write(tmp.path().join(name), b).unwrap();
            tmp.path().join(name).to_string_lossy().into_owned()
        };
        let (one, two) = (part("one.bin", &bytes), part("two.bin", &[&[9; 8], &bytes[..]].concat()));
        let path = tmp.path().join("main.h5");
        let open = |cache: &str| open_hdf5(&path, &tmp.path().join(cache), false, None);
        {
            let f = hdf5::File::create(&path).unwrap();
            // the first 20 of one file, then the other after its first 8 bytes, as far as it goes
            let b = f.new_dataset_builder().empty::<f64>().shape(80);
            b.external(&one, 0, 160).external(&two, 8, 0).create("v").unwrap();
        }
        let rec = open("a").unwrap();
        let at = |i| rec.value_at(0, i, &Held::default());
        assert_eq!([at(19), at(20), at(79)], [19.0, 0.0, 59.0]);
        part("two.bin", &bytes);
        let e = open("b").unwrap_err().to_string();
        assert!(
            e.contains("main.h5: HDF5: v takes its values from ") && e.contains("two.bin, which is cut short"),
            "{e}"
        );
        // gone is the library's error
        std::fs::remove_file(&one).unwrap();
        let e = open("b").unwrap_err().to_string();
        assert!(e.contains("two.bin, which is cut short") || e.contains("H5Dread()"), "{e}");
    }

    /// A cache entry is used again as long as the other files it was made from are what they were, and made again when one
    /// of them changes, goes, or appears where the library would look first; its name stays the recording's.
    #[test]
    fn an_entry_follows_the_files_it_was_made_from() {
        let tmp = tempfile::tempdir().unwrap();
        let (dir, cache) = (tmp.path().join("run"), tmp.path().join("cache"));
        // `v` in the file `name`: ten times `x`
        let flat = |name: &str, x: f64| {
            let _ = std::fs::remove_file(dir.join(name));
            let f = hdf5::File::create(dir.join(name)).unwrap();
            f.new_dataset_builder().with_data(&[x; 10]).create("v").unwrap();
        };
        std::fs::create_dir(&dir).unwrap();
        flat("raw.h5", 1.0);
        flat("other.h5", 2.0);
        let bytes = dir.join("v.bin");
        std::fs::write(&bytes, 3.0f64.to_ne_bytes().repeat(10)).unwrap();
        plain(&dir.join("part-0.h5"), &["v"], 5);
        plain(&dir.join("part-1.h5"), &["v"], 5);
        let (path, first) = (dir.join("main.h5"), tmp.path().join("first/raw.h5"));
        {
            let f = hdf5::File::create(&path).unwrap();
            virtually(&f, "array", first.to_str().unwrap(), "v", 10);
            f.link_external("other.h5", "/v", "link").unwrap();
            let b = f.new_dataset_builder().empty::<f64>().shape(10);
            b.external(bytes.to_str().unwrap(), 0, 0).create("bytes").unwrap();
            numbered(&f, c"parts", c"part-%b.h5", c"v", 5);
        }
        // the first value of each channel (-1: the entry's own files, changed below, so it was used again)
        let values = |path: &Path| {
            let rec = open_hdf5(path, &cache, false, None).unwrap();
            let c = &rec.info().channels;
            let v = |name: &str| c.iter().position(|c| c.name == name).map(|c| rec.value_at(c, 0, &Held::default()));
            (["array", "link", "bytes"].map(|n| v(n).unwrap()), v("parts").is_some())
        };
        let entries = || std::fs::read_dir(cache.join("hdf5")).unwrap().map(|e| e.unwrap().path()).collect::<Vec<_>>();
        let used_again = |path: &Path| {
            let [entry] = &entries()[..] else { panic!("{:?}", entries()) };
            for f in std::fs::read_dir(entry).unwrap().map(|e| e.unwrap().path()) {
                if f.extension().is_some_and(|e| e == "f64") {
                    std::fs::write(f, (-1.0f64).to_ne_bytes().repeat(10)).unwrap();
                }
            }
            values(path).0 == [-1.0; 3]
        };
        assert_eq!(values(&path), ([1.0, 2.0, 3.0], true));
        assert!(used_again(&path));
        flat("raw.h5", 10.0);
        assert_eq!(values(&path), ([10.0, 2.0, 3.0], true));
        assert!(used_again(&path));
        flat("other.h5", 20.0);
        assert_eq!(values(&path), ([10.0, 20.0, 3.0], true));
        assert!(used_again(&path));
        std::fs::write(&bytes, 30.0f64.to_ne_bytes().repeat(11)).unwrap();
        assert_eq!(values(&path), ([10.0, 20.0, 30.0], true));
        assert!(used_again(&path));
        // a third part: the array is longer than the others now, and left out
        plain(&dir.join("part-2.h5"), &["v"], 5);
        assert_eq!(values(&path), ([10.0, 20.0, 30.0], false));
        assert!(used_again(&path));
        // the file at the whole path, where there was none, is the one the library takes
        plain(&first, &["v"], 10);
        assert_eq!(values(&path).0, [0.0, 20.0, 30.0]);
        assert!(used_again(&path));

        // the same recording in another folder has the same name in the cache, and not the same files
        std::fs::remove_file(&first).unwrap();
        let there = tmp.path().join("there");
        std::fs::create_dir(&there).unwrap();
        for f in ["main.h5", "other.h5", "part-0.h5", "part-1.h5", "part-2.h5"] {
            std::fs::copy(dir.join(f), there.join(f)).unwrap();
        }
        let at = std::fs::metadata(&path).unwrap().modified().unwrap();
        File::options().write(true).open(there.join("main.h5")).unwrap().set_modified(at).unwrap();
        plain(&there.join("raw.h5"), &["w", "v"], 10);
        assert_eq!(values(&path).0, [10.0, 20.0, 30.0]);
        assert_eq!(values(&there.join("main.h5")).0, [0.0, 20.0, 30.0]);
        assert_eq!(entries().len(), 1);

        // gone, it is an error again, and not what was kept
        std::fs::remove_file(there.join("raw.h5")).unwrap();
        let e = open_hdf5(&there.join("main.h5"), &cache, false, None).unwrap_err().to_string();
        assert!(e.contains("raw.h5, which isn't there"), "{e}");
        assert_eq!(entries().len(), 1, "nothing is left beside the entry");
    }

    /// Two copies of a recording beside different files share an entry's name, and each replaces the other's: opened at the
    /// same moment, again and again, each gives its own values under its own key, and no error (but on Windows, where one
    /// that is open can't be replaced).
    #[test]
    fn copies_opened_at_the_same_moment_keep_their_own_values() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = tmp.path().join("cache");
        let copies = [1.0, 2.0].map(|x| {
            let dir = tmp.path().join(format!("day{x}"));
            std::fs::create_dir(&dir).unwrap();
            let f = hdf5::File::create(dir.join("raw.h5")).unwrap();
            f.new_dataset_builder().with_data(&[x; 10]).create("v").unwrap();
            (dir.join("main.h5"), x)
        });
        virtually(&hdf5::File::create(&copies[0].0).unwrap(), "v", "raw.h5", "v", 10);
        std::fs::copy(&copies[0].0, &copies[1].0).unwrap();
        let at = std::fs::metadata(&copies[0].0).unwrap().modified().unwrap();
        File::options().write(true).open(&copies[1].0).unwrap().set_modified(at).unwrap();
        let key = |path: &Path| Recording::layout_id(&open_hdf5(path, &cache, false, None).unwrap());
        let keys = [key(&copies[0].0), key(&copies[1].0)];
        assert_ne!(keys[0], keys[1]);
        let end = std::time::Instant::now() + std::time::Duration::from_secs(2);
        std::thread::scope(|s| {
            for k in 0..4 {
                let ((path, x), key, cache) = (&copies[k % 2], &keys[k % 2], &cache);
                s.spawn(move || {
                    while std::time::Instant::now() < end {
                        let rec = match open_hdf5(path, cache, false, None) {
                            Err(e) if cfg!(windows) && e.to_string().contains("in use") => continue,
                            rec => rec.unwrap(),
                        };
                        assert_eq!((rec.value_at(0, 9, &Held::default()), &Recording::layout_id(&rec)), (*x, key));
                    }
                });
            }
        });
        assert_eq!(std::fs::read_dir(cache.join("hdf5")).unwrap().count(), 1);
    }

    /// An entry from 1.0.1 may hold zeros for a file it couldn't read, and doesn't say: it is made again, once. A plain
    /// file's entry is used from then on.
    #[test]
    fn an_entry_of_an_older_version_is_made_again_once() {
        let tmp = tempfile::tempdir().unwrap();
        let (path, cache) = (tmp.path().join("run.h5"), tmp.path().join("cache"));
        plain(&path, &["v"], 10);
        let last = || open_hdf5(&path, &cache, false, None).unwrap().value_at(0, 9, &Held::default());
        assert_eq!(last(), 9.0);
        let entry = std::fs::read_dir(cache.join("hdf5")).unwrap().next().unwrap().unwrap().path();
        let older = |changes: fn(&mut serde_json::Value)| {
            std::fs::write(entry.join("c0.f64"), [0u8; 80]).unwrap();
            let at = entry.join("manifest.json");
            let mut m: serde_json::Value = serde_json::from_slice(&std::fs::read(&at).unwrap()).unwrap();
            changes(&mut m);
            std::fs::write(at, serde_json::to_vec(&m).unwrap()).unwrap();
        };
        older(|_| {});
        assert_eq!(last(), 0.0, "used as it is");
        older(|m| assert!(m.as_object_mut().unwrap().remove("outside").is_some()));
        assert_eq!(last(), 9.0);
        older(|m| m["version"] = 1.into());
        assert_eq!(last(), 9.0);
        assert_eq!(std::fs::read_dir(cache.join("hdf5")).unwrap().count(), 1);
    }

    /// Groups that link to each other twice each can be reached in 2^40 ways: the walk stops and says so.
    #[test]
    fn a_file_of_endless_links_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("maze.h5");
        {
            let f = hdf5::File::create(&path).unwrap();
            for k in 0..=40 {
                f.create_group(&format!("g{k}")).unwrap();
            }
            for k in 0..40 {
                for l in ["a", "b"] {
                    f.link_hard(&format!("/g{}", k + 1), &format!("/g{k}/{l}")).unwrap();
                }
            }
        }
        let e = inspect_file(&path).unwrap_err().to_string();
        assert!(e.contains("maze.h5: HDF5: it has more than a million links between its groups"), "{e}");
    }

    /// MAT v7.3 is HDF5 under MATLAB's header: a struct's fields are `data.field`, vectors are (1, n), an n×k matrix
    /// is (k, n); `#refs#` and text are left out.
    #[test]
    fn a_mat73_file_reads_matlabs_names_and_layout() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("log.mat");
        {
            let f = hdf5::File::with_options().with_fcpl(|p| p.userblock(512)).create(&path).unwrap();
            let g = f.create_group("data").unwrap();
            let t = ndarray::Array2::from_shape_fn((1, 50), |(_, i)| i as f64 * 0.1);
            g.new_dataset_builder().with_data(&t).create("t").unwrap();
            let m = ndarray::Array2::from_shape_fn((2, 50), |(j, i)| (j * 1000 + i) as f64);
            g.new_dataset_builder().with_data(&m).create("acc").unwrap();
            f.create_group("#refs#").unwrap();
        }
        let mut bytes = std::fs::read(&path).unwrap();
        let mut head = b"MATLAB 7.3 MAT-file, Platform: test".to_vec();
        head.resize(128, b' ');
        bytes[..128].copy_from_slice(&head);
        std::fs::write(&path, &bytes).unwrap();
        assert!(arrays::looks_like_mat73(&bytes) && arrays::looks_like_hdf5(&bytes));
        let rec = open_hdf5(&path, &tmp.path().join("cache"), true, None).unwrap();
        let names: Vec<_> = rec.info().channels.iter().map(|c| c.name.clone()).collect();
        assert_eq!(names, ["data.t", "data.acc_1", "data.acc_2"]);
        let h = Held::default();
        assert_eq!((rec.time_at(20), rec.value_at(2, 20, &h)), (2_000_000_000, 1020.0));
        assert_eq!(rec.info().format, "MAT");
    }

    /// Nanoseconds since 1970 (what `tlmbench convert --to hdf5` writes as `time_ns`) keep every digit.
    #[test]
    fn an_integer_time_in_nanoseconds_is_exact() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("abs.h5");
        {
            let f = hdf5::File::create(&path).unwrap();
            let t: Vec<i64> = (0..3).map(|i| 1_700_000_000_123_456_789 + i).collect();
            f.new_dataset_builder().with_data(&t).create("time_ns").unwrap();
            f.new_dataset_builder().with_data(&[1.0f64, 2.0, 3.0]).create("v").unwrap();
        }
        let rec = open_hdf5(&path, &tmp.path().join("cache"), false, None).unwrap();
        assert_eq!((rec.time_at(0), rec.time_at(2)), (1_700_000_000_123_456_789, 1_700_000_000_123_456_791));
    }

    #[test]
    fn a_mat5_file_opens_through_the_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("old.mat");
        let t: Vec<f64> = (0..10).map(f64::from).collect();
        let v: Vec<f64> = (0..10).map(|i| f64::from(i) * 2.0).collect();
        std::fs::write(&path, arrays::tests::mat5(&[("time_ms", 10, 1, &t), ("volts", 10, 1, &v)], true)).unwrap();
        let rec = open_mat5(&path, &tmp.path().join("cache"), None).unwrap();
        assert_eq!(rec.info().samples, 10);
        assert_eq!(rec.time_at(4), 4_000_000);
        assert_eq!(rec.value_at(1, 4, &Held::default()), 8.0);
    }

    /// The import step (owner, Dec 6): a file with no time-named array takes the one a profile names, in its unit;
    /// arrays are renamed, given units, skipped; the time can be only the timeline; or a rate is assumed. The
    /// inspection lists every array with its length, keyed by their names.
    #[test]
    fn an_import_profile_picks_the_time_renames_and_skips_arrays() {
        use crate::profile::*;
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("bench.mat");
        let clock: Vec<f64> = (0..10).map(|i| f64::from(i) * 5.0).collect();
        let a: Vec<f64> = (0..10).map(f64::from).collect();
        let b: Vec<f64> = (0..10).map(|i| f64::from(i) * 2.0).collect();
        let vars = [
            ("clock", 10, 1, &clock[..]),
            ("a", 10, 1, &a[..]),
            ("b", 10, 1, &b[..]),
            ("c", 10, 1, &a[..]),
            ("k", 1, 1, &[3.0][..]),
        ];
        std::fs::write(&path, arrays::tests::mat5(&vars, true)).unwrap();

        let i = inspect_file(&path).unwrap();
        let cols: Vec<_> = i.columns.iter().map(|c| (c.source.as_str(), c.kind, c.len)).collect();
        assert_eq!(cols[0], ("clock", "number", Some(10)));
        assert_eq!(cols[4], ("k", "number", Some(1)));
        assert_eq!((i.time, i.rows, i.format, i.preview[2][2].as_str()), (None, 10, Some("MAT"), "4"));
        let names: Vec<String> = i.columns.iter().map(|c| c.source.clone()).collect();
        assert_eq!(i.header_key, header_key(&names));

        let cache = tmp.path().join("cache");
        let col = |s: &str, name: Option<&str>, unit: Option<&str>, kind: Option<ColumnKind>| ColumnChoice {
            source: s.into(),
            name: name.map(Into::into),
            unit: unit.map(Into::into),
            kind,
            category: None,
        };
        let p = ImportProfile {
            time: TimeChoice::Column { name: "clock".into(), unit: Some("ms".into()) },
            columns: vec![col("b", Some("speed"), Some("m/s"), None), col("c", None, None, Some(ColumnKind::Skip))],
            time_only: true,
            ..Default::default()
        };
        let rec = open_mat5(&path, &cache, Some(&p)).unwrap();
        let info = rec.info();
        let names: Vec<_> = info.channels.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["a", "speed"]);
        assert_eq!(info.channels[1].unit.as_deref(), Some("m/s"));
        assert_eq!(rec.time_at(4), 20_000_000);

        let assume = ImportProfile { rate: RateChoice::Assume { hz: 100.0 }, ..Default::default() };
        let rec = open_mat5(&path, &cache, Some(&assume)).unwrap();
        assert_eq!((rec.time_at(3), rec.info().channels.len()), (30_000_000, 4));
        // without a profile the samples are numbered, from its own cache entry
        let plain = open_mat5(&path, &cache, None).unwrap();
        assert_eq!(plain.info().channels[0].name, "clock");
    }

    // ---- files that open through the cache, don't open, or are listed for the import dialog ----

    fn is_not_found(e: &crate::error::Error) -> bool {
        matches!(e, crate::error::Error::Io { source, .. } if source.kind() == std::io::ErrorKind::NotFound)
    }

    fn text_attr_of(ds: &hdf5::Dataset, name: &str, value: &str, how: &str) {
        use hdf5::types::{FixedAscii, FixedUnicode, VarLenAscii, VarLenUnicode};
        match how {
            "varlen-unicode" => {
                let v: VarLenUnicode = value.parse().unwrap();
                ds.new_attr::<VarLenUnicode>().create(name).unwrap().write_scalar(&v).unwrap();
            }
            "varlen-ascii" => {
                let v = VarLenAscii::from_ascii(value).unwrap();
                ds.new_attr::<VarLenAscii>().create(name).unwrap().write_scalar(&v).unwrap();
            }
            "fixed-ascii" => {
                let v: FixedAscii<16> = FixedAscii::from_ascii(value).unwrap();
                ds.new_attr::<FixedAscii<16>>().create(name).unwrap().write_scalar(&v).unwrap();
            }
            "fixed-unicode" => {
                let v: FixedUnicode<16> = value.parse().unwrap();
                ds.new_attr::<FixedUnicode<16>>().create(name).unwrap().write_scalar(&v).unwrap();
            }
            _ => unreachable!(),
        }
    }

    #[test]
    fn a_file_that_is_missing_or_not_what_it_seems_is_refused_with_its_own_message() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = tmp.path().join("cache");
        let missing = tmp.path().join("missing.h5");
        assert!(is_not_found(&open_hdf5(&missing, &cache, false, None).unwrap_err()));
        assert!(is_not_found(&open_mat5(&missing, &cache, None).unwrap_err()));
        assert!(is_not_found(&inspect_file(&missing).unwrap_err()));

        // neither format, and an empty file
        let text = tmp.path().join("notes.txt");
        std::fs::write(&text, "just some words").unwrap();
        assert!(inspect_file(&text).unwrap_err().to_string().ends_with("not an HDF5 or MAT file"));
        std::fs::write(&text, "").unwrap();
        assert!(inspect_file(&text).unwrap_err().to_string().ends_with("not an HDF5 or MAT file"));

        // the HDF5 signature without a file behind it
        let fake = tmp.path().join("fake.h5");
        std::fs::write(&fake, b"\x89HDF\r\n\x1a\nnothing else").unwrap();
        let e = open_hdf5(&fake, &cache, false, None).unwrap_err().to_string();
        assert!(e.contains("fake.h5") && e.contains(": HDF5: "), "{e}");
        let e = inspect_file(&fake).unwrap_err().to_string();
        assert!(e.contains(": HDF5: "), "{e}");
        // the same under MATLAB's header: a MAT v7.3 file that is not HDF5 behind it
        let fake = tmp.path().join("fake.mat");
        let mut bytes = b"MATLAB 7.3 MAT-file".to_vec();
        bytes.resize(512, b' ');
        bytes.extend(b"\x89HDF\r\n\x1a\ngarbage garbage");
        std::fs::write(&fake, &bytes).unwrap();
        assert!(open_hdf5(&fake, &cache, true, None).unwrap_err().to_string().contains(": MAT: "));

        // a MAT v5 file cut inside its first variable
        let t: Vec<f64> = (0..10).map(f64::from).collect();
        let whole = arrays::tests::mat5(&[("time", 10, 1, &t)], false);
        let cut = tmp.path().join("cut.mat");
        std::fs::write(&cut, &whole[..140]).unwrap();
        assert!(open_mat5(&cut, &cache, None).unwrap_err().to_string().ends_with("MAT: the file is cut short"));
        assert!(inspect_file(&cut).unwrap_err().to_string().ends_with("MAT: the file is cut short"));
    }

    #[test]
    fn a_file_opened_again_is_read_from_the_cache_not_decoded_again() {
        let tmp = tempfile::tempdir().unwrap();
        let cache = tmp.path().join("cache");
        let t: Vec<f64> = (0..10).map(f64::from).collect();
        let mat = tmp.path().join("a.mat");
        std::fs::write(&mat, arrays::tests::mat5(&[("time", 10, 1, &t)], false)).unwrap();
        let h5 = tmp.path().join("a.h5");
        {
            let f = hdf5::File::create(&h5).unwrap();
            f.new_dataset_builder().with_data(&t).create("time").unwrap();
        }
        let entries = |d: &str| std::fs::read_dir(cache.join(d)).unwrap().count();
        let first = open_mat5(&mat, &cache, None).unwrap();
        assert_eq!(entries("mat"), 1);
        let again = open_mat5(&mat, &cache, None).unwrap();
        assert_eq!((entries("mat"), first.info().samples, again.time_at(9)), (1, 10, 9_000_000_000));
        let first = open_hdf5(&h5, &cache, false, None).unwrap();
        assert_eq!(entries("hdf5"), 1);
        let again = open_hdf5(&h5, &cache, false, None).unwrap();
        assert_eq!((entries("hdf5"), first.info().samples, again.time_at(9)), (1, 10, 9_000_000_000));
    }

    /// What an HDF5 file's import dialog shows: arrays of every shape read for their first values (a vector, a row, a
    /// column, a matrix, an array of one long axis), with their units however they were written, and what is left out.
    #[test]
    fn an_hdf5_files_inspection_lists_every_shape_with_its_first_values_and_what_is_left_out() {
        use hdf5::types::VarLenUnicode;
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("shapes.h5");
        let ramp = |n: usize, k: f64| -> Vec<f64> { (0..n).map(|i| i as f64 * k).collect() };
        {
            let f = hdf5::File::create(&path).unwrap();
            let ds = f.new_dataset_builder().with_data(&ramp(20, 1.0)).create("time").unwrap();
            text_attr_of(&ds, "unit", "s", "varlen-unicode");
            let ds = f.new_dataset_builder().with_data(&ramp(20, 2.0)).create("ascii_unit").unwrap();
            text_attr_of(&ds, "units", "mV", "varlen-ascii");
            let ds = f.new_dataset_builder().with_data(&ramp(20, 3.0)).create("fixed_unit").unwrap();
            text_attr_of(&ds, "unit", "Pa", "fixed-ascii");
            let ds = f.new_dataset_builder().with_data(&ramp(20, 4.0)).create("fixed_utf8_unit").unwrap();
            text_attr_of(&ds, "unit", "°C", "fixed-unicode");
            let ds = f.new_dataset_builder().with_data(&ramp(20, 5.0)).create("blank_unit").unwrap();
            text_attr_of(&ds, "unit", "   ", "varlen-unicode");
            f.new_dataset_builder()
                .with_data(&ndarray::Array2::from_shape_fn((1, 20), |(_, i)| i as f64 * 6.0))
                .create("row")
                .unwrap();
            f.new_dataset_builder()
                .with_data(&ndarray::Array2::from_shape_fn((20, 1), |(i, _)| i as f64 * 7.0))
                .create("column")
                .unwrap();
            f.new_dataset_builder()
                .with_data(&ndarray::Array3::from_shape_fn((1, 1, 20), |(_, _, i)| i as f64 * 8.0))
                .create("deep")
                .unwrap();
            f.new_dataset_builder()
                .with_data(&ndarray::Array2::from_shape_fn((20, 2), |(i, j)| (i * 10 + j) as f64))
                .create("pair")
                .unwrap();
            f.new_dataset_builder().with_data(&ndarray::Array2::<f64>::zeros((3, 50))).create("wide").unwrap();
            f.new_dataset_builder().with_data(&ndarray::Array2::<f64>::zeros((100, 65))).create("toomany").unwrap();
            let name: VarLenUnicode = "sensor 7".parse().unwrap();
            f.new_dataset_builder().with_data(&[name]).create("label").unwrap();
            f.link_soft("/nowhere", "dangling").unwrap();
            f.commit_datatype("a_type", &hdf5::Datatype::from_type::<i32>().unwrap()).unwrap();
        }
        let i = inspect_file(&path).unwrap();
        let mut cols: Vec<_> = i.columns.iter().map(|c| (c.source.as_str(), c.unit.as_deref(), c.len)).collect();
        cols.sort(); // the file's own order is the library's
        assert_eq!(
            cols,
            [
                ("ascii_unit", Some("mV"), Some(20)),
                ("blank_unit", None, Some(20)),
                ("column", None, Some(20)),
                ("deep", None, Some(20)),
                ("fixed_unit", Some("Pa"), Some(20)),
                ("fixed_utf8_unit", Some("°C"), Some(20)),
                ("pair_1", None, Some(20)),
                ("pair_2", None, Some(20)),
                ("row", None, Some(20)),
                ("time", Some("s"), Some(20)),
            ]
        );
        assert_eq!(
            (i.time.map(|t| i.columns[t].source.as_str()), i.rows, i.format, i.time_unit),
            (Some("time"), 20, Some("HDF5"), Some("s"))
        );
        // the first values of each, whichever way it is laid out (8 of them)
        let first = |name: &str| -> Vec<String> {
            let c = i.columns.iter().position(|c| c.source == name).unwrap();
            i.preview.iter().map(|r| r[c].clone()).collect()
        };
        assert_eq!(first("time"), ["0", "1", "2", "3", "4", "5", "6", "7"]);
        assert_eq!(first("row")[..3], ["0", "6", "12"]);
        assert_eq!(first("column")[..3], ["0", "7", "14"]);
        assert_eq!(first("deep")[..3], ["0", "8", "16"]);
        assert_eq!(first("pair_2")[..3], ["1", "11", "21"]);
        assert_eq!(first("pair_1")[..3], ["0", "10", "20"]);
        assert_eq!(i.preview.len(), 8);
        assert_eq!(i.rate_hz, Some(1.0));

        // and opened: what is left out is listed, and the named type and the dangling link are not arrays at all
        let rec = open_hdf5(&path, &tmp.path().join("cache"), false, None).unwrap();
        let skipped = &rec.info().skipped;
        for expect in ["label (not numbers)", "wide (a 3×50 matrix)", "toomany (a 100×65 matrix)"] {
            assert!(skipped.iter().any(|s| s == expect), "{expect} in {skipped:?}");
        }
        assert!(!skipped.iter().any(|s| s.contains("dangling") || s.contains("a_type")), "{skipped:?}");
        assert_eq!(rec.info().channels.iter().find(|c| c.name == "blank_unit").unwrap().unit, None);
    }

    /// MATLAB's own, as opened: text, cells, function handles and empty arrays are left out (the empty ones silently), nested
    /// structs are `a.b.c`, and a matrix that is too wide or has no more rows than columns is listed as it is stored.
    #[test]
    fn a_mat73_file_opens_naming_matlabs_arrays_and_listing_what_it_leaves_out() {
        use hdf5::types::VarLenAscii;
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("log.mat");
        {
            let f = hdf5::File::with_options().with_fcpl(|p| p.userblock(512)).create(&path).unwrap();
            let class = |ds: &hdf5::Dataset, c: &str| {
                let v = VarLenAscii::from_ascii(c).unwrap();
                ds.new_attr::<VarLenAscii>().create("MATLAB_class").unwrap().write_scalar(&v).unwrap();
            };
            let g = f.create_group("data").unwrap();
            let t = ndarray::Array2::from_shape_fn((1, 30), |(_, i)| i as f64 * 0.5);
            g.new_dataset_builder().with_data(&t).create("t").unwrap();
            let m = ndarray::Array2::from_shape_fn((2, 30), |(j, i)| (j * 100 + i) as f64);
            g.new_dataset_builder().with_data(&m).create("acc").unwrap();
            let deep = g.create_group("deep").unwrap();
            deep.new_dataset_builder().with_data(&t).create("x").unwrap();
            for (name, c) in [("word", "char"), ("cell", "cell"), ("fn", "function_handle"), ("str", "string")] {
                let ds = f.new_dataset_builder().with_data(&[1u16, 2, 3]).create(name).unwrap();
                class(&ds, c);
            }
            let ds = f.new_dataset_builder().with_data(&[0u64, 0]).create("nothing").unwrap();
            ds.new_attr::<u8>().create("MATLAB_empty").unwrap().write_scalar(&1u8).unwrap();
            f.new_dataset_builder().with_data(&ndarray::Array2::<f64>::zeros((70, 100))).create("big").unwrap();
            f.new_dataset_builder().with_data(&ndarray::Array2::<f64>::zeros((30, 30))).create("square").unwrap();
            f.create_group("#refs#").unwrap();
        }
        let mut bytes = std::fs::read(&path).unwrap();
        let mut head = b"MATLAB 7.3 MAT-file, Platform: test".to_vec();
        head.resize(128, b' ');
        bytes[..128].copy_from_slice(&head);
        std::fs::write(&path, &bytes).unwrap();

        let rec = open_hdf5(&path, &tmp.path().join("cache"), true, None).unwrap();
        let skipped = &rec.info().skipped;
        for expect in [
            "word (char)",
            "cell (cell)",
            "fn (function_handle)",
            "str (string)",
            "big (a 70×100 matrix)",
            "square (a 30×30 matrix)",
        ] {
            assert!(skipped.iter().any(|s| s == expect), "{expect} in {skipped:?}");
        }
        assert!(!skipped.iter().any(|s| s.contains("nothing") || s.contains("refs")), "{skipped:?}");
    }

    /// A profile's rate to resample to makes a regular grid from the time (interpolating), and with no time to resample
    /// from the file is refused with a message that says why.
    #[test]
    fn an_import_profile_resamples_an_arrays_file_or_refuses_without_a_time() {
        use crate::profile::{ImportProfile, RateChoice};
        let tmp = tempfile::tempdir().unwrap();
        let cache = tmp.path().join("cache");
        let t: Vec<f64> = (0..10).map(|i| f64::from(i) * 10.0).collect();
        let v: Vec<f64> = (0..10).map(|i| f64::from(i) * 2.0).collect();
        let path = tmp.path().join("r.mat");
        std::fs::write(&path, arrays::tests::mat5(&[("time_ms", 10, 1, &t), ("v", 10, 1, &v)], false)).unwrap();
        let p = ImportProfile { rate: RateChoice::Resample { hz: 200.0 }, ..Default::default() };
        let rec = open_mat5(&path, &cache, Some(&p)).unwrap();
        // 0 to 90 ms at 5 ms: 19 samples, the odd ones between two recorded
        assert_eq!(rec.info().samples, 19);
        let h = Held::default();
        assert_eq!((rec.time_at(1), rec.value_at(1, 1, &h), rec.value_at(1, 18, &h)), (5_000_000, 1.0, 18.0));

        let no_time = tmp.path().join("n.mat");
        std::fs::write(&no_time, arrays::tests::mat5(&[("a", 10, 1, &v), ("b", 10, 1, &t)], false)).unwrap();
        let e = open_mat5(&no_time, &cache, Some(&p)).unwrap_err().to_string();
        assert!(e.ends_with("can't resample: the file has no time column"), "{e}");
    }

    /// BUG (found by this test): `inspect_file` reads only the first 136 bytes, but a MAT v7.3 file (and any HDF5 file
    /// with a user block) has its HDF5 signature at byte 512, so the import dialog says "not an HDF5 or MAT file" for
    /// every v7.3 file that `open_hdf5` opens fine.
    #[test]
    fn a_mat73_files_inspection_lists_its_arrays_and_a_broken_one_is_a_mat_error() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("log.mat");
        {
            let f = hdf5::File::with_options().with_fcpl(|p| p.userblock(512)).create(&path).unwrap();
            let t = ndarray::Array2::from_shape_fn((1, 30), |(_, i)| i as f64 * 0.5);
            let g = f.create_group("data").unwrap();
            g.new_dataset_builder().with_data(&t).create("t").unwrap();
            let m = ndarray::Array2::from_shape_fn((2, 30), |(j, i)| (j * 100 + i) as f64);
            g.new_dataset_builder().with_data(&m).create("acc").unwrap();
        }
        let mut bytes = std::fs::read(&path).unwrap();
        let mut head = b"MATLAB 7.3 MAT-file, Platform: test".to_vec();
        head.resize(128, b' ');
        bytes[..128].copy_from_slice(&head);
        std::fs::write(&path, &bytes).unwrap();
        let i = inspect_file(&path).unwrap();
        let mut cols: Vec<_> = i.columns.iter().map(|c| c.source.as_str()).collect();
        cols.sort();
        assert_eq!(cols, ["data.acc_1", "data.acc_2", "data.t"]);
        assert_eq!((i.format, i.rows), (Some("MAT"), 30));
        let c2 = i.columns.iter().position(|c| c.source == "data.acc_2").unwrap();
        assert_eq!(i.preview[1][c2], "101", "a matrix's row j is its column j");

        let fake = tmp.path().join("fake.mat");
        let mut bytes = b"MATLAB 7.3 MAT-file".to_vec();
        bytes.resize(512, b' ');
        bytes.extend(b"\x89HDF\r\n\x1a\ngarbage garbage");
        std::fs::write(&fake, &bytes).unwrap();
        assert!(inspect_file(&fake).unwrap_err().to_string().contains(": MAT: "));
    }
}
