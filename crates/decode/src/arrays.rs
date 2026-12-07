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
        .map(|a| format!("{} ({} values, not {len})", a.name, a.len))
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
            .map(|b| format!("{} ({} values, not {})", b.name, b.len, a.len))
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
        let mut steps: Vec<i64> = t.windows(2).map(|w| w[1] - w[0]).filter(|&d| d > 0).collect();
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
            assert_eq!(p.skipped, ["gain (1 values, not 5)"]);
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
}
