//! Tier 3 of the decoder plugin guide: a decoder plugin for a whole file format, the made-up BLOG logger format
//! (`make_samples.py` writes `bench.blog`). A descriptor can't describe it: its records come in blocks, some stored
//! as they are and some zlib-compressed, and its clock needs judgement (missing timestamps, a counter that wraps,
//! reboots).
//!
//! The format, little-endian:
//!
//! - A 16-byte file header: `BLOG`, `u16 version` (1), `u16 record_size` (16), `u32 period_us` (the logger's nominal
//!   sample period), `u32` reserved.
//! - Then blocks: an 8-byte block header (`u8 kind`: 1 stored, 2 zlib; `u8` reserved; `u16 count` records;
//!   `u32 body_len` bytes), then the body: `count` records, compressed when the kind is 2.
//! - A record: `u16 boot` (counts up at each power cycle), `u16 flags` (bit 0: no timestamp), `u32 t_us` (since
//!   boot; it wraps after about 71 minutes), `f32 volts`, `i16 temp` (tenths of a degree), `u16 status`.
//!
//! The clock this plugin makes of it (the host would otherwise hold every backwards step at the last time):
//!
//! - **A record with no timestamp** gets the time before it plus one period, and `time_filled` says so (1).
//! - **A wrap** (the counter drops by more than half its range in one boot) adds 2^32 µs.
//! - **A reboot** (the boot number changes) carries the timeline on one period after the last record, so the file
//!   reads as one stretch; `boot` shows where each power cycle starts.
//!
//! It is built for the `growing-decoder` world, so it also follows a live recording: it reads `source::len()` on
//! every `next`, takes whole blocks only, and leaves a block cut short for the next call.

wit_bindgen::generate!({ path: "../../../crates/plugin/wit", world: "growing-decoder" });

use std::cell::RefCell;

use tlmbench::plugin::source;
use tlmbench::plugin::types::Dtype;

const MAGIC: &[u8] = b"BLOG";
const FILE_HEADER: u64 = 16;
const BLOCK_HEADER: u64 = 8;
const RECORD: usize = 16;
/// A block can't say it holds more than this (a damaged length would otherwise ask for gigabytes).
const MAX_BODY: u32 = 64 << 20;

/// The decoded rows not yet handed to the host, one vector per output.
#[derive(Default)]
struct Rows {
    time: Vec<i64>,
    volts: Vec<f32>,
    temp: Vec<f32>,
    status: Vec<u16>,
    boot: Vec<u16>,
    filled: Vec<u8>,
}

impl Rows {
    fn len(&self) -> usize {
        self.time.len()
    }

    /// The first `n` rows as a chunk, removed from here.
    fn take(&mut self, n: usize) -> Chunk {
        let le = |v: &mut Vec<f32>| v.drain(..n).flat_map(f32::to_le_bytes).collect::<Vec<u8>>();
        Chunk {
            rows: n as u32,
            time: self.time.drain(..n).collect(),
            columns: vec![
                le(&mut self.volts),
                le(&mut self.temp),
                self.status.drain(..n).flat_map(u16::to_le_bytes).collect(),
                self.boot.drain(..n).flat_map(u16::to_le_bytes).collect(),
                self.filled.drain(..n).collect(),
            ],
        }
    }
}

/// The logger's clock turned into one timeline in nanoseconds.
#[derive(Default)]
struct Clock {
    period_ns: i64,
    /// The time of the last row, on the timeline.
    last_ns: Option<i64>,
    boot: Option<u16>,
    /// The last timestamp read in this boot, and how many times the counter has wrapped in it.
    last_raw: Option<u32>,
    wraps: i64,
    /// Added to this boot's own time.
    offset_ns: i64,
}

