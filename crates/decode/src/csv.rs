//! CSV parsing: the schema from the header and the first rows, then rows parsed in chunks (in parallel when no
//! field is quoted, since a quoted field may hold a newline).
//!
//! - Delimiter: comma, semicolon or tab, whichever the header row has most of.
//! - Header names are trimmed; empty ones become `column N`. A unit in brackets or parentheses after a space
//!   (`Speed [m/s]`, `Temp (°C)`) becomes the channel's unit; `accel[0]` is a name. Repeated names get ` (2)`, ` (3)`.
//! - Time: the first column named like a time (`time`, `t`, `timestamp`, `date`, `time_s`, `t_ms`, …) whose values
//!   parse, else the first column of ISO dates; numbers are seconds unless the name has a unit (`_ms`, `_us`,
//!   `_ns`, `[ms]`). With no time column the x axis is the row number.
//! - A column is numeric when at least 99% of its non-missing values in the first rows parse (the rest read as
//!   missing, and a note says so: one `#VALUE!` used to make a column text, Dec 20); others are text.
//!   Missing: empty, `NA`, `N/A`, `NaN`, `null`, `-`. Missing or unparsable numbers become NaN; rows whose time
//!   doesn't parse are skipped and counted.

use std::ops::Range;
use std::path::Path;

use csv_core::{ReadRecordResult, Reader, ReaderBuilder};
use tlmbench_core::Timestamp;
use tlmbench_core::datetime::{parse_decimal, parse_iso};

use crate::error::{Error, Result};
use crate::profile::{ColumnKind, ImportProfile, RateChoice, TimeChoice};

/// Rows used to infer column kinds.
const SAMPLE_ROWS: usize = 10_000;
/// Target chunk size for parallel parsing.
pub const CHUNK_BYTES: usize = 8 << 20;

#[derive(Clone, Debug, PartialEq)]
pub struct Schema {
    pub delimiter: u8,
    /// Byte offset of the first data row.
    pub data_start: usize,
    pub columns: Vec<Column>,
    pub time: TimeColumn,
    /// Read with the general CSV reader, in one piece: quotes were seen (a quoted field may hold a newline, so the
    /// data can't be split at arbitrary line ends). Set when the sampled rows have a quote, or when a chunk read on
    /// the fast path meets one (`Rows::quotes`) and the file is read again.
    pub quoted: bool,
    /// Rows are at this rate from zero (a profile's assumed rate; with `TimeColumn::Index`).
    pub index_rate: Option<f64>,
    /// The time column is a channel too (the default; a profile's `time_only` turns it off): its numbers as written,
    /// ISO dates as seconds since 1970. It comes in the file's column order, like a number column.
    pub time_channel: bool,
    /// Number columns with values in the sampled rows that aren't numbers (they read as missing): the column, how
    /// many of how many present, and the first such value.
    pub not_numbers: Vec<NotNumbers>,
}

/// A number column's values in the sampled rows that aren't numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct NotNumbers {
    pub column: usize,
    pub count: usize,
    pub of: usize,
    pub first: String,
}

impl NotNumbers {
    /// The note for the person.
    pub fn note(&self, name: &str) -> String {
        format!(
            "Column \"{name}\": {} of the first {} values {} a number (first \"{}\"); such values read as missing.",
            self.count,
            self.of,
            if self.count == 1 { "isn't" } else { "aren't" },
            self.first
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    pub name: String,
    pub unit: Option<String>,
    pub kind: Kind,
    /// The name as the file spells it (what an import profile finds the column by).
    pub source: String,
    pub category: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Number,
    Text,
    Time,
    /// Left out by an import profile.
    Skip,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeColumn {
    /// Numbers in this unit (nanoseconds per unit).
    Numeric {
        index: usize,
        unit_ns: i64,
    },
    Iso {
        index: usize,
    },
    /// No time column: row numbers.
    Index,
}

impl Schema {
    /// The columns read as numbers, in file order: the number columns and, when it is a channel too, the time column.
    pub fn numeric_columns(&self) -> impl Iterator<Item = (usize, &Column)> {
        self.columns.iter().enumerate().filter(|(_, c)| self.is_numeric(c.kind))
    }

    /// Whether a column of this kind is a channel of numbers.
    pub fn is_numeric(&self, kind: Kind) -> bool {
        kind == Kind::Number || (kind == Kind::Time && self.time_channel)
    }

    /// The text columns: each opens as a labelled channel when it has at most [`MAX_LABELS`] different texts.
    pub fn text_columns(&self) -> impl Iterator<Item = (usize, &Column)> {
        self.columns.iter().enumerate().filter(|(_, c)| c.kind == Kind::Text)
    }
}

/// The most different texts a text column may have and still open, as a labelled channel (D-ingest-12, owner Nov 16).
pub const MAX_LABELS: usize = 256;

/// A text column across the file: its texts in the order the file first has them (code `k` is `labels[k]`), filled
/// chunk by chunk in file order so the codes don't depend on which chunk was parsed first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Labels {
    pub labels: Vec<String>,
    /// It has more than [`MAX_LABELS`] different texts: it is left out.
    pub over: bool,
}

impl Labels {
    /// The codes of a chunk's cells (NaN for an empty one), adding its new texts.
    pub fn absorb(&mut self, t: &Texts) -> Vec<f64> {
        if t.over {
            self.over = true;
        }
        let map: Vec<f64> = t
            .dict
            .iter()
            .map(|d| match self.labels.iter().position(|l| l == d) {
                Some(k) => k as f64,
                None if self.labels.len() < MAX_LABELS => {
                    self.labels.push(d.clone());
                    (self.labels.len() - 1) as f64
                }
                None => {
                    self.over = true;
                    f64::NAN
                }
            })
            .collect();
        t.codes.iter().map(|&c| if c == u16::MAX { f64::NAN } else { map[c as usize] }).collect()
    }
}

/// One chunk's cells of a text column: the texts in the order the chunk first met them, and each row's index into them
/// (`u16::MAX` for an empty cell). A chunk that meets more than [`MAX_LABELS`] texts stops and says so.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Texts {
    pub dict: Vec<String>,
    pub codes: Vec<u16>,
    pub over: bool,
}

impl Texts {
    fn push(&mut self, cell: &[u8]) {
        let s = trim(cell);
        if s.is_empty() || self.over {
            self.codes.push(u16::MAX);
            return;
        }
        let s = String::from_utf8_lossy(s);
        match self.dict.iter().position(|d| *d == s) {
            Some(k) => self.codes.push(k as u16),
            None if self.dict.len() < MAX_LABELS => {
                self.codes.push(self.dict.len() as u16);
                self.dict.push(s.into_owned());
            }
            None => {
                self.over = true;
                self.codes.push(u16::MAX);
            }
        }
    }
}

/// Rows parsed from one chunk: the time of each row (None with index time) and each numeric column.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Rows {
    pub t: Vec<Timestamp>,
    pub columns: Vec<Vec<f64>>,
    /// The text columns' cells, in [`Schema::text_columns`] order.
    pub texts: Vec<Texts>,
    pub rows: usize,
    /// Rows left out because their time didn't parse.
    pub skipped: usize,
    /// The fast path met a quote character and stopped: read the file again with `Schema::quoted` set.
    pub quotes: bool,
}

