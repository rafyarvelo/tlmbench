//! Synthetic recordings: sine + noise + spikes + gaps, the same for a given seed, as the reference fixed-width
//! format (.tlm), as CSV, and as packet files (`packets`, `zstd`, `lz4`, `gzip`: `<name>.<format>.bin` with its
//! descriptor beside it as `<name>.<format>.toml`). Recordings are rebuilt from the seed, never stored in the repo.
//!
//! Each channel is a sine (period 30 s × (channel + 1), amplitude 10) plus uniform noise of ±0.5, a ±25 spike
//! about every 200k samples, and a gap about every 5M samples: a run of NaN for 0.1 s in .tlm (fixed rate), and
//! 2 s with no rows in CSV (a time jump).
//!
//! `--send` streams the same signal live instead, and `--verify` checks a recording of it (see `stream`).
//!
//! `--stress` writes files shaped to push the readers instead: many rows, 2,000 channels, no time, power cycles,
//! mixed packet types and damaged files (see `stress`).

mod stream;
mod stress;

use std::fs::File;
use std::io::{self, BufWriter, Write};
use std::path::PathBuf;
use std::time::Instant;

use clap::{Parser, ValueEnum};
use tlmbench_core::datetime::parse_iso;
use tlmbench_decode::descriptor::{
    Checksum, Compression, Counts, DType, Descriptor, Endian, Field, LengthField, Packets, SCHEMA, TimeSpec,
};
use tlmbench_decode::reference;

