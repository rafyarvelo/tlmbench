//! Live sources (design: Live streaming). A source reads a socket, a serial port or a growing file, and records it as it
//! arrives.
//!
//! **Recordings are always raw** (owner, Dec 1: "doing any translation is confusing"): what is kept is the bytes as
//! received, in `source-N.<ext>`, and live capture never writes a `.tlm`. A socket or serial port's bytes go to one
//! file per connection (fixed-width frames on TCP or serial: `source-N-2.<ext>` after a reconnect, so a frame a dropped
//! link cut short stays at the end of its file and the next starts on a frame), which reopens like any file of its kind: fixed-width frames and packet streams through the
//! session's copy of their descriptor (`.tlmbench/decoders/source-N.toml`, naming the file), a plugin's stream through
//! the plugin (its own extension). A followed file is recorded as the bytes it is appended with, under its own
//! extension (`source-1.csv`), a part per file at its path (`source-1-2.csv` after a rotation or truncation). A replay
//! records the records it plays (`source-1.bin`, with its layout's copy). A clock going back never starts a part of the
//! recording, which keeps the times as written; the live view's records start their next part there, so following
//! jumps to the device's new time (owner, Dec 1).
//!
//! The live view follows records decoded from that, in a scratch folder in the app cache (`live/`, see
//! [`raw::Scratch`]), dropped with the view. For a socket or serial port (see [`raw`]):
//!
//! - **ingest** reads the socket or port into a byte ring sized for about 10 s at the source's rate. It never blocks:
//!   bytes that don't fit are dropped and counted (fixed-width frames on a byte stream go whole, or not at all).
//! - **capture** drains the ring into the raw file and publishes how many bytes are on disk.
//! - **decode** follows the file as it grows: fixed-width frames back to back, packets framed by the descriptor, or a
//!   decoder plugin; each source's records go through a ring to its **writer**, which appends them to the scratch
//!   `.tlm`, checks the descriptor's sequence field for lost or repeated frames, and publishes how many records are on
//!   disk. Readers of the growing file see that many.
//!
//! A followed file or a replay is read and decoded by its ingest thread instead ([`tail`], [`replay`]), its bytes
//! recorded as they come.
//!
//! A live session is a folder, `session-<start>/`, with each source's recording and a `session.json`. Sessions go to the
//! app's data folder (see [`recordings_dir`]), never next to the data: they are kept, not cache.

#[cfg(all(test, target_os = "linux"))]
#[path = "../../decode/tests/disk/mod.rs"]
mod disk;
mod packets;
pub mod raw;
pub mod replay;
pub mod tail;
#[cfg(test)]
mod tests_cov;

use std::collections::VecDeque;
use std::fmt;
use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::net::{TcpStream, ToSocketAddrs, UdpSocket};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tlmbench_core::datetime::format_utc;
use tlmbench_decode::companion::{self, Companion, Places};
use tlmbench_decode::descriptor::{DType, Descriptor, Endian, TimeSpec};
use tlmbench_decode::reference;

/// Where a source's frames come from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Endpoint {
    /// Connect to a device (or sender) listening at `host:port`.
    Tcp(String),
    /// Listen for datagrams on `host:port`.
    Udp(String),
    /// Follow a growing file (CSV, or .tlm): what it holds so far, then each row or record appended.
    File(PathBuf),
    /// Read a serial port (`/dev/tty.usbserial…`, `COM3`) at a baud rate.
    Serial { port: String, baud: u32 },
    /// Replay a recording as if it were arriving now (see [`replay`]).
    Replay(replay::Replay),
}

impl FromStr for Endpoint {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, String> {
        match s.split_once("://") {
            Some(("tcp", a)) if !a.is_empty() => Ok(Endpoint::Tcp(a.to_owned())),
            Some(("udp", a)) if !a.is_empty() => Ok(Endpoint::Udp(a.to_owned())),
            Some(("file", p)) if !p.is_empty() => Ok(Endpoint::File(PathBuf::from(p))),
            Some(("serial", rest)) if !rest.is_empty() => {
                let (port, query) = rest.split_once('?').unwrap_or((rest, ""));
                let baud = match query.strip_prefix("baud=") {
                    Some(b) => b.parse().map_err(|_| format!("{s:?}: baud={b} isn't a number"))?,
                    None if query.is_empty() => DEFAULT_BAUD,
                    None => return Err(format!("{s:?}: expected ?baud=<rate>")),
                };
                Ok(Endpoint::Serial { port: port.to_owned(), baud })
            }
            Some(("replay", rest)) if !rest.is_empty() => {
                let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
                let mut r = replay::Replay { path: PathBuf::from(path), speed_milli: 1000, start_ms: 0, looped: false };
                for kv in query.split('&').filter(|kv| !kv.is_empty()) {
                    let bad = || format!("{s:?}: couldn't read {kv:?}");
                    match kv.split_once('=') {
                        Some(("speed", v)) => {
                            let x: f64 = v.parse().map_err(|_| bad())?;
                            if !(x > 0.0 && x <= 1000.0) {
                                return Err(format!("{s:?}: speed is between 0 and 1000"));
                            }
                            r.speed_milli = (x * 1000.0).round() as u32;
                        }
                        Some(("start", v)) => r.start_ms = (v.parse::<f64>().map_err(|_| bad())? * 1000.0) as u64,
                        Some(("loop", v)) => r.looped = matches!(v, "1" | "true"),
                        _ => return Err(bad()),
                    }
                }
                Ok(Endpoint::Replay(r))
            }
            _ => Err(format!(
                "{s:?}: expected tcp://host:port, udp://host:port, serial://port?baud=<rate>, file:///path or replay:///path?speed=<x>"
            )),
        }
    }
}

impl fmt::Display for Endpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Endpoint::Tcp(a) => write!(f, "tcp://{a}"),
            Endpoint::Udp(a) => write!(f, "udp://{a}"),
            Endpoint::File(p) => write!(f, "file://{}", p.display()),
            Endpoint::Serial { port, baud } => write!(f, "serial://{port}?baud={baud}"),
            Endpoint::Replay(r) => write!(
                f,
                "replay://{}?speed={}&start={}&loop={}",
                r.path.display(),
                f64::from(r.speed_milli) / 1000.0,
                r.start_ms as f64 / 1000.0,
                u8::from(r.looped)
            ),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Options {
    /// Ring buffer size in bytes (default: about 10 s at the descriptor's rate, 16–256 MB; 64 MB without a rate).
    pub ring_bytes: Option<usize>,
    /// How long a TCP source keeps trying to connect at first (without [`Options::reconnect`]; with it, it keeps
    /// trying until stopped).
    pub connect_timeout: Duration,
    /// A UDP source ends after this long without a datagram, once one has arrived, and a file source after this
    /// long without growing (None: only when stopped).
    pub idle_end: Option<Duration>,
    /// TCP and serial: when the link drops (the sender closes it, a cable is pulled), connect again until it answers
    /// or the source is stopped, and go on recording into the same file (D-live-11). Frames sent meanwhile are lost;
    /// a partial frame at the drop is counted as malformed.
    pub reconnect: bool,
    /// A raw stream's file extension (`bin` for `source-N.bin`); None: the descriptor's own (see
    /// [`raw::default_extension`]).
    pub raw_ext: Option<String>,
    /// Where a raw stream's decoded records are kept while it is live (the app cache's `live/`); None: the system's
    /// temporary folder.
    pub decoded_root: Option<PathBuf>,
    /// Where the files are that the plugins decoding a raw stream ask for (the companion file their descriptor names
    /// among them): there is no recording yet to look beside. The session keeps copies with the recording.
    pub places: Places,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            ring_bytes: None,
            connect_timeout: Duration::from_secs(10),
            idle_end: None,
            reconnect: false,
            raw_ext: None,
            decoded_root: None,
            places: Places::default(),
        }
    }
}

/// A source's stream health, as the Sources panel and the gate report show it.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Health {
    pub endpoint: String,
    pub bytes_in: u64,
    /// Whole records received.
    pub records_in: u64,
    /// Records that found the ring buffer full.
    pub records_dropped: u64,
    /// Records on disk.
    pub records_written: u64,
    /// Records missing by the sequence field, and records that came again or out of order.
    pub sequence_missing: u64,
    pub sequence_repeated: u64,
    /// Bytes of datagrams that weren't whole records.
    pub malformed_bytes: u64,
    /// File sources: rows whose time didn't parse, and rows earlier than the row before (both left out).
    pub rows_skipped: u64,
    pub rows_back_in_time: u64,
    /// The source's recording, part by part (more than one after a tailed file was rotated); a raw stream's one file.
    pub files: Vec<PathBuf>,
    /// A raw stream: what the live view follows, its records decoded from `files` as it grows (not kept).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub decoded: Vec<PathBuf>,
    /// A raw stream: bytes that found the ring buffer full, so are missing from the recording.
    pub bytes_dropped: u64,
    pub ring_bytes: u64,
    /// The most the ring buffer has held.
    pub ring_high_water_bytes: u64,
    /// The stream has ended (the sender closed it, it went quiet, or the source was stopped).
    pub ended: bool,
    pub error: Option<String>,
    pub paused: bool,
    pub seconds: f64,
    /// The link dropped and the source is connecting again (with [`Options::reconnect`]); how many times it has.
    pub reconnecting: bool,
    pub reconnects: u64,
    /// The device's clock went back by more than a second this many times: each starts the live view's next part
    /// (the recording keeps its times as written).
    pub clock_resets: u64,
}

#[derive(Debug, Default)]
struct Counters {
    bytes_in: AtomicU64,
    records_in: AtomicU64,
    dropped: AtomicU64,
    written: AtomicU64,
    seq_missing: AtomicU64,
    seq_repeated: AtomicU64,
    malformed: AtomicU64,
    rows_skipped: AtomicU64,
    rows_back: AtomicU64,
    ring_high: AtomicU64,
    ended: AtomicBool,
    /// Reading is paused (a replay's clock stops; a device's frames are let go by).
    paused: AtomicBool,
    /// Nothing answered the first try to connect, and the source is still trying.
    unanswered: AtomicBool,
    reconnecting: AtomicBool,
    reconnects: AtomicU64,
    clock_resets: AtomicU64,
    error: Mutex<Option<String>>,
}

impl Counters {
    fn fail(&self, e: impl fmt::Display) {
        self.error.lock().unwrap().get_or_insert_with(|| e.to_string());
    }
}