/// Cheap check for a text file worth parsing as CSV: the extension, or printable text with a delimiter.
pub fn looks_like_csv(path: &Path, head: &[u8]) -> bool {
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    if matches!(ext.as_deref(), Some("csv" | "tsv")) {
        return true;
    }
    let line = head[comment_lines(head)..].split(|&c| c == b'\n').next().unwrap_or_default();
    !head.contains(&0) && line.iter().any(|c| matches!(c, b',' | b';' | b'\t'))
}

/// A reader of rows: advance, then read fields of the current row.
trait RowReader {
    fn next(&mut self) -> bool;
    fn field(&self, i: usize) -> &[u8];
    fn is_blank(&self) -> bool;
}

/// Rows of data with no quote characters: lines split at the delimiter with memchr (the fast path; about 10x
/// faster than the general CSV state machine).
struct Lines<'a> {
    input: &'a [u8],
    pos: usize,
    line: &'a [u8],
    /// Delimiter positions in `line`, then its length.
    ends: Vec<usize>,
    delimiter: u8,
}

impl<'a> Lines<'a> {
    fn new(delimiter: u8, input: &'a [u8]) -> Self {
        Self { input, pos: 0, line: &[], ends: Vec::with_capacity(64), delimiter }
    }
}

impl RowReader for Lines<'_> {
    fn next(&mut self) -> bool {
        if self.pos >= self.input.len() {
            return false;
        }
        let rest = &self.input[self.pos..];
        let end = memchr::memchr(b'\n', rest).unwrap_or(rest.len());
        self.pos += end + 1;
        let line = &rest[..end];
        self.line = line.strip_suffix(b"\r").unwrap_or(line);
        self.ends.clear();
        self.ends.extend(memchr::memchr_iter(self.delimiter, self.line));
        self.ends.push(self.line.len());
        true
    }

    #[inline]
    fn field(&self, i: usize) -> &[u8] {
        match self.ends.get(i) {
            Some(&end) => &self.line[if i == 0 { 0 } else { self.ends[i - 1] + 1 }..end],
            None => &[],
        }
    }

    fn is_blank(&self) -> bool {
        self.line.iter().all(u8::is_ascii_whitespace)
    }
}

/// One record's fields, reusing buffers between records.
struct Records<'a> {
    rdr: Reader,
    input: &'a [u8],
    pos: usize,
    out: Vec<u8>,
    ends: Vec<usize>,
    nfields: usize,
    done: bool,
}

impl<'a> Records<'a> {
    fn new(delimiter: u8, input: &'a [u8]) -> Self {
        Self {
            rdr: ReaderBuilder::new().delimiter(delimiter).build(),
            input,
            pos: 0,
            out: vec![0; 4096],
            ends: vec![0; 64],
            nfields: 0,
            done: false,
        }
    }

    /// Reads the next record; false at the end. Afterwards `pos` is where the next record starts.
    fn next(&mut self) -> bool {
        if self.done {
            return false;
        }
        let (mut nout, mut nend) = (0, 0);
        loop {
            let (res, nin, o, e) =
                self.rdr.read_record(&self.input[self.pos..], &mut self.out[nout..], &mut self.ends[nend..]);
            self.pos += nin;
            nout += o;
            nend += e;
            match res {
                ReadRecordResult::InputEmpty => {
                    if self.pos >= self.input.len() {
                        // flush the last record (no trailing newline)
                        let (res, _, _, e) = self.rdr.read_record(&[], &mut self.out[nout..], &mut self.ends[nend..]);
                        nend += e;
                        if res == ReadRecordResult::Record {
                            self.nfields = nend;
                            return true;
                        }
                        self.done = true;
                        return false;
                    }
                }
                ReadRecordResult::OutputFull => {
                    let n = self.out.len();
                    self.out.resize(n * 2, 0);
                }
                ReadRecordResult::OutputEndsFull => {
                    let n = self.ends.len();
                    self.ends.resize(n * 2, 0);
                }
                ReadRecordResult::Record => {
                    self.nfields = nend;
                    return true;
                }
                ReadRecordResult::End => {
                    self.done = true;
                    return false;
                }
            }
        }
    }

    fn field_(&self, i: usize) -> &[u8] {
        if i >= self.nfields {
            return &[];
        }
        let start = if i == 0 { 0 } else { self.ends[i - 1] };
        &self.out[start..self.ends[i]]
    }

