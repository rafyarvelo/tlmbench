//! HDF5 and MATLAB files (MAT v5/v7, and v7.3, which is HDF5), decoded once into the columnar cache (see
//! [`crate::cache`]) and read through maps after that. Which arrays become channels, and the time, follow
//! [`crate::arrays`].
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

/// Opens an HDF5 file, or a MAT v7.3 one, through the cache under `root`, with an import profile's choices (keyed by
/// the names of its arrays; see [`inspect_file`]).
pub fn open_hdf5(path: &Path, root: &Path, mat: bool, profile: Option<&ImportProfile>) -> Result<CachedRecording> {
    let source = Source::open(path)?;
    let dir = root.join("hdf5").join(cache::profiled_key(source.fingerprint()?, profile));
    let manifest = match cache::read_manifest(&dir) {
        Some(m) => m,
        None => cache::build_entry(&dir, |tmp| build_hdf5(&source, tmp, mat, profile))?,
    };
    cache::load(path, &dir, manifest, if mat { "MAT" } else { "HDF5" })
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
    use std::io::Read;
    const SHOWN: usize = 8;
    let mut head = [0u8; 136];
    let n = File::open(path).and_then(|mut f| f.read(&mut head)).map_err(io_err(path))?;
    let head = &head[..n];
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
    let bad = |e: &dyn std::fmt::Display| format_err(path, format!("{}: {e}", if mat { "MAT" } else { "HDF5" }));
    let file = hdf5::File::open(path).map_err(|e| bad(&e))?;
    let (mut found, mut skipped) = (Vec::new(), Vec::new());
    walk(&file, "", mat, &mut found, &mut skipped);
    let first: Vec<Vec<f64>> = found
        .iter()
        .map(|(a, loc)| {
            let m = a.len.min(SHOWN);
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
    let list: Vec<Array> = found.into_iter().map(|f| f.0).collect();
    Ok(arrays::inspect(&list, &first, if mat { "MAT" } else { "HDF5" }))
}

/// Where an array's values are: a dataset, and for a matrix the column (or, MATLAB's being column-major, the row).
struct Loc {
    path: String,
    col: Option<(usize, usize)>,
    /// MATLAB's layout: an n×k matrix is (k, n) in HDF5, column `j` its row `j`.
    rows: bool,
}

fn build_hdf5(source: &Source, tmp: &Path, mat: bool, profile: Option<&ImportProfile>) -> Result<Manifest> {
    let path = source.path.as_path();
    let bad = |e: &dyn std::fmt::Display| format_err(path, format!("{}: {e}", if mat { "MAT" } else { "HDF5" }));
    let file = hdf5::File::open(path).map_err(|e| bad(&e))?;
    let (mut found, mut skipped) = (Vec::new(), Vec::new());
    walk(&file, "", mat, &mut found, &mut skipped);
    let list: Vec<Array> = found.iter().map(|f| f.0.clone()).collect();
    write(
        source,
        tmp,
        &list,
        skipped,
        profile,
        |i| {
            let loc = &found[i].1;
            let ds = file.dataset(&loc.path).map_err(|e| bad(&e))?;
            let all: Vec<f64> = ds.read_raw::<f64>().map_err(|e| bad(&e))?;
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
            let loc = &found[i].1;
            let ds = file.dataset(&loc.path).map_err(|e| bad(&e))?;
            let int = matches!(ds.dtype().and_then(|t| t.to_descriptor()), Ok(T::Integer(_) | T::Unsigned(_)));
            if !int || loc.col.is_some() {
                return Ok(None);
            }
            ds.read_raw::<i64>().map(Some).map_err(|e| bad(&e))
        },
    )
}

/// Every numeric dataset under `g`, in order, with what can't be read listed with why.
fn walk(g: &hdf5::Group, prefix: &str, mat: bool, out: &mut Vec<(Array, Loc)>, skipped: &mut Vec<String>) {
    let sep = if mat { "." } else { "/" };
    let Ok(names) = g.member_names() else { return };
    for n in names {
        // MATLAB's own: the targets of cell references, its subsystem data
        if mat && n.starts_with('#') {
            continue;
        }
        let shown = if prefix.is_empty() { n.clone() } else { format!("{prefix}{sep}{n}") };
        let at = if g.name() == "/" { format!("/{n}") } else { format!("{}/{n}", g.name()) };
        if let Ok(sub) = g.group(&n) {
            walk(&sub, &shown, mat, out, skipped);
            continue;
        }
        let Ok(ds) = g.dataset(&n) else { continue };
        let class = text_attr(&ds, "MATLAB_class");
        if ds.attr("MATLAB_empty").is_ok() {
            continue;
        }
        if mat && matches!(class.as_deref(), Some("char" | "cell" | "function_handle" | "string")) {
            skipped.push(format!("{shown} ({})", class.unwrap_or_default()));
            continue;
        }
        use hdf5::types::TypeDescriptor as T;
        let numeric =
            matches!(ds.dtype().and_then(|t| t.to_descriptor()), Ok(T::Integer(_) | T::Unsigned(_) | T::Float(_)));
        if !numeric {
            skipped.push(format!("{shown} (not numbers)"));
            continue;
        }
        let unit = text_attr(&ds, "unit").or_else(|| text_attr(&ds, "units"));
        let (name, unit) = arrays::name_and_unit(&shown, unit);
        let shape = ds.shape();
        let vector = shape.iter().filter(|&&d| d > 1).count() <= 1;
        if vector {
            let len = shape.iter().product();
            out.push((Array { name, unit, len }, Loc { path: at, col: None, rows: mat }));
            continue;
        }
        // a matrix: samples along MATLAB's rows (HDF5's last axis for MAT, its first otherwise)
        let (n, k) = match (shape.as_slice(), mat) {
            ([k, n], true) | ([n, k], false) => (*n, *k),
            _ => {
                skipped.push(format!("{shown} ({} dimensions)", shape.len()));
                continue;
            }
        };
        if k > MAX_COLUMNS || n <= k {
            skipped.push(format!("{shown} (a {}×{} matrix)", shape[0], shape[1]));
            continue;
        }
        for j in 0..k {
            out.push((
                Array { name: format!("{name}_{}", j + 1), unit: unit.clone(), len: n },
                Loc { path: at.clone(), col: Some((j, k)), rows: mat },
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
    };
    match pick.resample {
        Some(hz) => cache::resample(manifest, hz, tmp, &source.path),
        None => Ok(manifest),
    }
}

#[cfg(test)]
mod tests {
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
}
