//! Live sources (design: Live streaming). A source reads frames from a socket, or follows a growing file, and records
//! them as they arrive.
//!
//! Each source runs two threads:
//!
//! - **ingest** reads the socket or file, cuts whole records (frames) by the descriptor's record size (or turns CSV
//!   rows into records, see [`tail`]), and pushes them into a single-producer ring buffer sized for about 10 s at the
//!   source's rate. It never blocks: records that don't fit are dropped and counted.
//! - **writer** drains the ring and appends the records to the source's `.tlm` file (the reference format, with the
//!   descriptor in its header), checks the descriptor's sequence field for lost or repeated frames, and publishes how
//!   many records are on disk. Readers of the growing file see that many.
//!
//! A source's recording comes in parts: one file, unless a tailed file is truncated or replaced (log rotation), or a
//! socket's time goes back by more than a second (the device reset its clock: owner, W4 Nov 22), when the source
//! continues in `source-N-2.tlm` and so on, its times as written. The ingest thread queues each part's
//! descriptor in order with the records, so the writer starts each file at the right record.
//!
//! A live session is a folder, `session-<start>/`, with a `source-N.tlm` per source and a `session.json`. Sessions go
//! to the app's data folder (see [`recordings_dir`]), never next to the data: they are kept, not cache.

mod packets;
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
    /// How long a TCP source keeps trying to connect.
    pub connect_timeout: Duration,
    /// A UDP source ends after this long without a datagram, once one has arrived, and a file source after this
    /// long without growing (None: only when stopped).
    pub idle_end: Option<Duration>,
    /// TCP and serial: when the link drops (the sender closes it, a cable is pulled), connect again until it answers
    /// or the source is stopped, and go on recording into the same file (D-live-11). Frames sent meanwhile are lost;
    /// a partial frame at the drop is counted as malformed.
    pub reconnect: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { ring_bytes: None, connect_timeout: Duration::from_secs(10), idle_end: None, reconnect: false }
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
    /// The source's recording, part by part (more than one after a tailed file was rotated).
    pub files: Vec<PathBuf>,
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
    reconnecting: AtomicBool,
    reconnects: AtomicU64,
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
    files: Mutex<Vec<PathBuf>>,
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
    /// The thread reading the endpoint: sources of one packet stream share it (and `stop`).
    ingest: Arc<Mutex<Option<JoinHandle<()>>>>,
    /// The packet type it records, in a packet stream.
    part: Option<String>,
    writer: Option<JoinHandle<()>>,
}