    fn is_blank_(&self) -> bool {
        (0..self.nfields).all(|i| self.field_(i).iter().all(u8::is_ascii_whitespace))
    }
}

impl RowReader for Records<'_> {
    fn next(&mut self) -> bool {
        Records::next(self)
    }

    fn field(&self, i: usize) -> &[u8] {
        self.field_(i)
    }

    fn is_blank(&self) -> bool {
        self.is_blank_()
    }
}

fn trim(b: &[u8]) -> &[u8] {
    b.trim_ascii()
}

fn is_missing(b: &[u8]) -> bool {
    let b = trim(b);
    b.is_empty()
        || b == b"-"
        || b.eq_ignore_ascii_case(b"na")
        || b.eq_ignore_ascii_case(b"n/a")
        || b.eq_ignore_ascii_case(b"nan")
        || b.eq_ignore_ascii_case(b"null")
}

fn parse_number(b: &[u8]) -> Option<f64> {
    let b = trim(b);
    lexical_core::parse::<f64>(b).ok().or_else(|| if b.starts_with(b"+") { parse_number(&b[1..]) } else { None })
}

/// Time-like names, and the unit (nanoseconds per unit) from the name's suffix or its bracketed unit.
pub(crate) fn time_unit(name: &str, unit: Option<&str>) -> Option<i64> {
    let base = name.trim().to_ascii_lowercase();
    let base = base.as_str();
    let unit_ns = |u: &str| match u {
        "s" | "sec" | "secs" | "seconds" => Some(1_000_000_000),
        "ms" => Some(1_000_000),
        "us" | "µs" => Some(1_000),
        "ns" => Some(1),
        _ => None,
    };
    let (stem, suffix_unit) = match base.rsplit_once('_') {
        Some((stem, u)) if unit_ns(u).is_some() => (stem, unit_ns(u)),
        _ => (base, None),
    };
    let named =
        matches!(stem, "time" | "t" | "timestamp" | "ts" | "date" | "datetime" | "elapsed" | "time_since_start");
    named.then(|| unit.and_then(|u| unit_ns(&u.to_ascii_lowercase())).or(suffix_unit).unwrap_or(1_000_000_000))
}

/// `Speed [m/s]` → (`Speed`, `m/s`); `accel[0]` stays whole (no space before the bracket).
pub(crate) fn split_unit(name: &str) -> (&str, Option<String>) {
    let n = name.trim_end();
    for (open, close) in [('[', ']'), ('(', ')')] {
        if let Some(stripped) = n.strip_suffix(close)
            && let Some(i) = stripped.rfind(open)
            && stripped[..i].ends_with(' ')
            && i + 1 < stripped.len()
        {
            return (stripped[..i].trim_end(), Some(stripped[i + 1..].trim().to_owned()));
        }
    }
    (n, None)
}

/// Bytes taken by `#` comment lines before the header (exports note a resampled grid there).
fn comment_lines(bytes: &[u8]) -> usize {
    let mut at = 0;
    while bytes[at..].starts_with(b"#") {
        match memchr::memchr(b'\n', &bytes[at..]) {
            Some(i) => at += i + 1,
            None => return bytes.len(),
        }
    }
    at
}

/// Reads the header and the first rows to decide the schema. `#` comment lines before the header are skipped.
pub fn scan(all: &[u8]) -> Result<Schema> {
    scan_with(all, None)
}

/// The column names of a header as [`scan`] sees them (what profiles are keyed by), without reading any rows.
pub fn header_names(all: &[u8]) -> Result<Vec<String>> {
    let bytes = &all[comment_lines(all)..];
    let end = memchr::memchr(b'\n', bytes).map_or(bytes.len(), |i| i + 1);
    Ok(scan_with(&bytes[..end], None)?.columns.into_iter().map(|c| c.source).collect())
}

