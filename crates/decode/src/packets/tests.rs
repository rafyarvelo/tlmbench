use tlmbench_core::chunks::Held;
use tlmbench_core::{Recording, TraceKind, Viewport};

use super::*;
use crate::descriptor::{Checksum, Counts};
use crate::descriptor::{Field, LengthField, TimeUnit};
#[allow(unused_imports)]
use crate::packets_core::*;

/// 12-byte header: sync EB90, u16 payload length, u32 packet counter, 4 spare bytes. Records: u64 time (µs) and
/// an f32 and an i16 (scaled), 14 bytes.
fn desc(compression: Compression, checksum: Checksum) -> Descriptor {
    let field = |name: &str, dtype, offset| Field {
        name: name.into(),
        dtype,
        offset,
        unit: None,
        scale: 1.0,
        value_offset: 0.0,
        category: None,
        bits: None,
        plugin: None,
        size: 0,
        params: None,
    };
    let mut w = field("w", DType::I16, 24);
    w.scale = 0.5;
    Descriptor {
        schema: 1,
        name: Some("bench packets".into()),
        endian: Endian::Big,
        header_size: 0,
        record_size: 14,
        sequence: None,
        time: TimeSpec::Field { field: "t".into(), unit: TimeUnit::Us, t0_ns: 0, channel: false },
        fields: vec![field("count", DType::U32, 4), field("t", DType::U64, 12), field("v", DType::F32, 20), w],
        files: Vec::new(),
        packet_types: Vec::new(),
        events: Vec::new(),
        companion: None,
        packets: Some(Packets {
            sync: Some("EB90".into()),
            header_size: 12,
            id: None,
            length: Some(LengthField { offset: 2, dtype: DType::U16, counts: Counts::Payload, adjust: 0 }),
            checksum,
            compression,
        }),
    }
}

/// `packets` packets of `per` records each; record i has t = 1000·i µs, v = i / 4, w = i mod 100.
fn bytes(d: &Descriptor, packets: usize, per: usize) -> Vec<u8> {
    bytes_with(d, packets, per, |i| i * 1000)
}

/// [`bytes`] with record i's time field set to `time(i)`.
fn bytes_with(d: &Descriptor, packets: usize, per: usize, time: impl Fn(u64) -> u64) -> Vec<u8> {
    let p = d.packets.as_ref().unwrap();
    let mut out = Vec::new();
    for k in 0..packets {
        let mut header = vec![0u8; 12];
        header[4..8].copy_from_slice(&(k as u32).to_be_bytes());
        let mut payload = Vec::new();
        for j in 0..per {
            let i = (k * per + j) as u64;
            payload.extend_from_slice(&time(i).to_be_bytes());
            payload.extend_from_slice(&(i as f32 / 4.0).to_be_bytes());
            payload.extend_from_slice(&((i % 100) as i16).to_be_bytes());
        }
        out.extend(encode_packet(p, true, &header, &payload).unwrap());
    }
    out
}

fn open(dir: &Path, name: &str, d: &Descriptor, data: &[u8]) -> PacketFile {
    let path = dir.join(name);
    fs::write(&path, data).unwrap();
    PacketFile::open(&path, d.clone(), None, "bench", &dir.join("cache")).unwrap()
}