impl Clock {
    /// The time of a record from boot `boot` that says `t_us` (None: it has no timestamp).
    fn time(&mut self, boot: u16, t_us: Option<u32>) -> i64 {
        let t = match t_us {
            // no timestamp: one period after the row before (the first row of a file has nothing to go on: 0)
            None => self.last_ns.map_or(0, |l| l + self.period_ns),
            Some(raw) => {
                if self.boot.is_some_and(|b| b != boot) {
                    // a reboot: the counter started again. Carry the timeline on one period after the last row.
                    let at = self.last_ns.map_or(0, |l| l + self.period_ns);
                    self.offset_ns = at - raw as i64 * 1000;
                    self.wraps = 0;
                } else if self.last_raw.is_some_and(|l| l > raw && l - raw > u32::MAX / 2) {
                    // the counter wrapped
                    self.wraps += 1;
                }
                self.boot = Some(boot);
                self.last_raw = Some(raw);
                self.offset_ns + ((self.wraps << 32) + raw as i64) * 1000
            }
        };
        self.last_ns = Some(t);
        t
    }
}

struct State {
    /// Where the next block starts.
    pos: u64,
    clock: Clock,
    rows: Rows,
}

thread_local! {
    // One instance decodes one file: `start` resets this.
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
}

/// The nominal period a BLOG file's header gives, in ns.
fn parse_header(head: &[u8]) -> Result<i64, String> {
    if head.len() < FILE_HEADER as usize {
        // a live recording may not hold its header yet: the host asks again as more arrives
        return Err("the BLOG header is not all there yet".into());
    }
    if &head[..4] != MAGIC {
        return Err("not a BLOG file".into());
    }
    let version = u16::from_le_bytes([head[4], head[5]]);
    let record = u16::from_le_bytes([head[6], head[7]]);
    if version != 1 || record as usize != RECORD {
        return Err(format!(
            "BLOG version {version} with {record}-byte records: this plugin reads version 1, 16 bytes"
        ));
    }
    let period_us = u32::from_le_bytes(head[8..12].try_into().unwrap());
    if period_us == 0 {
        return Err("the BLOG header gives a period of 0".into());
    }
    Ok(period_us as i64 * 1000)
}

/// One block's records (`body` as stored) decoded onto the end of `st.rows`.
fn decode_block(kind: u8, count: u16, body: &[u8], st: &mut State) -> Result<(), String> {
    let want = count as usize * RECORD;
    let plain = match kind {
        1 => body.to_vec(),
        2 => miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(body, want)
            .map_err(|e| format!("a compressed block at byte {} doesn't decompress ({:?})", st.pos, e.status))?,
        k => return Err(format!("a block of kind {k} at byte {}: this plugin knows 1 (stored) and 2 (zlib)", st.pos)),
    };
    if plain.len() != want {
        return Err(format!("the block at byte {} holds {} bytes for {count} records", st.pos, plain.len()));
    }
    for r in plain.as_chunks::<RECORD>().0 {
        let boot = u16::from_le_bytes([r[0], r[1]]);
        let flags = u16::from_le_bytes([r[2], r[3]]);
        let t_us = u32::from_le_bytes(r[4..8].try_into().unwrap());
        let missing = flags & 1 != 0;
        st.rows.time.push(st.clock.time(boot, (!missing).then_some(t_us)));
        st.rows.volts.push(f32::from_le_bytes(r[8..12].try_into().unwrap()));
        st.rows.temp.push(i16::from_le_bytes([r[12], r[13]]) as f32 * 0.1);
        st.rows.status.push(u16::from_le_bytes([r[14], r[15]]));
        st.rows.boot.push(boot);
        st.rows.filled.push(missing as u8);
    }
    Ok(())
}