/// [`scan`] with an import profile: its names, units and types replace what was detected, and its time column
/// and rate decide the x axis.
pub fn scan_with(all: &[u8], profile: Option<&ImportProfile>) -> Result<Schema> {
    let skip = comment_lines(all);
    let bytes = &all[skip..];
    let first_line = bytes.split(|&c| c == b'\n').next().unwrap_or_default();
    let count = |d: u8| first_line.iter().filter(|&&c| c == d).count();
    let delimiter = b",;\t".iter().copied().max_by_key(|&d| (count(d), d == b',')).unwrap();

    let mut rec = Records::new(delimiter, bytes);
    if !rec.next() {
        return Err(Error::Descriptor("CSV: no header row".into()));
    }
    let mut seen = std::collections::HashMap::<String, usize>::new();
    let mut columns: Vec<Column> = (0..rec.nfields)
        .map(|i| {
            let raw = String::from_utf8_lossy(rec.field(i)).trim().to_owned();
            let raw = if raw.is_empty() { format!("column {}", i + 1) } else { raw };
            let (name, unit) = split_unit(&raw);
            let n = seen.entry(name.to_owned()).or_insert(0);
            *n += 1;
            let name = if *n > 1 { format!("{name} ({n})") } else { name.to_owned() };
            Column { source: name.clone(), name, unit, kind: Kind::Number, category: None }
        })
        .collect();
    let data_start = skip + rec.pos;

    // sample rows: per column, how many values are present, numeric, ISO times
    let mut stats = vec![(0usize, 0usize, 0usize); columns.len()];
    let mut first_bad: Vec<Option<String>> = vec![None; columns.len()];
    let mut rows = 0;
    while rows < SAMPLE_ROWS && rec.next() {
        if rec.is_blank() {
            continue;
        }
        rows += 1;
        for (i, s) in stats.iter_mut().enumerate() {
            let f = rec.field(i);
            if is_missing(f) {
                continue;
            }
            s.0 += 1;
            let num = parse_number(f).is_some();
            s.1 += usize::from(num);
            if !num && first_bad[i].is_none() {
                first_bad[i] = Some(String::from_utf8_lossy(&f[..f.len().min(40)]).into_owned());
            }
            s.2 += usize::from(std::str::from_utf8(f).ok().and_then(parse_iso).is_some());
        }
    }
    // a few cells that aren't numbers (`#VALUE!`, `ERR`) don't make a column of numbers text: at least 99% must parse
    let mut not_numbers = Vec::new();
    for (i, (c, &(any, num, _))) in columns.iter_mut().zip(&stats).enumerate() {
        c.kind = if num * 100 >= any * 99 && (num > 0 || any == 0) { Kind::Number } else { Kind::Text };
        if c.kind == Kind::Number && num < any {
            let first = first_bad[i].take().unwrap_or_default();
            not_numbers.push(NotNumbers { column: i, count: any - num, of: any, first });
        }
    }

    // a time column may have a few bad rows (they are skipped): at least 90% of its values must parse
    let mostly = |n: usize, any: usize| any > 0 && n * 10 >= any * 9;
    let time = columns
        .iter()
        .enumerate()
        .find_map(|(i, c)| {
            let unit_ns = time_unit(&c.name, c.unit.as_deref())?;
            let (any, num, iso) = stats[i];
            match () {
                _ if mostly(num, any) => Some(TimeColumn::Numeric { index: i, unit_ns }),
                _ if mostly(iso, any) => Some(TimeColumn::Iso { index: i }),
                _ => None,
            }
        })
        .or_else(|| stats.iter().position(|&(any, _, iso)| mostly(iso, any)).map(|index| TimeColumn::Iso { index }))
        .unwrap_or(TimeColumn::Index);
    let mut index_rate = None;
    let time = match profile {
        Some(p) => apply_profile(p, &mut columns, time, &mut index_rate)?,
        None => time,
    };
    let at = match time {
        TimeColumn::Numeric { index, unit_ns } => Some((index, unit_ns)),
        TimeColumn::Iso { index } => Some((index, 1_000_000_000)),
        TimeColumn::Index => None,
    };
    if let Some((index, unit_ns)) = at {
        columns[index].kind = Kind::Time;
        // as a channel it says its unit: the time's own (`time_ms` is in ms), seconds for ISO dates
        if columns[index].unit.is_none() {
            columns[index].unit = Some(unit_name(unit_ns).to_owned());
        }
    }
    let time_channel = time != TimeColumn::Index && !profile.is_some_and(|p| p.time_only);
    // quotes in the sampled rows only: the rest of the file is checked chunk by chunk as it is parsed
    let quoted = memchr::memchr(b'"', &all[data_start..(skip + rec.pos).max(data_start)]).is_some();
    // the time column's bad rows are skipped and counted, and a profile may have made a column text or left it out
    not_numbers.retain(|n| columns[n.column].kind == Kind::Number);
    Ok(Schema { delimiter, data_start, columns, time, quoted, index_rate, time_channel, not_numbers })
}

/// Applies a profile's column choices and decides the time: returns the time column to use.
fn apply_profile(
    p: &ImportProfile,
    columns: &mut [Column],
    detected: TimeColumn,
    index_rate: &mut Option<f64>,
) -> Result<TimeColumn> {
    p.validate().map_err(|e| Error::Descriptor(format!("import profile: {e}")))?;
    for c in columns.iter_mut() {
        let Some(ch) = p.column(&c.source) else { continue };
        if let Some(n) = ch.name.as_ref().filter(|n| !n.trim().is_empty()) {
            c.name = n.trim().to_owned();
        }
        if ch.unit.is_some() {
            c.unit = ch.unit.clone().filter(|u| !u.trim().is_empty());
        }
        c.category = ch.category.clone().filter(|u| !u.trim().is_empty());
        match ch.kind {
            Some(ColumnKind::Number) => c.kind = Kind::Number,
            Some(ColumnKind::Text) => c.kind = Kind::Text,
            Some(ColumnKind::Skip) => c.kind = Kind::Skip,
            None => {}
        }
    }
    // time: a choice of a column, or none, or the rate settings that drop the column
    let time = match &p.time {
        TimeChoice::Auto => detected,
        TimeChoice::None => TimeColumn::Index,
        TimeChoice::Column { name, unit } => {
            let index = columns
                .iter()
                .position(|c| c.source == *name)
                .ok_or_else(|| Error::Descriptor(format!("import profile: no time column named {name:?}")))?;
            let unit = unit.as_deref().map(str::to_ascii_lowercase);
            match unit.as_deref() {
                Some("iso") => TimeColumn::Iso { index },
                Some(u) => match time_unit_of(u) {
                    Some(unit_ns) => TimeColumn::Numeric { index, unit_ns },
                    None => return Err(Error::Descriptor(format!("import profile: unknown time unit {u:?}"))),
                },
                None => {
                    // the column's own unit (`stamp [ms]`), else a time-like name's suffix (`time_ms`), else
                    // seconds: a column chosen as the time needn't have a time-like name (coverage, Nov 24: a
                    // chosen `stamp [ms]` was read in seconds)
                    let c = &columns[index];
                    let unit_ns = c
                        .unit
                        .as_deref()
                        .and_then(|u| time_unit_of(&u.to_ascii_lowercase()))
                        .or_else(|| time_unit(&c.name, None))
                        .unwrap_or(1_000_000_000);
                    TimeColumn::Numeric { index, unit_ns }
                }
            }
        }
    };
    let time = match p.rate {
        RateChoice::Assume { hz } => {
            *index_rate = Some(hz);
            TimeColumn::Index
        }
        RateChoice::Samples => TimeColumn::Index,
        _ => time,
    };
    // a detected time column that isn't the time any more is an ordinary column again
    for (i, c) in columns.iter_mut().enumerate() {
        let is_time = matches!(time, TimeColumn::Numeric { index, .. } | TimeColumn::Iso { index } if index == i);
        if is_time && c.kind != Kind::Skip {
            c.kind = Kind::Time;
        } else if c.kind == Kind::Time {
            c.kind = Kind::Number;
        }
    }
    Ok(time)
}

