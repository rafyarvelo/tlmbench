//! Stress recordings (`--stress`): files shaped to push the readers, not to look nice. Each case is a folder of the
//! same kind of trouble in every format it applies to: CSV, Parquet, fixed-width binary and packets, with the
//! descriptors in the folder's `.tlmbench/decoders/` (so the app and the CLI find them) and, at the top,
//! `expected.json`: what was written and what a reader should report. Nothing is stored in the repo; `--preset`
//! picks the size (small: seconds and megabytes, for a quick look or a test; large: gigabytes; huge: tens of them).
//!
//! | Case | What it pushes |
//! | --- | --- |
//! | `long` | many rows: CSV, Parquet (many row groups), fixed-width and zstd packets |
//! | `wide` | 2,000 channels (and some text columns) in CSV, Parquet and 8 KB fixed-width records |
//! | `no-time` | no time at all: the x axis is the row number |
//! | `resets` | power cycles: uptime that starts again at 0, a real-time clock that falls back to 2000 until GPS sets it, a tick counter that resets |
//! | `mixed` | packet types in one file: compressed packets of three types and one no type claims, and fixed frames of two sizes |
//! | `damaged` | broken files: ragged and unparsable CSV rows, a header again mid-file, quotes found late, packets with bad checksums, junk and cut short, a Parquet file with no footer |
//!
//! Everything is the same for a given `--seed`, `--start` and `--preset`.

use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use arrow_array::{
    ArrayRef, Float32Array, Float64Array, RecordBatch, StringArray, TimestampNanosecondArray, UInt32Array,
};
use arrow_schema::{DataType, Field as ArrowField, Schema, TimeUnit as ArrowUnit};
use clap::ValueEnum;
use parquet::arrow::ArrowWriter;
use parquet::basic::{Compression as ParquetCompression, ZstdLevel};
use parquet::file::properties::WriterProperties;
use serde_json::{Value, json};
use tlmbench_decode::descriptor::{Descriptor, Packets};
use tlmbench_decode::packets::encode_packet;

use crate::{Rng, progress, push_fixed4, push_uint};

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Case {
    /// Every case
    All,
    Long,
    Wide,
    NoTime,
    Resets,
    Mixed,
    Damaged,
}

const CASES: [Case; 6] = [Case::Long, Case::Wide, Case::NoTime, Case::Resets, Case::Mixed, Case::Damaged];

