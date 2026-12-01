//! Raw capture (owner, Dec 1): a packet stream (a descriptor with `[packets]`) is recorded as it arrives, the bytes
//! exactly as received, to the session's `source-N.<ext>`. There is no `.tlm` beside it: the file reopens through the
//! same descriptor like any file of its kind, and the session keeps a copy of that descriptor naming the file
//! (`.tlmbench/decoders/source-N.toml`), so it does without the one it was connected with. A fixed-width stream keeps
//! its `.tlm`, which is already its raw records plus a header.
//!
//! Three threads share the work:
//!
//! - **ingest** reads the socket or port into a byte ring (never blocking: bytes that don't fit are dropped and
//!   counted, as for any source);
//! - **capture** drains the ring into the raw file and publishes how many bytes are on disk;
//! - **decode** follows that file as it grows, frames its packets by the descriptor's rules (the file reader's,
//!   `tlmbench_decode::packets::frame_stream`) and hands each packet type's records to its source's writer, which
//!   appends them to a `.tlm` in a scratch folder (the app cache's `live/`) that the live view follows. That copy is
//!   dropped with the view: the recording is the raw file.
//!
//! The decoder reads a file, so it never drops anything: it waits for the writers instead.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tlmbench_decode::descriptor::Descriptor;

use crate::{
    Counters, Endpoint, Options, Parts, Ring, connect_tcp, connect_tcp_until, linked, open_serial, packets, pump,
    pump_udp,
};

/// A raw stream's ring buffer: about 10 s at 6 MB/s.
pub(crate) const RAW_RING: usize = 64 << 20;
/// Each packet type's ring between the decoder and its writer.
pub(crate) const DECODED_RING: usize = 4 << 20;

/// A raw stream's capture, shared by the connection's sources.
#[derive(Debug)]
pub(crate) struct Raw {
    /// The recording: the bytes as received.
    pub file: PathBuf,
    /// The ring's size, and the most it has held.
    pub cap: usize,
    pub high: AtomicU64,
    /// Bytes received, and those that found the ring full (missing from the file).
    pub bytes_in: AtomicU64,
    pub dropped: AtomicU64,
    /// Bytes on disk: the decoder reads up to here.
    written: AtomicU64,
    /// The ingest thread has ended, and then the capture has written all it received.
    ingest_ended: AtomicBool,
    done: AtomicBool,
}

/// A folder for a raw stream's decoded records while it is live, removed when the last holder lets go. Its `.held`
/// is locked meanwhile, so the cache's sweep removes one that a process which ended left behind (D-store-11).
#[derive(Debug)]
pub struct Scratch {
    dir: PathBuf,
    held: Option<File>,
}