/// A time unit's name, for nanoseconds per unit (`time_unit_of`'s inverse).
fn unit_name(unit_ns: i64) -> &'static str {
    match unit_ns {
        1_000_000 => "ms",
        1_000 => "us",
        1 => "ns",
        _ => "s",
    }
}

pub(crate) fn time_unit_of(u: &str) -> Option<i64> {
    match u {
        "s" | "sec" | "secs" | "seconds" => Some(1_000_000_000),
        "ms" => Some(1_000_000),
        "us" | "µs" => Some(1_000),
        "ns" => Some(1),
        _ => None,
    }
}

/// Splits the data rows into chunks of about `target` bytes at line ends (one chunk if fields are quoted).
pub fn split(bytes: &[u8], schema: &Schema, target: usize) -> Vec<Range<usize>> {
    let (start, end) = (schema.data_start, bytes.len());
    if schema.quoted || end - start <= target {
        return std::iter::once(start..end).collect();
    }
    let mut out = Vec::new();
    let mut a = start;
    while a < end {
        let probe = (a + target).min(end);
        let b = match memchr::memchr(b'\n', &bytes[probe..]) {
            Some(i) => probe + i + 1,
            None => end,
        };
        out.push(a..b);
        a = b;
    }
    out
}

/// Parses the rows in `bytes[range]`.
pub fn parse(bytes: &[u8], range: Range<usize>, schema: &Schema) -> Rows {
    let numeric: Vec<usize> = schema.numeric_columns().map(|(i, _)| i).collect();
    let est = (range.len() / 32).max(16);
    let mut out = Rows {
        t: Vec::with_capacity(if schema.time == TimeColumn::Index { 0 } else { est }),
        columns: numeric.iter().map(|_| Vec::with_capacity(est)).collect(),
        texts: schema.text_columns().map(|_| Texts::default()).collect(),
        rows: 0,
        skipped: 0,
        quotes: false,
    };
    if schema.quoted {
        parse_rows(Records::new(schema.delimiter, &bytes[range]), schema, &numeric, &mut out);
    } else if memchr::memchr(b'"', &bytes[range.clone()]).is_some() {
        out.quotes = true;
    } else {
        parse_rows(Lines::new(schema.delimiter, &bytes[range]), schema, &numeric, &mut out);
    }
    out
}

fn parse_rows(mut rec: impl RowReader, schema: &Schema, numeric: &[usize], out: &mut Rows) {
    while rec.next() {
        if rec.is_blank() {
            continue;
        }
        let t = match schema.time {
            TimeColumn::Numeric { index, unit_ns } => {
                std::str::from_utf8(trim(rec.field(index))).ok().and_then(|s| parse_decimal(s, unit_ns))
            }
            TimeColumn::Iso { index } => std::str::from_utf8(rec.field(index)).ok().and_then(parse_iso),
            TimeColumn::Index => Some(0),
        };
        let Some(t) = t else {
            out.skipped += 1;
            continue;
        };
        if schema.time != TimeColumn::Index {
            out.t.push(t);
        }
        for (col, &i) in out.columns.iter_mut().zip(numeric) {
            col.push(match schema.time {
                // the time column as a channel: an ISO date as seconds since 1970
                TimeColumn::Iso { index } if index == i => t as f64 / 1e9,
                _ => parse_number(rec.field(i)).unwrap_or(f64::NAN),
            });
        }
        for (tx, (i, _)) in out.texts.iter_mut().zip(schema.text_columns()) {
            tx.push(rec.field(i));
        }
        out.rows += 1;
    }
}

/// Parses a whole CSV in memory (tests and fuzzing; the cache streams chunks instead).
pub fn parse_all(bytes: &[u8]) -> Result<(Schema, Rows)> {
    parse_all_with(bytes, None)
}