/// A part of a source's recording: its file starts once `at` records have been pushed into the ring.
#[derive(Debug)]
struct Part {
    at: u64,
    descriptor: Descriptor,
}

/// What the ingest and writer threads share besides the ring.
#[derive(Debug, Default)]
struct Parts {
    queue: Mutex<VecDeque<Part>>,
    /// The decoded records' files, part by part (what the live view follows).
    files: Mutex<Vec<PathBuf>>,
    /// The recording's raw files, part by part (a followed file's, a replay's).
    raw: Mutex<Vec<PathBuf>>,
}

/// A running source: frames from `endpoint` recorded to `<base>.tlm` (and `<base>-2.tlm`… after a rotation).
#[derive(Debug)]
pub struct Source {
    endpoint: Endpoint,
    ring_bytes: usize,
    counters: Arc<Counters>,
    parts: Arc<Parts>,
    stop: Arc<AtomicBool>,
    started: Instant,
    /// The threads reading the endpoint (and a raw stream's capture and decoder): sources of one packet stream share
    /// them (and `stop`).
    ingest: Arc<Mutex<Vec<JoinHandle<()>>>>,
    /// The packet type it records, in a packet stream.
    part: Option<String>,
    writer: Option<JoinHandle<()>>,
    /// A raw stream's capture, shared by the connection's sources.
    raw: Option<Arc<raw::Raw>>,
    /// Where a raw stream's decoded records are, kept while anyone holds it.
    scratch: Option<Arc<raw::Scratch>>,
    /// The companion file a packet stream's descriptor names, as its plugins were given it: it goes with the
    /// descriptor's copy.
    companion: Option<Companion>,
}

impl Source {
    /// Starts recording `endpoint` raw (owner, Dec 1: recordings are always raw): the bytes as received go to
    /// `<base>.<ext>` (which must not exist). Sockets need the frames' `descriptor` (fixed-width frames; a packet stream
    /// starts with [`Source::start_packets`]): the extension is `opts.raw_ext`, else the descriptor's own, and a copy
    /// of the descriptor naming the file goes to `.tlmbench/decoders/` beside it, so it reopens through it. A followed
    /// file is recorded as the bytes it is appended with, under its own extension, a part per file at its path (see
    /// [`tail`]); a replay records the records it plays, with their layout's copy. The live view follows the records
    /// decoded from that, in a scratch folder (`opts.decoded_root`).
    pub fn start(
        endpoint: Endpoint,
        descriptor: Option<&Descriptor>,
        base: &Path,
        opts: &Options,
    ) -> io::Result<Source> {
        let invalid = |m: String| io::Error::new(ErrorKind::InvalidInput, m);
        let first = match (&endpoint, descriptor) {
            (Endpoint::File(_) | Endpoint::Replay(_), _) => None,
            (_, Some(d)) => {
                d.validate().map_err(|e| invalid(e.to_string()))?;
                if d.packets.is_some() {
                    return Err(invalid(
                        "a packet stream is recorded raw, a source per packet type: start it with Source::start_packets"
                            .into(),
                    ));
                }
                Some(d.clone())
            }
            (_, None) => return Err(invalid(format!("{endpoint} needs a descriptor for its frames"))),
        };
        let scratch = raw::Scratch::create(opts.decoded_root.as_deref())?;
        let stem = base.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let typed = opts.raw_ext.as_deref().map(raw::check_extension).transpose().map_err(invalid)?;
        let counters = Arc::new(Counters::default());
        let parts = Arc::new(Parts::default());
        let stop = Arc::new(AtomicBool::new(false));
        let decoded = scratch.dir().join("source");

        // a socket or serial port: the capture, then fixed-width frames decoded from the file
        if let Some(d) = first {
            let ext = typed.unwrap_or_else(|| raw::default_extension(&d));
            let name = format!("{stem}.{ext}");
            let raw_file = base.with_file_name(&name);
            let file = OpenOptions::new().write(true).create_new(true).open(&raw_file)?;
            let rs = d.record_size as usize;
            let ring_bytes = raw::DECODED_RING.max(4 * rs);
            let (producer, consumer) = rtrb::RingBuffer::<u8>::new(ring_bytes);
            let mut w = Writer::new(&decoded, consumer, parts.clone());
            // a device that resets its clock: the view's next part (the recording keeps its times)
            w.watch = true;
            let undo = |e: io::Error| {
                let _ = std::fs::remove_file(&raw_file);
                Err(e)
            };
            if let Err(e) = w.open(&d) {
                return undo(e);
            }
            if let Some(dir) = base.parent()
                && let Err(e) = raw::write_decoder(dir, &d, &name, None)
            {
                return undo(e);
            }
            let writer = {
                let counters = counters.clone();
                thread::Builder::new().name(format!("record {}", decoded.display())).spawn(move || {
                    if let Err(e) = w.run(&counters) {
                        counters.fail(e);
                    }
                })
            };
            let writer = match writer {
                Ok(w) => w,
                Err(e) => return undo(e),
            };
            let mut source = Source {
                endpoint: endpoint.clone(),
                ring_bytes,
                counters: counters.clone(),
                parts: parts.clone(),
                stop: stop.clone(),
                started: Instant::now(),
                ingest: Arc::new(Mutex::new(Vec::new())),
                part: None,
                writer: Some(writer),
                raw: None,
                scratch: Some(scratch),
                companion: None,
            };
            let cap = opts.ring_bytes.unwrap_or_else(|| default_ring(&d));
            let end = (producer, ring_bytes, counters.clone(), parts, rs);
            let decoding = raw::Decoding::Fixed(rs);
            return match raw::start(
                endpoint,
                &raw_file,
                file,
                cap,
                decoding,
                vec![end],
                vec![counters],
                stop,
                opts,
                Some(d),
            ) {
                Ok((r, handles)) => {
                    source.raw = Some(r);
                    *source.ingest.lock().unwrap() = handles;
                    Ok(source)
                }
                Err(e) => {
                    source.counters.ended.store(true, Ordering::Release);
                    drop(source);
                    undo(e)
                }
            };
        }

        // a followed file or a replay: read and decoded here, the bytes recorded as they come
        let ring_bytes = opts.ring_bytes.unwrap_or(64 << 20);
        let (producer, consumer) = rtrb::RingBuffer::<u8>::new(ring_bytes);
        let mut writer_state = Writer::new(&decoded, consumer, parts.clone());
        let sink = match &endpoint {
            Endpoint::File(p) => {
                // its own extension, so it reopens as it does (a .tlm followed is a .tlm)
                let own = p.extension().map(|e| e.to_string_lossy().into_owned()).filter(|e| !e.is_empty());
                let ext = typed.or(own).unwrap_or_else(|| "bin".into());
                Some(tail::RawParts::new(base.with_file_name(&stem), ext))
            }
            _ => {
                writer_state.tee = Some(Tee::new(base.with_file_name(&stem), typed.unwrap_or_else(|| "bin".into())));
                None
            }
        };
        let ingest = {
            let (endpoint, counters, parts, stop, opts) =
                (endpoint.clone(), counters.clone(), parts.clone(), stop.clone(), opts.clone());
            thread::Builder::new().name(format!("ingest {endpoint}")).spawn(move || {
                let mut ring = Ring {
                    producer,
                    rs: 1,
                    cap: ring_bytes,
                    pushed: 0,
                    counters: &counters,
                    parts: &parts,
                    block: false,
                };
                let mut sink = sink;
                if let Err(e) = match &endpoint {
                    Endpoint::File(p) => tail::follow(p, &mut ring, &stop, &opts, sink.as_mut().expect("a file's")),
                    Endpoint::Replay(r) => replay::run(r, &mut ring, &stop),
                    _ => Ok(()),
                } {
                    counters.fail(e);
                }
                if let Some(Err(e)) = sink.map(|s| s.finish()) {
                    counters.fail(e);
                }
                counters.ended.store(true, Ordering::Release);
            })?
        };
        let writer = {
            let counters = counters.clone();
            thread::Builder::new().name(format!("record {}", decoded.display())).spawn(move || {
                if let Err(e) = writer_state.run(&counters) {
                    counters.fail(e);
                }
            })?
        };
        Ok(Source {
            endpoint,
            ring_bytes,
            counters,
            parts,
            stop,
            started: Instant::now(),
            ingest: Arc::new(Mutex::new(vec![ingest])),
            part: None,
            writer: Some(writer),
            raw: None,
            scratch: Some(scratch),
            companion: None,
        })
    }

