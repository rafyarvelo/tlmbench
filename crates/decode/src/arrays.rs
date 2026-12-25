//! Files of named numeric arrays (HDF5, MATLAB's MAT): which arrays make the recording, which is its time, and the
//! MAT v5/v7 reader. Pure Rust (flate2 only), so the browser's build includes this file as source and reads a MAT
//! file in the page as the app does.
//!
//! The arrays of the most common length make the recording, one channel each (a MATLAB `n×k` matrix gives `k`, named
//! `name_1`…). The time is the first of them named like a time (the CSV rule: `time`, `t`, `timestamp`, `time_ms`…,
//! unit from the name or a `unit` attribute; seconds by default), and it stays a channel too, as a CSV's time column
//! does. Without one the samples are numbered. Arrays of another length, text, cells and complex numbers are left out
//! and listed.

use std::collections::BTreeMap;

/// One array a file holds, as found: a vector (or one column of a matrix) of `len` values.
#[derive(Clone, Debug, PartialEq)]
pub struct Array {
    pub name: String,
    pub unit: Option<String>,
    pub len: usize,
}

/// What a file's arrays make: the arrays that are channels (indices into the list, in file order), the time among
/// them with its unit in nanoseconds, and what was left out.
#[derive(Clone, Debug, PartialEq)]
pub struct Pick {
    pub len: usize,
    pub channels: Vec<usize>,
    pub time: Option<(usize, i64)>,
    pub skipped: Vec<String>,
    /// No time: sample `i` is at `i / hz` (an import profile's assumed rate).
    pub rate: Option<f64>,
    /// An import profile's rate to resample to, from the time.
    pub resample: Option<f64>,
}

/// The arrays of the most common length (ties: the length with a time, then the first found) are the recording.
pub fn pick(arrays: &[Array]) -> Pick {
    let time_of = |a: &Array| crate::csv::time_unit(a.name.rsplit(['.', '/']).next().unwrap_or(""), a.unit.as_deref());
    let mut counts: BTreeMap<usize, (usize, bool, usize)> = BTreeMap::new();
    for (i, a) in arrays.iter().enumerate().filter(|(_, a)| a.len > 0) {
        let e = counts.entry(a.len).or_insert((0, false, i));
        e.0 += 1;
        e.1 |= time_of(a).is_some();
    }
    let len = counts
        .iter()
        .max_by(|a, b| (a.1.0, a.1.1, std::cmp::Reverse(a.1.2)).cmp(&(b.1.0, b.1.1, std::cmp::Reverse(b.1.2))))
        .map_or(0, |(l, _)| *l);
    let channels: Vec<usize> = (0..arrays.len()).filter(|&i| arrays[i].len == len && len > 0).collect();
    let time = channels.iter().find_map(|&i| time_of(&arrays[i]).map(|u| (i, u)));
    let skipped = arrays
        .iter()
        .filter(|a| a.len != len || len == 0)
        .map(|a| format!("{} ({}, not {len})", a.name, values(a.len)))
        .collect();
    Pick { len, channels, time, skipped, rate: None, resample: None }
}

/// [`pick`] with the choices of an import profile (the import step, owner Dec 6): a time array by name (its length is
/// then the recording's, and its unit the profile's, else its own, else seconds), no time, an assumed rate, skipped
/// arrays, and the time kept only as the timeline. A rate to resample to is the caller's (see `Pick::resample`).
pub fn pick_with(arrays: &[Array], profile: Option<&crate::profile::ImportProfile>) -> Pick {
    use crate::profile::{ColumnKind, RateChoice, TimeChoice};
    let Some(p) = profile else { return pick(arrays) };
    let mut out = pick(arrays);
    if let TimeChoice::Column { name, unit } = &p.time
        && let Some(i) = arrays.iter().position(|a| &a.name == name && a.len > 0)
    {
        let a = &arrays[i];
        let unit_ns = unit
            .as_deref()
            .and_then(|u| crate::csv::time_unit_of(&u.to_ascii_lowercase()))
            .or_else(|| a.unit.as_deref().and_then(|u| crate::csv::time_unit_of(&u.to_ascii_lowercase())))
            .or_else(|| crate::csv::time_unit(a.name.rsplit(['.', '/']).next().unwrap_or(""), None))
            .unwrap_or(1_000_000_000);
        out.len = a.len;
        out.channels = (0..arrays.len()).filter(|&j| arrays[j].len == a.len).collect();
        out.time = Some((i, unit_ns));
        out.skipped = arrays
            .iter()
            .filter(|b| b.len != a.len)
            .map(|b| format!("{} ({}, not {})", b.name, values(b.len), a.len))
            .collect();
    }
    match p.rate {
        RateChoice::Assume { hz } => (out.time, out.rate) = (None, Some(hz)),
        RateChoice::Samples => out.time = None,
        RateChoice::Resample { hz } => out.resample = Some(hz),
        RateChoice::AsRecorded => {}
    }
    if p.time == TimeChoice::None {
        out.time = None;
    }
    let time = out.time.map(|t| t.0);
    out.channels.retain(|&i| {
        let skip = p.column(&arrays[i].name).is_some_and(|c| c.kind == Some(ColumnKind::Skip));
        !skip && !(p.time_only && time == Some(i))
    });
    out
}