impl Case {
    fn dir(self) -> &'static str {
        match self {
            Case::All => "",
            Case::Long => "long",
            Case::Wide => "wide",
            Case::NoTime => "no-time",
            Case::Resets => "resets",
            Case::Mixed => "mixed",
            Case::Damaged => "damaged",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum Preset {
    /// A few MB a case, seconds to write: a quick look, and the tests
    Small,
    /// About 250 times small: 1 to 3 GB a file
    Large,
    /// About 2,500 times small: 10 to 30 GB a file (check the free space first)
    Huge,
}

impl Preset {
    fn scale(self) -> u64 {
        match self {
            Preset::Small => 1,
            Preset::Large => 250,
            Preset::Huge => 2500,
        }
    }

    /// Power cycles in the `resets` files.
    fn cycles(self) -> u64 {
        match self {
            Preset::Small => 20,
            Preset::Large => 500,
            Preset::Huge => 5000,
        }
    }
}

/// Rows of each case at `small` (the other presets multiply them).
const LONG_ROWS: u64 = 200_000;
const WIDE_ROWS: u64 = 400;
const WIDE_CHANNELS: usize = 2000;
const NO_TIME_ROWS: u64 = 100_000;
const RESET_ROWS: u64 = 100_000;
const MIXED_IMU: u64 = 200_000;
const DAMAGED_ROWS: u64 = 100_000;

/// What a run writes: the files and what a reader should find in each (`expected.json`).
pub struct Stress {
    out: PathBuf,
    preset: Preset,
    seed: u64,
    /// The first sample's time, nanoseconds since 1970.
    t0: i64,
    files: Vec<Value>,
}

/// Writes the cases into `out` (a folder each) and `out/expected.json`.
pub fn write(out: &Path, cases: &[Case], preset: Preset, seed: u64, t0: i64) -> io::Result<()> {
    let mut s = Stress { out: out.to_owned(), preset, seed, t0, files: Vec::new() };
    let cases: Vec<Case> = if cases.contains(&Case::All) { CASES.to_vec() } else { cases.to_vec() };
    for c in cases {
        let started = Instant::now();
        fs::create_dir_all(s.out.join(c.dir()))?;
        match c {
            Case::Long => s.long()?,
            Case::Wide => s.wide()?,
            Case::NoTime => s.no_time()?,
            Case::Resets => s.resets()?,
            Case::Mixed => s.mixed()?,
            Case::Damaged => s.damaged()?,
            Case::All => unreachable!("expanded above"),
        }
        eprintln!("{}: {:.1} s", c.dir(), started.elapsed().as_secs_f64());
    }
    let doc = json!({
        "preset": format!("{preset:?}").to_lowercase(),
        "seed": seed,
        "t0_ns": t0,
        "files": s.files,
    });
    fs::write(out.join("expected.json"), serde_json::to_string_pretty(&doc)? + "\n")?;
    Ok(())
}

/// A sine per channel (period 30 s × (k + 1), amplitude 10) plus noise of ±0.5.
fn wave(rng: &mut Rng, k: usize, t_s: f64) -> f32 {
    (10.0 * (std::f64::consts::TAU * t_s / (30.0 * (k + 1) as f64)).sin() + rng.unit() - 0.5) as f32
}

/// `us` microseconds as seconds with six decimals.
fn push_secs_us(buf: &mut Vec<u8>, us: i64) {
    if us < 0 {
        buf.push(b'-');
    }
    let u = us.unsigned_abs();
    push_uint(buf, u / 1_000_000);
    buf.push(b'.');
    let f = u % 1_000_000;
    let mut d = [b'0'; 6];
    let mut x = f;
    for slot in d.iter_mut().rev() {
        *slot = b'0' + (x % 10) as u8;
        x /= 10;
    }
    buf.extend_from_slice(&d);
}

/// `ns` since 1970 as ISO 8601 UTC with milliseconds: `2026-01-01T00:00:00.000Z`.
fn iso_ms(ns: i64) -> String {
    let ms = ns.div_euclid(1_000_000);
    let (days, rem) = (ms.div_euclid(86_400_000), ms.rem_euclid(86_400_000));
    // civil from days (Howard Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    let (h, mi, s, f) = (rem / 3_600_000, rem / 60_000 % 60, rem / 1000 % 60, rem % 1000);
    format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}.{f:03}Z")
}

/// How many times would go backwards for a reader that holds each row at the latest time so far (`backwards.rs`).
fn backwards(times: impl Iterator<Item = i64>) -> u64 {
    let (mut max, mut n) = (i64::MIN, 0);
    for t in times {
        if t < max {
            n += 1;
        } else {
            max = t;
        }
    }
    n
}

fn csv_writer(path: &Path) -> io::Result<BufWriter<File>> {
    Ok(BufWriter::with_capacity(8 << 20, File::create(path)?))
}

fn parquet_writer(path: &Path, schema: &Arc<Schema>, row_group: usize) -> io::Result<ArrowWriter<File>> {
    let props = WriterProperties::builder()
        .set_compression(ParquetCompression::ZSTD(ZstdLevel::default()))
        .set_max_row_group_row_count(Some(row_group))
        .build();
    ArrowWriter::try_new(File::create(path)?, schema.clone(), Some(props)).map_err(io::Error::other)
}

fn write_batch(w: &mut ArrowWriter<File>, schema: &Arc<Schema>, cols: Vec<ArrayRef>) -> io::Result<()> {
    let batch = RecordBatch::try_new(schema.clone(), cols).map_err(io::Error::other)?;
    w.write(&batch).map_err(io::Error::other)
}

/// Parses and checks a descriptor written for a case, and saves it in the folder's `.tlmbench/decoders/`.
fn save_descriptor(dir: &Path, name: &str, text: &str) -> io::Result<Descriptor> {
    let d = Descriptor::parse(text).map_err(|e| io::Error::other(format!("{name}: {e}")))?;
    d.validate().map_err(|e| io::Error::other(format!("{name}: {e}")))?;
    let decoders = dir.join(".tlmbench").join("decoders");
    fs::create_dir_all(&decoders)?;
    fs::write(decoders.join(format!("{name}.toml")), text)?;
    Ok(d)
}

fn packets_of(d: &Descriptor) -> &Packets {
    d.packets.as_ref().expect("a packet descriptor")
}

fn size_of(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

impl Stress {
    fn dir(&self, c: Case) -> PathBuf {
        self.out.join(c.dir())
    }

    fn rng(&self, salt: u64) -> Rng {
        Rng((self.seed ^ salt.wrapping_mul(0xA24B_AED4_963E_E407)).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    /// Notes a written file in `expected.json` (and prints it).
    fn done(&mut self, path: &Path, what: Value) {
        let rel = path.strip_prefix(&self.out).unwrap_or(path).to_string_lossy().replace('\\', "/");
        let bytes = size_of(path);
        eprint!("\r{:60}\r", "");
        println!("{} ({:.1} MB)", path.display(), bytes as f64 / 1e6);
        let mut v = json!({ "file": rel, "bytes": bytes });
        if let (Value::Object(a), Value::Object(b)) = (&mut v, what) {
            a.extend(b);
        }
        self.files.push(v);
    }

    // ---- long: many rows -------------------------------------------------------------------------------------------

    fn long(&mut self) -> io::Result<()> {
        let dir = self.dir(Case::Long);
        let rows = LONG_ROWS * self.preset.scale();
        let ch = 4;
        let t0_us = self.t0 / 1000;
        let at = |i: u64| t0_us + i as i64 * 1000; // 1 kHz

        // CSV: time in seconds since 1970 with microseconds
        let path = dir.join("long.csv");
        let (mut w, mut rng, started) = (csv_writer(&path)?, self.rng(1), Instant::now());
        writeln!(w, "time_s,ch_0 [V],ch_1 [V],ch_2 [V],ch_3 [V]")?;
        let mut line = Vec::with_capacity(64);
        for i in 0..rows {
            line.clear();
            push_secs_us(&mut line, at(i));
            for k in 0..ch {
                line.push(b',');
                push_fixed4(&mut line, wave(&mut rng, k, i as f64 / 1000.0));
            }
            line.push(b'\n');
            w.write_all(&line)?;
            progress("long.csv", i, rows, started);
        }
        w.flush()?;
        self.done(&path, json!({ "rows": rows, "channels": ch, "rate_hz": 1000, "time": "time_s" }));

        // Parquet: a nanosecond timestamp column, row groups of 100k rows
        let path = dir.join("long.parquet");
        let mut fields =
            vec![ArrowField::new("time", DataType::Timestamp(ArrowUnit::Nanosecond, Some("UTC".into())), false)];
        fields.extend((0..ch).map(|k| ArrowField::new(format!("ch_{k} [V]"), DataType::Float32, false)));
        let schema = Arc::new(Schema::new(fields));
        let (mut w, mut rng, started) = (parquet_writer(&path, &schema, 100_000)?, self.rng(1), Instant::now());
        let batch = 65_536u64;
        let mut i = 0;
        while i < rows {
            let n = batch.min(rows - i);
            let t: Vec<i64> = (i..i + n).map(|j| at(j) * 1000).collect();
            let mut vals: Vec<Vec<f32>> = (0..ch).map(|_| Vec::with_capacity(n as usize)).collect();
            for j in i..i + n {
                for (k, v) in vals.iter_mut().enumerate() {
                    v.push(wave(&mut rng, k, j as f64 / 1000.0));
                }
            }
            let mut cols: Vec<ArrayRef> = vec![Arc::new(TimestampNanosecondArray::from(t).with_timezone("UTC"))];
            cols.extend(vals.into_iter().map(|v| Arc::new(Float32Array::from(v)) as ArrayRef));
            write_batch(&mut w, &schema, cols)?;
            progress("long.parquet", i, rows, started);
            i += n;
        }
        w.close().map_err(io::Error::other)?;
        self.done(
            &path,
            json!({ "rows": rows, "channels": ch, "rate_hz": 1000, "row_groups": rows.div_ceil(100_000) }),
        );

        // fixed-width: a 64-byte file header, then 24-byte records (u64 microseconds since 1970, four f32)
        save_descriptor(
            &dir,
            "long-fixed",
            "schema = 1\nname = \"Stress long (fixed-width)\"\nfiles = [\"long.bin\"]\nendian = \"little\"\nheader_size = 64\nrecord_size = 24\n\n[time]\nsource = \"field\"\nfield = \"t_us\"\nunit = \"us\"\nchannel = false\n\n[[fields]]\nname = \"t_us\"\ntype = \"u64\"\noffset = 0\n\n[[fields]]\nname = \"ch_0\"\ntype = \"f32\"\noffset = 8\nunit = \"V\"\n\n[[fields]]\nname = \"ch_1\"\ntype = \"f32\"\noffset = 12\nunit = \"V\"\n\n[[fields]]\nname = \"ch_2\"\ntype = \"f32\"\noffset = 16\nunit = \"V\"\n\n[[fields]]\nname = \"ch_3\"\ntype = \"f32\"\noffset = 20\nunit = \"V\"\n",
        )?;
        let path = dir.join("long.bin");
        let (mut w, mut rng, started) = (csv_writer(&path)?, self.rng(1), Instant::now());
        let mut header = [0u8; 64];
        header[..8].copy_from_slice(b"STRESS01");
        w.write_all(&header)?;
        for i in 0..rows {
            w.write_all(&(at(i) as u64).to_le_bytes())?;
            for k in 0..ch {
                w.write_all(&wave(&mut rng, k, i as f64 / 1000.0).to_le_bytes())?;
            }
            progress("long.bin", i, rows, started);
        }
        w.flush()?;
        self.done(&path, json!({ "rows": rows, "channels": ch, "rate_hz": 1000, "descriptor": "long-fixed" }));

        // packets: zstd payloads of 1,000 such records, CRC-32
        let desc = save_descriptor(
            &dir,
            "long-packets",
            &packet_descriptor("Stress long (zstd packets)", "long.zstd.bin", "zstd"),
        )?;
        let path = dir.join("long.zstd.bin");
        let (mut w, mut rng, started) = (csv_writer(&path)?, self.rng(1), Instant::now());
        let p = packets_of(&desc);
        let mut payload = Vec::with_capacity(1000 * 24);
        let mut seq = 0u64;
        for i in 0..rows {
            payload.extend_from_slice(&(at(i) as u64).to_le_bytes());
            for k in 0..ch {
                payload.extend_from_slice(&wave(&mut rng, k, i as f64 / 1000.0).to_le_bytes());
            }
            if payload.len() == 1000 * 24 || i + 1 == rows {
                w.write_all(&packet(p, 1, seq, &payload)?)?;
                payload.clear();
                seq += 1;
            }
            progress("long.zstd.bin", i, rows, started);
        }
        w.flush()?;
        self.done(&path, json!({ "rows": rows, "channels": ch, "packets": seq, "descriptor": "long-packets" }));
        Ok(())
    }

    // ---- wide: 2,000 channels ----------------------------------------------------------------------------------------

    fn wide(&mut self) -> io::Result<()> {
        let dir = self.dir(Case::Wide);
        let rows = WIDE_ROWS * self.preset.scale();
        let ch = WIDE_CHANNELS;
        // 20 buses of 100 cells; each bus also has a text state column (left out of the channels)
        let name = |k: usize| format!("bus{:02}.cell{:03}", k / 100, k % 100);
        let t0_us = self.t0 / 1000;
        let at = |i: u64| t0_us + i as i64 * 10_000; // 100 Hz
        let state = |rng: &mut Rng| if rng.next().is_multiple_of(50) { "WARN" } else { "OK" };

        let path = dir.join("wide.csv");
        let (mut w, mut rng, started) = (csv_writer(&path)?, self.rng(2), Instant::now());
        let mut header = String::from("time_s");
        for k in 0..ch {
            header.push_str(&format!(",{} [V]", name(k)));
            if k % 100 == 99 {
                header.push_str(&format!(",bus{:02}.state", k / 100));
            }
        }
        writeln!(w, "{header}")?;
        let mut line = Vec::with_capacity(12 * ch);
        for i in 0..rows {
            line.clear();
            push_secs_us(&mut line, at(i));
            for k in 0..ch {
                line.push(b',');
                push_fixed4(&mut line, 3.7 + wave(&mut rng, k % 7, i as f64 / 100.0) / 50.0);
                if k % 100 == 99 {
                    line.push(b',');
                    line.extend_from_slice(state(&mut rng).as_bytes());
                }
            }
            line.push(b'\n');
            w.write_all(&line)?;
            progress("wide.csv", i, rows, started);
        }
        w.flush()?;
        self.done(&path, json!({ "rows": rows, "channels": ch, "text_columns": ch / 100, "rate_hz": 100 }));

        // Parquet: row groups small enough to hold in memory (16k rows × 2,000 f32 = 128 MB)
        let path = dir.join("wide.parquet");
        let mut fields =
            vec![ArrowField::new("time", DataType::Timestamp(ArrowUnit::Nanosecond, Some("UTC".into())), false)];
        for k in 0..ch {
            fields.push(ArrowField::new(format!("{} [V]", name(k)), DataType::Float32, false));
            if k % 100 == 99 {
                fields.push(ArrowField::new(format!("bus{:02}.state", k / 100), DataType::Utf8, false));
            }
        }
        let schema = Arc::new(Schema::new(fields));
        let (mut w, mut rng, started) = (parquet_writer(&path, &schema, 16_384)?, self.rng(2), Instant::now());
        let mut i = 0;
        while i < rows {
            let n = 4096u64.min(rows - i);
            let t: Vec<i64> = (i..i + n).map(|j| at(j) * 1000).collect();
            let mut vals: Vec<Vec<f32>> = (0..ch).map(|_| Vec::with_capacity(n as usize)).collect();
            let mut states: Vec<Vec<&str>> = (0..ch / 100).map(|_| Vec::with_capacity(n as usize)).collect();
            for j in i..i + n {
                for k in 0..ch {
                    vals[k].push(3.7 + wave(&mut rng, k % 7, j as f64 / 100.0) / 50.0);
                    if k % 100 == 99 {
                        states[k / 100].push(state(&mut rng));
                    }
                }
            }
            let mut cols: Vec<ArrayRef> = vec![Arc::new(TimestampNanosecondArray::from(t).with_timezone("UTC"))];
            let mut states = states.into_iter();
            for (k, v) in vals.into_iter().enumerate() {
                cols.push(Arc::new(Float32Array::from(v)));
                if k % 100 == 99 {
                    cols.push(Arc::new(StringArray::from(states.next().unwrap())));
                }
            }
            write_batch(&mut w, &schema, cols)?;
            progress("wide.parquet", i, rows, started);
            i += n;
        }
        w.close().map_err(io::Error::other)?;
        self.done(&path, json!({ "rows": rows, "channels": ch, "text_columns": ch / 100, "rate_hz": 100 }));

        // fixed-width: 8,008-byte records (u64 microseconds, 2,000 f32), each channel with its bus as category
        let mut text = String::from(
            "schema = 1\nname = \"Stress wide (fixed-width)\"\nfiles = [\"wide.bin\"]\nendian = \"little\"\nrecord_size = ",
        );
        text.push_str(&format!(
            "{}\n\n[time]\nsource = \"field\"\nfield = \"t_us\"\nunit = \"us\"\nchannel = false\n\n[[fields]]\nname = \"t_us\"\ntype = \"u64\"\noffset = 0\n",
            8 + 4 * ch
        ));
        for k in 0..ch {
            text.push_str(&format!(
                "\n[[fields]]\nname = \"{}\"\ntype = \"f32\"\noffset = {}\nunit = \"V\"\ncategory = \"bus{:02}\"\n",
                name(k),
                8 + 4 * k,
                k / 100
            ));
        }
        save_descriptor(&dir, "wide-fixed", &text)?;
        let path = dir.join("wide.bin");
        let (mut w, mut rng, started) = (csv_writer(&path)?, self.rng(2), Instant::now());
        for i in 0..rows {
            w.write_all(&(at(i) as u64).to_le_bytes())?;
            for k in 0..ch {
                w.write_all(&(3.7 + wave(&mut rng, k % 7, i as f64 / 100.0) / 50.0).to_le_bytes())?;
            }
            progress("wide.bin", i, rows, started);
        }
        w.flush()?;
        self.done(&path, json!({ "rows": rows, "channels": ch, "rate_hz": 100, "descriptor": "wide-fixed" }));
        Ok(())
    }

    // ---- no-time: nothing says when ------------------------------------------------------------------------------

    fn no_time(&mut self) -> io::Result<()> {
        let dir = self.dir(Case::NoTime);
        let rows = NO_TIME_ROWS * self.preset.scale();
        // no name a reader takes for a time (time, t, timestamp, date, …)
        let names = ["pressure [kPa]", "flow [L/min]", "valve", "inlet_c", "outlet_c", "v1", "v2", "v3"];
        let ch = names.len();

        let path = dir.join("no-time.csv");
        let (mut w, mut rng, started) = (csv_writer(&path)?, self.rng(3), Instant::now());
        writeln!(w, "{}", names.join(","))?;
        let mut line = Vec::with_capacity(96);
        for i in 0..rows {
            line.clear();
            for k in 0..ch {
                if k > 0 {
                    line.push(b',');
                }
                push_fixed4(&mut line, wave(&mut rng, k, i as f64 / 100.0));
            }
            line.push(b'\n');
            w.write_all(&line)?;
            progress("no-time.csv", i, rows, started);
        }
        w.flush()?;
        self.done(&path, json!({ "rows": rows, "channels": ch, "time": "none: the row number" }));

        let path = dir.join("no-time.parquet");
        let schema = Arc::new(Schema::new(
            names.iter().map(|n| ArrowField::new(*n, DataType::Float32, false)).collect::<Vec<_>>(),
        ));
        let (mut w, mut rng, started) = (parquet_writer(&path, &schema, 100_000)?, self.rng(3), Instant::now());
        let mut i = 0;
        while i < rows {
            let n = 65_536u64.min(rows - i);
            let mut vals: Vec<Vec<f32>> = (0..ch).map(|_| Vec::with_capacity(n as usize)).collect();
            for j in i..i + n {
                for (k, v) in vals.iter_mut().enumerate() {
                    v.push(wave(&mut rng, k, j as f64 / 100.0));
                }
            }
            write_batch(
                &mut w,
                &schema,
                vals.into_iter().map(|v| Arc::new(Float32Array::from(v)) as ArrayRef).collect(),
            )?;
            progress("no-time.parquet", i, rows, started);
            i += n;
        }
        w.close().map_err(io::Error::other)?;
        self.done(&path, json!({ "rows": rows, "channels": ch, "time": "none: the row number" }));

        // fixed-width with no [time]: the record number
        let mut text = String::from(
            "schema = 1\nname = \"Stress no time (fixed-width)\"\nfiles = [\"no-time.bin\"]\nendian = \"little\"\nrecord_size = 32\n",
        );
        for (k, n) in names.iter().enumerate() {
            let plain = n.split(' ').next().unwrap();
            text.push_str(&format!("\n[[fields]]\nname = \"{plain}\"\ntype = \"f32\"\noffset = {}\n", 4 * k));
        }
        save_descriptor(&dir, "no-time-fixed", &text)?;
        let path = dir.join("no-time.bin");
        let (mut w, mut rng, started) = (csv_writer(&path)?, self.rng(3), Instant::now());
        for i in 0..rows {
            for k in 0..ch {
                w.write_all(&wave(&mut rng, k, i as f64 / 100.0).to_le_bytes())?;
            }
            progress("no-time.bin", i, rows, started);
        }
        w.flush()?;
        self.done(
            &path,
            json!({ "rows": rows, "channels": ch, "time": "none: the record number", "descriptor": "no-time-fixed" }),
        );
        Ok(())
    }

    // ---- resets: power cycles ------------------------------------------------------------------------------------

    /// Where each boot starts (row numbers, the first 0) and how long the logger was off before it (seconds).
    fn boots(&self, rows: u64) -> Vec<(u64, f64)> {
        let cycles = self.preset.cycles().min(rows / 2);
        let mut rng = self.rng(4);
        let mut starts: Vec<u64> = (0..cycles).map(|_| 1 + rng.next() % (rows - 1)).collect();
        starts.push(0);
        starts.sort_unstable();
        starts.dedup();
        starts.into_iter().map(|s| (s, if s == 0 { 0.0 } else { 5.0 + rng.unit() * 600.0 })).collect()
    }

    fn resets(&mut self) -> io::Result<()> {
        let dir = self.dir(Case::Resets);
        let rows = RESET_ROWS * self.preset.scale();
        let ch = 6;
        let boots = self.boots(rows);
        let resets = boots.len() as u64 - 1;
        // per row: (boot number, row within the boot), at 100 Hz
        let boot_of = |i: u64| -> (u32, u64) {
            let b = boots.partition_point(|&(s, _)| s <= i) - 1;
            (b as u32, i - boots[b].0)
        };
        // wall-clock time of each boot's first row: the rows before it, plus the time the logger was off
        let mut wall0 = Vec::with_capacity(boots.len());
        let mut t = self.t0;
        for (b, &(s, off)) in boots.iter().enumerate() {
            if b > 0 {
                t += (s - boots[b - 1].0) as i64 * 10_000_000 + (off * 1e9) as i64;
            }
            wall0.push(t);
        }
        let uptime_us = |i: u64| boot_of(i).1 as i64 * 10_000;
        let uptime_back = backwards((0..rows).map(uptime_us));

        // CSV: time_s is seconds since power-on, back to 0 at each boot
        let path = dir.join("uptime.csv");
        let (mut w, mut rng, started) = (csv_writer(&path)?, self.rng(5), Instant::now());
        writeln!(w, "time_s,boot,bus_v [V],current [A],temp [degC],a,b,c")?;
        let mut line = Vec::with_capacity(96);
        for i in 0..rows {
            let (b, _) = boot_of(i);
            line.clear();
            push_secs_us(&mut line, uptime_us(i));
            line.push(b',');
            push_uint(&mut line, b as u64);
            for k in 0..ch {
                line.push(b',');
                push_fixed4(&mut line, wave(&mut rng, k, i as f64 / 100.0));
            }
            line.push(b'\n');
            w.write_all(&line)?;
            progress("uptime.csv", i, rows, started);
        }
        w.flush()?;
        self.done(
            &path,
            json!({ "rows": rows, "channels": ch + 2, "power_cycles": resets, "rows_with_time_backwards": uptime_back,
                    "note": "time is seconds since power-on: a reader that holds backward times stacks most rows of every boot after the first at one instant" }),
        );

        // CSV: a real-time clock that forgets the time at power-off and reads 2000-01-01 until GPS sets it (3 s)
        let rtc_unset = 946_684_800_000_000_000i64; // 2000-01-01T00:00:00Z
        let rtc = |i: u64| -> i64 {
            let (b, j) = boot_of(i);
            if b > 0 && j < 300 { rtc_unset + j as i64 * 10_000_000 } else { wall0[b as usize] + j as i64 * 10_000_000 }
        };
        let path = dir.join("rtc.csv");
        let (mut w, mut rng, started) = (csv_writer(&path)?, self.rng(5), Instant::now());
        writeln!(w, "timestamp,gps_fix,bus_v [V],current [A],temp [degC],a,b,c")?;
        for i in 0..rows {
            let (b, j) = boot_of(i);
            line.clear();
            line.extend_from_slice(iso_ms(rtc(i)).as_bytes());
            line.extend_from_slice(if b > 0 && j < 300 { b",0" } else { b",1" });
            for k in 0..ch {
                line.push(b',');
                push_fixed4(&mut line, wave(&mut rng, k, i as f64 / 100.0));
            }
            line.push(b'\n');
            w.write_all(&line)?;
            progress("rtc.csv", i, rows, started);
        }
        w.flush()?;
        self.done(
            &path,
            json!({ "rows": rows, "channels": ch + 1, "power_cycles": resets, "rows_with_time_backwards": backwards((0..rows).map(rtc)),
                    "note": "after each power-on the clock reads 2000-01-01 for 300 rows (3 s) until GPS sets it, then jumps to the real time (the logger was off 5 to 605 s)" }),
        );

        // Parquet: the uptime file again
        let path = dir.join("uptime.parquet");
        let mut fields =
            vec![ArrowField::new("time_s", DataType::Float64, false), ArrowField::new("boot", DataType::UInt32, false)];
        fields.extend((0..ch).map(|k| ArrowField::new(format!("ch_{k}"), DataType::Float32, false)));
        let schema = Arc::new(Schema::new(fields));
        let (mut w, mut rng, started) = (parquet_writer(&path, &schema, 100_000)?, self.rng(5), Instant::now());
        let mut i = 0;
        while i < rows {
            let n = 65_536u64.min(rows - i);
            let t: Vec<f64> = (i..i + n).map(|j| uptime_us(j) as f64 / 1e6).collect();
            let bt: Vec<u32> = (i..i + n).map(|j| boot_of(j).0).collect();
            let mut vals: Vec<Vec<f32>> = (0..ch).map(|_| Vec::with_capacity(n as usize)).collect();
            for j in i..i + n {
                for (k, v) in vals.iter_mut().enumerate() {
                    v.push(wave(&mut rng, k, j as f64 / 100.0));
                }
            }
            let mut cols: Vec<ArrayRef> = vec![Arc::new(Float64Array::from(t)), Arc::new(UInt32Array::from(bt))];
            cols.extend(vals.into_iter().map(|v| Arc::new(Float32Array::from(v)) as ArrayRef));
            write_batch(&mut w, &schema, cols)?;
            progress("uptime.parquet", i, rows, started);
            i += n;
        }
        w.close().map_err(io::Error::other)?;
        self.done(&path, json!({ "rows": rows, "channels": ch + 2, "power_cycles": resets, "rows_with_time_backwards": uptime_back }));

        // fixed-width: u32 boot, 4 spare bytes, u64 microseconds since power-on, six f32
        let mut text = String::from(
            "schema = 1\nname = \"Stress resets (fixed-width)\"\nfiles = [\"uptime.bin\"]\nendian = \"little\"\nrecord_size = 40\n\n[time]\nsource = \"field\"\nfield = \"uptime_us\"\nunit = \"us\"\n\n[[fields]]\nname = \"boot\"\ntype = \"u32\"\noffset = 0\n\n[[fields]]\nname = \"uptime_us\"\ntype = \"u64\"\noffset = 8\n",
        );
        for k in 0..ch {
            text.push_str(&format!("\n[[fields]]\nname = \"ch_{k}\"\ntype = \"f32\"\noffset = {}\n", 16 + 4 * k));
        }
        save_descriptor(&dir, "uptime-fixed", &text)?;
        let path = dir.join("uptime.bin");
        let (mut w, mut rng, started) = (csv_writer(&path)?, self.rng(5), Instant::now());
        for i in 0..rows {
            w.write_all(&boot_of(i).0.to_le_bytes())?;
            w.write_all(&[0; 4])?;
            w.write_all(&(uptime_us(i) as u64).to_le_bytes())?;
            for k in 0..ch {
                w.write_all(&wave(&mut rng, k, i as f64 / 100.0).to_le_bytes())?;
            }
            progress("uptime.bin", i, rows, started);
        }
        w.flush()?;
        self.done(
            &path,
            json!({ "rows": rows, "channels": ch + 2, "power_cycles": resets, "rows_with_time_backwards": uptime_back, "descriptor": "uptime-fixed" }),
        );

        // packets: one record a frame, timed by a u16 tick counter at 100 Hz that wraps every 655.36 s and starts again
        // at 0 at power-on; a reset from above half its range reads as a wrap (time jumps on), one from below as time
        // going backwards
        let mut text = String::from(
            "schema = 1\nname = \"Stress resets (tick counter frames)\"\nfiles = [\"ticks.bin\"]\nendian = \"little\"\nrecord_size = 24\n\n[time]\nsource = \"counter\"\nfield = \"ticks\"\nclock_hz = 100.0\n\n[packets]\nsync = \"A55A\"\nheader_size = 8\nchecksum = \"sum8\"\n\n[[fields]]\nname = \"ticks\"\ntype = \"u16\"\noffset = 2\n\n[[fields]]\nname = \"boot\"\ntype = \"u32\"\noffset = 4\n",
        );
        for k in 0..ch {
            text.push_str(&format!("\n[[fields]]\nname = \"ch_{k}\"\ntype = \"f32\"\noffset = {}\n", 8 + 4 * k));
        }
        let desc = save_descriptor(&dir, "ticks-frames", &text)?;
        let p = packets_of(&desc).clone();
        let path = dir.join("ticks.bin");
        let (mut w, mut rng, started) = (csv_writer(&path)?, self.rng(5), Instant::now());
        let (mut as_wrap, mut as_back) = (0u64, 0u64);
        for i in 0..rows {
            let (b, j) = boot_of(i);
            let ticks = (j % 65_536) as u16;
            if j == 0 && i > 0 {
                let before = (boot_of(i - 1).1 % 65_536) as u16;
                if before > 32_768 { as_wrap += 1 } else { as_back += 1 }
            }
            let mut header = [0u8; 8];
            header[2..4].copy_from_slice(&ticks.to_le_bytes());
            header[4..8].copy_from_slice(&b.to_le_bytes());
            let mut rec = Vec::with_capacity(24);
            for k in 0..ch {
                rec.extend_from_slice(&wave(&mut rng, k, i as f64 / 100.0).to_le_bytes());
            }
            w.write_all(&encode_packet(&p, false, &header, &rec).map_err(io::Error::other)?)?;
            progress("ticks.bin", i, rows, started);
        }
        w.flush()?;
        self.done(
            &path,
            json!({ "rows": rows, "channels": ch + 2, "power_cycles": resets, "resets_read_as_a_wrap": as_wrap, "resets_read_as_backwards": as_back, "descriptor": "ticks-frames" }),
        );
        Ok(())
    }

    // ---- mixed: packet types -------------------------------------------------------------------------------------

    fn mixed(&mut self) -> io::Result<()> {
        let dir = self.dir(Case::Mixed);
        let imu_rows = MIXED_IMU * self.preset.scale();
        let t0_us = self.t0 / 1000;

        // compressed packets: imu at 1 kHz (100 records a packet), gps at 10 Hz and status at 1 Hz (one each), and
        // every 5 s a packet of type 9, which no type claims
        let desc = save_descriptor(&dir, "mixed-packets", MIXED_DESCRIPTOR)?;
        let p = packets_of(&desc).clone();
        let path = dir.join("mixed.zstd.bin");
        let (mut w, mut rng, started) = (csv_writer(&path)?, self.rng(6), Instant::now());
        let (mut seq, mut gps, mut status, mut unknown) = (0u64, 0u64, 0u64, 0u64);
        let mut imu = Vec::with_capacity(100 * 32);
        for i in 0..imu_rows {
            let t_us = t0_us + i as i64 * 1000;
            imu.extend_from_slice(&(t_us as u64).to_le_bytes());
            for k in 0..6 {
                imu.extend_from_slice(&wave(&mut rng, k, i as f64 / 1000.0).to_le_bytes());
            }
            if imu.len() == 100 * 32 || i + 1 == imu_rows {
                w.write_all(&packet(&p, 1, seq, &imu)?)?;
                imu.clear();
                seq += 1;
            }
            if i % 100 == 0 {
                let s = i as f64 / 1000.0;
                let mut rec = Vec::with_capacity(28);
                rec.extend_from_slice(&(t_us as u64).to_le_bytes());
                rec.extend_from_slice(&(26.7 + s * 1e-6).to_le_bytes());
                rec.extend_from_slice(&(-80.3 + (s / 600.0).sin() * 1e-3).to_le_bytes());
                rec.extend_from_slice(&(12.0f32 + wave(&mut rng, 0, s)).to_le_bytes());
                w.write_all(&packet(&p, 2, seq, &rec)?)?;
                seq += 1;
                gps += 1;
            }
            if i % 1000 == 0 {
                let s = i / 1000;
                let mut rec = Vec::with_capacity(16);
                rec.extend_from_slice(&(t_us as u64).to_le_bytes());
                rec.extend_from_slice(&(((s / 60) % 4) as u16).to_le_bytes());
                let flags: u16 = u16::from(s % 7 != 0) | (u16::from(s % 97 == 0) << 1) | (((s % 8) as u16) << 4);
                rec.extend_from_slice(&flags.to_le_bytes());
                rec.extend_from_slice(&((s / 97) as u32).to_le_bytes());
                w.write_all(&packet(&p, 3, seq, &rec)?)?;
                seq += 1;
                status += 1;
            }
            if i % 5000 == 2500 {
                let junk: Vec<u8> = (0..40).map(|_| rng.next() as u8).collect();
                w.write_all(&packet(&p, 9, seq, &junk)?)?;
                seq += 1;
                unknown += 1;
            }
            progress("mixed.zstd.bin", i, imu_rows, started);
        }
        w.flush()?;
        self.done(
            &path,
            json!({ "descriptor": "mixed-packets", "packets": seq,
                    "types": { "imu": { "rows": imu_rows, "channels": 6, "rate_hz": 1000 }, "gps": { "rows": gps, "channels": 3, "rate_hz": 10 },
                               "status": { "rows": status, "channels": 5, "rate_hz": 1 } },
                    "packets_no_type_claims": unknown }),
        );

        // fixed frames: no length field, so each frame's size comes from its type (fast: 16-byte records at 500 Hz,
        // slow: 24-byte records at 50 Hz), uncompressed, CRC-16
        let desc = save_descriptor(&dir, "mixed-frames", FRAMES_DESCRIPTOR)?;
        let p = packets_of(&desc).clone();
        let path = dir.join("frames.bin");
        let (mut w, mut rng, started) = (csv_writer(&path)?, self.rng(7), Instant::now());
        let fast_rows = imu_rows / 2;
        let mut slow = 0u64;
        for i in 0..fast_rows {
            let t_us = t0_us + i as i64 * 2000;
            let mut header = [0u8; 4];
            header[2] = 1;
            let mut rec = Vec::with_capacity(24);
            rec.extend_from_slice(&(t_us as u64).to_le_bytes());
            for k in 0..2 {
                rec.extend_from_slice(&wave(&mut rng, k, i as f64 / 500.0).to_le_bytes());
            }
            w.write_all(&encode_packet(&p, false, &header, &rec).map_err(io::Error::other)?)?;
            if i % 10 == 0 {
                header[2] = 2;
                rec.clear();
                rec.extend_from_slice(&(t_us as u64).to_le_bytes());
                for k in 0..4 {
                    rec.extend_from_slice(&wave(&mut rng, k + 2, i as f64 / 500.0).to_le_bytes());
                }
                w.write_all(&encode_packet(&p, false, &header, &rec).map_err(io::Error::other)?)?;
                slow += 1;
            }
            progress("frames.bin", i, fast_rows, started);
        }
        w.flush()?;
        self.done(
            &path,
            json!({ "descriptor": "mixed-frames",
                    "types": { "fast": { "rows": fast_rows, "channels": 2, "rate_hz": 500 }, "slow": { "rows": slow, "channels": 4, "rate_hz": 50 } } }),
        );
        Ok(())
    }

    // ---- damaged: broken files -----------------------------------------------------------------------------------

    fn damaged(&mut self) -> io::Result<()> {
        let dir = self.dir(Case::Damaged);
        let rows = DAMAGED_ROWS * self.preset.scale();
        let t0_us = self.t0 / 1000;

        // CSV: a byte-order mark, CRLF line ends, a repeated and an empty column name, a text column, and about one
        // row in 500 broken in one of eight ways; the last line has no line end
        let path = dir.join("messy.csv");
        let (mut w, mut rng, started) = (csv_writer(&path)?, self.rng(8), Instant::now());
        let header = "Time (s),Voltage [V],Current [A],Current [A],,mode,Temp (°C)";
        write!(w, "\u{feff}{header}\r\n")?;
        let mut n = [0u64; 8];
        let mut line = Vec::with_capacity(96);
        let mut good = 0u64;
        for i in 0..rows {
            line.clear();
            let t = t0_us + i as i64 * 10_000;
            let s = i as f64 / 100.0;
            let kind = if i > 10 && rng.next() % 500 == 0 { 1 + (rng.next() % 8) as usize } else { 0 };
            let mut vals: Vec<String> = (0..4).map(|k| format!("{:.4}", wave(&mut rng, k, s))).collect();
            let mode = ["IDLE", "RUN", "RUN", "STOP"][(i / 3000 % 4) as usize];
            let mut time = String::new();
            let mut tb = Vec::new();
            push_secs_us(&mut tb, t);
            time.push_str(std::str::from_utf8(&tb).unwrap());
            let row = match kind {
                1 => format!("{time},{},{}", vals[0], vals[1]), // too few fields
                2 => format!("{time},{},{},{},,{mode},{},EXTRA,9.9", vals[0], vals[1], vals[2], vals[3]), // too many
                3 => format!("ERR,{},{},{},,{mode},{}", vals[0], vals[1], vals[2], vals[3]), // time that doesn't parse
                4 => {
                    let miss = ["NA", "N/A", "null", "-", "NaN", ""][(rng.next() % 6) as usize];
                    vals[(rng.next() % 4) as usize] = miss.into();
                    format!("{time},{},{},{},,{mode},{}", vals[0], vals[1], vals[2], vals[3])
                }
                5 => format!("{time},{},#VALUE!,{},,{mode},{}", vals[0], vals[2], vals[3]), // a number that isn't one
                6 => header.to_string(),                                                    // the logger started again
                7 => String::new(),                                                         // a blank line
                8 => {
                    // time from 10 s ago
                    let mut tb = Vec::new();
                    push_secs_us(&mut tb, t - 10_000_000);
                    format!(
                        "{},{},{},{},,{mode},{}",
                        std::str::from_utf8(&tb).unwrap(),
                        vals[0],
                        vals[1],
                        vals[2],
                        vals[3]
                    )
                }
                _ => format!("{time},{},{},{},,{mode},{}", vals[0], vals[1], vals[2], vals[3]),
            };
            n[kind.saturating_sub(1)] += u64::from(kind > 0);
            good += u64::from(kind == 0 || kind == 4);
            line.extend_from_slice(row.as_bytes());
            if i + 1 < rows {
                line.extend_from_slice(b"\r\n");
            }
            w.write_all(&line)?;
            progress("messy.csv", i, rows, started);
        }
        w.flush()?;
        self.done(
            &path,
            json!({ "rows": rows, "rows_intact": good,
                    "broken": { "too_few_fields": n[0], "too_many_fields": n[1], "time_unparsable": n[2], "missing_values": n[3],
                                "number_not_a_number": n[4], "header_again": n[5], "blank_line": n[6], "time_backwards": n[7] },
                    "note": "byte-order mark, CRLF, columns `Current [A]` twice and one with no name, `mode` is text, no line end on the last row" }),
        );

        // CSV with a quoted field only after the rows a reader samples (it must start again with the slow reader)
        let path = dir.join("quoted-late.csv");
        let (mut w, mut rng, started) = (csv_writer(&path)?, self.rng(9), Instant::now());
        writeln!(w, "time_s,a,b,note")?;
        let mut line = Vec::with_capacity(64);
        let quote_at = 20_000.min(rows / 2);
        let mut quoted = 0u64;
        for i in 0..rows {
            line.clear();
            push_secs_us(&mut line, t0_us + i as i64 * 10_000);
            for k in 0..2 {
                line.push(b',');
                push_fixed4(&mut line, wave(&mut rng, k, i as f64 / 100.0));
            }
            if i >= quote_at && i % 997 == 0 {
                line.extend_from_slice(b",\"two\nlines, with a comma\"\n");
                quoted += 1;
            } else {
                line.extend_from_slice(b",\n");
            }
            w.write_all(&line)?;
            progress("quoted-late.csv", i, rows, started);
        }
        w.flush()?;
        self.done(
            &path,
            json!({ "rows": rows, "channels": 2, "quoted_fields_with_a_line_break": quoted, "first_quote_at_row": quote_at }),
        );

        // packets like long.zstd.bin, damaged: about one packet in 40 has a flipped byte (bad checksum), junk before
        // it, a length that is far too long, or is cut short; the file also ends part-way through a packet
        let desc = save_descriptor(
            &dir,
            "damaged-packets",
            &packet_descriptor("Stress damaged (zstd packets)", "damaged.zstd.bin", "zstd"),
        )?;
        let p = packets_of(&desc).clone();
        let path = dir.join("damaged.zstd.bin");
        let (mut w, mut rng, started) = (csv_writer(&path)?, self.rng(10), Instant::now());
        let mut payload = Vec::with_capacity(250 * 24);
        let (mut seq, mut lost_rows) = (0u64, 0u64);
        let mut d = [0u64; 4];
        for i in 0..rows {
            payload.extend_from_slice(&((t0_us + i as i64 * 1000) as u64).to_le_bytes());
            for k in 0..4 {
                payload.extend_from_slice(&wave(&mut rng, k, i as f64 / 1000.0).to_le_bytes());
            }
            if payload.len() == 250 * 24 || i + 1 == rows {
                let mut bytes = packet(&p, 1, seq, &payload)?;
                let recs = (payload.len() / 24) as u64;
                let kind = if i + 1 == rows {
                    4
                } else if rng.next() % 40 == 0 {
                    1 + rng.next() % 4
                } else {
                    0
                };
                match kind {
                    1 => {
                        let at = 16 + (rng.next() as usize % (bytes.len() - 20));
                        bytes[at] ^= 0x5A;
                        lost_rows += recs;
                    }
                    2 => {
                        let junk: Vec<u8> = (0..1 + rng.next() % 300).map(|_| rng.next() as u8).collect();
                        w.write_all(&junk)?;
                    }
                    3 => {
                        bytes[4..8].copy_from_slice(&0x7FFF_FFF0u32.to_le_bytes());
                        lost_rows += recs;
                    }
                    4 => {
                        bytes.truncate(bytes.len() / 2);
                        lost_rows += recs;
                    }
                    _ => {}
                }
                if kind > 0 {
                    d[(kind - 1) as usize] += 1;
                }
                w.write_all(&bytes)?;
                payload.clear();
                seq += 1;
            }
            progress("damaged.zstd.bin", i, rows, started);
        }
        w.flush()?;
        self.done(
            &path,
            json!({ "descriptor": "damaged-packets", "packets": seq, "rows": rows, "rows_in_damaged_packets": lost_rows,
                    "damaged": { "bad_checksum": d[0], "junk_before": d[1], "length_too_long": d[2], "cut_short": d[3] },
                    "note": "a packet with junk before it is intact; the others lose their records" }),
        );

        // Parquet with its footer cut off: it must fail with a message, not take the reader down
        let path = dir.join("no-footer.parquet");
        let schema = Arc::new(Schema::new(vec![
            ArrowField::new("time", DataType::Timestamp(ArrowUnit::Nanosecond, Some("UTC".into())), false),
            ArrowField::new("a", DataType::Float32, false),
        ]));
        let mut w = parquet_writer(&path, &schema, 10_000)?;
        let mut rng = self.rng(11);
        let n = rows.min(100_000);
        let t: Vec<i64> = (0..n).map(|i| self.t0 + i as i64 * 10_000_000).collect();
        let a: Vec<f32> = (0..n).map(|i| wave(&mut rng, 0, i as f64 / 100.0)).collect();
        write_batch(
            &mut w,
            &schema,
            vec![Arc::new(TimestampNanosecondArray::from(t).with_timezone("UTC")), Arc::new(Float32Array::from(a))],
        )?;
        w.close().map_err(io::Error::other)?;
        let full = size_of(&path);
        let f = fs::OpenOptions::new().write(true).open(&path)?;
        f.set_len(full * 6 / 10)?;
        drop(f);
        self.done(&path, json!({ "rows": n, "expect": "an error naming the file (no footer)" }));
        Ok(())
    }
}

/// A single-type packet descriptor: a 16-byte header (sync `EB90`, the u8 type, a spare byte, the u32 payload length,
/// the u64 packet count), payloads of 24-byte records (u64 microseconds since 1970, four f32), CRC-32.
fn packet_descriptor(name: &str, file: &str, compression: &str) -> String {
    let mut t = format!(
        "schema = 1\nname = \"{name}\"\nfiles = [\"{file}\"]\nendian = \"little\"\nrecord_size = 24\n\n[time]\nsource = \"field\"\nfield = \"t_us\"\nunit = \"us\"\nchannel = false\n\n[packets]\nsync = \"EB90\"\nheader_size = 16\nlength = {{ offset = 4, type = \"u32\" }}\nchecksum = \"crc32\"\ncompression = \"{compression}\"\n\n[[fields]]\nname = \"t_us\"\ntype = \"u64\"\noffset = 16\n"
    );
    for k in 0..4 {
        t.push_str(&format!(
            "\n[[fields]]\nname = \"ch_{k}\"\ntype = \"f32\"\noffset = {}\nunit = \"V\"\n",
            24 + 4 * k
        ));
    }
    t
}

/// One packet with that header (type at byte 2, count at 8).
fn packet(p: &Packets, kind: u8, seq: u64, payload: &[u8]) -> io::Result<Vec<u8>> {
    let mut header = [0u8; 16];
    header[2] = kind;
    header[8..16].copy_from_slice(&seq.to_le_bytes());
    encode_packet(p, false, &header, payload).map_err(io::Error::other)
}

const MIXED_DESCRIPTOR: &str = r#"schema = 1
name = "Stress mixed (zstd packets of three types)"
files = ["mixed.zstd.bin"]
endian = "little"

[packets]
sync = "EB90"
header_size = 16
length = { offset = 4, type = "u32" }
id = { offset = 2, type = "u8" }
checksum = "crc32"
compression = "zstd"

[[packet_types]]
id = 1
name = "imu"
record_size = 32
time = { source = "field", field = "t_us", unit = "us", channel = false }
fields = [
  { name = "t_us", type = "u64", offset = 16 },
  { name = "ax", type = "f32", offset = 24, unit = "m/s^2" },
  { name = "ay", type = "f32", offset = 28, unit = "m/s^2" },
  { name = "az", type = "f32", offset = 32, unit = "m/s^2" },
  { name = "gx", type = "f32", offset = 36, unit = "rad/s" },
  { name = "gy", type = "f32", offset = 40, unit = "rad/s" },
  { name = "gz", type = "f32", offset = 44, unit = "rad/s" },
]

[[packet_types]]
id = 2
name = "gps"
record_size = 28
time = { source = "field", field = "t_us", unit = "us", channel = false }
fields = [
  { name = "t_us", type = "u64", offset = 16 },
  { name = "lat", type = "f64", offset = 24, unit = "deg" },
  { name = "lon", type = "f64", offset = 32, unit = "deg" },
  { name = "alt", type = "f32", offset = 40, unit = "m" },
]

[[packet_types]]
id = 3
name = "status"
record_size = 16
time = { source = "field", field = "t_us", unit = "us", channel = false }
fields = [
  { name = "t_us", type = "u64", offset = 16 },
  { name = "mode", type = "u16", offset = 24 },
  { name = "armed", type = "u16", offset = 26, bits = { shift = 0, width = 1 } },
  { name = "fault", type = "u16", offset = 26, bits = { shift = 1, width = 1 } },
  { name = "stage", type = "u16", offset = 26, bits = { shift = 4, width = 3 } },
  { name = "errors", type = "u32", offset = 28 },
]
"#;

const FRAMES_DESCRIPTOR: &str = r#"schema = 1
name = "Stress mixed (fixed frames of two sizes)"
files = ["frames.bin"]
endian = "little"

[packets]
sync = "7E7E"
header_size = 4
id = { offset = 2, type = "u8" }
checksum = "crc16-ccitt"

[[packet_types]]
id = 1
name = "fast"
record_size = 16
time = { source = "field", field = "t_us", unit = "us", channel = false }
fields = [
  { name = "t_us", type = "u64", offset = 4 },
  { name = "x", type = "f32", offset = 12 },
  { name = "y", type = "f32", offset = 16 },
]

[[packet_types]]
id = 2
name = "slow"
record_size = 24
time = { source = "field", field = "t_us", unit = "us", channel = false }
fields = [
  { name = "t_us", type = "u64", offset = 4 },
  { name = "p", type = "f32", offset = 12 },
  { name = "q", type = "f32", offset = 16 },
  { name = "r", type = "f32", offset = 20 },
  { name = "s", type = "f32", offset = 24 },
]
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_times_are_utc_with_milliseconds() {
        assert_eq!(iso_ms(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso_ms(946_684_800_000_000_000), "2000-01-01T00:00:00.000Z");
        assert_eq!(iso_ms(1_767_225_600_123_000_000), "2026-01-01T00:00:00.123Z");
        assert_eq!(iso_ms(951_782_400_000_000_000), "2000-02-29T00:00:00.000Z");
    }

    #[test]
    fn seconds_keep_six_decimals_and_their_sign() {
        let s = |us| {
            let mut b = Vec::new();
            push_secs_us(&mut b, us);
            String::from_utf8(b).unwrap()
        };
        assert_eq!(s(0), "0.000000");
        assert_eq!(s(1_500_000), "1.500000");
        assert_eq!(s(-2_000_001), "-2.000001");
    }

    #[test]
    fn backwards_counts_rows_under_the_latest_time_so_far() {
        assert_eq!(backwards([0, 1, 2, 3].into_iter()), 0);
        // a reset to 0 after 3: every row under 3 is backwards until the time passes it
        assert_eq!(backwards([0, 1, 2, 3, 0, 1, 2, 3, 4].into_iter()), 3);
    }

    #[test]
    fn the_descriptors_parse() {
        for text in [MIXED_DESCRIPTOR, FRAMES_DESCRIPTOR, &packet_descriptor("x", "x.bin", "zstd")] {
            let d = Descriptor::parse(text).unwrap();
            d.validate().unwrap();
        }
    }
}