    /// Starts reading a packet stream (`d` has `[packets]`) from a socket or serial port, recorded raw (owner, Dec 1):
    /// the bytes as received go to `raw_file` (which must not exist), and the live view's records are decoded from
    /// that file as it grows, one source per packet type (owner, Nov 16; ledger D-ingest-11), into `scratch`. Stopping
    /// any of them ends the connection, and so all of them. See [`raw`].
    pub fn start_packets(
        endpoint: Endpoint,
        d: &Descriptor,
        raw_file: &Path,
        scratch: &Arc<raw::Scratch>,
        opts: &Options,
    ) -> io::Result<Vec<Source>> {
        let invalid = |m: String| io::Error::new(ErrorKind::InvalidInput, m);
        d.validate().map_err(|e| invalid(e.to_string()))?;
        if matches!(endpoint, Endpoint::File(_) | Endpoint::Replay(_)) {
            return Err(invalid(
                "packets come live from a socket or a serial port: open a packet file as a file".into(),
            ));
        }
        let mut kept = packets::Kept::default();
        let plans = packets::plans(d, &opts.places, &mut kept).map_err(invalid)?;
        // beside the recording, for when it is opened as a file
        if let Some(dir) = raw_file.parent() {
            for (plugin, needs, lent) in &kept.plugins {
                raw::keep_files(dir, needs, lent, d.companion.is_some())?;
                raw::keep_settings(dir, plugin, lent)?;
            }
        }
        let layouts: Vec<(Option<String>, Descriptor)> =
            plans.iter().map(|p| (p.name.clone(), p.record.clone())).collect();
        let demux = packets::Demux::new(d, plans).map_err(invalid)?;
        // the recording exists from the start (and an existing file is never written over)
        let file = OpenOptions::new().write(true).create_new(true).open(raw_file)?;
        let stop = Arc::new(AtomicBool::new(false));
        let ingest = Arc::new(Mutex::new(Vec::new()));
        let (mut sources, mut ends): (Vec<Source>, Vec<raw::End>) = (Vec::new(), Vec::new());
        // a start that fails part way: the writers started end, and the file goes
        let undo = |sources: Vec<Source>, e: io::Error| {
            for s in &sources {
                s.counters.ended.store(true, Ordering::Release);
            }
            drop(sources);
            let _ = std::fs::remove_file(raw_file);
            Err(e)
        };
        for (k, (name, record)) in layouts.into_iter().enumerate() {
            // the decoder reads a file: it waits for room rather than dropping, so a small ring will do
            let ring_bytes = raw::DECODED_RING.max(4 * record.record_size as usize);
            let (producer, consumer) = rtrb::RingBuffer::<u8>::new(ring_bytes);
            let (counters, parts) = (Arc::new(Counters::default()), Arc::new(Parts::default()));
            // one part: the time is held where it goes back, as the raw file reopens
            let base = scratch.dir().join(format!("type-{}", k + 1));
            let mut w = Writer::new(&base, consumer, parts.clone());
            // a device that resets its clock: the view's next part (the recording keeps its times)
            w.watch = true;
            if let Err(e) = w.open(&record) {
                return undo(sources, e);
            }
            let writer = {
                let counters = counters.clone();
                thread::Builder::new().name(format!("record {}", base.display())).spawn(move || {
                    if let Err(e) = w.run(&counters) {
                        counters.fail(e);
                    }
                })
            };
            let writer = match writer {
                Ok(w) => w,
                Err(e) => return undo(sources, e),
            };
            ends.push((producer, ring_bytes, counters.clone(), parts.clone(), record.record_size as usize));
            sources.push(Source {
                endpoint: endpoint.clone(),
                ring_bytes,
                counters,
                parts,
                stop: stop.clone(),
                started: Instant::now(),
                ingest: ingest.clone(),
                part: name,
                writer: Some(writer),
                raw: None,
                scratch: Some(scratch.clone()),
                companion: kept.companion.clone(),
            });
        }
        let all: Vec<Arc<Counters>> = ends.iter().map(|e| e.2.clone()).collect();
        let cap = opts.ring_bytes.unwrap_or(raw::RAW_RING);
        let (raw, handles) =
            match raw::start(endpoint, raw_file, file, cap, raw::Decoding::Packets(demux), ends, all, stop, opts, None)
            {
                Ok(r) => r,
                Err(e) => return undo(sources, e),
            };
        for s in &mut sources {
            s.raw = Some(raw.clone());
        }
        *ingest.lock().unwrap() = handles;
        Ok(sources)
    }

    /// Starts reading a stream from a socket or serial port that a decoder plugin decodes, recorded raw (owner, Dec 1):
    /// the bytes as received go to `raw_file` (which must not exist), and the live view's records are decoded from that
    /// file by `plugin` as it grows, into `scratch` (see [`raw::follow_plugin`]). Its layout is the plugin's schema, so
    /// its file there appears once the plugin can open what has come.
    pub fn start_plugin(
        endpoint: Endpoint,
        plugin: Arc<dyn tlmbench_decode::plugin::DecoderPlugin>,
        raw_file: &Path,
        scratch: &Arc<raw::Scratch>,
        opts: &Options,
    ) -> io::Result<Source> {
        if matches!(endpoint, Endpoint::File(_) | Endpoint::Replay(_)) {
            return Err(io::Error::new(
                ErrorKind::InvalidInput,
                "a plugin decodes a live stream from a socket or a serial port: open a file of its kind as a file",
            ));
        }
        let lent = companion::lend(&plugin.info().name, plugin.needs(), plugin.choice(), None, &opts.places, None)
            .map_err(|e| io::Error::new(ErrorKind::InvalidInput, format!("{}: {e}", plugin.info().name)))?;
        // beside the recording, for when it is opened as a file
        if let Some(dir) = raw_file.parent() {
            raw::keep_files(dir, plugin.needs(), &lent, false)?;
            raw::keep_settings(dir, &plugin.info().name, &lent)?;
        }
        let file = OpenOptions::new().write(true).create_new(true).open(raw_file)?;
        let ring_bytes = raw::DECODED_RING;
        let (producer, consumer) = rtrb::RingBuffer::<u8>::new(ring_bytes);
        let (counters, parts) = (Arc::new(Counters::default()), Arc::new(Parts::default()));
        let stop = Arc::new(AtomicBool::new(false));
        let base = scratch.dir().join("plugin");
        // the layout comes with the plugin's schema: the writer opens the file then
        let mut w = Writer::new(&base, consumer, parts.clone());
        // a device that resets its clock: the view's next part (the recording keeps its times)
        w.watch = true;
        let writer = {
            let counters = counters.clone();
            thread::Builder::new().name(format!("record {}", base.display())).spawn(move || {
                if let Err(e) = w.run(&counters) {
                    counters.fail(e);
                }
            })
        };
        let writer = writer.inspect_err(|_| {
            let _ = std::fs::remove_file(raw_file);
        })?;
        let mut source = Source {
            endpoint: endpoint.clone(),
            ring_bytes,
            counters: counters.clone(),
            parts: parts.clone(),
            stop: stop.clone(),
            started: Instant::now(),
            ingest: Arc::new(Mutex::new(Vec::new())),
            part: None,
            writer: Some(writer),
            raw: None,
            scratch: Some(scratch.clone()),
            companion: None,
        };
        let cap = opts.ring_bytes.unwrap_or(raw::RAW_RING);
        let end = (producer, ring_bytes, counters.clone(), parts, 1);
        match raw::start(
            endpoint,
            raw_file,
            file,
            cap,
            raw::Decoding::Plugin(plugin, lent),
            vec![end],
            vec![counters],
            stop,
            opts,
            None,
        ) {
            Ok((raw, handles)) => {
                source.raw = Some(raw);
                *source.ingest.lock().unwrap() = handles;
                Ok(source)
            }
            Err(e) => {
                source.counters.ended.store(true, Ordering::Release);
                drop(source);
                let _ = std::fs::remove_file(raw_file);
                Err(e)
            }
        }
    }

    /// The packet type this source records, in a packet stream.
    pub fn part(&self) -> Option<&str> {
        self.part.as_deref()
    }

    /// The recording's files so far, part by part: the bytes as received (a socket's one file).
    pub fn files(&self) -> Vec<PathBuf> {
        match &self.raw {
            Some(r) => r.files(),
            None => self.parts.raw.lock().unwrap().clone(),
        }
    }

    /// What a live view follows, part by part: the recording's files, or a raw stream's records as decoded so far.
    pub fn decoded_files(&self) -> Vec<PathBuf> {
        self.parts.files.lock().unwrap().clone()
    }

    /// Where a raw stream's decoded records are: hold it for as long as a view follows them (it is removed with the
    /// last holder).
    pub fn scratch(&self) -> Option<Arc<raw::Scratch>> {
        self.scratch.clone()
    }

    /// Records on disk so far, in all parts: readers of the files see at least this many.
    pub fn records_written(&self) -> u64 {
        self.counters.written.load(Ordering::Acquire)
    }

    /// Without [`Options::reconnect`]: nothing has answered at the TCP address yet, and the source keeps trying
    /// ([`Options::connect_timeout`]). Set as soon as the first try fails; false once it connects, or gives up and [`Health::error`] says why.
    pub fn unanswered(&self) -> bool {
        self.counters.unanswered.load(Ordering::Acquire)
    }

    pub fn health(&self) -> Health {
        let c = &self.counters;
        let get = |a: &AtomicU64| a.load(Ordering::Relaxed);
        let raw = self.raw.as_deref();
        Health {
            endpoint: self.endpoint.to_string(),
            // a raw stream: what arrived, and its ring (the type's own only waits on the decoder)
            bytes_in: raw.map_or_else(|| get(&c.bytes_in), |r| get(&r.bytes_in)),
            bytes_dropped: raw.map_or(0, |r| get(&r.dropped)),
            decoded: self.decoded_files(),
            records_in: get(&c.records_in),
            records_dropped: get(&c.dropped),
            records_written: c.written.load(Ordering::Acquire),
            sequence_missing: get(&c.seq_missing),
            sequence_repeated: get(&c.seq_repeated),
            malformed_bytes: get(&c.malformed),
            rows_skipped: get(&c.rows_skipped),
            rows_back_in_time: get(&c.rows_back),
            files: self.files(),
            ring_bytes: raw.map_or(self.ring_bytes as u64, |r| r.cap as u64),
            ring_high_water_bytes: raw.map_or_else(|| get(&c.ring_high), |r| get(&r.high)),
            ended: c.ended.load(Ordering::Acquire),
            error: c.error.lock().unwrap().clone(),
            paused: c.paused.load(Ordering::Relaxed),
            seconds: self.started.elapsed().as_secs_f64(),
            reconnecting: c.reconnecting.load(Ordering::Acquire),
            reconnects: get(&c.reconnects),
            clock_resets: get(&c.clock_resets),
        }
    }

    /// Pauses or resumes reading. A replay's clock stops, so it resumes without a gap; a device keeps sending, its
    /// frames in the meantime are let go, so resuming leaves a gap in the recording.
    pub fn set_paused(&self, paused: bool) {
        self.counters.paused.store(paused, Ordering::Release);
    }

    /// Waits for the stream to end, then for every received record to be on disk.
    pub fn wait(mut self) -> Health {
        self.join();
        self.health()
    }

    /// Stops reading, records what was received, and returns the final health.
    pub fn stop(mut self) -> Health {
        self.stop.store(true, Ordering::Release);
        self.join();
        self.health()
    }

    fn join(&mut self) {
        let ingest = std::mem::take(&mut *self.ingest.lock().unwrap());
        for h in ingest.into_iter().chain(self.writer.take()) {
            if h.join().is_err() {
                self.counters.fail("a source thread panicked");
            }
        }
    }
}

impl Drop for Source {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        self.join();
    }
}

/// About 10 s of the descriptor's rate, within 16–256 MB; 64 MB when the rate isn't known.
/// The name of the hidden time field a live layout adds before its channels: `time`, unless a channel is called that
/// (a CSV's time column is a channel too since rc.6: replaying one gave "field \"time\" appears twice"), then
/// `time_ns`, `time_ns_2`…
pub(crate) fn time_field_name<'a>(channels: impl IntoIterator<Item = &'a str>) -> String {
    let taken: std::collections::HashSet<&str> = channels.into_iter().collect();
    std::iter::once("time".to_owned())
        .chain(std::iter::once("time_ns".to_owned()))
        .chain((2..).map(|k| format!("time_ns_{k}")))
        .find(|n| !taken.contains(n.as_str()))
        .unwrap()
}