impl Source {
    /// Starts reading `endpoint` into `<base>.tlm` (which must not exist). Sockets need the frames' `descriptor`; a
    /// file source takes its layout from the file (a .tlm's header, or a CSV's header and first rows).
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
                        "a packet stream records a source per packet type: start it with Source::start_packets".into(),
                    ));
                }
                Some(d.clone())
            }
            (_, None) => return Err(invalid(format!("{endpoint} needs a descriptor for its frames"))),
        };
        let ring_bytes = opts.ring_bytes.unwrap_or_else(|| first.as_ref().map_or(64 << 20, default_ring));
        let (producer, consumer) = rtrb::RingBuffer::<u8>::new(ring_bytes);
        let counters = Arc::new(Counters::default());
        let parts = Arc::new(Parts::default());
        let stop = Arc::new(AtomicBool::new(false));
        // a socket's single part is known now: its file exists from the start
        let mut writer_state = Writer::new(base, consumer, parts.clone());
        writer_state.watch = first.is_some();
        if let Some(d) = &first {
            writer_state.open(d)?;
        }

        let ingest = {
            let (endpoint, counters, parts, stop, opts) =
                (endpoint.clone(), counters.clone(), parts.clone(), stop.clone(), opts.clone());
            thread::Builder::new().name(format!("ingest {endpoint}")).spawn(move || {
                let rs = first.as_ref().map_or(1, |d| d.record_size as usize);
                let mut ring = Ring { producer, rs, cap: ring_bytes, pushed: 0, counters: &counters, parts: &parts };
                if let Err(e) = match &endpoint {
                    Endpoint::Tcp(a) => ingest_tcp(a, &mut ring, &stop, &opts, &counters),
                    Endpoint::Udp(a) => ingest_udp(a, &mut ring, &stop, &opts),
                    Endpoint::File(p) => tail::follow(p, &mut ring, &stop, &opts),
                    Endpoint::Replay(r) => replay::run(r, &mut ring, &stop),
                    Endpoint::Serial { port, baud } => ingest_serial(port, *baud, &mut ring, &stop, &opts, &counters),
                } {
                    counters.fail(e);
                }
                counters.ended.store(true, Ordering::Release);
            })?
        };
        let writer = {
            let counters = counters.clone();
            thread::Builder::new().name(format!("record {}", base.display())).spawn(move || {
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
            ingest: Arc::new(Mutex::new(Some(ingest))),
            part: None,
            writer: Some(writer),
        })
    }

    /// Starts reading a packet stream (`d` has `[packets]`) from a socket or serial port: one source per packet type,
    /// all from one connection (owner, Nov 16; ledger D-ingest-11), recorded to `base_for(k)`.tlm for type `k`.
    /// Stopping any of them ends the connection, and so all of them.
    pub fn start_packets(
        endpoint: Endpoint,
        d: &Descriptor,
        base_for: &dyn Fn(usize) -> PathBuf,
        opts: &Options,
    ) -> io::Result<Vec<Source>> {
        let invalid = |m: String| io::Error::new(ErrorKind::InvalidInput, m);
        d.validate().map_err(|e| invalid(e.to_string()))?;
        if matches!(endpoint, Endpoint::File(_) | Endpoint::Replay(_)) {
            return Err(invalid(
                "packets come live from a socket or a serial port: open a packet file as a file".into(),
            ));
        }
        let plans = packets::plans(d).map_err(invalid)?;
        let stop = Arc::new(AtomicBool::new(false));
        let ingest = Arc::new(Mutex::new(None));
        let (mut sources, mut ends) = (Vec::new(), Vec::new());
        for (k, plan) in plans.iter().enumerate() {
            let ring_bytes = opts.ring_bytes.unwrap_or_else(|| default_ring(&plan.record));
            let (producer, consumer) = rtrb::RingBuffer::<u8>::new(ring_bytes);
            let (counters, parts) = (Arc::new(Counters::default()), Arc::new(Parts::default()));
            let mut w = Writer::new(&base_for(k), consumer, parts.clone());
            w.watch = true;
            w.open(&plan.record)?;
            let writer = {
                let counters = counters.clone();
                thread::Builder::new().name(format!("record {}", base_for(k).display())).spawn(move || {
                    if let Err(e) = w.run(&counters) {
                        counters.fail(e);
                    }
                })?
            };
            ends.push((producer, ring_bytes, counters.clone(), parts.clone(), plan.record.record_size as usize));
            sources.push(Source {
                endpoint: endpoint.clone(),
                ring_bytes,
                counters,
                parts,
                stop: stop.clone(),
                started: Instant::now(),
                ingest: ingest.clone(),
                part: plan.name.clone(),
                writer: Some(writer),
            });
        }
        let mut demux = packets::Demux::new(d, plans).map_err(invalid)?;
        let handle = {
            let (endpoint, stop, opts) = (endpoint.clone(), stop.clone(), opts.clone());
            thread::Builder::new().name(format!("ingest {endpoint}")).spawn(move || {
                let all: Vec<Arc<Counters>> = ends.iter().map(|e| e.2.clone()).collect();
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
                    })
                    .collect();
                let mut feed = |b: &[u8]| demux.feed(b, &mut rings);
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
                for c in &all {
                    if let Err(e) = &r {
                        c.fail(e);
                    }
                    c.ended.store(true, Ordering::Release);
                }
            })?
        };
        *ingest.lock().unwrap() = Some(handle);
        Ok(sources)
    }

    /// The packet type this source records, in a packet stream.
    pub fn part(&self) -> Option<&str> {
        self.part.as_deref()
    }

    /// The recording's files so far, part by part.
    pub fn files(&self) -> Vec<PathBuf> {
        self.parts.files.lock().unwrap().clone()
    }

    /// Records on disk so far, in all parts: readers of the files see at least this many.
    pub fn records_written(&self) -> u64 {
        self.counters.written.load(Ordering::Acquire)
    }

    pub fn health(&self) -> Health {
        let c = &self.counters;
        let get = |a: &AtomicU64| a.load(Ordering::Relaxed);
        Health {
            endpoint: self.endpoint.to_string(),
            bytes_in: get(&c.bytes_in),
            records_in: get(&c.records_in),
            records_dropped: get(&c.dropped),
            records_written: c.written.load(Ordering::Acquire),
            sequence_missing: get(&c.seq_missing),
            sequence_repeated: get(&c.seq_repeated),
            malformed_bytes: get(&c.malformed),
            rows_skipped: get(&c.rows_skipped),
            rows_back_in_time: get(&c.rows_back),
            files: self.files(),
            ring_bytes: self.ring_bytes as u64,
            ring_high_water_bytes: get(&c.ring_high),
            ended: c.ended.load(Ordering::Acquire),
            error: c.error.lock().unwrap().clone(),
            paused: c.paused.load(Ordering::Relaxed),
            seconds: self.started.elapsed().as_secs_f64(),
            reconnecting: c.reconnecting.load(Ordering::Acquire),
            reconnects: get(&c.reconnects),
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
        let ingest = self.ingest.lock().unwrap().take();
        for h in [ingest, self.writer.take()].into_iter().flatten() {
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
        let fit = n.min(self.producer.slots() / self.rs);
        if fit > 0 {
            let mut chunk = self.producer.write_chunk(fit * self.rs).expect("fits: checked against slots");
            let (a, b) = chunk.as_mut_slices();
            a.copy_from_slice(&bytes[..a.len()]);
            b.copy_from_slice(&bytes[a.len()..fit * self.rs]);
            chunk.commit_all();
        }
        self.pushed += fit as u64;
        let c = self.counters;
        c.records_in.fetch_add(n as u64, Ordering::Relaxed);
        c.dropped.fetch_add((n - fit) as u64, Ordering::Relaxed);
        c.ring_high.fetch_max((self.cap - self.producer.slots()) as u64, Ordering::Relaxed);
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

fn ingest_tcp(addr: &str, ring: &mut Ring, stop: &AtomicBool, opts: &Options, counters: &Counters) -> io::Result<()> {
    linked(
        |first| if first { connect_tcp(addr, stop, opts) } else { connect_tcp_until(addr, stop, None) },
        |s| read_stream(s, ring, stop),
        stop,
        opts,
        &[counters],
    )
}

/// How long a source that lost its link waits between tries to connect again.
const RETRY: Duration = Duration::from_millis(500);

/// Runs a link (`open` makes it, true the first time; `read` reads it until it ends) and, with
/// [`Options::reconnect`], makes it again whenever it drops, until the source is stopped. The first connection's
/// failure is the source's error, as without reconnecting; later tries go on quietly, `reconnecting` set meanwhile.
fn linked<S>(
    mut open: impl FnMut(bool) -> io::Result<S>,
    mut read: impl FnMut(&mut S) -> io::Result<()>,
    stop: &AtomicBool,
    opts: &Options,
    counters: &[&Counters],
) -> io::Result<()> {
    let mut link = open(true)?;
    loop {
        let r = read(&mut link);
        if stop.load(Ordering::Acquire) || !opts.reconnect {
            return r;
        }
        drop(link);
        counters.iter().for_each(|c| c.reconnecting.store(true, Ordering::Release));
        link = loop {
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
            c.reconnects.fetch_add(1, Ordering::Relaxed);
            c.reconnecting.store(false, Ordering::Release);
        }
    }
}

fn connect_tcp(addr: &str, stop: &AtomicBool, opts: &Options) -> io::Result<TcpStream> {
    connect_tcp_until(addr, stop, Some(Instant::now() + opts.connect_timeout))
}

/// Connects to `addr`, trying again until `deadline` (None: one try) or the source stops.
fn connect_tcp_until(addr: &str, stop: &AtomicBool, deadline: Option<Instant>) -> io::Result<TcpStream> {
    let to = resolve(addr)?;
    let stream = loop {
        match TcpStream::connect_timeout(&to, POLL) {
            Ok(s) => break s,
            Err(_) if deadline.is_some_and(|d| Instant::now() < d) && !stop.load(Ordering::Acquire) => {
                thread::sleep(POLL)
            }
            Err(e) => return Err(io::Error::new(e.kind(), format!("couldn't connect to {addr}: {e}"))),
        }
    };
    stream.set_read_timeout(Some(POLL))?;
    stream.set_nodelay(true)?;
    Ok(stream)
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

/// Reads a byte stream (a TCP connection, a serial port) into whole records until it ends or the source stops.
fn read_stream(stream: &mut dyn Read, ring: &mut Ring, stop: &AtomicBool) -> io::Result<()> {
    let mut buf = vec![0u8; (1 << 20).max(4 * ring.rs)];
    let mut have = 0;
    while !stop.load(Ordering::Acquire) {
        match stream.read(&mut buf[have..]) {
            Ok(0) => break,
            Ok(n) => {
                ring.counters.bytes_in.fetch_add(n as u64, Ordering::Relaxed);
                have += n;
                let whole = have / ring.rs * ring.rs;
                ring.push(&buf[..whole]);
                buf.copy_within(whole..have, 0);
                have -= whole;
                // a short read means the socket is drained: let a millisecond's frames gather rather than wake for
                // every segment (that cost a core at 24 MB/s); the socket buffer holds far more than that
                if n < BATCH {
                    thread::sleep(GATHER);
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {}
            Err(e) => return Err(e),
        }
    }
    ring.counters.malformed.fetch_add(have as u64, Ordering::Relaxed);
    Ok(())
}

/// A serial port's baud rate when the endpoint names none.
pub const DEFAULT_BAUD: u32 = 115_200;

fn ingest_serial(
    port: &str,
    baud: u32,
    ring: &mut Ring,
    stop: &AtomicBool,
    opts: &Options,
    counters: &Counters,
) -> io::Result<()> {
    linked(|_| open_serial(port, baud), |s| read_stream(&mut **s, ring, stop), stop, opts, &[counters])
}

fn open_serial(port: &str, baud: u32) -> io::Result<Box<dyn serialport::SerialPort>> {
    serialport::new(port, baud).timeout(POLL).open().map_err(|e| io::Error::other(format!("couldn't open {port}: {e}")))
}

fn ingest_udp(addr: &str, ring: &mut Ring, stop: &AtomicBool, opts: &Options) -> io::Result<()> {
    pump_udp(addr, stop, opts, &mut |d: &[u8]| {
        ring.counters.bytes_in.fetch_add(d.len() as u64, Ordering::Relaxed);
        let whole = d.len() / ring.rs * ring.rs;
        ring.counters.malformed.fetch_add((d.len() - whole) as u64, Ordering::Relaxed);
        ring.push(&d[..whole]);
    })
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
    /// The time field, watched for a reset (a jump back of more than a second starts the next part).
    clock: Option<TimeWatch>,
    /// Whether to watch the clock (sockets: a file's time is read as written).
    watch: bool,
    /// The part being written's descriptor (the next part after a clock reset has the same).
    descriptor: Option<Descriptor>,
    /// Records taken from the ring so far.
    taken: u64,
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
            clock: None,
            watch: false,
            descriptor: None,
            taken: 0,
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
            // the next part starts here: open its file first
            let next = self.parts.queue.lock().unwrap().front().map(|p| p.at);
            if next == Some(self.taken) {
                let p = self.parts.queue.lock().unwrap().pop_front().expect("just seen");
                self.open(&p.descriptor)?;
                continue;
            }
            let mut take = self.consumer.slots() / self.rs * self.rs;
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
        match self.file.take() {
            Some(f) => f.sync_data(),
            None => Ok(()),
        }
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

/// Watches a socket source's time field for a device that reset its clock: a jump back of more than a second (a counter's
/// wrap is not one). A smaller step back is kept, held at the latest time as a file's is.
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
                .collect();
            let bytes = std::fs::read_dir(&dir)
                .map_or(0, |rd| rd.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum());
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
        let s = Session { dir, started, sources: Vec::new(), _held: Some(held) };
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
        let base = self.dir.join(format!("source-{}", self.sources.len() + 1));
        let source = Source::start(endpoint.clone(), descriptor, &base, opts)?;
        let name = descriptor.and_then(|d| d.name.clone());
        self.sources.push(SourceEntry { files: Vec::new(), endpoint: endpoint.to_string(), descriptor: name });
        self.update(self.sources.len() - 1, &source)?;
        Ok(source)
    }

    /// Starts recording `endpoint` into the session: one source, or one per packet type for a packet stream (a
    /// descriptor with `[packets]`, all from one connection; see [`Source::start_packets`]), as its next `source-N`s.
    pub fn add_sources(
        &mut self,
        endpoint: Endpoint,
        descriptor: Option<&Descriptor>,
        opts: &Options,
    ) -> io::Result<Vec<Source>> {
        let Some(d) = descriptor.filter(|d| d.packets.is_some()) else {
            return Ok(vec![self.add_source(endpoint, descriptor, opts)?]);
        };
        let first = self.sources.len();
        let dir = self.dir.clone();
        let sources =
            Source::start_packets(endpoint.clone(), d, &|k| dir.join(format!("source-{}", first + k + 1)), opts)?;
        for s in &sources {
            let name = s.part().map(str::to_owned).or_else(|| d.name.clone());
            self.sources.push(SourceEntry { files: Vec::new(), endpoint: endpoint.to_string(), descriptor: name });
            self.update(self.sources.len() - 1, s)?;
        }
        Ok(sources)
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
        let h = src.wait();
        let path = h.files[0].clone();
        sender.join().unwrap();
        assert_eq!((h.records_in, h.records_written, h.records_dropped), (100_000, 100_000, 0), "{h:?}");
        assert_eq!((h.sequence_missing, h.sequence_repeated, h.malformed_bytes, h.error.as_deref()), (0, 0, 0, None));
        assert!(h.ended && h.ring_high_water_bytes > 0 && h.ring_high_water_bytes <= h.ring_bytes);
        assert_eq!(body(&path), sent);
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(session.dir().join("session.json")).unwrap()).unwrap();
        assert_eq!(json["sources"][0]["files"][0], "source-1.tlm");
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
        assert_eq!(body(&path), sent);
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
        assert!(h.ended && !h.reconnecting && h.error.is_none() && h.files.len() == 1, "{h:?}");
        assert_eq!(body(&h.files[0]), records(0..3000));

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

    /// A device that resets its clock (owner, W4 Nov 22): when a socket's time goes back by more than a second the
    /// source starts its next part, so a live chart keeps drawing; a smaller step back stays in the part (held).
    #[test]
    fn a_clock_reset_starts_the_next_part() {
        let mut d = desc();
        d.sequence = None;
        d.fields[0].name = "t".into();
        d.time = TimeSpec::Field { field: "t".into(), unit: tlmbench_decode::descriptor::TimeUnit::Ms, t0_ns: 0 };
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
        assert_eq!(h.files.len(), 2, "{h:?}");
        let part = |p: &Path| {
            let bytes = std::fs::read(p).unwrap();
            let (start, _) = reference::read_header(&bytes).unwrap();
            bytes[start..].to_vec()
        };
        assert_eq!(part(&h.files[0]), first, "the step back of half a second stays in the first part");
        assert_eq!(part(&h.files[1]), second, "the reset starts the second");
        assert!(h.files[1].file_name().unwrap().to_str().unwrap().ends_with("-2.tlm"));
    }

    #[test]
    fn udp_counts_lost_and_repeated_frames() {
        let dir = tempfile::tempdir().unwrap();
        let probe = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = probe.local_addr().unwrap();
        drop(probe);
        let opts = Options { idle_end: Some(Duration::from_millis(300)), ..Options::default() };
        let src = Source::start(Endpoint::Udp(addr.to_string()), Some(&desc()), &dir.path().join("u"), &opts).unwrap();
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
        assert_eq!(body(&h.files[0]), sent);
    }

    #[test]
    fn a_missing_serial_port_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let ep: Endpoint = "serial:///dev/tlmbench-no-such-port".parse().unwrap();
        let h = Source::start(ep, Some(&desc()), &dir.path().join("s"), &Options::default()).unwrap().wait();
        assert!(
            h.ended && h.error.as_deref().is_some_and(|e| e.contains("couldn't open /dev/tlmbench-no-such-port")),
            "{h:?}"
        );
    }

    #[test]
    fn a_full_ring_drops_whole_records() {
        let (counters, parts) = (Counters::default(), Parts::default());
        let (producer, mut consumer) = rtrb::RingBuffer::<u8>::new(8 * 10);
        let mut ring = Ring { producer, rs: 8, cap: 80, pushed: 0, counters: &counters, parts: &parts };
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