/// What the import dialog shows of a file of arrays: each array as a column (with its length), the detected time,
/// the first values (`head`: up to 8 of each array, in the list's order) and the recorded rate from them.
pub fn inspect(arrays: &[Array], head: &[Vec<f64>], format: &'static str) -> crate::csv::Inspection {
    let pick = pick(arrays);
    let names: Vec<String> = arrays.iter().map(|a| a.name.clone()).collect();
    let rows = head.iter().map(Vec::len).max().unwrap_or(0);
    let preview =
        (0..rows).map(|r| head.iter().map(|v| v.get(r).map_or(String::new(), |x| format!("{x}"))).collect()).collect();
    let rate_hz = pick.time.and_then(|(i, unit_ns)| {
        let t = times(head.get(i)?, unit_ns);
        let mut steps: Vec<i64> = t.windows(2).map(|w| w[1].saturating_sub(w[0])).filter(|&d| d > 0).collect();
        steps.sort_unstable();
        steps.get(steps.len() / 2).map(|&d| 1e9 / d as f64)
    });
    crate::csv::Inspection {
        header_key: crate::profile::header_key(&names),
        delimiter: ',',
        columns: arrays
            .iter()
            .enumerate()
            .map(|(i, a)| crate::csv::InspectedColumn {
                source: a.name.clone(),
                name: a.name.clone(),
                unit: a.unit.clone(),
                kind: if pick.time.is_some_and(|t| t.0 == i) { "time" } else { "number" },
                texts: None,
                len: Some(a.len),
            })
            .collect(),
        time: pick.time.map(|t| t.0),
        time_unit: pick.time.map(|t| match t.1 {
            1_000_000_000 => "s",
            1_000_000 => "ms",
            1_000 => "us",
            _ => "ns",
        }),
        preview,
        rows: pick.len,
        rows_exact: true,
        rate_hz,
        format: Some(format),
    }
}

/// The note that says which arrays were left out (the first few, then how many more), shown when the file opens.
pub fn left_out_note(skipped: &[String]) -> Option<String> {
    const SHOWN: usize = 4;
    let (first, more) = skipped.split_at(skipped.len().min(SHOWN));
    let more = if more.is_empty() { String::new() } else { format!(" and {} more", more.len()) };
    (!skipped.is_empty()).then(|| format!("left out: {}{more}", first.join(", ")))
}

/// A time array's values in nanoseconds; a value that isn't a number holds the one before (the first: 0).
pub fn times(v: &[f64], unit_ns: i64) -> Vec<i64> {
    let mut last = 0i64;
    v.iter()
        .map(|&x| {
            if x.is_finite() {
                last = (x * unit_ns as f64).round() as i64;
            }
            last
        })
        .collect()
}

/// A name and unit from an array's name: `Speed [m/s]` reads as `Speed` in m/s, as a CSV header does.
pub fn name_and_unit(raw: &str, unit: Option<String>) -> (String, Option<String>) {
    let (n, u) = crate::csv::split_unit(raw);
    (n.to_owned(), unit.filter(|u| !u.trim().is_empty()).or(u))
}

// ---------------------------------------------------------------------------------------------------------------
// MAT v5/v7 (Level 5): a 128-byte header, then data elements, each variable a matrix, compressed (v7) or not

/// A variable of a MAT file: real values, column-major, `rows × cols`.
#[derive(Clone, Debug, PartialEq)]
pub struct Var {
    pub name: String,
    pub rows: usize,
    pub cols: usize,
    pub values: Vec<f64>,
}

/// Whether `head` (the file's first bytes) starts like a MAT v5/v7 file.
pub fn looks_like_mat5(head: &[u8]) -> bool {
    head.len() >= 128 && head.starts_with(b"MATLAB 5.0 MAT-file") && matches!(&head[126..128], b"IM" | b"MI")
}

/// Whether `head` starts like a MAT v7.3 file (HDF5 after a 512-byte header).
pub fn looks_like_mat73(head: &[u8]) -> bool {
    head.starts_with(b"MATLAB 7.3 MAT-file")
}

/// Whether `head` starts like an HDF5 file (its signature at 0, or after a user block of 512, 1024 or 2048 bytes).
pub fn looks_like_hdf5(head: &[u8]) -> bool {
    const SIG: &[u8] = b"\x89HDF\r\n\x1a\n";
    [0usize, 512, 1024, 2048].iter().any(|&at| head.get(at..at + 8) == Some(SIG))
}

/// MAT element types.
const MI_INT8: u32 = 1;
const MI_UINT8: u32 = 2;
const MI_INT16: u32 = 3;
const MI_UINT16: u32 = 4;
const MI_INT32: u32 = 5;
const MI_UINT32: u32 = 6;
const MI_SINGLE: u32 = 7;
const MI_DOUBLE: u32 = 9;
const MI_INT64: u32 = 12;
const MI_UINT64: u32 = 13;
const MI_MATRIX: u32 = 14;
const MI_COMPRESSED: u32 = 15;
/// Array classes: struct, then the numeric ones (double to uint64).
const MX_STRUCT: u8 = 2;
const MX_NUMERIC: std::ops::RangeInclusive<u8> = 6..=15;
/// More than this many columns is a table of something else, not channels.
pub const MAX_COLUMNS: usize = 64;

struct Rd<'a> {
    b: &'a [u8],
    big: bool,
}