fn default_ring(d: &Descriptor) -> usize {
    const MB: usize = 1 << 20;
    match d.time {
        TimeSpec::Rate { rate_hz, .. } => ((rate_hz * d.record_size as f64 * 10.0) as usize).clamp(16 * MB, 256 * MB),
        _ => 64 * MB,
    }
}

/// The ring buffer's producing end, which takes whole records or drops them.
struct Ring<'a> {
    producer: rtrb::Producer<u8>,
    rs: usize,
    cap: usize,
    /// Records pushed so far (dropped ones aren't).
    pushed: u64,
    counters: &'a Counters,
    parts: &'a Parts,
    /// Wait for room rather than drop (a raw stream's decoder: it reads a file, which waits for it).
    block: bool,
}

impl Ring<'_> {
    /// Pushes the whole records in `bytes` (a multiple of the record size); those that don't fit are dropped.
    fn push(&mut self, bytes: &[u8]) {
        // a device's frames are let go by while paused (a gap)
        if self.counters.paused.load(Ordering::Relaxed) {
            return;
        }
        self.push_always(bytes);
    }

    /// Pushes whatever the pause: a replay stops its own clock, so a batch it has already made is never thrown away
    /// (pausing between building a batch and pushing it would lose the batch).
    fn push_always(&mut self, bytes: &[u8]) {
        let n = bytes.len() / self.rs;
        let mut fit = n.min(self.producer.slots() / self.rs);
        self.write(&bytes[..fit * self.rs]);
        // waiting: the rest goes in as the writer makes room, unless the writer has stopped (it failed)
        while self.block && fit < n {
            let more = (n - fit).min(self.producer.slots() / self.rs);
            if more == 0 {
                if self.producer.is_abandoned() || self.counters.error.lock().unwrap().is_some() {
                    break;
                }
                thread::sleep(Duration::from_millis(1));
                continue;
            }
            self.write(&bytes[fit * self.rs..(fit + more) * self.rs]);
            fit += more;
        }
        let c = self.counters;
        c.records_in.fetch_add(n as u64, Ordering::Relaxed);
        c.dropped.fetch_add((n - fit) as u64, Ordering::Relaxed);
        c.ring_high.fetch_max((self.cap - self.producer.slots()) as u64, Ordering::Relaxed);
    }

    /// Writes whole records that fit (checked by the caller).
    fn write(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        let mut chunk = self.producer.write_chunk(bytes.len()).expect("fits: checked against slots");
        let (a, b) = chunk.as_mut_slices();
        let k = a.len();
        a.copy_from_slice(&bytes[..k]);
        b.copy_from_slice(&bytes[k..]);
        chunk.commit_all();
        self.pushed += (bytes.len() / self.rs) as u64;
    }

    /// Starts the recording's next part: records pushed from now on go to a new file laid out by `d`.
    fn part(&mut self, d: Descriptor) {
        self.rs = d.record_size as usize;
        self.parts.queue.lock().unwrap().push_back(Part { at: self.pushed, descriptor: d });
    }
}

const POLL: Duration = Duration::from_millis(100);
/// A TCP source reads at most this often while frames trickle in, and at once while they arrive faster.
const GATHER: Duration = Duration::from_millis(1);
const BATCH: usize = 256 << 10;

fn resolve(addr: &str) -> io::Result<std::net::SocketAddr> {
    addr.to_socket_addrs()?.next().ok_or_else(|| io::Error::new(ErrorKind::NotFound, format!("{addr}: no address")))
}

/// How long a source that lost its link waits between tries to connect again.
const RETRY: Duration = Duration::from_millis(500);

/// Runs a link (`open` makes it, true the first time; `read` reads it until it ends) and, with
/// [`Options::reconnect`], makes it again whenever it drops, until the source is stopped. Without it, the first
/// connection's failure is the source's error; with it, a first connection that fails is tried again as a dropped
/// one (owner, Dec 3: connect first, power the rig second), `reconnecting` set meanwhile.
fn linked<S>(
    mut open: impl FnMut(bool) -> io::Result<S>,
    mut read: impl FnMut(&mut S) -> io::Result<()>,
    stop: &AtomicBool,
    opts: &Options,
    counters: &[&Counters],
) -> io::Result<()> {
    let mut link = match open(true) {
        Ok(l) => Some(l),
        Err(e) if !opts.reconnect => return Err(e),
        Err(_) => None,
    };
    // a link made before: the next one is a reconnect (the first, made late, isn't)
    let mut had = link.is_some();
    loop {
        if let Some(mut l) = link.take() {
            let r = read(&mut l);
            if stop.load(Ordering::Acquire) || !opts.reconnect {
                return r;
            }
        }
        counters.iter().for_each(|c| c.reconnecting.store(true, Ordering::Release));
        let l = loop {
            if stop.load(Ordering::Acquire) {
                counters.iter().for_each(|c| c.reconnecting.store(false, Ordering::Release));
                return Ok(());
            }
            match open(false) {
                Ok(l) => break l,
                Err(_) => thread::sleep(RETRY),
            }
        };
        for c in counters {
            if had {
                c.reconnects.fetch_add(1, Ordering::Relaxed);
            }
            c.reconnecting.store(false, Ordering::Release);
        }
        had = true;
        link = Some(l);
    }
}

/// A TCP source's first connection without [`Options::reconnect`]: tried until [`Options::connect_timeout`], [`Source::unanswered`] meanwhile.
fn connect_tcp(addr: &str, stop: &AtomicBool, opts: &Options, counters: &[&Counters]) -> io::Result<TcpStream> {
    let waiting = |on: bool| counters.iter().for_each(|c| c.unanswered.store(on, Ordering::Release));
    let r = connect_tcp_until(addr, stop, Some(Instant::now() + opts.connect_timeout), || waiting(true));
    waiting(false);
    r
}

/// Connects to `addr`, trying again until `deadline` (None: one try) or the source stops, and calling `failed` after
/// each try that is followed by another. Each try waits up to [`TRY`] for an answer (a slow link's handshake takes more
/// than a poll).
fn connect_tcp_until(
    addr: &str,
    stop: &AtomicBool,
    deadline: Option<Instant>,
    failed: impl Fn(),
) -> io::Result<TcpStream> {
    let to = resolve(addr)?;
    let stream = loop {
        let wait = deadline.map_or(TRY, |d| d.saturating_duration_since(Instant::now()).clamp(POLL, TRY));
        match TcpStream::connect_timeout(&to, wait) {
            Ok(s) => break s,
            Err(_) if deadline.is_some_and(|d| Instant::now() < d) && !stop.load(Ordering::Acquire) => {
                failed();
                thread::sleep(POLL)
            }
            Err(e) => return Err(no_link(addr, e)),
        }
    };
    stream.set_read_timeout(Some(POLL))?;
    stream.set_nodelay(true)?;
    Ok(stream)
}

/// The longest one try to connect waits for an answer.
const TRY: Duration = Duration::from_secs(1);

/// A failed connection in plain words: refused or unanswered is "nothing is listening" (owner, Dec 3; the system's
/// own words differ: "refused" on macOS and Linux, "timed out" on Windows).
fn no_link(addr: &str, e: io::Error) -> io::Error {
    match e.kind() {
        ErrorKind::ConnectionRefused | ErrorKind::TimedOut => {
            io::Error::new(e.kind(), format!("nothing is listening at {addr}"))
        }
        _ => io::Error::new(e.kind(), format!("couldn't connect to {addr}: {e}")),
    }
}