#[test]
fn every_compression_reads_back() {
    let tmp = tempfile::tempdir().unwrap();
    for c in [Compression::None, Compression::Zstd, Compression::Lz4, Compression::Gzip] {
        let d = desc(c, Checksum::Crc16Ccitt);
        let f = open(tmp.path(), &format!("{c:?}.bin"), &d, &bytes(&d, 300, 500));
        let n = 150_000;
        assert_eq!((f.info().samples, f.bad_packets, f.skipped_bytes), (n, 0, 0), "{c:?}");
        let names: Vec<_> = f.info().channels.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["count", "v", "w"]);
        assert_eq!((f.info().t_first, f.info().t_last), (Some(0), Some((n as i64 - 1) * 1_000_000)));
        let h = Held::default();
        // header fields repeat for each record of a packet
        assert_eq!((f.value_at(0, 499, &h), f.value_at(0, 500, &h)), (0.0, 1.0), "{c:?}");
        assert_eq!(f.value_at(1, 123_457, &h), 123_457.0 / 4.0);
        assert_eq!(f.value_at(2, 123_457, &h), 57.0 * 0.5);
        assert_eq!(f.time_at(70_001), 70_001_000_000);
        assert_eq!(f.lower_bound(70_000_500_000), 70_001);
        // decoded chunks and summaries agree with reads one by one
        let chunks = Channels::decode_chunks(&f, &[1, 2], 1..3);
        assert_eq!(chunks[0][1].values::<f32>()[5], (2 * CHUNK_SAMPLES + 5) as f32 / 4.0);
        assert_eq!(chunks[1][0].values::<i16>()[7], ((CHUNK_SAMPLES + 7) % 100) as i16);
        let all = Channels::summarize_all(&f, 1024, 1024 + 4096);
        assert_eq!(all[1], f.summarize(1, 1024, 1024 + 4096));
        let tr = f.trace(1, Viewport { t0: 0, t1: n as i64 * 1_000_000, width_px: 200, raw_max: 0 });
        assert_eq!(tr.kind, TraceKind::M4);
        assert_eq!(f.read(1, 10, 13), tlmbench_core::Column::F32(vec![2.5, 2.75, 3.0]));
    }
}

/// Every field type in a packet's records, both byte orders: values, chunks and summaries agree with what was
/// written; and a file timed by its packets' order alone (coverage, Nov 24).
#[test]
fn every_type_reads_alike_and_an_index_time_counts_records() {
    use DType::*;
    let types = [I8, I16, I32, I64, U8, U16, U32, U64, F32, F64];
    let value =
        |t: DType, i: usize| if matches!(t, U8 | U16 | U32 | U64) { (i % 100) as f64 } else { -((i % 100) as f64) };
    let tmp = tempfile::tempdir().unwrap();
    for (k, endian) in [Endian::Little, Endian::Big].into_iter().enumerate() {
        let big = endian == Endian::Big;
        let mut offset = 12; // after the packet header
        let fields: Vec<Field> = types
            .iter()
            .map(|&t| {
                let f = Field {
                    name: format!("{t:?}"),
                    dtype: t,
                    offset,
                    unit: None,
                    scale: 1.0,
                    value_offset: 0.0,
                    category: None,
                    bits: None,
                    plugin: None,
                    size: 0,
                    params: None,
                };
                offset += t.size();
                f
            })
            .collect();
        let mut d = desc(Compression::Lz4, Checksum::None);
        d.endian = endian;
        d.record_size = offset - 12;
        d.fields = fields;
        d.time = if big { TimeSpec::Index } else { TimeSpec::Rate { rate_hz: 1000.0, t0_ns: 0 } };
        let p = d.packets.clone().unwrap();
        // a u16 length: 1000 records of 42 bytes fit a packet
        let (packets, per) = (80, 1000);
        let mut data = Vec::new();
        for pk in 0..packets {
            let mut payload = Vec::new();
            for j in 0..per {
                let i = pk * per + j;
                for &t in &types {
                    let v = value(t, i);
                    macro_rules! put {
                        ($ty:ty) => {{
                            let x = v as $ty;
                            payload.extend_from_slice(&if big { x.to_be_bytes() } else { x.to_le_bytes() });
                        }};
                    }
                    match t {
                        I8 => put!(i8),
                        I16 => put!(i16),
                        I32 => put!(i32),
                        I64 => put!(i64),
                        U8 => put!(u8),
                        U16 => put!(u16),
                        U32 => put!(u32),
                        U64 => put!(u64),
                        F32 => put!(f32),
                        F64 => put!(f64),
                    }
                }
            }
            data.extend(encode_packet(&p, big, &[0u8; 12], &payload).unwrap());
        }
        let f = open(tmp.path(), &format!("types{k}.bin"), &d, &data);
        let n = packets * per;
        assert_eq!(f.info().samples, n, "{endian:?}: {} bad packets, {} bytes skipped", f.bad_packets, f.skipped_bytes);
        let h = Held::default();
        for (c, &t) in types.iter().enumerate() {
            for i in [0, 999, 1000, n - 1] {
                assert_eq!(f.value_at(c, i, &h), value(t, i), "{t:?} {endian:?} record {i}");
            }
        }
        if big {
            // timed by order: record i at i seconds, from 0
            assert_eq!(f.info().time, TimeSource::Index);
            assert_eq!((f.time_at(0), f.time_at(n - 1)), (0, (n as i64 - 1) * 1_000_000_000));
            assert_eq!((f.info().t_first, f.info().t_last), (Some(0), Some((n as i64 - 1) * 1_000_000_000)));
        }
        let chans: Vec<usize> = (0..types.len()).collect();
        let chunks = Channels::decode_chunks(&f, &chans, 0..2);
        assert!(chunks.iter().all(|c| c.len() == 2));
        for (a, b) in [(0, n), (256 * 4, 256 * 200)] {
            let all = Channels::summarize_all(&f, a, b);
            for (c, got) in all.iter().enumerate() {
                assert_eq!(got.len(), f.summarize(c, a, b).len(), "{:?}", types[c]);
            }
        }
        // past the end: no records, and a time past the last finds the end
        assert_eq!(f.lower_bound(f.time_at(n - 1) + 1), n);
    }
}