/// Decodes whole blocks from `st.pos` until `want` rows are waiting or the file (of `len` bytes, read through `read`)
/// has no whole block left. A block cut short at the end stays for a later call: the file may still be growing.
fn fill(read: impl Fn(u64, u32) -> Vec<u8>, len: u64, want: usize, st: &mut State) -> Result<(), String> {
    while st.rows.len() < want && st.pos + BLOCK_HEADER <= len {
        let h = read(st.pos, BLOCK_HEADER as u32);
        let (kind, count) = (h[0], u16::from_le_bytes([h[2], h[3]]));
        let body_len = u32::from_le_bytes(h[4..8].try_into().unwrap());
        if body_len > MAX_BODY {
            return Err(format!("the block at byte {} says it holds {body_len} bytes", st.pos));
        }
        if st.pos + BLOCK_HEADER + body_len as u64 > len {
            break;
        }
        let body = read(st.pos + BLOCK_HEADER, body_len);
        decode_block(kind, count, &body, st)?;
        st.pos += BLOCK_HEADER + body_len as u64;
    }
    Ok(())
}

struct Blog;

impl Guest for Blog {
    fn describe() -> About {
        About {
            name: "blog".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            description: Some("The guide's BLOG logger format: blocks of records, some zlib-compressed".into()),
            files: vec!["*.blog".into()],
        }
    }

    fn follows_growth() -> bool {
        true
    }

    fn sniff(head: Vec<u8>, _name: String) -> bool {
        head.starts_with(MAGIC)
    }

    fn start() -> Result<Schema, String> {
        let period_ns = parse_header(&source::read(0, FILE_HEADER as u32))?;
        let clock = Clock { period_ns, ..Clock::default() };
        STATE.with(|s| *s.borrow_mut() = Some(State { pos: FILE_HEADER, clock, rows: Rows::default() }));
        let ch =
            |name: &str, unit: Option<&str>, dtype| Channel { name: name.into(), unit: unit.map(Into::into), dtype };
        Ok(Schema {
            channels: vec![
                ch("volts", Some("V"), Dtype::F32),
                ch("temp", Some("°C"), Dtype::F32),
                ch("status", None, Dtype::U16),
                ch("boot", None, Dtype::U16),
                ch("time_filled", None, Dtype::U8),
            ],
            timed: true,
        })
    }

    fn next(max_rows: u32) -> Result<Option<Chunk>, String> {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            let st = s.as_mut().ok_or("start was not called")?;
            // the length is read every time: a growing file has more of it now
            fill(source::read, source::len(), max_rows as usize, st)?;
            let n = st.rows.len().min(max_rows as usize);
            Ok((n > 0).then(|| st.rows.take(n)))
        })
    }
}

export!(Blog);

// `cargo test` runs the format code natively: `source` is a stub off WASM, so `fill` takes a closure over bytes.
#[cfg(test)]
mod tests {
    use super::*;

    const P: i64 = 10_000_000; // 10 ms

    fn record(boot: u16, t_us: Option<u32>, volts: f32) -> Vec<u8> {
        let mut r = boot.to_le_bytes().to_vec();
        r.extend_from_slice(&(t_us.is_none() as u16).to_le_bytes());
        r.extend_from_slice(&t_us.unwrap_or(0).to_le_bytes());
        r.extend_from_slice(&volts.to_le_bytes());
        r.extend_from_slice(&215i16.to_le_bytes());
        r.extend_from_slice(&1u16.to_le_bytes());
        r
    }

    fn block(kind: u8, records: &[Vec<u8>]) -> Vec<u8> {
        let plain = records.concat();
        let body = if kind == 2 { miniz_oxide::deflate::compress_to_vec_zlib(&plain, 6) } else { plain };
        let mut b = vec![kind, 0];
        b.extend_from_slice(&(records.len() as u16).to_le_bytes());
        b.extend_from_slice(&(body.len() as u32).to_le_bytes());
        b.extend(body);
        b
    }

    fn file(blocks: &[Vec<u8>]) -> Vec<u8> {
        let mut f = MAGIC.to_vec();
        f.extend_from_slice(&1u16.to_le_bytes());
        f.extend_from_slice(&16u16.to_le_bytes());
        f.extend_from_slice(&10_000u32.to_le_bytes());
        f.extend_from_slice(&[0; 4]);
        f.extend(blocks.concat());
        f
    }