impl Rd<'_> {
    fn u32(&self, at: usize) -> Result<u32, String> {
        let b: [u8; 4] = self.b.get(at..at + 4).ok_or("the file is cut short")?.try_into().unwrap();
        Ok(if self.big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) })
    }

    /// The element at `at`: its type, its data and where the next one starts.
    fn element(&self, at: usize) -> Result<(u32, &[u8], usize), String> {
        let first = self.u32(at)?;
        if first >> 16 != 0 {
            // small element: type and size in one word, up to 4 bytes of data after it
            let (t, n) = (first & 0xFFFF, (first >> 16) as usize);
            let data = self.b.get(at + 4..at + 4 + n.min(4)).ok_or("the file is cut short")?;
            return Ok((t, data, at + 8));
        }
        let n = self.u32(at + 4)? as usize;
        let data = self.b.get(at + 8..at + 8 + n).ok_or("the file is cut short")?;
        let next = if first == MI_COMPRESSED { at + 8 + n } else { at + 8 + n.div_ceil(8) * 8 };
        Ok((first, data, next))
    }

    fn numbers(&self, t: u32, d: &[u8]) -> Result<Vec<f64>, String> {
        macro_rules! conv {
            ($ty:ty, $n:literal) => {
                d.chunks_exact($n)
                    .map(|c| {
                        let a: [u8; $n] = c.try_into().unwrap();
                        (if self.big { <$ty>::from_be_bytes(a) } else { <$ty>::from_le_bytes(a) }) as f64
                    })
                    .collect()
            };
        }
        Ok(match t {
            MI_INT8 => d.iter().map(|&x| x as i8 as f64).collect(),
            MI_UINT8 => d.iter().map(|&x| x as f64).collect(),
            MI_INT16 => conv!(i16, 2),
            MI_UINT16 => conv!(u16, 2),
            MI_INT32 => conv!(i32, 4),
            MI_UINT32 => conv!(u32, 4),
            MI_SINGLE => conv!(f32, 4),
            MI_DOUBLE => conv!(f64, 8),
            MI_INT64 => conv!(i64, 8),
            MI_UINT64 => conv!(u64, 8),
            t => return Err(format!("an element of type {t} where numbers belong")),
        })
    }

    fn ints(&self, t: u32, d: &[u8]) -> Result<Vec<usize>, String> {
        Ok(self.numbers(t, d)?.into_iter().map(|x| x.max(0.0) as usize).collect())
    }
}

/// Reads a MAT v5/v7 file's variables: numeric ones as they are, a 1×1 struct's fields as `struct.field`. Text,
/// cells, sparse and complex arrays are listed in `skipped` with why.
pub fn read_mat5(bytes: &[u8]) -> Result<(Vec<Var>, Vec<String>), String> {
    if !looks_like_mat5(bytes) {
        return Err("not a MAT v5 or v7 file".into());
    }
    let big = &bytes[126..128] == b"MI";
    let (mut vars, mut skipped) = (Vec::new(), Vec::new());
    let rd = Rd { b: bytes, big };
    let mut at = 128;
    while at + 8 <= bytes.len() {
        let (t, data, next) = rd.element(at)?;
        match t {
            MI_COMPRESSED => {
                let mut out = Vec::new();
                std::io::Read::read_to_end(&mut flate2::read::ZlibDecoder::new(data), &mut out)
                    .map_err(|e| format!("a compressed variable doesn't unpack: {e}"))?;
                let inner = Rd { b: &out, big };
                let (t, d, _) = inner.element(0)?;
                if t == MI_MATRIX {
                    matrix(&inner, d, "", &mut vars, &mut skipped)?;
                }
            }
            MI_MATRIX => matrix(&rd, data, "", &mut vars, &mut skipped)?,
            _ => {}
        }
        at = next;
    }
    Ok((vars, skipped))
}

/// One miMATRIX element's contents (its subelements): flags, dimensions, name, then the data or a struct's fields.
fn matrix(rd: &Rd, d: &[u8], prefix: &str, vars: &mut Vec<Var>, skipped: &mut Vec<String>) -> Result<(), String> {
    let sub = Rd { b: d, big: rd.big };
    let (_, flags, at) = sub.element(0)?;
    let flags = sub_u32(&sub, flags)?;
    let (class, complex) = ((flags & 0xFF) as u8, flags & 0x800 != 0);
    let (t, dims, at) = sub.element(at)?;
    let dims = sub.ints(t, dims)?;
    let (_, name, mut at) = sub.element(at)?;
    let name = format!("{prefix}{}", String::from_utf8_lossy(name));
    if class == MX_STRUCT {
        // a file's dimensions can be anything: their product checked, not overflowed (fuzz target mat5, Dec 7)
        if dims.iter().try_fold(1usize, |n, &d| n.checked_mul(d)) != Some(1) {
            skipped.push(format!("{name} (an array of structs)"));
            return Ok(());
        }
        let (t, len, a2) = sub.element(at)?;
        let len = sub.ints(t, len)?.first().copied().unwrap_or(0).max(1);
        let (_, names, a3) = sub.element(a2)?;
        at = a3;
        for f in names.chunks(len) {
            let field = String::from_utf8_lossy(f).trim_end_matches('\0').to_owned();
            let (t, fd, next) = sub.element(at)?;
            if t == MI_MATRIX {
                // a field's own name element is empty: the struct names it
                matrix(&sub, fd, &format!("{name}.{field}"), vars, skipped)?;
            }
            at = next;
        }
        return Ok(());
    }
    if !MX_NUMERIC.contains(&class) {
        let what = match class {
            1 => "a cell array",
            4 => "text",
            5 => "a sparse array",
            _ => "not numbers",
        };
        if !name.is_empty() {
            skipped.push(format!("{name} ({what})"));
        }
        return Ok(());
    }
    if complex {
        skipped.push(format!("{name} (complex numbers)"));
        return Ok(());
    }
    if dims.len() != 2 {
        skipped.push(format!("{name} ({} dimensions)", dims.len()));
        return Ok(());
    }
    let (t, real, _) = sub.element(at)?;
    let values = sub.numbers(t, real)?;
    if Some(values.len()) != dims[0].checked_mul(dims[1]) {
        return Err(format!("{name}: {} values for {}×{}", values.len(), dims[0], dims[1]));
    }
    vars.push(Var { name, rows: dims[0], cols: dims[1], values });
    Ok(())
}