/// Reads a byte stream into `feed` until it ends or the source stops (a packet stream: framing is the feed's).
fn pump(stream: &mut dyn Read, stop: &AtomicBool, feed: &mut dyn FnMut(&[u8])) -> io::Result<()> {
    let mut buf = vec![0u8; 1 << 20];
    while !stop.load(Ordering::Acquire) {
        match stream.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                feed(&buf[..n]);
                if n < BATCH {
                    thread::sleep(GATHER);
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// A serial port's baud rate when the endpoint names none.
pub const DEFAULT_BAUD: u32 = 115_200;

fn open_serial(port: &str, baud: u32) -> io::Result<Box<dyn serialport::SerialPort>> {
    serialport::new(port, baud).timeout(POLL).open().map_err(|e| io::Error::other(format!("couldn't open {port}: {e}")))
}

/// Receives datagrams into `feed` until the source stops (or goes quiet for `opts.idle_end`, once one has come).
fn pump_udp(addr: &str, stop: &AtomicBool, opts: &Options, feed: &mut dyn FnMut(&[u8])) -> io::Result<()> {
    // a large receive buffer rides out the moments the thread isn't reading (the default, 768 KB on macOS, holds
    // about 30 ms at 24 MB/s); the OS may cap it
    let at = resolve(addr)?;
    let sock =
        socket2::Socket::new(socket2::Domain::for_address(at), socket2::Type::DGRAM, Some(socket2::Protocol::UDP))?;
    for bytes in [8 << 20, 4 << 20, 2 << 20] {
        if sock.set_recv_buffer_size(bytes).is_ok() {
            break;
        }
    }
    sock.bind(&at.into())?;
    let socket: UdpSocket = sock.into();
    socket.set_read_timeout(Some(POLL))?;
    let mut buf = vec![0u8; 65_536];
    let mut last: Option<Instant> = None;
    while !stop.load(Ordering::Acquire) {
        match socket.recv(&mut buf) {
            Ok(n) => {
                last = Some(Instant::now());
                feed(&buf[..n]);
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {
                if let (Some(t), Some(idle)) = (last, opts.idle_end)
                    && t.elapsed() >= idle
                {
                    break;
                }
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// The writer thread: drains the ring into the current part's file, starting each part's file at its record.
struct Writer {
    base: PathBuf,
    consumer: rtrb::Consumer<u8>,
    parts: Arc<Parts>,
    file: Option<File>,
    rs: usize,
    seq: Option<SeqCheck>,
    /// The part being written's descriptor (the next part after a clock reset has the same).
    descriptor: Option<Descriptor>,
    /// Records taken from the ring so far.
    taken: u64,
    /// A replay's recording: the records it plays, as they come.
    tee: Option<Tee>,
    /// The time field, watched for a reset (a jump back of more than a second starts the view's next part; a socket's
    /// decoded records only).
    clock: Option<TimeWatch>,
    watch: bool,
}

/// A replay's raw recording: `<base>.<ext>` (then `<base>-2.<ext>`… a part each), the records as played, with a copy
/// of their layout in `.tlmbench/decoders/` beside it so it reopens through that.
#[derive(Debug)]
struct Tee {
    base: PathBuf,
    ext: String,
    file: Option<File>,
}

impl Tee {
    fn new(base: PathBuf, ext: String) -> Tee {
        Tee { base, ext, file: None }
    }

    fn open(&mut self, d: &Descriptor, parts: &Parts) -> io::Result<()> {
        if let Some(f) = self.file.take() {
            f.sync_data()?;
        }
        let mut raw = parts.raw.lock().unwrap();
        let stem = self.base.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let name = match raw.len() {
            0 => format!("{stem}.{}", self.ext),
            n => format!("{stem}-{}.{}", n + 1, self.ext),
        };
        let path = self.base.with_file_name(&name);
        self.file = Some(OpenOptions::new().write(true).create_new(true).open(&path)?);
        if let Some(dir) = path.parent() {
            raw::write_decoder(dir, d, &name, None)?;
        }
        raw.push(path);
        Ok(())
    }
}

impl Writer {
    fn new(base: &Path, consumer: rtrb::Consumer<u8>, parts: Arc<Parts>) -> Writer {
        Writer {
            base: base.to_owned(),
            consumer,
            parts,
            file: None,
            rs: 1,
            seq: None,
            descriptor: None,
            taken: 0,
            tee: None,
            clock: None,
            watch: false,
        }
    }

    /// Creates the next part's file (`<base>.tlm`, then `<base>-2.tlm`…) and writes its header.
    fn open(&mut self, d: &Descriptor) -> io::Result<()> {
        if let Some(f) = self.file.take() {
            f.sync_data()?;
        }
        let mut files = self.parts.files.lock().unwrap();
        let name = self.base.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let name = match files.len() {
            0 => format!("{name}.{}", reference::EXTENSION),
            n => format!("{name}-{}.{}", n + 1, reference::EXTENSION),
        };
        let path = self.base.with_file_name(name);
        let mut file = OpenOptions::new().write(true).create_new(true).open(&path)?;
        reference::write_header(&mut file, d)?;
        files.push(path);
        drop(files);
        if let Some(t) = &mut self.tee {
            t.open(d, &self.parts)?;
        }
        (self.file, self.rs, self.seq) = (Some(file), d.record_size as usize, SeqCheck::new(d));
        self.clock = if self.watch { TimeWatch::new(d) } else { None };
        self.descriptor = Some(d.clone());
        Ok(())
    }

    /// Runs until the ingest thread has ended and every record and part is written.
    fn run(&mut self, counters: &Counters) -> io::Result<()> {
        let mut straddle = Vec::new();
        loop {
            let ended = counters.ended.load(Ordering::Acquire);
            // the bytes in the ring before the queue: a part is queued before its records are pushed, so every byte
            // counted here has its part in the queue read next (the other order raced: records seen with no part
            // open, "records come after their part", macOS CI 47793281938)
            let avail = self.consumer.slots();
            // the next part starts here: open its file first
            let next = self.parts.queue.lock().unwrap().front().map(|p| p.at);
            if next == Some(self.taken) {
                let p = self.parts.queue.lock().unwrap().pop_front().expect("just seen");
                self.open(&p.descriptor)?;
                continue;
            }
            let mut take = avail / self.rs * self.rs;
            if let Some(at) = next {
                take = take.min((at - self.taken) as usize * self.rs);
            }
            if take == 0 {
                if ended && next.is_none() && self.consumer.slots() < self.rs {
                    break;
                }
                thread::sleep(Duration::from_millis(1));
                continue;
            }
            let rs = self.rs;
            // a clock that jumps back: the records before it go to this part, the rest start the next
            if let Some(w) = &mut self.clock {
                // a look only: the chunk goes uncommitted, read again below
                let reset = {
                    let peek = self.consumer.read_chunk(take).expect("available: checked against slots");
                    let (a, b) = peek.as_slices();
                    w.first_reset(a, b, rs)
                };
                match reset {
                    Some(0) => {
                        let d = self.descriptor.clone().expect("records come after their part");
                        self.open(&d)?;
                        counters.clock_resets.fetch_add(1, Ordering::Relaxed);
                        continue;
                    }
                    Some(k) => take = k * rs,
                    None => {}
                }
            }
            let file = self.file.as_mut().expect("records come after their part");
            let chunk = self.consumer.read_chunk(take).expect("available: checked against slots");
            let (a, b) = chunk.as_slices();
            file.write_all(a)?;
            file.write_all(b)?;
            if let Some(f) = self.tee.as_mut().and_then(|t| t.file.as_mut()) {
                f.write_all(a)?;
                f.write_all(b)?;
            }
            if let Some(s) = &mut self.seq {
                // a record may straddle the ring's end
                let head = a.len() / rs * rs;
                a[..head].chunks_exact(rs).for_each(|r| s.next(r, counters));
                let mut rest = b;
                if head < a.len() {
                    let need = rs - (a.len() - head);
                    straddle.clear();
                    straddle.extend_from_slice(&a[head..]);
                    straddle.extend_from_slice(&b[..need]);
                    s.next(&straddle, counters);
                    rest = &b[need..];
                }
                rest.chunks_exact(rs).for_each(|r| s.next(r, counters));
            }
            chunk.commit_all();
            self.taken += (take / rs) as u64;
            counters.written.fetch_add((take / rs) as u64, Ordering::Release);
        }
        if let Some(f) = self.tee.as_mut().and_then(|t| t.file.take()) {
            f.sync_data()?;
        }
        match self.file.take() {
            Some(f) => f.sync_data(),
            None => Ok(()),
        }
    }
}

/// Watches a socket source's decoded time for a device that reset its clock: a jump back of more than a second (a
/// counter's wrap is not one). The live view's records then start their next part, so following jumps to the device's
/// new time at once (owner, Dec 1); the recording keeps the times as written. A smaller step back is kept, held at the
/// latest time as a file's is.
#[derive(Debug)]
struct TimeWatch {
    offset: usize,
    dtype: DType,
    bits: Option<(u32, u32)>,
    big: bool,
    /// Nanoseconds per raw unit.
    ns: f64,
    /// A counter's range: a drop of more than half of it is a wrap.
    range: Option<i64>,
    last: Option<f64>,
}

impl TimeWatch {
    const RESET_NS: f64 = 1e9;

    fn new(d: &Descriptor) -> Option<TimeWatch> {
        let (name, ns, range) = match &d.time {
            TimeSpec::Field { field, unit, .. } => (field, unit.ns() as f64, None),
            TimeSpec::Counter { field, clock_hz, wraps_at, .. } => {
                let f = d.fields.iter().find(|f| &f.name == field)?;
                (field, 1e9 / clock_hz, Some(tlmbench_decode::descriptor::counter_range(f, *wraps_at)?))
            }
            _ => return None,
        };
        let f = d.fields.iter().find(|f| &f.name == name)?;
        Some(TimeWatch {
            offset: f.offset as usize,
            dtype: f.dtype,
            bits: f.bits.map(|b| (b.shift, b.width)),
            big: d.endian == Endian::Big,
            ns,
            range,
            last: None,
        })
    }

    /// The raw time of a record, as a number.
    fn raw(&self, record: &[u8]) -> f64 {
        let n = self.dtype.size() as usize;
        let mut b = [0u8; 8];
        b[..n].copy_from_slice(&record[self.offset..self.offset + n]);
        if self.big {
            b[..n].reverse();
        }
        let sign = |v: u64, bits: u32| ((v << (64 - bits)) as i64 >> (64 - bits)) as f64;
        let u = u64::from_le_bytes(b);
        let v = match self.dtype {
            DType::F32 => f32::from_le_bytes(b[..4].try_into().expect("4 bytes")) as f64,
            DType::F64 => f64::from_le_bytes(b),
            DType::I8 | DType::I16 | DType::I32 | DType::I64 => sign(u, self.dtype.bits()),
            _ => u as f64,
        };
        match self.bits {
            Some((shift, width)) if !self.dtype.is_float() => ((u >> shift) & ((1u64 << width) - 1)) as f64,
            _ => v,
        }
    }

    /// Whether this record's time is a reset; otherwise it becomes the latest.
    fn is_reset(&mut self, record: &[u8]) -> bool {
        let t = self.raw(record);
        if let Some(l) = self.last
            && t < l
        {
            let drop = l - t;
            let wrap = self.range.is_some_and(|r| drop > r as f64 / 2.0);
            if !wrap && drop * self.ns > Self::RESET_NS {
                return true;
            }
            if !wrap {
                return false; // held at the latest
            }
        }
        self.last = Some(t);
        false
    }

    /// The first record (of the whole records in `a` then `b`) whose time is a reset. The next part starts its watch
    /// afresh.
    fn first_reset(&mut self, a: &[u8], b: &[u8], rs: usize) -> Option<usize> {
        let n = (a.len() + b.len()) / rs;
        let mut rec = vec![0u8; rs];
        for i in 0..n {
            let at = i * rs;
            let r: &[u8] = if at + rs <= a.len() {
                &a[at..at + rs]
            } else if at >= a.len() {
                &b[at - a.len()..at - a.len() + rs]
            } else {
                let head = a.len() - at;
                rec[..head].copy_from_slice(&a[at..]);
                rec[head..].copy_from_slice(&b[..rs - head]);
                &rec
            };
            if self.is_reset(r) {
                return Some(i);
            }
        }
        None
    }
}

/// Follows a sequence field: each record should count up by one (wrapping at the field's width).
#[derive(Debug)]
struct SeqCheck {
    offset: usize,
    dtype: DType,
    big: bool,
    mask: u64,
    expect: Option<u64>,
}

impl SeqCheck {
    fn new(d: &Descriptor) -> Option<SeqCheck> {
        let f = d.fields.iter().find(|f| Some(&f.name) == d.sequence.as_ref())?;
        let bits = 8 * f.dtype.size();
        Some(SeqCheck {
            offset: f.offset as usize,
            dtype: f.dtype,
            big: d.endian == Endian::Big,
            mask: if bits == 64 { u64::MAX } else { (1 << bits) - 1 },
            expect: None,
        })
    }

    fn next(&mut self, record: &[u8], c: &Counters) {
        let n = self.dtype.size() as usize;
        let mut raw = [0u8; 8];
        if self.big {
            raw[8 - n..].copy_from_slice(&record[self.offset..self.offset + n]);
            raw.reverse();
        } else {
            raw[..n].copy_from_slice(&record[self.offset..self.offset + n]);
        }
        let v = u64::from_le_bytes(raw) & self.mask;
        if let Some(e) = self.expect {
            let jump = v.wrapping_sub(e) & self.mask;
            if jump > self.mask / 2 {
                c.seq_repeated.fetch_add(1, Ordering::Relaxed);
                return; // behind: keep waiting for the expected one
            }
            c.seq_missing.fetch_add(jump, Ordering::Relaxed);
        }
        self.expect = Some(v.wrapping_add(1) & self.mask);
    }
}

/// Where live sessions are recorded: `$TLMBENCH_RECORDINGS`, else the OS data folder's `TelemetryBench/Recordings`.
pub fn recordings_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("TLMBENCH_RECORDINGS").filter(|p| !p.is_empty()) {
        return PathBuf::from(p);
    }
    dirs::data_dir().unwrap_or_else(std::env::temp_dir).join("TelemetryBench").join("Recordings")
}

/// A recorded session in a recordings folder, for the start page's list (design: "they are your data, not cache: the
/// start page lists them and you delete them").
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct SessionInfo {
    /// The session's folder.
    pub path: String,
    /// Its folder's name (`session-<start>`).
    pub name: String,
    /// When it started (UTC, from `session.json`).
    pub started: String,
    /// Its recordings' files, every source's parts in order, those still there.
    pub files: Vec<String>,
    /// The size of everything in it.
    pub bytes: u64,
    /// Still being recorded (its `.held` is locked).
    pub recording: bool,
}

/// Whether the session in `dir` is still being recorded: its `.held` is locked by the process recording it.
fn held(dir: &Path) -> bool {
    let Ok(f) = File::options().write(true).open(dir.join(".held")) else { return false };
    match f.try_lock() {
        Ok(()) => {
            let _ = f.unlock();
            false
        }
        Err(_) => true,
    }
}

/// The size of everything under `dir`, its folders' too (a session's `.tlmbench/` copy of its descriptors).
fn size_of(dir: &Path) -> u64 {
    std::fs::read_dir(dir).map_or(0, |rd| {
        rd.flatten()
            .filter_map(|e| Some((e.path(), e.file_type().ok()?, e.metadata().ok()?)))
            .map(|(p, t, m)| if t.is_dir() { size_of(&p) } else { m.len() })
            .sum()
    })
}

/// The sessions recorded under `root`, newest first; a folder without a `session.json` that reads isn't one.
pub fn list_sessions(root: &Path) -> Vec<SessionInfo> {
    let Ok(rd) = std::fs::read_dir(root) else { return Vec::new() };
    let mut out: Vec<SessionInfo> = rd
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let dir = e.path();
            let v: serde_json::Value = serde_json::from_slice(&std::fs::read(dir.join("session.json")).ok()?).ok()?;
            let files: Vec<String> = v["sources"]
                .as_array()
                .into_iter()
                .flatten()
                .flat_map(|s| s["files"].as_array().into_iter().flatten().filter_map(|f| f.as_str()))
                .map(|f| dir.join(f))
                .filter(|f| f.is_file())
                .map(|f| f.display().to_string())
                .fold(Vec::new(), |mut all, f| {
                    // a packet stream's types share their raw file
                    if !all.contains(&f) {
                        all.push(f);
                    }
                    all
                });
            let bytes = size_of(&dir);
            Some(SessionInfo {
                path: dir.display().to_string(),
                name: e.file_name().to_string_lossy().into_owned(),
                started: v["started"].as_str().unwrap_or_default().to_owned(),
                files,
                bytes,
                recording: held(&dir),
            })
        })
        .collect();
    out.sort_by(|a, b| b.started.cmp(&a.started).then_with(|| b.name.cmp(&a.name)));
    out
}

/// Deletes the recorded session `dir`, which must be a session folder directly in `root` and not still recording.
pub fn delete_session(root: &Path, dir: &Path) -> io::Result<()> {
    let (root, dir) = (root.canonicalize()?, dir.canonicalize()?);
    let refuse = |why: &str| Err(io::Error::other(format!("{}: {why}", dir.display())));
    if dir.parent() != Some(root.as_path()) {
        return refuse("not a session in the recordings folder");
    }
    if !dir.join("session.json").is_file() {
        return refuse("not a recorded session (no session.json)");
    }
    if held(&dir) {
        return refuse("still being recorded: stop it first");
    }
    std::fs::remove_dir_all(&dir)
}

/// A live session: a folder of sources recorded side by side on one time axis.
#[derive(Debug)]
pub struct Session {
    dir: PathBuf,
    started: String,
    sources: Vec<SourceEntry>,
    /// The next recording's number (`source-N`): a packet stream's types share one raw file.
    next: usize,
    /// A lock on `.held` while the session is open: the app's cache sweep leaves a session that isn't kept alone until
    /// then, and removes one a process that ended left behind (D-store-11).
    _held: Option<File>,
}

#[derive(Clone, Debug, Serialize)]
struct SourceEntry {
    /// The recording's files, part by part (`source-N.tlm`, then `source-N-2.tlm`… after a rotation).
    files: Vec<String>,
    endpoint: String,
    descriptor: Option<String>,
    /// The decoder plugin that decodes it (its name).
    #[serde(skip_serializing_if = "Option::is_none")]
    plugin: Option<String>,
}

impl Session {
    /// A new, empty session folder under `root` (created if missing), named by its start time.
    pub fn create(root: &Path) -> io::Result<Session> {
        std::fs::create_dir_all(root)?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let started = format_utc(now.as_secs() as i64 * 1_000_000_000);
        let stem = format!("session-{}", started.trim_end_matches('Z').replace(':', "-"));
        let mut dir = root.join(&stem);
        for k in 2.. {
            match std::fs::create_dir(&dir) {
                Ok(()) => break,
                Err(e) if e.kind() == ErrorKind::AlreadyExists => dir = root.join(format!("{stem}-{k}")),
                Err(e) => return Err(e),
            }
        }
        let held = File::options().create(true).truncate(false).write(true).open(dir.join(".held"))?;
        let _ = held.try_lock();
        let s = Session { dir, started, sources: Vec::new(), next: 1, _held: Some(held) };
        s.save()?;
        Ok(s)
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// How many sources have been added.
    pub fn sources(&self) -> usize {
        self.sources.len()
    }

    /// Starts recording `endpoint` into the session as its next `source-N` (see [`Source::start`]).
    pub fn add_source(
        &mut self,
        endpoint: Endpoint,
        descriptor: Option<&Descriptor>,
        opts: &Options,
    ) -> io::Result<Source> {
        let base = self.dir.join(format!("source-{}", self.next));
        let source = Source::start(endpoint.clone(), descriptor, &base, opts)?;
        self.next += 1;
        let name = descriptor.and_then(|d| d.name.clone());
        self.sources.push(SourceEntry {
            files: Vec::new(),
            endpoint: endpoint.to_string(),
            descriptor: name,
            plugin: None,
        });
        self.update(self.sources.len() - 1, &source)?;
        Ok(source)
    }

    /// Starts recording `endpoint` into the session: one source, or one per packet type for a packet stream (a
    /// descriptor with `[packets]`, all from one connection; see [`Source::start_packets`]), as its next `source-N`s.
    /// A packet stream is recorded raw to one `source-N.<ext>` (`opts.raw_ext`, else the descriptor's own), with the
    /// session's copy of its descriptor beside it (see [`raw`]).
    pub fn add_sources(
        &mut self,
        endpoint: Endpoint,
        descriptor: Option<&Descriptor>,
        opts: &Options,
    ) -> io::Result<Vec<Source>> {
        let Some(d) = descriptor.filter(|d| d.packets.is_some()) else {
            return Ok(vec![self.add_source(endpoint, descriptor, opts)?]);
        };
        let ext = match &opts.raw_ext {
            Some(e) => raw::check_extension(e).map_err(|e| io::Error::new(ErrorKind::InvalidInput, e))?,
            None => raw::default_extension(d),
        };
        let file = format!("source-{}.{ext}", self.next);
        let scratch = raw::Scratch::create(opts.decoded_root.as_deref())?;
        let sources = Source::start_packets(endpoint.clone(), d, &self.dir.join(&file), &scratch, opts)?;
        self.next += 1;
        raw::write_decoder(&self.dir, d, &file, sources.first().and_then(|s| s.companion.as_ref()))?;
        for s in &sources {
            let name = s.part().map(str::to_owned).or_else(|| d.name.clone());
            self.sources.push(SourceEntry {
                files: Vec::new(),
                endpoint: endpoint.to_string(),
                descriptor: name,
                plugin: None,
            });
            self.update(self.sources.len() - 1, s)?;
        }
        Ok(sources)
    }

    /// Starts recording a stream that the decoder plugin `plugin` decodes into the session as its next `source-N`,
    /// raw to `source-N.<ext>` (`opts.raw_ext`, else the plugin's own extension; see [`raw::check_plugin_extension`]).
    /// See [`Source::start_plugin`].
    pub fn add_plugin_source(
        &mut self,
        endpoint: Endpoint,
        plugin: Arc<dyn tlmbench_decode::plugin::DecoderPlugin>,
        opts: &Options,
    ) -> io::Result<Source> {
        let info = plugin.info().clone();
        let ext = match &opts.raw_ext {
            Some(e) => raw::check_plugin_extension(&info, e).map_err(|e| io::Error::new(ErrorKind::InvalidInput, e))?,
            None => raw::plugin_extension(&info),
        };
        let file = format!("source-{}.{ext}", self.next);
        let scratch = raw::Scratch::create(opts.decoded_root.as_deref())?;
        let source = Source::start_plugin(endpoint.clone(), plugin, &self.dir.join(&file), &scratch, opts)?;
        self.next += 1;
        self.sources.push(SourceEntry {
            files: Vec::new(),
            endpoint: endpoint.to_string(),
            descriptor: None,
            plugin: Some(info.name),
        });
        self.update(self.sources.len() - 1, &source)?;
        Ok(source)
    }

    /// Notes source `index`'s files in `session.json` (call it when a part starts, or when the source stops).
    pub fn update(&mut self, index: usize, source: &Source) -> io::Result<()> {
        self.update_files(index, &source.files())
    }

    /// [`Session::update`] from the files a stopped source's [`Health`] lists.
    pub fn update_files(&mut self, index: usize, files: &[PathBuf]) -> io::Result<()> {
        let names = files.iter().filter_map(|f| f.file_name()).map(|n| n.to_string_lossy().into_owned());
        self.sources[index].files = names.collect();
        self.save()
    }

    fn save(&self) -> io::Result<()> {
        let json = serde_json::json!({ "started": self.started, "sources": self.sources });
        let tmp = self.dir.join("session.json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(&json)?)?;
        std::fs::rename(tmp, self.dir.join("session.json"))
    }
}

#[cfg(test)]
mod tests_support {
    /// A loopback address for a test's source to bind, from 10000-32000: below the ports every OS hands out by
    /// itself (Linux from 32768, macOS and Windows from 49152), so another test's passing socket can't take it between
    /// this check and the source's bind. Taking a port from the OS and closing it did that on Windows CI (os error
    /// 10013, Dec 12). Checked free for UDP and TCP; a port Windows reserves fails the check and the next is tried.
    pub(crate) fn free_addr() -> std::net::SocketAddr {
        use std::hash::{BuildHasher, Hasher};
        for _ in 0..200 {
            let mut h = std::collections::hash_map::RandomState::new().build_hasher();
            h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos());
            let port = 10_000 + (h.finish() % 22_000) as u16;
            let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
            if std::net::UdpSocket::bind(addr).is_ok() && std::net::TcpListener::bind(addr).is_ok() {
                return addr;
            }
        }
        panic!("no free loopback port in 10000-32000");
    }

    use tlmbench_decode::descriptor::{Field, SCHEMA};

    use super::*;

    /// seq (u32) and one f32 channel, 1 kHz.
    pub(crate) fn desc() -> Descriptor {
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
        Descriptor {
            sequence: Some("seq".into()),
            files: Vec::new(),
            packet_types: Vec::new(),
            events: Vec::new(),
            companion: None,
            packets: None,
            schema: SCHEMA,
            name: Some("test".into()),
            endian: Endian::Little,
            header_size: 0,
            record_size: 8,
            time: TimeSpec::Rate { rate_hz: 1000.0, t0_ns: 0 },
            fields: vec![field("seq", DType::U32, 0), field("v", DType::F32, 4)],
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    use crate::tests_support::desc;

    fn records(seqs: impl IntoIterator<Item = u32>) -> Vec<u8> {
        seqs.into_iter().flat_map(|s| [s.to_le_bytes(), (s as f32 * 0.5).to_le_bytes()].concat()).collect()
    }

    fn body(path: &Path) -> Vec<u8> {
        let bytes = std::fs::read(path).unwrap();
        let (start, d) = reference::read_header(&bytes).unwrap();
        assert_eq!(d, desc());
        bytes[start..].to_vec()
    }

    #[test]
    fn tcp_records_everything_in_order() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let sent = records(0..100_000);
        let data = sent.clone();
        let sender = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            // odd-sized writes: records arrive split across reads
            for part in data.chunks(1001) {
                s.write_all(part).unwrap();
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::create(dir.path()).unwrap();
        let src = session.add_source(Endpoint::Tcp(addr.to_string()), Some(&desc()), &Options::default()).unwrap();
        let _keep = src.scratch();
        let h = src.wait();
        let path = h.files[0].clone();
        sender.join().unwrap();
        assert_eq!((h.records_in, h.records_written, h.records_dropped), (100_000, 100_000, 0), "{h:?}");
        assert_eq!((h.sequence_missing, h.sequence_repeated, h.malformed_bytes, h.error.as_deref()), (0, 0, 0, None));
        assert!(h.ended && h.ring_high_water_bytes > 0 && h.ring_high_water_bytes <= h.ring_bytes);
        assert_eq!(std::fs::read(&path).unwrap(), sent, "the bytes as received (owner, Dec 1: always raw)");
        assert_eq!(body(&h.decoded[0]), sent, "the live view's records");
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(session.dir().join("session.json")).unwrap()).unwrap();
        assert_eq!(json["sources"][0]["files"][0], "source-1.bin");
        // the session's copy of the descriptor names the file, so it reopens like any file of its kind
        let rec = tlmbench_decode::open(&path, &Default::default()).unwrap();
        assert_eq!(rec.info().samples, 100_000);
        assert_eq!(rec.value_at(1, 99_999, &Default::default()), 99_999.0 * 0.5);
        assert!(session.dir().file_name().unwrap().to_str().unwrap().starts_with("session-20"));
    }

    /// A ring whose size isn't a multiple of the record size: as it wraps, records straddle its end and the sequence
    /// check reads them stitched from both halves (coverage, Nov 24: no test reached that path). Nothing is missing or
    /// repeated, and the file holds every byte in order.
    #[test]
    fn records_that_straddle_the_rings_end_are_whole() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let sent = records(0..200_000);
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::create(dir.path()).unwrap();
        // 1.6 MB through a 64 KiB + 3 ring: about 24 wraps, each ending part-way through a record
        let ring = (64 << 10) + 3;
        let opts = Options { ring_bytes: Some(ring), ..Options::default() };
        let src = session.add_source(Endpoint::Tcp(addr.to_string()), Some(&desc()), &opts).unwrap();
        let (mut s, _) = listener.accept().unwrap();
        // a full ring drops records (by design): send only while the ring has room, so a slow runner can't fill it
        // (CI, Nov 24: paced by time alone, a loaded Linux runner dropped 4,790)
        let room = (ring / 8 / 4) as u64;
        for (k, part) in sent.chunks(4000).enumerate() {
            let before = (k * 500) as u64;
            while before.saturating_sub(src.health().records_written) > room {
                thread::sleep(Duration::from_millis(1));
            }
            s.write_all(part).unwrap();
        }
        drop(s);
        let h = src.wait();
        let path = h.files[0].clone();
        assert_eq!(h.ring_bytes as usize % 8, 3, "the ring's size must not be a multiple of the 8-byte record");
        assert_eq!((h.records_in, h.records_written, h.records_dropped), (200_000, 200_000, 0), "{h:?}");
        assert_eq!((h.sequence_missing, h.sequence_repeated, h.malformed_bytes, h.error.as_deref()), (0, 0, 0, None));
        assert_eq!(std::fs::read(&path).unwrap(), sent);
    }

    /// Reconnect (D-live-11): the sender drops the link twice, once mid-record; the source connects again each time,
    /// records into the same file and goes on; once nothing listens it says it is reconnecting, and it ends only when
    /// stopped. Without the option the first drop ends it.
    #[test]
    fn a_dropped_link_reconnects_until_stopped() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let sender = thread::spawn(move || {
            // three connections: 0..1000, then 1000..2000 with a third of a record at the end, then 2000..3000; the
            // listener goes with the thread, so the last drop finds nobody to connect to
            for (k, range) in [0..1000u32, 1000..2000, 2000..3000].into_iter().enumerate() {
                let (mut s, _) = listener.accept().unwrap();
                s.write_all(&records(range)).unwrap();
                if k == 1 {
                    s.write_all(&[1, 2, 3]).unwrap();
                }
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::create(dir.path()).unwrap();
        let opts = Options { reconnect: true, ..Options::default() };
        let src = session.add_source(Endpoint::Tcp(addr.to_string()), Some(&desc()), &opts).unwrap();
        let until = |f: &dyn Fn(&Health) -> bool| {
            let t = Instant::now();
            while !f(&src.health()) {
                assert!(t.elapsed() < Duration::from_secs(10), "{:?}", src.health());
                thread::sleep(Duration::from_millis(5));
            }
        };
        until(&|h| h.records_written == 3000 && h.reconnects == 2);
        sender.join().unwrap();
        until(&|h| h.reconnecting);
        assert!(!src.health().ended, "a dropped link with Reconnect doesn't end the source");
        let h = src.stop();
        assert_eq!((h.records_written, h.reconnects, h.malformed_bytes), (3000, 2, 3), "{h:?}");
        assert!(h.ended && !h.reconnecting && h.error.is_none(), "{h:?}");
        // a part per connection, strictly raw (owner, Dec 1): the third of a record the link dropped in stays at the
        // end of its file, and the next connection's file starts on a record
        let names: Vec<_> = h.files.iter().map(|f| f.file_name().unwrap().to_str().unwrap().to_owned()).collect();
        assert_eq!(names, ["source-1.bin", "source-1-2.bin", "source-1-3.bin"]);
        assert_eq!(std::fs::read(&h.files[0]).unwrap(), records(0..1000));
        assert_eq!(std::fs::read(&h.files[1]).unwrap(), [records(1000..2000), vec![1, 2, 3]].concat());
        assert_eq!(std::fs::read(&h.files[2]).unwrap(), records(2000..3000));
        // each reopens through its own descriptor copy, the trailing partial record left out by the reader
        for f in &h.files {
            assert_eq!(tlmbench_decode::open(f, &Default::default()).unwrap().info().samples, 1000, "{f:?}");
        }

        // without Reconnect the first drop ends it
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let sender = thread::spawn(move || {
            let (mut s, _) = listener.accept().unwrap();
            s.write_all(&records(0..10)).unwrap();
        });
        let src = session.add_source(Endpoint::Tcp(addr.to_string()), Some(&desc()), &Options::default()).unwrap();
        let h = src.wait();
        sender.join().unwrap();
        assert_eq!((h.records_written, h.reconnects, h.ended), (10, 0, true));
    }

    /// Nothing listening (owner, Dec 3): without Reconnect the source ends soon, saying so in plain words; with it,
    /// the source is reconnecting from the start and records once the device comes up (connect first, power the
    /// rig second), in one file, not counted as a reconnect.
    #[test]
    fn nothing_listening_fails_fast_or_waits_reconnecting() {
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let addr = format!("127.0.0.1:{port}");
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::create(dir.path()).unwrap();
        let t = Instant::now();
        // Windows takes about 2 s to refuse a local address, so a try ends unanswered after its 1 s: longer than one
        let quick = Options { connect_timeout: Duration::from_millis(1500), ..Options::default() };
        let src = session.add_source(Endpoint::Tcp(addr.clone()), Some(&desc()), &quick).unwrap();
        // it says so at the first try that fails, while it keeps trying
        while !src.unanswered() {
            assert!(!src.health().ended && t.elapsed() < Duration::from_secs(5), "{:?}", src.health());
            thread::sleep(Duration::from_millis(1));
        }
        while src.health().error.is_none() {
            assert!(t.elapsed() < Duration::from_secs(5), "{:?}", src.health());
            thread::sleep(Duration::from_millis(5));
        }
        assert!(!src.unanswered(), "it gave up: the error says why");
        let h = src.wait();
        assert!(t.elapsed() < Duration::from_secs(5), "{:?}", t.elapsed());
        assert_eq!(h.error.as_deref(), Some(format!("nothing is listening at {addr}").as_str()), "{h:?}");
        assert!(h.ended && !h.reconnecting, "{h:?}");

        // the app's 3 s don't hold it up: it is reconnecting from the first try that fails
        let opts = Options { reconnect: true, connect_timeout: Duration::from_secs(60), ..quick };
        let src = session.add_source(Endpoint::Tcp(addr.clone()), Some(&desc()), &opts).unwrap();
        let until = |f: &dyn Fn(&Health) -> bool| {
            let t = Instant::now();
            while !f(&src.health()) {
                assert!(t.elapsed() < Duration::from_secs(10), "{:?}", src.health());
                thread::sleep(Duration::from_millis(5));
            }
        };
        until(&|h| h.reconnecting);
        thread::sleep(Duration::from_millis(500));
        let h = src.health();
        assert!(h.reconnecting && !h.ended && h.error.is_none() && h.records_written == 0, "{h:?}");
        let listener = TcpListener::bind(&addr).unwrap();
        // a try given up just as the device comes up is still accepted, with no one at its other end: Windows asks a
        // refused address again after 0.5 and 1 s, and a try ends at 1 s (CI 51640907778)
        drop(TcpStream::connect(&addr).unwrap());
        let device = thread::spawn(move || {
            loop {
                let (mut s, _) = listener.accept().unwrap();
                s.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
                // the source never writes: only a link it still has runs out of time
                let sent = s.write_all(&records(0..10));
                if sent.is_ok()
                    && matches!(s.read(&mut [0]), Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut))
                {
                    break s;
                }
            }
        });
        // kept until the source has stopped: dropped before its listener, the source could connect once more
        let _link = device.join().unwrap();
        until(&|h| h.records_written == 10 && !h.reconnecting);
        let h = src.stop();
        assert_eq!((h.records_written, h.reconnects, h.files.len()), (10, 0, 1), "{h:?}");
    }

    /// A device that resets its clock (owner, Dec 1, after W4 Nov 22): the recording keeps the times as written, and
    /// the live view's records start their next part, so following jumps to the device's new time at once.
    #[test]
    fn a_clock_reset_jumps_the_view_and_keeps_the_file() {
        let mut d = desc();
        d.sequence = None;
        d.fields[0].name = "t".into();
        d.time = TimeSpec::Field {
            field: "t".into(),
            unit: tlmbench_decode::descriptor::TimeUnit::Ms,
            t0_ns: 0,
            channel: false,
        };
        let ms = |r: std::ops::Range<u32>| records(r);
        // first link: 0..2000 ms, then back half a second (1500..2500: kept); second link: the clock starts over at 0
        let (first, second) = ([ms(0..2000), ms(1500..2500)].concat(), ms(0..1000));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let sent = (first.clone(), second.clone());
        let sender = thread::spawn(move || {
            for bytes in [sent.0, sent.1] {
                let (mut s, _) = listener.accept().unwrap();
                for part in bytes.chunks(777) {
                    s.write_all(part).unwrap();
                }
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let mut session = Session::create(dir.path()).unwrap();
        let opts = Options { reconnect: true, ..Options::default() };
        let src = session.add_source(Endpoint::Tcp(addr.to_string()), Some(&d), &opts).unwrap();
        let t = Instant::now();
        while src.health().records_written < 4000 {
            assert!(t.elapsed() < Duration::from_secs(10), "{:?}", src.health());
            thread::sleep(Duration::from_millis(5));
        }
        sender.join().unwrap();
        let h = src.stop();
        // a part per connection (the second link), each the bytes as received with the times as written; the live
        // view's records start their next part at the reset, so following jumps to the device's new time
        assert_eq!((h.files.len(), h.decoded.len(), h.records_written, h.clock_resets), (2, 2, 4000, 1), "{h:?}");
        assert_eq!(std::fs::read(&h.files[0]).unwrap(), first);
        assert_eq!(std::fs::read(&h.files[1]).unwrap(), second);
    }

    #[test]
    fn udp_counts_lost_and_repeated_frames() {
        let dir = tempfile::tempdir().unwrap();
        let addr = crate::tests_support::free_addr();
        let opts = Options { idle_end: Some(Duration::from_millis(300)), ..Options::default() };
        let src = Source::start(Endpoint::Udp(addr.to_string()), Some(&desc()), &dir.path().join("u"), &opts).unwrap();
        let _keep = src.scratch();
        thread::sleep(Duration::from_millis(100));
        let out = UdpSocket::bind("127.0.0.1:0").unwrap();
        // 0..10, then 15..20 (5 lost), then 17 again, plus 3 stray bytes
        for d in [records(0..10), records(15..20), records([17]), vec![1, 2, 3]] {
            out.send_to(&d, addr).unwrap();
        }
        let h = src.wait();
        assert_eq!(
            (h.records_written, h.sequence_missing, h.sequence_repeated, h.malformed_bytes),
            (16, 5, 1, 3),
            "{h:?}"
        );
    }

    /// A pseudo-terminal stands in for a serial device: what the far end writes is recorded exactly. (Linux only:
    /// on macOS the serial library sets every baud rate with an ioctl that pseudo-terminals refuse.)
    #[cfg(target_os = "linux")]
    #[test]
    fn a_serial_port_is_recorded() {
        use std::os::fd::FromRawFd;
        let (mut master, mut slave) = (0, 0);
        // SAFETY: openpty fills the two descriptors; the name buffer is unused (null)
        let r = unsafe {
            libc::openpty(
                &mut master,
                &mut slave,
                std::ptr::null_mut(),
                std::ptr::null_mut() as _,
                std::ptr::null_mut() as _,
            )
        };
        assert_eq!(r, 0, "openpty");
        // SAFETY: slave is an open descriptor from openpty
        let name = unsafe { std::ffi::CStr::from_ptr(libc::ttyname(slave)) }.to_string_lossy().into_owned();
        let dir = tempfile::tempdir().unwrap();
        let ep: Endpoint = format!("serial://{name}?baud=115200").parse().unwrap();
        let src = Source::start(ep, Some(&desc()), &dir.path().join("s"), &Options::default()).unwrap();
        let _keep = src.scratch();
        thread::sleep(Duration::from_millis(300)); // the port is open and raw before anything is sent
        assert!(src.health().error.is_none(), "{:?}", src.health().error);
        // SAFETY: master is an open descriptor from openpty, owned by this File from here on
        let mut far = unsafe { File::from_raw_fd(master) };
        let sent = records(0..20_000);
        let data = sent.clone();
        // the pty's buffer is small: the far end writes on a thread of its own while the source reads
        let writer = thread::spawn(move || {
            for part in data.chunks(777) {
                far.write_all(part).unwrap();
            }
            far
        });
        let start = Instant::now();
        while src.records_written() < 20_000 && start.elapsed() < Duration::from_secs(10) {
            thread::sleep(Duration::from_millis(20));
        }
        let h = src.stop();
        drop(writer.join().unwrap());
        // SAFETY: slave is still open here, and nothing else closes it
        unsafe { libc::close(slave) };
        assert_eq!(
            (h.records_written, h.sequence_missing, h.records_dropped, &h.error),
            (20_000, 0, 0, &None),
            "{h:?}"
        );
        assert_eq!(std::fs::read(&h.files[0]).unwrap(), sent);
    }

    #[test]
    fn a_missing_serial_port_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let ep: Endpoint = "serial:///dev/tlmbench-no-such-port".parse().unwrap();
        let src = Source::start(ep, Some(&desc()), &dir.path().join("s"), &Options::default()).unwrap();
        let _keep = src.scratch();
        let h = src.wait();
        assert!(
            h.ended && h.error.as_deref().is_some_and(|e| e.contains("couldn't open /dev/tlmbench-no-such-port")),
            "{h:?}"
        );
    }

    #[test]
    fn a_full_ring_drops_whole_records() {
        let (counters, parts) = (Counters::default(), Parts::default());
        let (producer, mut consumer) = rtrb::RingBuffer::<u8>::new(8 * 10);
        let mut ring = Ring { producer, rs: 8, cap: 80, pushed: 0, counters: &counters, parts: &parts, block: false };
        ring.push(&records(0..6));
        ring.push(&records(6..12)); // 4 fit, 2 dropped
        assert_eq!(counters.records_in.load(Ordering::Relaxed), 12);
        assert_eq!(counters.dropped.load(Ordering::Relaxed), 2);
        assert_eq!(counters.ring_high.load(Ordering::Relaxed), 80);
        let got = consumer.read_chunk(80).unwrap();
        let (a, b) = got.as_slices();
        assert_eq!([a, b].concat(), records(0..10));
    }

    #[test]
    fn sequence_wraps_at_its_width() {
        let c = Counters::default();
        let mut d = desc();
        d.fields[0].dtype = DType::U16;
        let mut s = SeqCheck::new(&d).unwrap();
        for v in [65_534u32, 65_535, 0, 1, 3] {
            s.next(&records([v]), &c);
        }
        assert_eq!((c.seq_missing.load(Ordering::Relaxed), c.seq_repeated.load(Ordering::Relaxed)), (1, 0));
    }

    #[test]
    fn endpoints_parse() {
        assert_eq!("tcp://127.0.0.1:9000".parse(), Ok(Endpoint::Tcp("127.0.0.1:9000".into())));
        assert_eq!("udp://0.0.0.0:5000".parse::<Endpoint>().unwrap().to_string(), "udp://0.0.0.0:5000");
        assert_eq!("file:///data/run.csv".parse(), Ok(Endpoint::File("/data/run.csv".into())));
        assert_eq!(
            "serial:///dev/ttyUSB0".parse(),
            Ok(Endpoint::Serial { port: "/dev/ttyUSB0".into(), baud: DEFAULT_BAUD })
        );
        let com: Endpoint = "serial://COM3?baud=921600".parse().unwrap();
        assert_eq!(
            (com.to_string(), "serial://COM3?bod=1".parse::<Endpoint>().is_err()),
            ("serial://COM3?baud=921600".into(), true)
        );
        assert!("bluetooth://dev".parse::<Endpoint>().is_err());
        assert!(Source::start(Endpoint::Tcp("127.0.0.1:1".into()), None, Path::new("x"), &Options::default()).is_err());
    }
}