/// A descriptor without [packets] isn't a packet file; an empty file has no times; a damaged index left in the
/// cache is rebuilt, not trusted (coverage, Nov 24).
#[test]
fn a_wrong_descriptor_an_empty_file_and_a_stale_index() {
    let tmp = tempfile::tempdir().unwrap();
    let d = desc(Compression::None, Checksum::None);
    let path = tmp.path().join("p.bin");
    fs::write(&path, bytes(&d, 3, 10)).unwrap();
    let mut flat = d.clone();
    flat.packets = None;
    // big enough for the fields' offsets (which count the packet header), so it fails for the missing table alone
    flat.record_size = 26;
    let err = PacketFile::open(&path, flat, None, "bench", &tmp.path().join("cache")).unwrap_err().to_string();
    assert!(err.contains("no [packets] table"), "{err}");

    let empty = open(tmp.path(), "empty.bin", &d, &[]);
    assert_eq!((empty.info().samples, empty.info().t_first, empty.info().t_last), (0, None, None));

    let f = open(tmp.path(), "p.bin", &d, &bytes(&d, 3, 10));
    assert_eq!(f.info().samples, 30);
    drop(f);
    let dirs: Vec<_> = fs::read_dir(tmp.path().join("cache/packets")).unwrap().flatten().map(|e| e.path()).collect();
    for dir in &dirs {
        if dir.join("index.bin").exists() {
            fs::write(dir.join("index.bin"), b"short").unwrap();
        }
    }
    let again = PacketFile::open(&path, d.clone(), None, "bench", &tmp.path().join("cache")).unwrap();
    assert_eq!(again.info().samples, 30, "rebuilt from the file");
    assert_eq!(again.value_at(1, 29, &Held::default()), 29.0 / 4.0);
}

#[test]
fn the_index_names_its_source_for_the_cache() {
    // the store keeps a packet index while its source is open (it reads the source's fingerprint from `opened`)
    let tmp = tempfile::tempdir().unwrap();
    let d = desc(Compression::None, Checksum::None);
    let f = open(tmp.path(), "named.bin", &d, &bytes(&d, 3, 10));
    let fp = crate::cache::fingerprint(&tmp.path().join("named.bin")).unwrap();
    let dirs: Vec<_> = fs::read_dir(tmp.path().join("cache/packets")).unwrap().flatten().map(|e| e.path()).collect();
    assert_eq!(dirs.len(), 1);
    assert_eq!(fs::read_to_string(dirs[0].join("opened")).unwrap(), fp);
    drop(f);
}