/// [`parse_all`] with an import profile (browser-only mode reads a CSV in memory with the import dialog's choices).
/// A resample the profile asks for is the caller's.
pub fn parse_all_with(bytes: &[u8], profile: Option<&ImportProfile>) -> Result<(Schema, Rows)> {
    let mut schema = scan_with(bytes, profile)?;
    let parts: Vec<Rows> = split(bytes, &schema, CHUNK_BYTES).into_iter().map(|r| parse(bytes, r, &schema)).collect();
    let parts = if parts.iter().any(|r| r.quotes) {
        schema.quoted = true;
        split(bytes, &schema, CHUNK_BYTES).into_iter().map(|r| parse(bytes, r, &schema)).collect()
    } else {
        parts
    };
    let mut all = Rows::default();
    for r in parts {
        if all.columns.is_empty() {
            all.columns = vec![Vec::new(); r.columns.len()];
        }
        if all.texts.is_empty() {
            all.texts = vec![Texts::default(); r.texts.len()];
        }
        all.t.extend(r.t);
        for (a, b) in all.columns.iter_mut().zip(r.columns) {
            a.extend(b);
        }
        // the chunks' texts into one dictionary per column, in file order (as the cache's writer does)
        for (a, b) in all.texts.iter_mut().zip(r.texts) {
            a.over |= b.over;
            let map: Vec<u16> = b
                .dict
                .iter()
                .map(|d| match a.dict.iter().position(|x| x == d) {
                    Some(k) => k as u16,
                    None if a.dict.len() < MAX_LABELS => {
                        a.dict.push(d.clone());
                        (a.dict.len() - 1) as u16
                    }
                    None => {
                        a.over = true;
                        u16::MAX
                    }
                })
                .collect();
            a.codes.extend(b.codes.iter().map(|&c| if c == u16::MAX { u16::MAX } else { map[c as usize] }));
        }
        all.rows += r.rows;
        all.skipped += r.skipped;
    }
    Ok((schema, all))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comment_lines_before_the_header_are_skipped() {
        let (schema, rows) = parse_all(b"# resampled to 2 Hz\n# second note\nt,v\n0,1\n0.5,2\n").unwrap();
        assert_eq!(schema.columns.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["t", "v"]);
        assert_eq!(rows.rows, 2);
    }
    use proptest::prelude::Just;

    #[test]
    fn nasty_headers() {
        let csv = "time_s,Speed [m/s],Temp (°C),Motor.RPM,\"Note, quoted\",accel[0],Flight Mode,Speed [m/s],MixedCase  ,\n\
                   0.00,10.0,25.0,3000,N/A,0.0,IDLE,11.0,0,\n\
                   0.01,10.5,,3001,ok,0.05,IDLE,11.5,1,\n";
        let (s, rows) = parse_all(csv.as_bytes()).unwrap();
        let names: Vec<_> = s.columns.iter().map(|c| (c.name.as_str(), c.unit.as_deref(), c.kind)).collect();
        assert_eq!(
            names,
            [
                ("time_s", Some("s"), Kind::Time),
                ("Speed", Some("m/s"), Kind::Number),
                ("Temp", Some("°C"), Kind::Number),
                ("Motor.RPM", None, Kind::Number),
                ("Note, quoted", None, Kind::Text),
                ("accel[0]", None, Kind::Number),
                ("Flight Mode", None, Kind::Text),
                ("Speed (2)", Some("m/s"), Kind::Number),
                ("MixedCase", None, Kind::Number),
                ("column 10", None, Kind::Number),
            ]
        );
        assert_eq!(s.time, TimeColumn::Numeric { index: 0, unit_ns: 1_000_000_000 });
        assert!(!s.quoted); // the only quotes are in the header
        assert_eq!(rows.t, [0, 10_000_000]);
        // the numeric columns: the time column first (as written), then Speed, then Temp
        assert_eq!(rows.columns[0], [0.0, 0.01]);
        assert_eq!(rows.columns[1], [10.0, 10.5]);
        assert!(rows.columns[2][1].is_nan());
    }

    #[test]
    fn units_and_delimiters() {
        let (s, rows) = parse_all(b"t_ms;value\n0;1,5\n20;2\n").unwrap();
        assert_eq!(s.delimiter, b';');
        assert_eq!(s.time, TimeColumn::Numeric { index: 0, unit_ns: 1_000_000 });
        assert_eq!(rows.t, [0, 20_000_000]);
        // decimal commas aren't read as numbers yet, so the column is text
        assert_eq!(s.columns[1].kind, Kind::Text);
        let (s, _) = parse_all(b"time [ms]\tv\n1\t2\n").unwrap();
        assert_eq!(s.delimiter, b'\t');
        assert_eq!(s.time, TimeColumn::Numeric { index: 0, unit_ns: 1_000_000 });
    }

    #[test]
    fn iso_dates_and_no_time() {
        let (s, rows) = parse_all(b"Date,Close\n2023-01-03,150.69\n2023-01-04,148.18\n").unwrap();
        assert_eq!(s.time, TimeColumn::Iso { index: 0 });
        assert_eq!(rows.t[1] - rows.t[0], 86_400_000_000_000);
        let (s, rows) = parse_all(b"alpha,beta\n0.0,1.0\n0.1,0.9\n\n").unwrap();
        assert_eq!(s.time, TimeColumn::Index);
        assert_eq!((rows.rows, rows.t.len()), (2, 0));
    }

    #[test]
    fn bad_times_are_skipped() {
        let mut csv = String::from("time,v\n");
        for i in 0..20 {
            csv.push_str(&format!("{i},{i}\n"));
        }
        csv.push_str("bad,2\n");
        let (_, rows) = parse_all(csv.as_bytes()).unwrap();
        assert_eq!((rows.t.len(), rows.skipped), (20, 1));
    }

    proptest::proptest! {
        /// The memchr fast path reads unquoted data exactly as the general CSV reader does.
        #[test]
        fn fast_path_matches_csv_core(
            rows in proptest::collection::vec(
                proptest::collection::vec(
                    proptest::prop_oneof![
                        "-?[0-9]{1,6}(\\.[0-9]{0,4})?", Just(String::new()), Just("N/A".to_string()),
                        Just(" 7 ".to_string()), Just("1e3".to_string()), Just("x".to_string()),
                    ],
                    0..5,
                ),
                0..40,
            ),
            crlf in proptest::bool::ANY,
        ) {
            let nl = if crlf { "\r\n" } else { "\n" };
            let mut csv = format!("time,a,b,c{nl}");
            for (i, r) in rows.iter().enumerate() {
                csv.push_str(&format!("{i}"));
                for f in r {
                    csv.push(',');
                    csv.push_str(f);
                }
                csv.push_str(nl);
                if i % 7 == 3 {
                    csv.push_str(nl); // blank line
                }
            }
            let b = csv.as_bytes();
            let mut schema = scan(b).unwrap();
            proptest::prop_assume!(!schema.quoted);
            let fast = parse(b, schema.data_start..b.len(), &schema);
            schema.quoted = true;
            let general = parse(b, schema.data_start..b.len(), &schema);
            proptest::prop_assert_eq!(fast.t, general.t);
            proptest::prop_assert_eq!(fast.rows, general.rows);
            for (x, y) in fast.columns.iter().zip(&general.columns) {
                proptest::prop_assert_eq!(x.len(), y.len());
                for (p, q) in x.iter().zip(y) {
                    proptest::prop_assert!(p == q || (p.is_nan() && q.is_nan()), "{} vs {}", p, q);
                }
            }
        }
    }

    #[test]
    fn quotes_past_the_sample_switch_to_the_general_reader() {
        let mut csv = String::from("time,v,note\n");
        for i in 0..20_000 {
            csv.push_str(&format!("{i},{i},x\n"));
        }
        csv.push_str("20000,1,\"two\nlines\"\n20001,2,y\n");
        let b = csv.as_bytes();
        assert!(!scan(b).unwrap().quoted);
        let (schema, rows) = parse_all(b).unwrap();
        assert!(schema.quoted);
        assert_eq!(rows.rows, 20_002);
        assert_eq!(*rows.t.last().unwrap(), 20_001_000_000_000);
    }

    /// Coverage (Nov 24): a quoted field longer than the reader's first buffer and a header wider than its first
    /// field list make it grow, and nothing is lost.
    #[test]
    fn the_quoted_reader_grows_for_long_fields_and_wide_rows() {
        let names: Vec<String> = (0..100).map(|i| format!("c{i}")).collect();
        let long = "x".repeat(10_000);
        let row = |t: usize| {
            format!("{t},{},\"{long}\"\n", (1..99).map(|i| (i * t).to_string()).collect::<Vec<_>>().join(","))
        };
        let csv = format!("{}\n{}{}", names.join(","), row(0), row(1));
        let (schema, rows) = parse_all(csv.as_bytes()).unwrap();
        assert!(schema.quoted);
        assert_eq!(schema.columns.len(), 100);
        assert_eq!(rows.rows, 2);
        // c98 is the 98th number of the row (c0 is the time)
        let c98 = schema.columns.iter().filter(|c| c.kind == Kind::Number).count() - 1;
        assert_eq!(rows.columns[c98], [0.0, 98.0]);
    }

    /// A text column with more than MAX_LABELS different texts is left out, within a chunk and across chunks, and a
    /// file of several chunks keeps one dictionary in file order (coverage, Nov 24).
    #[test]
    fn text_columns_past_the_label_limit_are_left_out() {
        let mut csv = String::from("t,mode\n");
        for i in 0..(MAX_LABELS + 44) {
            csv.push_str(&format!("{i},m{i}\n"));
        }
        let (_, rows) = parse_all(csv.as_bytes()).unwrap();
        assert!(rows.texts[0].over, "{} labels", rows.texts[0].dict.len());

        // two chunks' texts merged as the cache's writer does: the overflow is noted and gets no label
        let chunk = |from: usize, to: usize| Texts {
            dict: (from..to).map(|i| format!("m{i}")).collect(),
            codes: (0..(to - from) as u16).collect(),
            over: false,
        };
        let mut labels = Labels::default();
        assert_eq!(labels.absorb(&chunk(0, 200))[199], 199.0);
        let second = labels.absorb(&chunk(150, 300));
        assert_eq!(second[0], 150.0, "a text already seen keeps its code");
        assert_eq!(second[105], 255.0, "the last that fits");
        assert!(second[106].is_nan() && labels.over);

        // a file of several chunks: one dictionary, in the order the texts first appear
        let mut big = String::from("t,mode,v\n");
        let modes = ["IDLE", "TAXI", "CLIMB"];
        let mut i = 0usize;
        while big.len() < 2 * CHUNK_BYTES + 1000 {
            big.push_str(&format!("{i},{},{}\n", modes[(i / 100_000) % 3], i % 7));
            i += 1;
        }
        let (_, rows) = parse_all(big.as_bytes()).unwrap();
        assert_eq!(rows.rows, i);
        assert_eq!(rows.texts[0].dict, modes);
        assert!(!rows.texts[0].over);
        assert_eq!(rows.texts[0].codes[i - 1] as usize, (i - 1) / 100_000 % 3);
    }

    #[test]
    fn an_empty_file_has_no_header_and_header_names_skip_comments() {
        assert!(scan(b"").unwrap_err().to_string().contains("no header row"));
        assert_eq!(header_names(b"# exported by a logger\ntime [s],alt\n0,1\n").unwrap(), ["time", "alt"]);
    }

    /// An import profile's choices of time column and kind (coverage, Nov 24).
    #[test]
    fn a_profile_picks_the_time_column_its_unit_and_kinds() {
        let csv = b"stamp [ms],alt,code\n0,10,1\n500,11,2\n1000,12,3\n";
        let with = |time: TimeChoice, columns: Vec<crate::profile::ColumnChoice>| {
            scan_with(csv, Some(&ImportProfile { time, columns, ..Default::default() }))
        };
        let col = |name: &str, unit: Option<&str>| TimeChoice::Column { name: name.into(), unit: unit.map(Into::into) };
        // the unit from the profile, then from the header's own unit
        assert_eq!(
            with(col("alt", Some("us")), vec![]).unwrap().time,
            TimeColumn::Numeric { index: 1, unit_ns: 1_000 }
        );
        assert_eq!(
            with(col("stamp", None), vec![]).unwrap().time,
            TimeColumn::Numeric { index: 0, unit_ns: 1_000_000 }
        );
        assert!(with(col("alt", Some("fortnights")), vec![]).unwrap_err().to_string().contains("unknown time unit"));
        assert_eq!(with(TimeChoice::None, vec![]).unwrap().time, TimeColumn::Index);
        // a number column read as text, and the old time column becomes a number when another is chosen
        let text =
            crate::profile::ColumnChoice { source: "code".into(), kind: Some(ColumnKind::Text), ..Default::default() };
        let s = with(col("alt", None), vec![text]).unwrap();
        let kinds: Vec<Kind> = s.columns.iter().map(|c| c.kind).collect();
        assert_eq!(kinds, [Kind::Number, Kind::Time, Kind::Text]);
    }

    #[test]
    fn chunked_equals_whole() {
        let mut csv = String::from("time,a,b\n");
        for i in 0..5000 {
            csv.push_str(&format!("{}.{:03},{},{}\n", i / 1000, i % 1000, i, -i));
        }
        let b = csv.as_bytes();
        let s = scan(b).unwrap();
        let mut t = Vec::new();
        for r in split(b, &s, 1000) {
            assert_eq!(b[r.end - 1], b'\n');
            t.extend(parse(b, r, &s).t);
        }
        assert_eq!(t, parse_all(b).unwrap().1.t);
        assert_eq!(t.len(), 5000);
    }
}