    fn state(f: &[u8]) -> State {
        let period_ns = parse_header(f).unwrap();
        State { pos: FILE_HEADER, clock: Clock { period_ns, ..Clock::default() }, rows: Rows::default() }
    }

    fn reader(f: &[u8]) -> impl Fn(u64, u32) -> Vec<u8> + '_ {
        move |at, n| f[at as usize..(at as usize + n as usize).min(f.len())].to_vec()
    }

    #[test]
    fn stored_and_compressed_blocks_decode_alike() {
        let recs: Vec<_> = (0..3).map(|i| record(1, Some(i * 10_000), i as f32)).collect();
        let f = file(&[block(1, &recs), block(2, &recs[..2])]);
        let mut st = state(&f);
        fill(reader(&f), f.len() as u64, 100, &mut st).unwrap();
        assert_eq!(st.rows.volts, [0.0, 1.0, 2.0, 0.0, 1.0]);
        let c = st.rows.take(4);
        assert_eq!(c.rows, 4);
        assert_eq!(c.columns.len(), 5);
        assert_eq!(c.columns[0].len(), 4 * 4);
        assert_eq!(st.rows.len(), 1);
    }

    #[test]
    fn missing_times_wraps_and_reboots_make_one_timeline() {
        let near = u32::MAX - 9_999; // 10 ms before the counter wraps
        let recs = [
            record(1, Some(near - 10_000), 0.0),
            record(1, None, 0.0), // no timestamp: the time before plus one period
            record(1, Some(near.wrapping_add(10_000)), 0.0), // the counter wrapped
            record(2, Some(2_500), 0.0), // a reboot: the counter starts again
            record(2, Some(12_500), 0.0),
        ];
        let f = file(&[block(1, &recs)]);
        let mut st = state(&f);
        fill(reader(&f), f.len() as u64, 100, &mut st).unwrap();
        let t0 = (near as i64 - 10_000) * 1000;
        assert_eq!(st.rows.time, [t0, t0 + P, t0 + 2 * P, t0 + 3 * P, t0 + 4 * P]);
        assert_eq!(st.rows.filled, [0, 1, 0, 0, 0]);
        assert_eq!(st.rows.boot, [1, 1, 1, 2, 2]);
    }

    #[test]
    fn a_block_cut_short_waits_for_the_file_to_grow() {
        let recs: Vec<_> = (0..4).map(|i| record(1, Some(i * 10_000), 0.0)).collect();
        let f = file(&[block(1, &recs[..2]), block(2, &recs[2..])]);
        let mut st = state(&f);
        // the second block isn't all there yet
        fill(reader(&f), f.len() as u64 - 3, 100, &mut st).unwrap();
        assert_eq!(st.rows.len(), 2);
        // the file grew: the second block is read from where it starts
        fill(reader(&f), f.len() as u64, 100, &mut st).unwrap();
        assert_eq!(st.rows.time, [0, P, 2 * P, 3 * P]);
    }

    #[test]
    fn damage_is_an_error_that_says_where() {
        // a block of an unknown kind 9, one record
        let f = file(&[[vec![9, 0, 1, 0, 16, 0, 0, 0], vec![0; 16]].concat()]);
        let mut st = state(&f);
        let e = fill(reader(&f), f.len() as u64, 100, &mut st).unwrap_err();
        assert_eq!(e, "a block of kind 9 at byte 16: this plugin knows 1 (stored) and 2 (zlib)");
        assert!(parse_header(b"BLOG").is_err());
        assert_eq!(parse_header(b"NOPE\x01\0\x10\0\x10\x27\0\0\0\0\0\0").unwrap_err(), "not a BLOG file");
        assert!(Blog::sniff(f.clone(), "x.bin".into()));
    }
}