#[test]
fn damaged_packets_are_skipped_and_counted() {
    let tmp = tempfile::tempdir().unwrap();
    let d = desc(Compression::Zstd, Checksum::Crc32);
    let mut data = b"junk before".to_vec();
    let good = bytes(&d, 10, 100);
    data.extend_from_slice(&good);
    // flip a byte inside the third packet's payload
    let starts: Vec<usize> = data.windows(2).enumerate().filter(|(_, w)| w == &[0xeb, 0x90]).map(|(i, _)| i).collect();
    data[starts[2] + 20] ^= 0xff;
    data.extend_from_slice(b"trailing");
    let f = open(tmp.path(), "damaged.bin", &d, &data);
    assert_eq!((f.info().samples, f.bad_packets), (900, 1));
    assert!(f.skipped_bytes >= 19, "{}", f.skipped_bytes);
    // and says so when it opens (stress `damaged`, Dec 20: counted but never shown)
    let notes = f.info().notes.join(" ");
    assert!(
        notes.contains("1 packet was damaged (a bad checksum") && notes.contains("of the file are in no good packet"),
        "{notes}"
    );
    // record 200 is now the fourth packet's first
    assert_eq!(f.time_at(200), 300 * 1_000_000);
}

#[test]
fn without_a_sync_word_a_bad_length_ends_the_file() {
    let tmp = tempfile::tempdir().unwrap();
    let mut d = desc(Compression::None, Checksum::Sum8);
    let mut data = bytes(&d, 5, 10);
    d.packets.as_mut().unwrap().sync = None;
    let per = data.len() / 5;
    data[2 * per + 2] = 0xff; // the third packet's length now runs past the end
    let f = open(tmp.path(), "nosync.bin", &d, &data);
    assert_eq!((f.info().samples, f.bad_packets), (20, 0));
}

#[test]
fn the_index_is_built_once() {
    let tmp = tempfile::tempdir().unwrap();
    let d = desc(Compression::Lz4, Checksum::None);
    let data = bytes(&d, 20, 50);
    let a = open(tmp.path(), "once.bin", &d, &data);
    let dirs: Vec<_> = fs::read_dir(tmp.path().join("cache/packets")).unwrap().map(|e| e.unwrap().path()).collect();
    assert_eq!(dirs.len(), 1);
    let before = fs::metadata(dirs[0].join("index.bin")).unwrap().modified().unwrap();
    let b = PacketFile::open(&tmp.path().join("once.bin"), d, None, "bench", &tmp.path().join("cache")).unwrap();
    assert_eq!(a.info(), b.info());
    assert_eq!(fs::metadata(dirs[0].join("index.bin")).unwrap().modified().unwrap(), before);
}

#[test]
fn backwards_time_is_flagged_and_placed_after_not_reordered() {
    let tmp = tempfile::tempdir().unwrap();
    let d = desc(Compression::None, Checksum::None);
    let mut data = bytes(&d, 2, 3);
    let second = data.len() / 2;
    data.extend_from_within(..second); // packet 0 again, after packet 1
    let path = tmp.path().join("back.bin");
    fs::write(&path, &data).unwrap();
    let f = PacketFile::open(&path, d.clone(), None, "bench", &tmp.path().join("cache")).unwrap();
    // nine records in file order: the packet that starts again follows the latest time, keeping its spacing
    assert_eq!(f.info().samples, 9);
    let notes = f.info().notes.join(" ");
    assert!(notes.contains("Time goes backwards in 1 record (first at record 7"), "{notes}");
    let times: Vec<i64> = (0..9).map(|i| Times::at(&PacketTimes { file: &f }, i)).collect();
    assert!(times.windows(2).all(|w| w[0] < w[1]), "{times:?}");
    assert_eq!(times[6] - times[5], times[5] - times[4]);
    assert_eq!(times[8] - times[6], times[2] - times[0]);
    assert_eq!(f.info().t_last, Some(times[8]));
    // reopened from the index: the places and the note come back with it
    let again = PacketFile::open(&path, d, None, "bench", &tmp.path().join("cache")).unwrap();
    assert_eq!(again.info().notes, f.info().notes);
    let again_times: Vec<i64> = (0..9).map(|i| Times::at(&PacketTimes { file: &again }, i)).collect();
    assert_eq!(again_times, times);
}

/// The TOML the prototype's descriptor form writes for the ESC logger: fixed 24-byte frames (sync, CRC-16, no length).
const ESC: &str = r#"schema = 1
name = "ESC telemetry"
files = ["esc_bench_*.bin"]
endian = "little"
record_size = 20