/// What the import dialog shows about a CSV file: its columns as detected, the first rows as text, and the time
/// and rate it would use.
#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct Inspection {
    /// The key import profiles are found by (see [`crate::profile::header_key`]).
    pub header_key: String,
    pub delimiter: char,
    pub columns: Vec<InspectedColumn>,
    /// Index into `columns` of the detected time column.
    pub time: Option<usize>,
    /// `s`, `ms`, `us`, `ns` or `iso` for the detected time column.
    pub time_unit: Option<&'static str>,
    /// The first rows, as the file spells them (up to 8).
    pub preview: Vec<Vec<String>>,
    /// Rows in the file: counted when the whole file was read, else estimated from the size.
    pub rows: usize,
    pub rows_exact: bool,
    /// The recorded rate from the median step of the first times, when there is a time column.
    pub rate_hz: Option<f64>,
    /// A file of arrays (`HDF5` or `MAT`), not a CSV: its columns are arrays, and `rows` the length of the most
    /// common ones (see [`crate::arrays::inspect`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub format: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, serde::Serialize)]
pub struct InspectedColumn {
    pub source: String,
    pub name: String,
    pub unit: Option<String>,
    /// `number`, `text` or `time`.
    pub kind: &'static str,
    /// A text column: the different texts in the rows read (more than [`MAX_LABELS`]: it will be left out).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub texts: Option<usize>,
    /// An array's length (files of arrays only): one of another length than the time's is left out.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub len: Option<usize>,
}