#[derive(Parser, Debug)]
#[command(about = "Write deterministic synthetic recordings (sine + noise + spikes + gaps)")]
struct Args {
    /// Samples per channel: a number, or with a K, M or G suffix (100M)
    #[arg(long, value_parser = parse_count, default_value = "1M")]
    samples: u64,
    /// Size of the .tlm instead of --samples: samples per channel are this over 4 bytes × channels (10G, 20 channels:
    /// 125M samples each)
    #[arg(long, value_parser = parse_count, conflicts_with = "samples")]
    size: Option<u64>,
    #[arg(long, default_value_t = 1)]
    channels: usize,
    /// Sample rate in Hz (a K or M suffix works: 1M)
    #[arg(long, value_parser = parse_count, default_value = "10K")]
    rate: u64,
    /// Formats to write
    #[arg(long, value_enum, value_delimiter = ',', default_value = "tlm,csv")]
    format: Vec<Format>,
    /// Output folder (default: $TLMBENCH_DATA, else ~/tlmbench-data)
    #[arg(long)]
    out: Option<PathBuf>,
    /// File name without extension (default: synth-<samples>-<channels>ch)
    #[arg(long)]
    name: Option<String>,
    #[arg(long, default_value_t = 1)]
    seed: u64,
    /// Time of the first sample (ISO 8601)
    #[arg(long, default_value = "2026-01-01T00:00:00Z")]
    start: String,
    /// Stream live instead of writing files: tcp://host:port (listens, sends to the first client) or
    /// udp://host:port (sends to it). --rate records a second, each a sequence number and the channels.
    #[arg(long)]
    send: Option<tlmbench_live::Endpoint>,
    /// How long --send streams
    #[arg(long, default_value_t = 60.0)]
    seconds: f64,
    /// Append CSV rows to this file at --rate rows a second for --seconds, in uneven chunks (lines cut mid-way), as
    /// a growing log; with --rotate-at, it is truncated once after that many seconds and starts again
    #[arg(long, conflicts_with = "send")]
    append: Option<PathBuf>,
    #[arg(long, requires = "append")]
    rotate_at: Option<f64>,
    /// Write {"start_unix_ms": …} here when --send starts its schedule (record n is due n / --rate seconds later): a
    /// receiver on the same machine can then time each record from its due time to the screen
    #[arg(long, requires = "send")]
    start_stamp: Option<PathBuf>,
    /// Write the descriptor of --send's records here (a receiver's --descriptor)
    #[arg(long)]
    descriptor_out: Option<PathBuf>,
    /// Check a recording of --send (or of an --append file, tailed) holds every record in order, bit for bit (with
    /// --expect: that many; for a tailed file, --rate as when appending)
    #[arg(long)]
    verify: Option<PathBuf>,
    #[arg(long, requires = "verify")]
    expect: Option<u64>,
    /// Packet files: records per packet
    #[arg(long, default_value_t = 1000)]
    per_packet: usize,
    /// Write stress files instead, a folder per case (`all` for every one), with `expected.json` beside them:
    /// --samples, --channels, --rate and --format don't apply (see tools/gen/STRESS.md)
    #[arg(long, value_enum, value_delimiter = ',', conflicts_with_all = ["send", "append", "verify"])]
    stress: Vec<stress::Case>,
    /// How big the stress files are (small: a few MB a case; large: 1 to 3 GB a file; huge: 10 to 30 GB a file)
    #[arg(long, value_enum, default_value = "small", requires = "stress")]
    preset: stress::Preset,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
enum Format {
    Tlm,
    Csv,
    /// Packets, uncompressed
    Packets,
    Zstd,
    Lz4,
    Gzip,
}

impl Format {
    fn compression(self) -> Option<Compression> {
        match self {
            Format::Packets => Some(Compression::None),
            Format::Zstd => Some(Compression::Zstd),
            Format::Lz4 => Some(Compression::Lz4),
            Format::Gzip => Some(Compression::Gzip),
            Format::Tlm | Format::Csv => None,
        }
    }
}

fn parse_count(s: &str) -> Result<u64, String> {
    let s = s.trim();
    let (num, mult) = match s.chars().last().map(|c| c.to_ascii_uppercase()) {
        Some('K') => (&s[..s.len() - 1], 1_000),
        Some('M') => (&s[..s.len() - 1], 1_000_000),
        Some('G') => (&s[..s.len() - 1], 1_000_000_000),
        _ => (s, 1),
    };
    num.parse::<u64>().map(|n| n * mult).map_err(|e| format!("{s:?}: {e}"))
}

/// xorshift64*: small, fast and the same everywhere.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Uniform in [0, 1).
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The signal of every channel, sample by sample.
struct Signal {
    rng: Rng,
    channels: usize,
    rate: f64,
    next_spike: u64,
    next_gap: u64,
}

const SPIKE_EVERY: f64 = 200_000.0;
const GAP_EVERY: f64 = 5_000_000.0;

impl Signal {
    fn new(seed: u64, channels: usize, rate: u64) -> Self {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let next_spike = (rng.unit() * SPIKE_EVERY * 2.0) as u64;
        let next_gap = (GAP_EVERY * (0.5 + rng.unit())) as u64;
        Self { rng, channels, rate: rate as f64, next_spike, next_gap }
    }