[time]
source = "field"
field = "timestamp_us"
unit = "us"

[[fields]]
name = "seq"
type = "u16"
offset = 2

[[fields]]
name = "timestamp_us"
type = "u32"
offset = 4

[[fields]]
name = "battery_v"
type = "u16"
offset = 14
unit = "V"
scale = 0.001

[packets]
sync = "A55A"
header_size = 2
checksum = "crc16-ccitt"
"#;

#[test]
fn fixed_frames_without_a_length_field() {
    let tmp = tempfile::tempdir().unwrap();
    let d = Descriptor::parse(ESC).unwrap();
    assert_eq!(d.files, ["esc_bench_*.bin"]);
    let p = d.packets.as_ref().unwrap();
    let mut data = vec![0x00, 0x13]; // stray bytes before the first sync
    for k in 0..50u32 {
        let mut rec = vec![0u8; 20];
        rec[0..2].copy_from_slice(&(k as u16).to_le_bytes());
        rec[2..6].copy_from_slice(&(120_000_000 + k * 10_000).to_le_bytes());
        rec[12..14].copy_from_slice(&(24_000 + k as u16).to_le_bytes());
        // `encode_packet` puts the sync in the 2-byte header; the record follows it
        data.extend(encode_packet(p, false, &[0, 0], &rec).unwrap());
    }
    data[2 + 24 * 10 + 9] ^= 1; // a bit flip in frame 10: its CRC fails
    let f = open(tmp.path(), "esc_bench_0930.bin", &d, &data);
    assert_eq!((f.info().samples, f.bad_packets), (49, 1));
    let h = Held::default();
    assert_eq!(f.info().t_first, Some(120_000_000_000));
    assert_eq!((f.value_at(0, 9, &h), f.value_at(0, 10, &h)), (9.0, 11.0)); // frame 10 is gone
    assert!((f.value_at(2, 0, &h) - 24.0).abs() < 1e-9); // seq, timestamp_us (kept as a channel), battery_v
}

const TYPES: &str = r#"
    schema = 1
    name = "flight"
    endian = "big"
    [packets]
    sync = "EB90"
    header_size = 8
    length = { offset = 2, type = "u16" }
    id = { offset = 4, type = "u8" }
    checksum = "crc16-ccitt"
    compression = "zstd"
    [[packet_types]]
    id = 1
    name = "gps"
    record_size = 12
    time = { source = "field", field = "t", unit = "us" }
    fields = [ { name = "t", type = "u64", offset = 8 }, { name = "lat", type = "f32", offset = 16 } ]
    [[packet_types]]
    id = 2
    name = "imu"
    record_size = 14
    time = { source = "rate", rate_hz = 1000.0 }
    fields = [ { name = "ax", type = "i16", offset = 8 }, { name = "ay", type = "i16", offset = 10 } ]
"#;

/// Packets of both types alternating, then one with an id no type claims: gps record i (t = i s, lat = i),
/// imu record i (ax = i, ay = -i).
fn flight(d: &Descriptor, rounds: usize) -> Vec<u8> {
    let p = d.packets.as_ref().unwrap();
    let packet = |id: u8, payload: &[u8]| {
        let mut header = vec![0u8; 8];
        header[4] = id;
        encode_packet(p, true, &header, payload).unwrap()
    };
    let mut out = Vec::new();
    for r in 0..rounds {
        let gps: Vec<u8> = (0..10u64)
            .flat_map(|j| {
                let i = (r * 10) as u64 + j;
                [(i * 1_000_000).to_be_bytes().to_vec(), (i as f32).to_be_bytes().to_vec()].concat()
            })
            .collect();
        let imu: Vec<u8> = (0..20i16)
            .flat_map(|j| {
                let i = r as i16 * 20 + j;
                [0u8; 0].into_iter().chain(i.to_be_bytes()).chain((-i).to_be_bytes()).chain([0; 10])
            })
            .collect();
        out.extend(packet(1, &gps));
        out.extend(packet(2, &imu));
        if r == 1 {
            out.extend(packet(9, &[1, 2, 3]));
        }
    }
    out
}