/// Inspects the start of a CSV file (`head`: its first bytes, cut at a line end; `file_len`: the whole file's size).
pub fn inspect(head: &[u8], file_len: u64) -> Result<Inspection> {
    let schema = scan(head)?;
    let mut rec = Records::new(schema.delimiter, &head[schema.data_start..]);
    let mut preview = Vec::new();
    let mut rows = 0usize;
    let mut times: Vec<i64> = Vec::new();
    let text_cols: Vec<usize> = schema.text_columns().map(|(i, _)| i).collect();
    let mut seen: Vec<std::collections::HashSet<Vec<u8>>> = text_cols.iter().map(|_| Default::default()).collect();
    while rec.next() {
        if rec.is_blank() {
            continue;
        }
        rows += 1;
        for (s, &i) in seen.iter_mut().zip(&text_cols) {
            let cell = trim(rec.field(i));
            if !cell.is_empty() && s.len() <= MAX_LABELS {
                s.insert(cell.to_vec());
            }
        }
        if preview.len() < 8 {
            preview.push(
                (0..schema.columns.len()).map(|i| String::from_utf8_lossy(rec.field(i)).trim().to_owned()).collect(),
            );
        }
        if times.len() < 1000 {
            let t = match schema.time {
                TimeColumn::Numeric { index, unit_ns } => {
                    std::str::from_utf8(trim(rec.field(index))).ok().and_then(|s| parse_decimal(s, unit_ns))
                }
                TimeColumn::Iso { index } => std::str::from_utf8(rec.field(index)).ok().and_then(parse_iso),
                TimeColumn::Index => None,
            };
            times.extend(t);
        }
    }
    let exact = head.len() as u64 >= file_len;
    if !exact && !head.is_empty() {
        rows = (rows as f64 * file_len as f64 / head.len() as f64) as usize;
    }
    let mut steps: Vec<i64> = times.windows(2).map(|w| w[1] - w[0]).filter(|&d| d > 0).collect();
    steps.sort_unstable();
    let rate_hz = steps.get(steps.len() / 2).map(|&d| 1e9 / d as f64);
    let (time, time_unit) = match schema.time {
        TimeColumn::Numeric { index, unit_ns } => (
            Some(index),
            Some(match unit_ns {
                1_000_000_000 => "s",
                1_000_000 => "ms",
                1_000 => "us",
                _ => "ns",
            }),
        ),
        TimeColumn::Iso { index } => (Some(index), Some("iso")),
        TimeColumn::Index => (None, None),
    };
    let names: Vec<String> = schema.columns.iter().map(|c| c.source.clone()).collect();
    Ok(Inspection {
        header_key: crate::profile::header_key(&names),
        delimiter: schema.delimiter as char,
        columns: schema
            .columns
            .iter()
            .enumerate()
            .map(|(i, c)| InspectedColumn {
                texts: text_cols.iter().position(|&k| k == i).map(|k| seen[k].len()),
                len: None,
                source: c.source.clone(),
                name: c.name.clone(),
                unit: c.unit.clone(),
                kind: match c.kind {
                    Kind::Number => "number",
                    Kind::Time => "time",
                    Kind::Text | Kind::Skip => "text",
                },
            })
            .collect(),
        time,
        time_unit,
        preview,
        rows,
        rows_exact: exact,
        rate_hz: if time.is_some() { rate_hz } else { None },
        format: None,
    })
}

/// Inspects a CSV file for the import dialog: reads its first 4 MB.
pub fn inspect_file(path: &Path) -> Result<Inspection> {
    use std::io::Read;
    const HEAD: usize = 4 << 20;
    let file = std::fs::File::open(path).map_err(crate::error::io_err(path))?;
    let len = file.metadata().map_err(crate::error::io_err(path))?.len();
    let mut head = Vec::new();
    file.take(HEAD as u64).read_to_end(&mut head).map_err(crate::error::io_err(path))?;
    if (head.len() as u64) < len
        && let Some(end) = memchr::memrchr(b'\n', &head)
    {
        head.truncate(end + 1);
    }
    inspect(&head, len)
}