    /// Values of sample `i` into `out`; returns whether a gap starts here.
    fn sample(&mut self, i: u64, out: &mut [f32]) -> bool {
        let t = i as f64 / self.rate;
        let spike = i == self.next_spike;
        if spike {
            self.next_spike += 1 + (self.rng.unit() * SPIKE_EVERY * 2.0) as u64;
        }
        for (k, v) in out.iter_mut().enumerate().take(self.channels) {
            let period = 30.0 * (k + 1) as f64;
            let mut x = 10.0 * (std::f64::consts::TAU * t / period).sin() + self.rng.unit() - 0.5;
            if spike {
                x += if self.rng.next() & 1 == 0 { 25.0 } else { -25.0 };
            }
            *v = x as f32;
        }
        let gap = i == self.next_gap;
        if gap {
            self.next_gap += (GAP_EVERY * (0.5 + self.rng.unit())) as u64;
        }
        gap
    }
}

fn progress(label: &str, i: u64, n: u64, started: Instant) {
    if n >= 10 && i.is_multiple_of(n / 10) && i > 0 {
        eprint!("\r{label}: {}% ({:.0} s)", i * 100 / n, started.elapsed().as_secs_f64());
    }
}

fn write_tlm(path: &PathBuf, a: &Args, t0: i64) -> io::Result<()> {
    let desc = Descriptor {
        sequence: None,
        files: Vec::new(),
        packet_types: Vec::new(),
        events: Vec::new(),
        companion: None,
        packets: None,
        schema: SCHEMA,
        name: Some("tlmbench-gen synthetic".into()),
        endian: Endian::Little,
        header_size: 0,
        record_size: 4 * a.channels as u64,
        time: TimeSpec::Rate { rate_hz: a.rate as f64, t0_ns: t0 },
        fields: (0..a.channels)
            .map(|k| Field {
                name: format!("signal_{k}"),
                dtype: DType::F32,
                offset: 4 * k as u64,
                unit: Some("V".into()),
                scale: 1.0,
                value_offset: 0.0,
                category: None,
                bits: None,
                plugin: None,
                size: 0,
                params: None,
            })
            .collect(),
    };
    let mut w = BufWriter::with_capacity(8 << 20, File::create(path)?);
    reference::write_header(&mut w, &desc)?;
    let mut sig = Signal::new(a.seed, a.channels, a.rate);
    let mut vals = vec![0f32; a.channels];
    let gap_len = (a.rate / 10).max(1);
    let (mut gap_left, started) = (0u64, Instant::now());
    for i in 0..a.samples {
        if sig.sample(i, &mut vals) {
            gap_left = gap_len;
        }
        if gap_left > 0 {
            gap_left -= 1;
            vals.fill(f32::NAN);
        }
        for v in &vals {
            w.write_all(&v.to_le_bytes())?;
        }
        progress("tlm", i, a.samples, started);
    }
    w.flush()?;
    eprintln!();
    Ok(())
}

/// The descriptor of the packet files: a 16-byte header (sync `EB90`, the u32 payload length, 2 spare bytes, the
/// u64 packet counter), records of an f32 per channel at the rate, a CRC-32 after each payload.
fn packet_descriptor(a: &Args, t0: i64, compression: Compression) -> Descriptor {
    let mut fields: Vec<Field> = (0..a.channels)
        .map(|k| Field {
            name: format!("signal_{k}"),
            dtype: DType::F32,
            offset: 16 + 4 * k as u64,
            unit: Some("V".into()),
            scale: 1.0,
            value_offset: 0.0,
            category: None,
            bits: None,
            plugin: None,
            size: 0,
            params: None,
        })
        .collect();
    fields.push(Field {
        name: "packet".into(),
        dtype: DType::U64,
        offset: 8,
        unit: None,
        scale: 1.0,
        value_offset: 0.0,
        category: None,
        bits: None,
        plugin: None,
        size: 0,
        params: None,
    });
    Descriptor {
        sequence: None,
        schema: SCHEMA,
        name: Some(format!("tlmbench-gen packets ({compression:?})").to_lowercase()),
        endian: Endian::Little,
        header_size: 0,
        record_size: 4 * a.channels as u64,
        time: TimeSpec::Rate { rate_hz: a.rate as f64, t0_ns: t0 },
        fields,
        files: Vec::new(),
        packet_types: Vec::new(),
        events: Vec::new(),
        companion: None,
        packets: Some(Packets {
            sync: Some("EB90".into()),
            header_size: 16,
            id: None,
            length: Some(LengthField { offset: 2, dtype: DType::U32, counts: Counts::Payload, adjust: 0 }),
            checksum: Checksum::Crc32,
            compression,
        }),
    }
}

/// A packet file of the same signal as the .tlm (NaN gaps included), `--per-packet` records each.
fn write_packets(path: &PathBuf, a: &Args, t0: i64, compression: Compression) -> io::Result<()> {
    let desc = packet_descriptor(a, t0, compression);
    std::fs::write(path.with_extension("toml"), desc.to_toml())?;
    let p = desc.packets.as_ref().unwrap();
    let mut w = BufWriter::with_capacity(8 << 20, File::create(path)?);
    let mut sig = Signal::new(a.seed, a.channels, a.rate);
    let mut vals = vec![0f32; a.channels];
    let gap_len = (a.rate / 10).max(1);
    let (mut gap_left, started) = (0u64, Instant::now());
    let per = a.per_packet.max(1) as u64;
    let mut payload = Vec::with_capacity(per as usize * 4 * a.channels);
    let mut header = [0u8; 16];
    let mut flush = |payload: &mut Vec<u8>, k: u64, w: &mut BufWriter<File>| -> io::Result<()> {
        header[8..].copy_from_slice(&k.to_le_bytes());
        let bytes = tlmbench_decode::packets::encode_packet(p, false, &header, payload).map_err(io::Error::other)?;
        payload.clear();
        w.write_all(&bytes)
    };
    for i in 0..a.samples {
        if sig.sample(i, &mut vals) {
            gap_left = gap_len;
        }
        if gap_left > 0 {
            gap_left -= 1;
            vals.fill(f32::NAN);
        }
        for v in &vals {
            payload.extend_from_slice(&v.to_le_bytes());
        }
        if (i + 1) % per == 0 {
            flush(&mut payload, i / per, &mut w)?;
        }
        progress("packets", i, a.samples, started);
    }
    if !payload.is_empty() {
        flush(&mut payload, a.samples / per, &mut w)?;
    }
    w.flush()?;
    eprintln!();
    Ok(())
}

/// `-12.3456` with four decimals, without going through `format!` (100M rows).
pub(crate) fn push_fixed4(buf: &mut Vec<u8>, v: f32) {
    let scaled = (v as f64 * 1e4).round() as i64;
    if scaled < 0 {
        buf.push(b'-');
    }
    let (int, frac) = (scaled.unsigned_abs() / 10_000, scaled.unsigned_abs() % 10_000);
    push_uint(buf, int);
    buf.push(b'.');
    let f = frac as u32;
    buf.extend_from_slice(&[
        b'0' + (f / 1000) as u8,
        b'0' + (f / 100 % 10) as u8,
        b'0' + (f / 10 % 10) as u8,
        b'0' + (f % 10) as u8,
    ]);
}

fn push_uint(buf: &mut Vec<u8>, mut n: u64) {
    let mut tmp = [0u8; 20];
    let mut i = tmp.len();
    loop {
        i -= 1;
        tmp[i] = b'0' + (n % 10) as u8;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    buf.extend_from_slice(&tmp[i..]);
}

fn write_csv(path: &PathBuf, a: &Args, t0: i64) -> io::Result<()> {
    // fraction digits: as few as the sample period needs (10 kHz: 4)
    let period_num = 1_000_000_000u64;
    let exact = period_num.is_multiple_of(a.rate);
    let period_ns = period_num / a.rate;
    let digits = (0..=9u32)
        .find(|&d| exact && period_ns.is_multiple_of(10u64.pow(9 - d)) && t0 % 10i64.pow(9 - d) == 0)
        .unwrap_or(9);
    let mut w = BufWriter::with_capacity(8 << 20, File::create(path)?);
    let mut header = String::from("time_s");
    for k in 0..a.channels {
        header.push_str(&format!(",signal_{k} [V]"));
    }
    writeln!(w, "{header}")?;
    let mut sig = Signal::new(a.seed, a.channels, a.rate);
    let mut vals = vec![0f32; a.channels];
    let mut line = Vec::with_capacity(32 + 12 * a.channels);
    let gap_ns = 2_000_000_000i128;
    let (mut skip_until, started) = (i128::MIN, Instant::now());
    let mut written = 0u64;
    let mut i = 0u64;
    while written < a.samples {
        let t = t0 as i128 + i as i128 * period_num as i128 / a.rate as i128;
        if sig.sample(i, &mut vals) {
            skip_until = t + gap_ns;
        }
        i += 1;
        if t < skip_until {
            continue;
        }
        line.clear();
        let (secs, ns) = (t.div_euclid(1_000_000_000) as i64, t.rem_euclid(1_000_000_000) as u64);
        if secs < 0 {
            line.push(b'-');
        }
        push_uint(&mut line, secs.unsigned_abs());
        if digits > 0 {
            line.push(b'.');
            let frac = ns / 10u64.pow(9 - digits);
            let s = format!("{frac:0width$}", width = digits as usize);
            line.extend_from_slice(s.as_bytes());
        }
        for &v in &vals {
            line.push(b',');
            push_fixed4(&mut line, v);
        }
        line.push(b'\n');
        w.write_all(&line)?;
        progress("csv", written, a.samples, started);
        written += 1;
    }
    w.flush()?;
    eprintln!();
    Ok(())
}

fn main() -> io::Result<()> {
    let mut a = Args::parse();
    if let Some(path) = &a.verify {
        let ok = stream::verify(path, a.seed, a.rate, a.expect)?;
        std::process::exit(if ok { 0 } else { 1 });
    }
    if let Some(path) = &a.descriptor_out {
        std::fs::write(path, stream::descriptor(a.channels, a.rate).to_toml())?;
    }
    if let Some(to) = &a.send {
        return stream::send(to, a.channels, a.rate, a.seconds, a.seed, a.start_stamp.as_deref());
    }
    if let Some(path) = &a.append {
        return stream::append(path, a.channels, a.rate, a.seconds, a.seed, a.rotate_at);
    }
    if a.descriptor_out.is_some() {
        return Ok(());
    }
    if let Some(size) = a.size {
        a.samples = size / (4 * a.channels.max(1) as u64);
    }
    if a.channels == 0 || a.rate == 0 {
        eprintln!("tlmbench-gen: --channels and --rate must be at least 1");
        std::process::exit(2);
    }
    let t0 = parse_iso(&a.start).unwrap_or_else(|| {
        eprintln!("tlmbench-gen: --start {:?} is not an ISO 8601 time", a.start);
        std::process::exit(2);
    });
    let out = a.out.clone().unwrap_or_else(|| {
        std::env::var_os("TLMBENCH_DATA")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::home_dir().unwrap_or_default().join("tlmbench-data"))
    });
    if !a.stress.is_empty() {
        let out = if a.out.is_some() { out } else { out.join(format!("stress-{:?}", a.preset).to_lowercase()) };
        std::fs::create_dir_all(&out)?;
        return stress::write(&out, &a.stress, a.preset, a.seed, t0);
    }
    std::fs::create_dir_all(&out)?;
    let name = a.name.clone().unwrap_or_else(|| format!("synth-{}-{}ch", a.samples, a.channels));
    for f in &a.format {
        let (path, started) = match f {
            Format::Tlm => (out.join(format!("{name}.{}", reference::EXTENSION)), Instant::now()),
            Format::Csv => (out.join(format!("{name}.csv")), Instant::now()),
            f => (out.join(format!("{name}.{}.bin", format!("{f:?}").to_lowercase())), Instant::now()),
        };
        match (f, f.compression()) {
            (Format::Tlm, _) => write_tlm(&path, &a, t0)?,
            (Format::Csv, _) => write_csv(&path, &a, t0)?,
            (_, Some(c)) => write_packets(&path, &a, t0, c)?,
            (_, None) => unreachable!("every other format is a packet file"),
        }
        let size = std::fs::metadata(&path)?.len();
        println!("{} ({:.1} MB, {:.1} s)", path.display(), size as f64 / 1e6, started.elapsed().as_secs_f64());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixed4(v: f32) -> String {
        let mut b = Vec::new();
        push_fixed4(&mut b, v);
        String::from_utf8(b).unwrap()
    }

    #[test]
    fn counts_take_k_m_and_g_suffixes_in_either_case() {
        assert_eq!(parse_count("250"), Ok(250));
        assert_eq!(parse_count("10K"), Ok(10_000));
        assert_eq!(parse_count("2m"), Ok(2_000_000));
        assert_eq!(parse_count(" 3G "), Ok(3_000_000_000));
    }

    #[test]
    fn counts_that_are_not_whole_numbers_are_refused_with_the_text() {
        for bad in ["", "K", "1.5M", "-3", "abc"] {
            let e = parse_count(bad).unwrap_err();
            assert!(e.contains(&format!("{:?}", bad.trim())), "{e}");
        }
    }

    #[test]
    fn four_decimals_are_rounded_signed_and_padded() {
        assert_eq!(fixed4(0.0), "0.0000");
        assert_eq!(fixed4(1.5), "1.5000");
        assert_eq!(fixed4(-12.3456), "-12.3456");
        assert_eq!(fixed4(0.00004), "0.0000");
        assert_eq!(fixed4(0.00006), "0.0001");
        assert_eq!(fixed4(25.0), "25.0000");
        assert_eq!(fixed4(-0.5), "-0.5000");
    }

    #[test]
    fn push_uint_writes_every_digit_including_zero_and_the_largest_value() {
        let s = |n| {
            let mut b = Vec::new();
            push_uint(&mut b, n);
            String::from_utf8(b).unwrap()
        };
        assert_eq!(s(0), "0");
        assert_eq!(s(1_000_100), "1000100");
        assert_eq!(s(u64::MAX), u64::MAX.to_string());
    }

    #[test]
    fn the_random_unit_stays_in_zero_to_one_and_the_same_seed_repeats() {
        let (mut a, mut b) = (Rng(12345), Rng(12345));
        for _ in 0..1000 {
            let u = a.unit();
            assert!((0.0..1.0).contains(&u));
            assert_eq!(u.to_bits(), b.unit().to_bits());
        }
    }

    #[test]
    fn a_signal_repeats_per_seed_and_differs_between_seeds() {
        let run = |seed| {
            let mut s = Signal::new(seed, 2, 100);
            let mut out = [0f32; 2];
            (0..50)
                .flat_map(|i| {
                    s.sample(i, &mut out);
                    out
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(run(1), run(1));
        assert_ne!(run(1), run(2));
    }

    #[test]
    fn channels_follow_a_sine_of_amplitude_ten_with_noise_of_half_a_unit() {
        let mut s = Signal::new(1, 2, 100);
        let mut out = [0f32; 2];
        // 7.5 s in: a quarter of channel 0's 30 s period (sin = 1), an eighth of channel 1's 60 s period
        s.sample(750, &mut out);
        assert!((out[0] - 10.0).abs() <= 0.5 + 1e-4, "{out:?}");
        let want = 10.0 * (std::f64::consts::TAU * 7.5 / 60.0).sin();
        assert!((out[1] as f64 - want).abs() <= 0.5 + 1e-4, "{out:?}");
    }

    #[test]
    fn a_spike_adds_or_subtracts_25_and_a_gap_is_reported_where_it_starts() {
        let mut s = Signal::new(1, 1, 100);
        let (spike_at, gap_at) = (s.next_spike, s.next_gap);
        let mut out = [0f32; 1];
        assert!(!s.sample(spike_at.saturating_sub(1), &mut out) || spike_at == 0);
        s.sample(spike_at, &mut out);
        let plain = 10.0 * (std::f64::consts::TAU * spike_at as f64 / 100.0 / 30.0).sin();
        assert!((out[0] as f64 - plain).abs() > 24.0, "{} vs {plain}", out[0]);
        assert!(s.next_spike > spike_at);
        assert!(s.sample(gap_at, &mut out));
        assert!(s.next_gap > gap_at);
    }

    #[test]
    fn only_packet_formats_have_a_compression() {
        assert_eq!(Format::Tlm.compression(), None);
        assert_eq!(Format::Csv.compression(), None);
        assert_eq!(Format::Packets.compression(), Some(Compression::None));
        assert_eq!(Format::Zstd.compression(), Some(Compression::Zstd));
        assert_eq!(Format::Lz4.compression(), Some(Compression::Lz4));
        assert_eq!(Format::Gzip.compression(), Some(Compression::Gzip));
    }
}