#[test]
fn packet_types_open_one_recording_each() {
    let tmp = tempfile::tempdir().unwrap();
    let d = Descriptor::parse(TYPES).unwrap();
    let data = flight(&d, 5);
    let (path, toml) = (tmp.path().join("flight.bin"), tmp.path().join("flight.toml"));
    fs::write(&path, &data).unwrap();
    fs::write(&toml, TYPES).unwrap();
    let opts = crate::OpenOptions {
        descriptor: Some(toml.clone()),
        part: None,
        profile: None,
        cache_dir: Some(tmp.path().join("c")),
        adjust: Vec::new(),
    };
    let all = crate::open_all(&path, &opts).unwrap();
    let infos: Vec<_> = all.iter().map(|r| (r.info().part.clone().unwrap(), r.info().samples)).collect();
    assert_eq!(infos, [("gps".to_owned(), 50), ("imu".to_owned(), 100)]);
    let h = Held::default();
    assert_eq!(all[0].value_at(1, 33, &h), 33.0); // t is channel 0
    assert_eq!(all[0].time_at(33), 33_000_000_000);
    assert_eq!((all[1].value_at(0, 77, &h), all[1].value_at(1, 77, &h)), (77.0, -77.0));
    assert_eq!(all[1].info().channels.len(), 2);
    // one type by name; without one, a file with several refuses to open
    let imu = crate::open(&path, &crate::OpenOptions { part: Some("imu".into()), ..opts.clone() }).unwrap();
    assert_eq!(imu.info().samples, 100);
    let err = crate::open(&path, &opts).err().unwrap().to_string();
    assert!(err.contains("2 packet types (gps, imu)"), "{err}");
    let err = crate::open(&path, &crate::OpenOptions { part: Some("nope".into()), ..opts }).err().unwrap().to_string();
    assert!(err.contains("no packet type \"nope\""), "{err}");
}

#[test]
fn packet_types_split_the_skipped_counts() {
    let tmp = tempfile::tempdir().unwrap();
    let d = Descriptor::parse(TYPES).unwrap();
    let mut data = flight(&d, 3);
    data.extend_from_slice(b"tail");
    let path = tmp.path().join("flight.bin");
    fs::write(&path, &data).unwrap();
    let parts = d.parts();
    let open = |k: usize| {
        let (pd, part) = parts[k].clone();
        PacketFile::open(&path, pd, part, "flight", &tmp.path().join("cache")).unwrap()
    };
    let (gps, imu) = (open(0), open(1));
    // the unknown-id packet is bad once (the first type counts it); other types' bytes are not skipped bytes
    assert_eq!((gps.bad_packets, imu.bad_packets), (1, 0));
    assert_eq!(gps.skipped_bytes, imu.skipped_bytes);
    // and the note says it is of a type no one named, not damaged (Dec 20)
    let notes = gps.info().notes.join(" ");
    assert!(
        notes.contains("1 packet is of a type the descriptor doesn't name") && !notes.contains("damaged"),
        "{notes}"
    );
    assert!(gps.skipped_bytes < 40, "{}", gps.skipped_bytes);
    // each type has its own index
    assert_eq!(fs::read_dir(tmp.path().join("cache/packets")).unwrap().count(), 2);
}

#[test]
fn packet_types_without_a_length_frame_by_the_types_size() {
    let tmp = tempfile::tempdir().unwrap();
    let text = TYPES.replace("    length = { offset = 2, type = \"u16\" }\n", "").replace("\"zstd\"", "\"none\"");
    let d = Descriptor::parse(&text).unwrap();
    let p = d.packets.as_ref().unwrap();
    let mut data = Vec::new();
    for i in 0..6u8 {
        let (id, size) = if i % 2 == 0 { (1u8, 12) } else { (2, 14) };
        let mut header = vec![0u8; 8];
        header[4] = id;
        data.extend(encode_packet(p, true, &header, &vec![i; size]).unwrap());
    }
    let path = tmp.path().join("fixed.bin");
    fs::write(&path, &data).unwrap();
    for (k, want) in [3, 3].into_iter().enumerate() {
        let (pd, part) = d.parts()[k].clone();
        let f = PacketFile::open(&path, pd, part, "flight", &tmp.path().join("cache")).unwrap();
        assert_eq!((f.info().samples, f.bad_packets, f.skipped_bytes), (want, 0, 0), "type {k}");
    }
}