fn sub_u32(rd: &Rd, d: &[u8]) -> Result<u32, String> {
    let b: [u8; 4] = d.get(..4).ok_or("an array's flags are cut short")?.try_into().unwrap();
    Ok(if rd.big { u32::from_be_bytes(b) } else { u32::from_le_bytes(b) })
}

/// A MAT variable's columns as arrays: a vector is one, an `n×k` matrix (n > k, k up to [`MAX_COLUMNS`]) gives `k`
/// named `name_1`…; anything else is left out. Each array comes with its values.
/// "1 value", "20 values": an array's length as a skipped list says it.
fn values(n: usize) -> String {
    if n == 1 { "1 value".into() } else { format!("{n} values") }
}

pub fn columns_of(vars: Vec<Var>, skipped: &mut Vec<String>) -> Vec<(Array, Vec<f64>)> {
    let mut out = Vec::new();
    for v in vars {
        let (name, unit) = name_and_unit(&v.name, None);
        if v.rows == 1 || v.cols == 1 {
            out.push((Array { name, unit, len: v.values.len() }, v.values));
        } else if v.cols <= MAX_COLUMNS && v.rows > v.cols {
            for (j, col) in v.values.chunks(v.rows).enumerate() {
                out.push((Array { name: format!("{name}_{}", j + 1), unit: unit.clone(), len: v.rows }, col.to_vec()));
            }
        } else {
            skipped.push(format!("{name} (a {}×{} matrix)", v.rows, v.cols));
        }
    }
    out
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A MAT v5 file (little-endian) holding these variables, each as an uncompressed or compressed miMATRIX.
    pub(crate) fn mat5(vars: &[(&str, usize, usize, &[f64])], compress: bool) -> Vec<u8> {
        let mut out = b"MATLAB 5.0 MAT-file, Platform: test".to_vec();
        out.resize(116, b' ');
        out.extend([0u8; 8]);
        out.extend(0x0100u16.to_le_bytes());
        out.extend(b"IM");
        let el = |t: u32, d: &[u8]| {
            let mut e = t.to_le_bytes().to_vec();
            e.extend((d.len() as u32).to_le_bytes());
            e.extend(d);
            e.resize(8 + d.len().div_ceil(8) * 8, 0);
            e
        };
        for (name, r, c, vals) in vars {
            let mut m = el(MI_UINT32, &[6u32.to_le_bytes(), 0u32.to_le_bytes()].concat());
            m.extend(el(MI_INT32, &[(*r as i32).to_le_bytes(), (*c as i32).to_le_bytes()].concat()));
            m.extend(el(MI_INT8, name.as_bytes()));
            m.extend(el(MI_DOUBLE, &vals.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()));
            let whole = el(MI_MATRIX, &m);
            if compress {
                let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
                std::io::Write::write_all(&mut z, &whole).unwrap();
                let z = z.finish().unwrap();
                out.extend(MI_COMPRESSED.to_le_bytes());
                out.extend((z.len() as u32).to_le_bytes());
                out.extend(z);
            } else {
                out.extend(whole);
            }
        }
        out
    }

    /// Times from one end of the clock to the other (a damaged file's: found by the HDF5 fuzz target): the rate is asked
    /// of their distance, which is more than a time can hold.
    #[test]
    fn times_over_292_years_apart_dont_overflow_the_rate() {
        let list = [Array { name: "time_ns".into(), unit: None, len: 2 }];
        let i = inspect(&list, &[vec![-9e18, 9e18]], "HDF5");
        assert!(i.rate_hz.is_some_and(|hz| hz > 0.0 && hz < 1e-9), "{:?}", i.rate_hz);
    }

    #[test]
    fn a_mat5_file_reads_its_vectors_and_matrix_columns_compressed_or_not() {
        for compress in [false, true] {
            let t: Vec<f64> = (0..5).map(|i| i as f64 * 0.5).collect();
            let rpm = [100.0, 110.0, 120.0, 130.0, 140.0];
            let m = [1.0, 2.0, 3.0, 4.0, 5.0, 10.0, 20.0, 30.0, 40.0, 50.0]; // 5×2, column-major
            let bytes =
                mat5(&[("time", 5, 1, &t), ("rpm", 1, 5, &rpm), ("acc", 5, 2, &m), ("gain", 1, 1, &[3.0])], compress);
            assert!(looks_like_mat5(&bytes) && !looks_like_hdf5(&bytes));
            let (vars, mut skipped) = read_mat5(&bytes).unwrap();
            assert!(skipped.is_empty());
            let cols = columns_of(vars, &mut skipped);
            let arrays: Vec<Array> = cols.iter().map(|c| c.0.clone()).collect();
            let names: Vec<&str> = arrays.iter().map(|a| a.name.as_str()).collect();
            assert_eq!(names, ["time", "rpm", "acc_1", "acc_2", "gain"]);
            assert_eq!(cols[3].1, [10.0, 20.0, 30.0, 40.0, 50.0]);
            let p = pick(&arrays);
            assert_eq!((p.len, p.channels.clone(), p.time), (5, vec![0, 1, 2, 3], Some((0, 1_000_000_000))));
            assert_eq!(p.skipped, ["gain (1 value, not 5)"]);
            assert_eq!(times(&cols[0].1, 1_000_000_000)[3], 1_500_000_000);
        }
    }

    /// A 1×1 struct `data` with fields `time` and `rpm` (MATLAB's usual way to save a log), uncompressed.
    #[test]
    fn a_structs_fields_read_as_struct_dot_field() {
        let el = |t: u32, d: &[u8]| {
            let mut e = t.to_le_bytes().to_vec();
            e.extend((d.len() as u32).to_le_bytes());
            e.extend(d);
            e.resize(8 + d.len().div_ceil(8) * 8, 0);
            e
        };
        let field = |vals: &[f64]| {
            let mut m = el(MI_UINT32, &[6u32.to_le_bytes(), 0u32.to_le_bytes()].concat());
            m.extend(el(MI_INT32, &[(vals.len() as i32).to_le_bytes(), 1i32.to_le_bytes()].concat()));
            m.extend(el(MI_INT8, b""));
            m.extend(el(MI_DOUBLE, &vals.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<_>>()));
            el(MI_MATRIX, &m)
        };
        let mut m = el(MI_UINT32, &[2u32.to_le_bytes(), 0u32.to_le_bytes()].concat());
        m.extend(el(MI_INT32, &[1i32.to_le_bytes(), 1i32.to_le_bytes()].concat()));
        m.extend(el(MI_INT8, b"data"));
        // the field name length as a small element, then the names padded to it
        m.extend([MI_INT32 as u8, 0, 4, 0]);
        m.extend(8i32.to_le_bytes());
        let mut names = b"time\0\0\0\0rpm\0\0\0\0\0".to_vec();
        names.truncate(16);
        m.extend(el(MI_INT8, &names));
        m.extend(field(&[0.0, 0.1, 0.2]));
        m.extend(field(&[5.0, 6.0, 7.0]));
        let mut bytes = mat5(&[], false);
        bytes.extend(el(MI_MATRIX, &m));
        let (vars, skipped) = read_mat5(&bytes).unwrap();
        assert!(skipped.is_empty(), "{skipped:?}");
        let names: Vec<&str> = vars.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(names, ["data.time", "data.rpm"]);
        let arrays: Vec<Array> = columns_of(vars, &mut Vec::new()).into_iter().map(|c| c.0).collect();
        assert_eq!(pick(&arrays).time, Some((0, 1_000_000_000)));
    }

    #[test]
    fn no_time_numbers_the_samples_and_a_time_by_its_unit_reads_in_it() {
        let a = |n: &str, u: Option<&str>| Array { name: n.into(), unit: u.map(Into::into), len: 3 };
        assert_eq!(pick(&[a("x", None), a("y", None)]).time, None);
        assert_eq!(pick(&[a("x", None), a("t", Some("ms"))]).time, Some((1, 1_000_000)));
        assert_eq!(pick(&[a("data.time_us", None)]).time, Some((0, 1_000)));
        assert_eq!(times(&[1.0, f64::NAN, 3.0], 1_000), [1_000, 1_000, 3_000]);
        let many: Vec<String> = (0..6).map(|i| format!("x{i}")).collect();
        assert_eq!(left_out_note(&many).unwrap(), "left out: x0, x1, x2, x3 and 2 more");
        assert_eq!(left_out_note(&[]), None);
        assert!(read_mat5(b"not a mat file").is_err());
        assert!(read_mat5(&mat5(&[("x", 1, 3, &[1.0, 2.0, 3.0])], false)[..140]).is_err());
    }

    /// Dimensions whose product overflows read as an error or a left-out variable, never a panic (found by the `mat5`
    /// fuzz target, Dec 7: a struct's 1×1 check multiplied them unchecked).
    #[test]
    fn dimensions_that_overflow_are_refused_not_multiplied() {
        let _ = read_mat5(include_bytes!("../fuzz/seeds/mat5/overflowing_dims"));
        let mut huge = mat5(&[("x", 1, 3, &[1.0, 2.0, 3.0])], false);
        // the dims subelement's two i32s: rows and columns, far too big for their product
        let at = huge.windows(8).position(|w| w == [1, 0, 0, 0, 3, 0, 0, 0]).unwrap();
        huge[at..at + 8].copy_from_slice(&[0xff, 0xff, 0xff, 0x7f, 0xff, 0xff, 0xff, 0x7f]);
        assert!(read_mat5(&huge).is_err());
    }

    // ---- a MAT writer for every shape a file can take (either byte order, any class), for the refusals ----

    /// An element in the given byte order: type, size, data padded to 8 bytes.
    fn el_in(big: bool, t: u32, d: &[u8]) -> Vec<u8> {
        let w = |x: u32| if big { x.to_be_bytes() } else { x.to_le_bytes() };
        let mut e = w(t).to_vec();
        e.extend(w(d.len() as u32));
        e.extend(d);
        e.resize(8 + d.len().div_ceil(8) * 8, 0);
        e
    }

    /// Values as the element type `t` stores them.
    fn enc(t: u32, big: bool, v: &[f64]) -> Vec<u8> {
        macro_rules! to {
            ($ty:ty) => {
                v.iter()
                    .flat_map(
                        |&x| if big { (x as $ty).to_be_bytes().to_vec() } else { (x as $ty).to_le_bytes().to_vec() },
                    )
                    .collect()
            };
        }
        match t {
            MI_INT8 => to!(i8),
            MI_UINT8 => to!(u8),
            MI_INT16 => to!(i16),
            MI_UINT16 => to!(u16),
            MI_INT32 => to!(i32),
            MI_UINT32 => to!(u32),
            MI_SINGLE => to!(f32),
            MI_DOUBLE => to!(f64),
            MI_INT64 => to!(i64),
            MI_UINT64 => to!(u64),
            _ => panic!("no such numeric type"),
        }
    }

    /// The file's first 128 bytes.
    fn header(big: bool) -> Vec<u8> {
        let mut out = b"MATLAB 5.0 MAT-file, Platform: test".to_vec();
        out.resize(124, b' ');
        out.extend([1, 0]);
        out.extend(if big { b"MI" } else { b"IM" });
        out
    }

    /// An miMATRIX of `class` with its flags, dimensions and name, then `rest` (data elements, already encoded).
    fn matrix_in(big: bool, class: u8, complex: bool, dims: &[i32], name: &str, rest: &[u8]) -> Vec<u8> {
        let w = |x: u32| if big { x.to_be_bytes() } else { x.to_le_bytes() };
        let flags = class as u32 | if complex { 0x800 } else { 0 };
        let mut m = el_in(big, MI_UINT32, &[w(flags), w(0)].concat());
        m.extend(el_in(big, MI_INT32, &dims.iter().flat_map(|&d| w(d as u32)).collect::<Vec<_>>()));
        m.extend(el_in(big, MI_INT8, name.as_bytes()));
        m.extend(rest);
        el_in(big, MI_MATRIX, &m)
    }

    fn file_of(big: bool, elements: &[Vec<u8>]) -> Vec<u8> {
        let mut out = header(big);
        elements.iter().for_each(|e| out.extend(e));
        out
    }

    fn doubles(v: &[f64]) -> Vec<u8> {
        el_in(false, MI_DOUBLE, &enc(MI_DOUBLE, false, v))
    }

    #[test]
    fn every_numeric_element_type_reads_in_either_byte_order() {
        let types =
            [MI_INT8, MI_UINT8, MI_INT16, MI_UINT16, MI_INT32, MI_UINT32, MI_SINGLE, MI_DOUBLE, MI_INT64, MI_UINT64];
        for big in [false, true] {
            for t in types {
                let data = el_in(big, t, &enc(t, big, &[1.0, 2.0, 100.0]));
                let bytes = file_of(big, &[matrix_in(big, 6, false, &[1, 3], "v", &data)]);
                let (vars, skipped) = read_mat5(&bytes).unwrap();
                assert!(skipped.is_empty());
                let want = Var { name: "v".into(), rows: 1, cols: 3, values: vec![1.0, 2.0, 100.0] };
                assert_eq!(vars, [want], "element type {t}, big-endian {big}");
            }
        }
    }

    #[test]
    fn a_files_shapes_that_are_not_channels_are_left_out_with_why() {
        let none: &[u8] = &[];
        let four = doubles(&[1.0, 2.0, 3.0, 4.0]);
        let (vars, skipped) = read_mat5(&file_of(
            false,
            &[
                matrix_in(false, 1, false, &[1, 1], "cells", none),
                matrix_in(false, 4, false, &[1, 3], "label", none),
                matrix_in(false, 5, false, &[3, 3], "sp", none),
                matrix_in(false, 3, false, &[1, 1], "obj", none),
                matrix_in(false, 1, false, &[1, 1], "", none),
                matrix_in(false, 6, true, &[1, 4], "z", &four),
                matrix_in(false, 6, false, &[1, 2, 2], "cube", &four),
                matrix_in(false, 2, false, &[1, 2], "many", none),
                matrix_in(false, 6, false, &[1, 4], "ok", &four),
            ],
        ))
        .unwrap();
        assert_eq!(
            skipped,
            [
                "cells (a cell array)",
                "label (text)",
                "sp (a sparse array)",
                "obj (not numbers)",
                "z (complex numbers)",
                "cube (3 dimensions)",
                "many (an array of structs)"
            ],
            "an unnamed variable is left out without a word"
        );
        assert_eq!(vars.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["ok"]);
    }

    #[test]
    fn a_matrix_whose_values_do_not_fill_its_dimensions_is_an_error() {
        let e = read_mat5(&file_of(false, &[matrix_in(false, 6, false, &[1, 3], "short", &doubles(&[1.0, 2.0]))]))
            .unwrap_err();
        assert_eq!(e, "short: 2 values for 1×3");
        // a type that is not numbers where the values belong
        let text = el_in(false, 16, b"abc");
        let e = read_mat5(&file_of(false, &[matrix_in(false, 6, false, &[1, 3], "x", &text)])).unwrap_err();
        assert_eq!(e, "an element of type 16 where numbers belong");
        // a negative dimension reads as none: an empty variable, not a panic
        let (vars, _) =
            read_mat5(&file_of(false, &[matrix_in(false, 6, false, &[-4, 3], "neg", &doubles(&[]))])).unwrap();
        assert_eq!((vars[0].rows, vars[0].cols, vars[0].values.len()), (0, 3, 0));
    }

    #[test]
    fn a_file_cut_short_inside_an_element_says_so_at_each_place_it_can_be_cut() {
        let cut = "the file is cut short";
        // the matrix has no elements at all; an element whose size word, or its data, is missing; a small element
        // (type and size in one word) without its data
        let small = (MI_INT8 | 4 << 16).to_le_bytes().to_vec();
        let no_size = 6u32.to_le_bytes().to_vec();
        let no_data = [6u32.to_le_bytes(), 100u32.to_le_bytes()].concat();
        for payload in [Vec::new(), small, no_size, no_data] {
            let e = read_mat5(&file_of(false, &[el_in(false, MI_MATRIX, &payload)])).unwrap_err();
            assert_eq!(e, cut, "{payload:?}");
        }
        // flags shorter than a word
        let flags = el_in(false, MI_UINT32, &[1, 2]);
        let e = read_mat5(&file_of(false, &[el_in(false, MI_MATRIX, &flags)])).unwrap_err();
        assert_eq!(e, "an array's flags are cut short");
        // a struct with nothing after its name
        let e = read_mat5(&file_of(false, &[matrix_in(false, 2, false, &[1, 1], "s", &[])])).unwrap_err();
        assert_eq!(e, cut);
    }

    #[test]
    fn a_compressed_variable_that_does_not_unpack_or_is_empty_is_an_error_and_other_elements_are_passed_over() {
        let z = |bytes: &[u8]| {
            let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
            std::io::Write::write_all(&mut z, bytes).unwrap();
            z.finish().unwrap()
        };
        // a compressed element's size is not padded
        let packed = |data: &[u8]| {
            [MI_COMPRESSED.to_le_bytes(), (data.len() as u32).to_le_bytes()]
                .concat()
                .into_iter()
                .chain(data.iter().copied())
                .collect::<Vec<u8>>()
        };
        let e = read_mat5(&file_of(false, &[packed(b"not zlib at all")])).unwrap_err();
        assert!(e.starts_with("a compressed variable doesn't unpack: "), "{e}");
        assert_eq!(read_mat5(&file_of(false, &[packed(&z(b""))])).unwrap_err(), "the file is cut short");
        // a compressed matrix that is itself cut short fails as an uncompressed one does
        let broken = el_in(false, MI_MATRIX, &[]);
        assert_eq!(read_mat5(&file_of(false, &[packed(&z(&broken))])).unwrap_err(), "the file is cut short");
        // a compressed element that isn't a matrix, and top-level elements of other types, are passed over
        let good = matrix_in(false, 6, false, &[1, 1], "g", &doubles(&[5.0]));
        let others = [packed(&z(&el_in(false, MI_INT8, b"hello"))), el_in(false, MI_INT8, b"x"), good];
        let (vars, skipped) = read_mat5(&file_of(false, &others)).unwrap();
        assert!(skipped.is_empty());
        assert_eq!(vars.iter().map(|v| (v.name.as_str(), v.values[0])).collect::<Vec<_>>(), [("g", 5.0)]);
    }

    /// A struct of structs, a field that is text, one that isn't a matrix, and one that is cut short.
    #[test]
    fn a_struct_reads_nested_fields_and_lists_what_it_cannot_read() {
        let field_names = |names: &[&str]| {
            let mut out = el_in(false, MI_INT32, &4i32.to_le_bytes());
            let mut packed = Vec::new();
            for n in names {
                let mut b = n.as_bytes().to_vec();
                b.resize(4, 0);
                packed.extend(b);
            }
            out.extend(el_in(false, MI_INT8, &packed));
            out
        };
        let leaf = |v: f64| matrix_in(false, 6, false, &[1, 1], "", &doubles(&[v]));
        let inner = {
            let mut rest = field_names(&["x"]);
            rest.extend(leaf(7.0));
            matrix_in(false, 2, false, &[1, 1], "", &rest)
        };
        let mut rest = field_names(&["in", "txt", "raw", "n"]);
        rest.extend(inner);
        rest.extend(matrix_in(false, 4, false, &[1, 2], "", &[]));
        rest.extend(el_in(false, MI_INT8, b"not a matrix"));
        rest.extend(leaf(1.0));
        let (vars, skipped) = read_mat5(&file_of(false, &[matrix_in(false, 2, false, &[1, 1], "s", &rest)])).unwrap();
        let got: Vec<_> = vars.iter().map(|v| (v.name.as_str(), v.values[0])).collect();
        assert_eq!(got, [("s.in.x", 7.0), ("s.n", 1.0)]);
        assert_eq!(skipped, ["s.txt (text)"]);
        // a field that is cut short is the file's error
        let mut rest = field_names(&["a"]);
        rest.extend(el_in(false, MI_MATRIX, &[]));
        let e = read_mat5(&file_of(false, &[matrix_in(false, 2, false, &[1, 1], "s", &rest)])).unwrap_err();
        assert_eq!(e, "the file is cut short");
    }

    #[test]
    fn matrix_variables_split_into_columns_and_the_ones_that_are_not_channels_are_listed() {
        let var = |name: &str, rows: usize, cols: usize| Var {
            name: name.into(),
            rows,
            cols,
            values: vec![1.0; rows * cols],
        };
        let mut skipped = vec!["earlier".to_owned()];
        let got = columns_of(
            vec![
                var("wide", 3, 5),
                var("square", 4, 4),
                var("many", 100, MAX_COLUMNS + 1),
                var("Speed [m/s]", 4, 2),
                var("v", 1, 4),
            ],
            &mut skipped,
        );
        assert_eq!(skipped, ["earlier", "wide (a 3×5 matrix)", "square (a 4×4 matrix)", "many (a 100×65 matrix)"]);
        let arrays: Vec<(&str, Option<&str>, usize)> =
            got.iter().map(|(a, _)| (a.name.as_str(), a.unit.as_deref(), a.len)).collect();
        assert_eq!(arrays, [("Speed_1", Some("m/s"), 4), ("Speed_2", Some("m/s"), 4), ("v", None, 4)]);
    }

    #[test]
    fn a_profile_names_the_time_in_its_unit_and_chooses_the_rate_and_what_is_left_out() {
        use crate::profile::{ColumnChoice, ColumnKind, ImportProfile, RateChoice, TimeChoice};
        let arr = |n: &str, u: Option<&str>, len: usize| Array { name: n.into(), unit: u.map(Into::into), len };
        let arrays = [
            arr("clock", None, 10),
            arr("a", None, 10),
            arr("t_ms", None, 20),
            arr("b", None, 20),
            arr("c", Some("us"), 20),
            arr("k", None, 1),
        ];
        let named = |name: &str, unit: Option<&str>| ImportProfile {
            time: TimeChoice::Column { name: name.into(), unit: unit.map(Into::into) },
            ..Default::default()
        };
        // the default: the arrays of the most common length, the time found by its name
        let plain = pick_with(&arrays, None);
        assert_eq!((plain.len, plain.time), (20, Some((2, 1_000_000))));
        assert_eq!(plain.channels, [2, 3, 4]);

        // by the profile's unit (in any case), the array's own, its name's, else seconds
        let by = |p: &ImportProfile| pick_with(&arrays, Some(p));
        assert_eq!(by(&named("clock", Some("MS"))).time, Some((0, 1_000_000)));
        assert_eq!(by(&named("c", None)).time, Some((4, 1_000)), "the array's unit");
        assert_eq!(by(&named("t_ms", None)).time, Some((2, 1_000_000)), "the name's suffix");
        let clock = by(&named("clock", None));
        assert_eq!(clock.time, Some((0, 1_000_000_000)), "seconds");
        // its length is the recording's, and the other lengths are listed
        assert_eq!((clock.len, clock.channels.clone()), (10, vec![0, 1]));
        assert_eq!(
            clock.skipped,
            ["t_ms (20 values, not 10)", "b (20 values, not 10)", "c (20 values, not 10)", "k (1 value, not 10)"]
        );
        assert_eq!(by(&named("nope", None)), plain, "a name the file doesn't have changes nothing");

        // the rate
        let rate = |r| by(&ImportProfile { rate: r, ..Default::default() });
        assert_eq!(rate(RateChoice::Samples).time, None);
        assert_eq!(rate(RateChoice::AsRecorded).time, plain.time);
        let resample = rate(RateChoice::Resample { hz: 50.0 });
        assert_eq!((resample.time, resample.resample), (plain.time, Some(50.0)));
        let assume = rate(RateChoice::Assume { hz: 20.0 });
        assert_eq!((assume.time, assume.rate), (None, Some(20.0)));
        assert_eq!(by(&ImportProfile { time: TimeChoice::None, ..Default::default() }).time, None);

        // arrays left out, and the time kept only as the timeline
        let skip = ColumnChoice { source: "b".into(), kind: Some(ColumnKind::Skip), ..Default::default() };
        let p = ImportProfile { columns: vec![skip], time_only: true, ..Default::default() };
        assert_eq!(by(&p).channels, [4], "b skipped, the time t_ms not a channel");
        assert_eq!(by(&p).time, plain.time);
    }

    #[test]
    fn the_inspection_of_arrays_lists_each_with_its_length_the_time_and_the_recorded_rate() {
        let arr = |n: &str, u: Option<&str>, len: usize| Array { name: n.into(), unit: u.map(Into::into), len };
        let arrays = [arr("time_ms", None, 5), arr("rpm", Some("1/min"), 5), arr("gain", None, 1)];
        let head = vec![vec![0.0, 10.0, 20.0, 30.0, 40.0], vec![100.0, 110.5], vec![3.0]];
        let i = inspect(&arrays, &head, "MAT");
        assert_eq!((i.time, i.time_unit, i.rows, i.rows_exact, i.format), (Some(0), Some("ms"), 5, true, Some("MAT")));
        assert_eq!(i.rate_hz, Some(100.0), "a 10 ms step");
        let columns: Vec<_> = i.columns.iter().map(|c| (c.source.as_str(), c.kind, c.len, c.unit.as_deref())).collect();
        assert_eq!(
            columns,
            [
                ("time_ms", "time", Some(5), None),
                ("rpm", "number", Some(5), Some("1/min")),
                ("gain", "number", Some(1), None)
            ]
        );
        // the rows of the longest head, a shorter one's missing values empty
        assert_eq!((i.preview.len(), i.preview[0].clone()), (5, ["0", "100", "3"].map(String::from).to_vec()));
        assert_eq!(i.preview[1], ["10", "110.5", ""]);
        assert_eq!(i.preview[4], ["40", "", ""]);
        let names: Vec<String> = arrays.iter().map(|a| a.name.clone()).collect();
        assert_eq!(i.header_key, crate::profile::header_key(&names));

        // every unit of the time, named
        for (name, unit) in [("t", "s"), ("t_us", "us"), ("t_ns", "ns"), ("t_ms", "ms")] {
            let got = inspect(&[arr(name, None, 2)], &[vec![0.0, 1.0]], "HDF5");
            assert_eq!(got.time_unit, Some(unit), "{name}");
        }
        // one time value has no step, and no time no rate or unit
        assert_eq!(inspect(&[arr("t", None, 1)], &[vec![0.0]], "HDF5").rate_hz, None);
        let none = inspect(&[arr("x", None, 2)], &[vec![1.0, 2.0]], "HDF5");
        assert_eq!((none.time, none.time_unit, none.rate_hz), (None, None, None));
    }

    /// A matrix or struct cut anywhere inside is the file's error ("cut short"), never a panic or a half-read variable.
    #[test]
    fn a_variable_cut_at_any_element_boundary_is_refused() {
        let leaf = |n: &str| matrix_in(false, 6, false, &[1, 2], n, &doubles(&[1.0, 2.0]));
        let strukt = {
            let mut rest = el_in(false, MI_INT32, &4i32.to_le_bytes());
            rest.extend(el_in(false, MI_INT8, b"a\0\0\0"));
            rest.extend(leaf(""));
            matrix_in(false, 2, false, &[1, 1], "s", &rest)
        };
        for whole in [leaf("v"), strukt] {
            // the element's own payload, cut at each 8-byte boundary short of the whole
            let payload = &whole[8..];
            let mut refused = 0;
            for cut in (0..payload.len()).step_by(8) {
                let bytes = file_of(false, &[el_in(false, MI_MATRIX, &payload[..cut])]);
                match read_mat5(&bytes) {
                    Err(e) => {
                        assert_eq!(e, "the file is cut short", "cut at {cut}");
                        refused += 1;
                    }
                    Ok((vars, _)) => assert!(vars.is_empty(), "cut at {cut} read {vars:?}"),
                }
            }
            assert!(refused >= 3, "{refused} cuts refused");
        }
    }
}