impl Scratch {
    /// A new folder under `root` (the system's temporary folder when None).
    pub fn create(root: Option<&Path>) -> io::Result<Arc<Scratch>> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let root = root.map_or_else(|| std::env::temp_dir().join("tlmbench-live"), Path::to_owned);
        let dir = root.join(format!("raw-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        if dir.exists() {
            // left by an earlier process with this id
            std::fs::remove_dir_all(&dir)?;
        }
        std::fs::create_dir_all(&dir)?;
        let held = File::options().create(true).truncate(false).write(true).open(dir.join(".held"))?;
        let _ = held.try_lock();
        Ok(Arc::new(Scratch { dir, held: Some(held) }))
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        drop(self.held.take());
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The extension a stream decoded by `d` is recorded raw with, by default: its first `files` pattern's (`*.bin`
/// gives `bin`), else `bin`. None: `d` records `.tlm` (fixed-width frames, no `[packets]`).
pub fn default_extension(d: &Descriptor) -> Option<String> {
    d.packets.as_ref()?;
    let own = d.files.iter().find_map(|p| p.rsplit_once('.').and_then(|(_, e)| check_extension(e).ok()));
    Some(own.unwrap_or_else(|| "bin".into()))
}

/// A raw file's extension as typed (`.bin` or `bin`): letters, digits, `-` and `_`, at most 16, and not `tlm` (the
/// reference format's, which a raw file isn't).
pub fn check_extension(ext: &str) -> Result<String, String> {
    let e = ext.trim().trim_start_matches('.');
    if e.is_empty() {
        return Err("Type an extension for the recording's file, like bin".into());
    }
    if e.len() > 16 || !e.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        return Err(format!("\"{e}\" can't be a file extension: use letters, digits, - and _ (at most 16)"));
    }
    if e.eq_ignore_ascii_case(tlmbench_decode::reference::EXTENSION) {
        return Err("A raw recording can't be a .tlm file: that's the reference format. Try bin".into());
    }
    Ok(e.to_owned())
}

/// Writes the session's copy of `d` for its raw file `file` (in `session`): `.tlmbench/decoders/<stem>.toml`, its
/// `files` naming that file alone, so the recording reopens through it wherever the folder goes.
pub fn write_decoder(session: &Path, d: &Descriptor, file: &str) -> io::Result<PathBuf> {
    let dir = session.join(".tlmbench").join("decoders");
    std::fs::create_dir_all(&dir)?;
    let mut d = d.clone();
    d.files = vec![file.to_owned()];
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    let path = dir.join(format!("{stem}.toml"));
    std::fs::write(&path, d.to_toml())?;
    Ok(path)
}

/// A packet type's end of the decoder: its ring's producer and size, its source's counters and parts, its record size.
pub(crate) type End = (rtrb::Producer<u8>, usize, Arc<Counters>, Arc<Parts>, usize);

/// Starts capturing `endpoint` into `raw_file` (just created as `file`) and decoding it into `ends`; returns
/// the capture and its threads. `all` are every type's counters: an error is theirs, and they end together.
#[allow(clippy::too_many_arguments)]
pub(crate) fn start(
    endpoint: Endpoint,
    raw_file: &Path,
    mut file: File,
    cap: usize,
    mut demux: packets::Demux,
    ends: Vec<End>,
    all: Vec<Arc<Counters>>,
    stop: Arc<AtomicBool>,
    opts: &Options,
) -> io::Result<(Arc<Raw>, Vec<JoinHandle<()>>)> {
    let raw = Arc::new(Raw {
        file: raw_file.to_owned(),
        cap,
        high: AtomicU64::new(0),
        bytes_in: AtomicU64::new(0),
        dropped: AtomicU64::new(0),
        written: AtomicU64::new(0),
        ingest_ended: AtomicBool::new(false),
        done: AtomicBool::new(false),
    });
    let (mut producer, mut consumer) = rtrb::RingBuffer::<u8>::new(cap);
    let fail_all = |all: &[Arc<Counters>], e: &dyn std::fmt::Display| all.iter().for_each(|c| c.fail(e));

    let ingest = {
        let (raw, all, stop, opts, endpoint) = (raw.clone(), all.clone(), stop.clone(), opts.clone(), endpoint.clone());
        thread::Builder::new().name(format!("ingest {endpoint}")).spawn(move || {
            let mut feed = |b: &[u8]| {
                raw.bytes_in.fetch_add(b.len() as u64, Ordering::Relaxed);
                // a device's bytes are let go while every type is paused (a gap)
                if all.iter().all(|c| c.paused.load(Ordering::Relaxed)) {
                    return;
                }
                let fit = b.len().min(producer.slots());
                if fit > 0 {
                    let mut chunk = producer.write_chunk(fit).expect("fits: checked against slots");
                    let (x, y) = chunk.as_mut_slices();
                    let k = x.len();
                    x.copy_from_slice(&b[..k]);
                    y.copy_from_slice(&b[k..fit]);
                    chunk.commit_all();
                }
                raw.dropped.fetch_add((b.len() - fit) as u64, Ordering::Relaxed);
                raw.high.fetch_max((cap - producer.slots()) as u64, Ordering::Relaxed);
            };
            let held: Vec<&Counters> = all.iter().map(|c| &**c).collect();
            let r = match &endpoint {
                Endpoint::Tcp(a) => linked(
                    |first| if first { connect_tcp(a, &stop, &opts) } else { connect_tcp_until(a, &stop, None) },
                    |s| pump(s, &stop, &mut feed),
                    &stop,
                    &opts,
                    &held,
                ),
                Endpoint::Serial { port, baud } => {
                    linked(|_| open_serial(port, *baud), |s| pump(&mut **s, &stop, &mut feed), &stop, &opts, &held)
                }
                Endpoint::Udp(a) => pump_udp(a, &stop, &opts, &mut feed),
                Endpoint::File(_) | Endpoint::Replay(_) => Ok(()),
            };
            if let Err(e) = &r {
                fail_all(&all, e);
            }
            raw.ingest_ended.store(true, Ordering::Release);
        })?
    };

    let capture = {
        let (raw, all) = (raw.clone(), all.clone());
        thread::Builder::new().name(format!("record {}", raw_file.display())).spawn(move || {
            let r = (|| -> io::Result<()> {
                loop {
                    let ended = raw.ingest_ended.load(Ordering::Acquire);
                    let n = consumer.slots();
                    if n == 0 {
                        if ended {
                            break;
                        }
                        thread::sleep(Duration::from_millis(1));
                        continue;
                    }
                    let chunk = consumer.read_chunk(n).expect("available: checked against slots");
                    let (a, b) = chunk.as_slices();
                    file.write_all(a)?;
                    file.write_all(b)?;
                    chunk.commit_all();
                    raw.written.fetch_add(n as u64, Ordering::Release);
                }
                file.sync_data()
            })();
            if let Err(e) = r {
                fail_all(&all, &e);
            }
            raw.done.store(true, Ordering::Release);
        })?
    };

    let decode = {
        let (raw, all) = (raw.clone(), all.clone());
        thread::Builder::new().name(format!("decode {}", raw_file.display())).spawn(move || {
            let held: Vec<(Arc<Counters>, Arc<Parts>)> = ends.iter().map(|e| (e.2.clone(), e.3.clone())).collect();
            let mut rings: Vec<Ring> = ends
                .into_iter()
                .zip(&held)
                .map(|((producer, cap, _, _, rs), (c, p))| Ring {
                    producer,
                    rs,
                    cap,
                    pushed: 0,
                    counters: c,
                    parts: p,
                    block: true,
                })
                .collect();
            if let Err(e) = follow(&raw, &mut |b| demux.feed(b, &mut rings)) {
                fail_all(&all, &e);
            }
            for c in &all {
                c.ended.store(true, Ordering::Release);
            }
        })?
    };
    Ok((raw, vec![ingest, capture, decode]))
}

/// Reads the raw file as the capture writes it, handing each new piece to `feed`, until the capture is done and
/// everything it wrote has been read.
fn follow(raw: &Raw, feed: &mut dyn FnMut(&[u8])) -> io::Result<()> {
    let mut f = File::open(&raw.file)?;
    let mut buf = vec![0u8; 1 << 20];
    let mut at = 0u64;
    loop {
        let done = raw.done.load(Ordering::Acquire);
        let ready = raw.written.load(Ordering::Acquire) - at;
        if ready == 0 {
            if done {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(1));
            continue;
        }
        let n = (ready as usize).min(buf.len());
        f.read_exact(&mut buf[..n])?;
        at += n as u64;
        feed(&buf[..n]);
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;
    use std::time::Instant;

    use tlmbench_core::Recording;
    use tlmbench_core::chunks::Held;
    use tlmbench_decode::fixed::FixedWidth;
    use tlmbench_decode::packets::encode_packet;

    use super::*;
    use crate::{Session, list_sessions};

    const BEACON: &str = r#"
schema = 1
name = "beacon"
files = ["*.bcn", "beacon_*.dat"]
[packets]
sync = "EB90"
header_size = 6
length = { offset = 2, type = "u16" }
id = { offset = 4, type = "u8" }
checksum = "crc16-ccitt"

[[packet_types]]
id = 1
name = "imu"
record_size = 9
time = { source = "field", field = "t", unit = "us" }
fields = [
  { name = "t", type = "u64", offset = 6 },
  { name = "count", type = "u8", offset = 14 },
]

[[packet_types]]
id = 2
name = "power"
record_size = 12
time = { source = "field", field = "t", unit = "us" }
fields = [
  { name = "t", type = "u64", offset = 6 },
  { name = "volts", type = "f32", offset = 14 },
]
"#;

    fn beacon() -> Descriptor {
        Descriptor::parse(BEACON).unwrap()
    }

    /// Packet `k` of a stream: an imu packet of two records, and every third a power packet.
    fn stream(d: &Descriptor, ks: std::ops::Range<u64>) -> Vec<u8> {
        let p = d.packets.as_ref().unwrap();
        let mut out = Vec::new();
        for k in ks {
            let imu: Vec<u8> =
                (2 * k..2 * k + 2).flat_map(|i| [(i * 1000).to_le_bytes().to_vec(), vec![i as u8]].concat()).collect();
            out.extend(encode_packet(p, false, &[0, 0, 0, 0, 1, 0], &imu).unwrap());
            if k % 3 == 0 {
                let pw =
                    [(2 * k * 1000 + 500).to_le_bytes().to_vec(), (12.0f32 + k as f32).to_le_bytes().to_vec()].concat();
                out.extend(encode_packet(p, false, &[0, 0, 0, 0, 2, 0], &pw).unwrap());
            }
        }
        out
    }

    fn until(what: &str, mut f: impl FnMut() -> bool) {
        let t = Instant::now();
        while !f() {
            assert!(t.elapsed() < Duration::from_secs(10), "timed out waiting for {what}");
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// Every sample of `a` and `b`, time and values, are the same.
    fn same_samples(a: &dyn Recording, b: &dyn Recording) {
        let (ia, ib) = (a.info(), b.info());
        let names = |i: &tlmbench_core::RecordingInfo| i.channels.iter().map(|c| c.name.clone()).collect::<Vec<_>>();
        assert_eq!(names(ia), names(ib));
        assert_eq!(ia.samples, ib.samples);
        let h = Held::default();
        for i in 0..ia.samples {
            assert_eq!(a.time_at(i), b.time_at(i), "time of sample {i}");
            for c in 0..ia.channels.len() {
                assert_eq!(a.value_at(c, i, &h).to_bits(), b.value_at(c, i, &h).to_bits(), "channel {c} sample {i}");
            }
        }
    }

    #[test]
    fn the_extension_defaults_to_the_descriptors_own_and_refuses_what_cannot_be_one() {
        assert_eq!(default_extension(&beacon()).as_deref(), Some("bcn"));
        let mut d = beacon();
        d.files = vec!["beacon_*".into(), "*.dat".into()];
        assert_eq!(default_extension(&d).as_deref(), Some("dat"), "the first pattern with an extension");
        d.files.clear();
        assert_eq!(default_extension(&d).as_deref(), Some("bin"));
        assert_eq!(default_extension(&crate::tests_support::desc()), None, "fixed-width frames record .tlm");

        assert_eq!(check_extension(" .Raw ").unwrap(), "Raw");
        assert_eq!(check_extension("pkt_2-b").unwrap(), "pkt_2-b");
        assert!(check_extension("").unwrap_err().contains("Type an extension"));
        assert!(check_extension("a/b").unwrap_err().contains("can't be a file extension"));
        assert!(check_extension("a.b").is_err());
        assert!(check_extension(&"x".repeat(17)).is_err());
        assert!(check_extension("TLM").unwrap_err().contains("reference format"));
    }

    /// The raw file holds the bytes exactly as sent (split across reads anyhow, damage and all), under the extension
    /// chosen; it reopens through the session's copy of the descriptor with the samples the live view decoded; the
    /// session lists it once, for both packet types.
    #[test]
    fn a_raw_stream_round_trips_byte_exact_and_reopens_as_the_live_view_showed() {
        let d = beacon();
        // damage between packets: skipped by both readers alike
        let sent = [stream(&d, 0..200), b"junk".to_vec(), stream(&d, 200..400)].concat();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let data = sent.clone();
        let sender = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            for part in data.chunks(77) {
                s.write_all(part).unwrap();
            }
        });
        let tmp = tempfile::tempdir().unwrap();
        let (root, cache) = (tmp.path().join("Recordings"), tmp.path().join("cache"));
        let mut session = Session::create(&root).unwrap();
        let opts =
            Options { raw_ext: Some(".pkt".into()), decoded_root: Some(cache.join("live")), ..Options::default() };
        let sources = session.add_sources(Endpoint::Tcp(addr.to_string()), Some(&d), &opts).unwrap();
        let scratch = sources[0].scratch().expect("a raw stream's decoded records");
        assert!(scratch.dir().starts_with(cache.join("live")));
        let health: Vec<_> = sources.into_iter().map(|s| s.wait()).collect();
        sender.join().unwrap();
        let file = session.dir().join("source-1.pkt");
        for h in &health {
            assert!(h.ended && h.error.is_none(), "{h:?}");
            assert_eq!(h.files, std::slice::from_ref(&file));
            assert_eq!((h.bytes_in, h.bytes_dropped), (sent.len() as u64, 0));
        }
        assert_eq!(std::fs::read(&file).unwrap(), sent, "the bytes as received");
        assert_eq!((health[0].records_written, health[1].records_written), (800, 134));

        // no .tlm beside it: the raw file, the session's record and the descriptor's copy
        let mut names: Vec<String> =
            std::fs::read_dir(session.dir()).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, [".held", ".tlmbench", "session.json", "source-1.pkt"]);
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(session.dir().join("session.json")).unwrap()).unwrap();
        assert_eq!(json["sources"][0]["files"], serde_json::json!(["source-1.pkt"]));
        assert_eq!(json["sources"][1]["files"], serde_json::json!(["source-1.pkt"]));
        assert_eq!(list_sessions(&root)[0].files, [file.display().to_string()], "listed once");

        // reopened as any file of its kind: the same samples, type by type
        let opened = tlmbench_decode::open_all(
            &file,
            &tlmbench_decode::OpenOptions { cache_dir: Some(cache.clone()), ..Default::default() },
        )
        .unwrap();
        assert_eq!(opened.len(), 2);
        for (rec, h) in opened.iter().zip(&health) {
            let live = FixedWidth::open_reference(&h.decoded[0]).unwrap();
            same_samples(rec.as_ref(), &live);
        }
        let h = Held::default();
        assert_eq!((opened[1].value_at(0, 3, &h), opened[1].time_at(3)), (21.0, 18_500_000));

        drop(scratch);
        assert!(!health[0].decoded[0].exists(), "the decoded records go with the last holder");
    }