#[test]
fn a_counter_time_base_is_unwrapped_across_and_inside_packets() {
    let tmp = tempfile::tempdir().unwrap();
    let mut d = desc(Compression::Zstd, Checksum::Crc16Ccitt);
    // a counter of 100 000 ticks of 1 MHz: one wrap every 100 records, 1 ms a record
    d.time = TimeSpec::Counter { field: "t".into(), clock_hz: 1e6, wraps_at: Some(100_000), t0_ns: 7, channel: false };
    let data = bytes_with(&d, 300, 250, |i| i * 1000 % 100_000);
    let f = open(tmp.path(), "counter.bin", &d, &data);
    let n = 300 * 250;
    assert_eq!(f.info().samples, n);
    assert_eq!(f.info().time, TimeSource::Column { name: "t".into() });
    assert_eq!((f.info().t_first, f.info().t_last), (Some(7), Some(7 + (n as i64 - 1) * 1_000_000)));
    // a window over a wrap inside a packet (record 100) and one at a packet boundary (record 5000 = 20 × 250)
    for at in [100i64, 5_000] {
        let tr = f.trace(
            0,
            Viewport { t0: (at - 3) * 1_000_000 + 7, t1: (at + 3) * 1_000_000 + 7, width_px: 100, raw_max: 0 },
        );
        let want: Vec<i64> = (at - 4..=at + 3).map(|i| i * 1_000_000 + 7).collect(); // and the sample before
        assert_eq!(&tr.t[..8], &want[..], "window at {at}");
    }
    // reopened from the index: the wraps come from the manifest
    let again =
        PacketFile::open(&tmp.path().join("counter.bin"), d.clone(), None, "bench", &tmp.path().join("cache")).unwrap();
    assert_eq!(again.info().t_last, f.info().t_last);
    // a counter that goes back by less than half its range is time going backwards: flagged and placed after
    let bad = bytes_with(&d, 2, 3, |i| [10u64, 20, 5, 6, 7, 8][i as usize] * 1000);
    let path = tmp.path().join("bad.bin");
    fs::write(&path, &bad).unwrap();
    let f = PacketFile::open(&path, d, None, "bench", &tmp.path().join("cache")).unwrap();
    // it follows the latest time, one interval (10 ms) on, and the rest keep their spacing; it says so
    assert_eq!(f.info().t_last, Some(33_000_000 + 7));
    let notes = f.info().notes.join(" ");
    assert!(notes.contains("Time goes backwards in 1 record (first at record 3"), "{notes}");
}

#[test]
fn a_bitfield_in_a_packet_header_is_read_in_place() {
    let tmp = tempfile::tempdir().unwrap();
    let mut d = desc(Compression::None, Checksum::None);
    // the packet counter (u32 at 4): its low 4 bits as a channel, and bits 4 to 9 signed
    let mut low = d.fields[0].clone();
    low.name = "low".into();
    low.bits = Some(crate::descriptor::Bits { shift: 0, width: 4 });
    let mut signed = d.fields[0].clone();
    signed.name = "mid".into();
    signed.dtype = DType::I32;
    signed.bits = Some(crate::descriptor::Bits { shift: 4, width: 6 });
    d.fields.extend([low, signed]);
    let f = open(tmp.path(), "bits.bin", &d, &bytes(&d, 40, 10));
    let h = Held::default();
    let names: Vec<_> = f.info().channels.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["count", "v", "w", "low", "mid"]);
    for k in [0usize, 7, 15, 16, 33, 39] {
        let i = k * 10 + 3; // a record of packet k
        let k = k as i64;
        assert_eq!(f.value_at(3, i, &h), (k & 15) as f64, "low of packet {k}");
        let mid = (k >> 4) & 63;
        assert_eq!(f.value_at(4, i, &h), if mid >= 32 { mid - 64 } else { mid } as f64, "mid of packet {k}");
    }
}