    /// The live view decodes the file as it grows: what is on disk so far, a packet cut at its end waiting for the
    /// rest.
    #[test]
    fn a_growing_raw_file_is_decoded_as_it_grows() {
        let d = beacon();
        let sent = stream(&d, 0..30);
        let cut = sent.len() / 2 + 3; // inside a packet
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let mut session = Session::create(tmp.path()).unwrap();
        let opts = Options { decoded_root: Some(tmp.path().join("cache")), ..Options::default() };
        let sources = session.add_sources(Endpoint::Tcp(addr.to_string()), Some(&d), &opts).unwrap();
        // the file is there, and listed, before anything arrives (a crash keeps what came)
        let file = session.dir().join("source-1.bcn");
        assert!(file.is_file());
        let listed = list_sessions(tmp.path());
        assert_eq!((listed[0].files.clone(), listed[0].recording), (vec![file.display().to_string()], true));

        let (mut s, _) = listener.accept().unwrap();
        s.write_all(&sent[..cut]).unwrap();
        until("the first half on disk", || std::fs::metadata(&file).unwrap().len() == cut as u64);
        let whole = tlmbench_decode::packets::frame_stream(
            &sent[..cut],
            d.packets.as_ref().unwrap(),
            &d.packet_types.iter().map(|t| (t.id, t.record_size)).collect::<Vec<_>>(),
            d.record_size,
            &d.packets.as_ref().unwrap().sync_bytes().unwrap(),
            false,
        );
        let imu_so_far = 2 * whole.packets.iter().filter(|p| p.id == Some(1)).count() as u64;
        until("the whole packets so far", || sources[0].records_written() == imu_so_far);
        let live = FixedWidth::open_reference(&sources[0].decoded_files()[0]).unwrap();
        assert_eq!(live.info().samples as u64, imu_so_far, "the cut packet waits");
        // the source's own file is the raw one; its decoded records grow apart
        assert_eq!(sources[0].files(), std::slice::from_ref(&file));

        s.write_all(&sent[cut..]).unwrap();
        drop(s);
        let keep = sources[0].scratch();
        let health: Vec<_> = sources.into_iter().map(|s| s.wait()).collect();
        assert_eq!((health[0].records_written, health[1].records_written), (60, 10));
        assert_eq!(std::fs::read(&file).unwrap(), sent);
        let live = FixedWidth::open_reference(&health[0].decoded[0]).unwrap();
        let h = Held::default();
        assert_eq!((live.value_at(0, 59, &h), live.time_at(59)), (59.0, 59_000_000));
        drop(keep);
    }

    /// A recording cut short (the app stopped mid-packet: a crash, a full disk) reopens with its whole packets, and
    /// its session, no longer held, can be deleted with its raw file.
    #[test]
    fn a_raw_file_cut_mid_packet_reopens_with_its_whole_packets() {
        let d = beacon();
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("Recordings");
        let session = Session::create(&root).unwrap();
        let dir = session.dir().to_owned();
        let sent = stream(&d, 0..9);
        std::fs::write(dir.join("source-1.bcn"), &sent[..sent.len() - 5]).unwrap();
        write_decoder(&dir, &d, "source-1.bcn").unwrap();
        drop(session); // the process is gone: its lock with it
        let rec = tlmbench_decode::open_all(
            &dir.join("source-1.bcn"),
            &tlmbench_decode::OpenOptions { cache_dir: Some(tmp.path().join("cache")), ..Default::default() },
        )
        .unwrap();
        // the last packet (imu, k = 8) is the cut one
        assert_eq!((rec[0].info().samples, rec[1].info().samples), (16, 3));
        assert!(!list_sessions(&root)[0].recording);
        crate::delete_session(&root, &dir).unwrap();
        assert!(!dir.exists());
    }
}
