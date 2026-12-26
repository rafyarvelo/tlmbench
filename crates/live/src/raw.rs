//! Raw capture (owner, Dec 1): a stream is recorded as it arrives, the bytes exactly as received, to the session's
//! `source-N.<ext>`. There is no `.tlm` beside it: the file reopens like any file of its kind. For a fixed-width or
//! packet stream the session keeps a copy of the descriptor naming the file (`.tlmbench/decoders/source-N.toml`), so it
//! does without the one it was connected with; a plugin's recording is named so the plugin claims it (its own file
//! pattern's extension). The live view decodes into a scratch `.tlm` in the cache, dropped with the view.
//!
//! Three threads share the work:
//!
//! - **ingest** reads the socket or port into a byte ring (never blocking: bytes that don't fit are dropped and
//!   counted, as for any source);
//! - **capture** drains the ring into the raw file and publishes how many bytes are on disk;
//! - **decode** follows that file as it grows, frames its packets by the descriptor's rules (the file reader's,
//!   `tlmbench_decode::packets::frame_stream`) and hands each packet type's records to its source's writer, which
//!   appends them to a `.tlm` in a scratch folder (the app cache's `live/`) that the live view follows. That copy is
//!   dropped with the view: the recording is the raw file. A plugin decodes the file the way it opens one: one that
//!   follows growth is asked for more each time the file grows, one that doesn't decodes the whole file again, at
//!   most once a second, and only the rows it hadn't given yet go on (see [`follow_plugin`]).
//!
//! The decoder reads a file, so it never drops anything: it waits for the writers instead.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tlmbench_decode::companion::{self, Companion, Lent, Needs};
use tlmbench_decode::descriptor::{DType, Descriptor, Field, TimeSpec, TimeUnit, name_matches};
use tlmbench_decode::plugin::{DecoderPlugin, DecoderSession, PluginInfo, PluginSchema};
use tlmbench_decode::plugin_settings::{self, PluginSettings};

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
    /// The recording: the bytes as received (its first part).
    pub file: PathBuf,
    /// Its parts and where each starts in the stream: fixed-width frames on TCP or serial get a part per connection,
    /// so a frame a dropped link cuts short stays (strictly raw) at the end of its file and the next file starts on a
    /// frame (owner, Dec 1).
    parts: std::sync::Mutex<Vec<(PathBuf, u64)>>,
    /// Where in the stream the next connection's bytes start, for the capture to start their part.
    cuts: std::sync::Mutex<std::collections::VecDeque<u64>>,
    /// The ring's size, and the most it has held.
    pub cap: usize,
    pub high: AtomicU64,
    /// Bytes received, and those that found the ring full (missing from the file).
    pub bytes_in: AtomicU64,
    pub dropped: AtomicU64,
    /// Bytes on disk, all parts: the decoder reads up to here.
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
/// gives `bin`), else `bin`. Every recording is raw (owner, Dec 1: "doing any translation is confusing").
pub fn default_extension(d: &Descriptor) -> String {
    let own = d.files.iter().find_map(|p| p.rsplit_once('.').and_then(|(_, e)| check_extension(e).ok()));
    own.unwrap_or_else(|| "bin".into())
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
/// `files` naming that file alone, so the recording reopens through it wherever the folder goes. A stream has no file
/// header: fixed-width frames are recorded back to back from the first byte. The companion file its plugins were given
/// goes beside the copy, as `<stem>.<name>`, and the copy names that one: the recording keeps the description it was
/// made with, whatever happens to the original.
pub fn write_decoder(session: &Path, d: &Descriptor, file: &str, companion: Option<&Companion>) -> io::Result<PathBuf> {
    let dir = session.join(".tlmbench").join("decoders");
    std::fs::create_dir_all(&dir)?;
    let mut d = d.clone();
    d.files = vec![file.to_owned()];
    if d.packets.is_none() {
        d.header_size = 0;
    }
    let stem = file.rsplit_once('.').map_or(file, |(s, _)| s);
    if let Some(c) = companion {
        let name = format!("{stem}.{}", c.name());
        std::fs::write(dir.join(&name), c.bytes())?;
        d.companion = Some(name);
    }
    let path = dir.join(format!("{stem}.toml"));
    std::fs::write(&path, d.to_toml())?;
    Ok(path)
}

/// Keeps the files a plugin was lent in `session`, beside the recording it decodes, where the plugin finds each again by
/// the name it asks for: the recording keeps the description it was made with. The one a descriptor names (`named`) goes
/// with the descriptor's copy instead ([`write_decoder`]), and a file only ever chosen in Settings stays chosen there. A
/// session that holds another one by a name is refused: two recordings would share it.
pub(crate) fn keep_files(session: &Path, needs: &Needs, lent: &Lent, named: bool) -> io::Result<()> {
    let bad = |m: String| io::Error::new(io::ErrorKind::InvalidInput, m);
    for need in needs.files.iter().filter(|n| !(named && n.id == companion::COMPANION)) {
        let Some(c) = lent.file(&need.id).filter(|c| name_matches(&need.name, c.name())) else { continue };
        match companion::in_folder(&need.name, session).map_err(bad)? {
            Some(there) if there.same_as(c) => {}
            Some(there) => {
                return Err(bad(format!(
                    "this session already holds another {}: connect in a new session to record with this one",
                    there.name()
                )));
            }
            None => std::fs::write(session.join(c.name()), c.bytes())?,
        }
    }
    Ok(())
}

/// Keeps the settings that a folder shared for `plugin` in the session's own `.tlmbench/`, as [`keep_files`] keeps its
/// files: the recording goes on reading as it was made. Yours stay yours, in Settings.
pub(crate) fn keep_settings(session: &Path, plugin: &str, lent: &Lent) -> io::Result<()> {
    if lent.shared().is_empty() {
        return Ok(());
    }
    let s = PluginSettings::new(plugin, lent.shared().clone());
    let path = session.join(".tlmbench").join(plugin_settings::DIR).join(s.file_name());
    match std::fs::read_to_string(&path) {
        Ok(there) if there == s.to_toml() => Ok(()),
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "this session was recorded with other settings for {plugin}: connect in a new session to record with these"
            ),
        )),
        Err(_) => {
            std::fs::create_dir_all(path.parent().expect("in a folder"))?;
            std::fs::write(&path, s.to_toml())
        }
    }
}

/// The extension a stream `plugin` decodes is recorded raw with, by default: its first `*.<ext>` file pattern's,
/// else `bin`.
pub fn plugin_extension(plugin: &PluginInfo) -> String {
    plugin
        .files
        .iter()
        .find_map(|p| p.strip_prefix("*.").and_then(|e| check_extension(e).ok()))
        .unwrap_or_else(|| "bin".into())
}

/// A raw file's extension for a stream `plugin` decodes, as typed ([`check_extension`]): when the plugin names files
/// by extension (`*.demo`), one of those, so the recording reopens through it. A plugin that names files otherwise
/// (or not at all) claims its files by their first bytes, so any extension will do.
pub fn check_plugin_extension(plugin: &PluginInfo, ext: &str) -> Result<String, String> {
    let e = check_extension(ext)?;
    let simple: Vec<&str> = plugin.files.iter().filter_map(|p| p.strip_prefix("*.")).collect();
    let name = format!("source-1.{e}");
    if simple.is_empty() || plugin.files.iter().any(|p| tlmbench_decode::descriptor::name_matches(p, &name)) {
        return Ok(e);
    }
    let list = simple.iter().map(|x| format!(".{x}")).collect::<Vec<_>>().join(" or ");
    Err(format!("{} reads {list} files: use {list}, so the recording reopens through it", plugin.name))
}

/// How a raw stream is decoded for the live view.
pub(crate) enum Decoding {
    /// Framed by a descriptor's `[packets]`, a ring per packet type.
    Packets(packets::Demux),
    /// By a decoder plugin, into one source, with the files and settings it asked for.
    Plugin(Arc<dyn DecoderPlugin>, Lent),
    /// Fixed-width frames of this many bytes, read back to back as the file holds them, into one source.
    Fixed(usize),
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
    decoding: Decoding,
    ends: Vec<End>,
    all: Vec<Arc<Counters>>,
    stop: Arc<AtomicBool>,
    opts: &Options,
    copy: Option<Descriptor>,
) -> io::Result<(Arc<Raw>, Vec<JoinHandle<()>>)> {
    let raw = Arc::new(Raw {
        file: raw_file.to_owned(),
        parts: std::sync::Mutex::new(vec![(raw_file.to_owned(), 0)]),
        cuts: Default::default(),
        cap,
        high: AtomicU64::new(0),
        bytes_in: AtomicU64::new(0),
        dropped: AtomicU64::new(0),
        written: AtomicU64::new(0),
        ingest_ended: AtomicBool::new(false),
        done: AtomicBool::new(false),
    });
    let (producer, mut consumer) = rtrb::RingBuffer::<u8>::new(cap);
    // fixed-width frames on a byte stream (TCP, serial) are kept aligned: pausing or a full ring lets whole frames go,
    // and each connection starts a part, so a frame a dropped link cuts short is kept at the end of its file (strictly
    // raw: the reader leaves a trailing partial frame out). A datagram goes in whole or not at all, back to back.
    let frame = match (&decoding, &endpoint) {
        (Decoding::Fixed(rs), Endpoint::Tcp(_) | Endpoint::Serial { .. }) => Some(*rs),
        _ => None,
    };
    let datagrams = matches!(endpoint, Endpoint::Udp(_));
    let fail_all = |all: &[Arc<Counters>], e: &dyn std::fmt::Display| all.iter().for_each(|c| c.fail(e));

    let ingest = {
        let (raw, all, stop, opts, endpoint) = (raw.clone(), all.clone(), stop.clone(), opts.clone(), endpoint.clone());
        thread::Builder::new().name(format!("ingest {endpoint}")).spawn(move || {
            let pend = std::cell::RefCell::new(Vec::<u8>::new());
            let producer = std::cell::RefCell::new(producer);
            // bytes into the ring so far: where the next connection starts
            let pushed = std::cell::Cell::new(0u64);
            let paused = || all.iter().all(|c| c.paused.load(Ordering::Relaxed));
            // puts `b` in the ring, whole frames (or a whole datagram, or all of `whole`) or as much as fits
            let put = |b: &[u8], whole: bool| {
                let mut producer = producer.borrow_mut();
                let room = producer.slots();
                let fit = match frame {
                    _ if whole || datagrams => {
                        if b.len() <= room {
                            b.len()
                        } else {
                            0
                        }
                    }
                    Some(rs) => b.len().min(room / rs * rs),
                    None => b.len().min(room),
                };
                if fit > 0 {
                    let mut chunk = producer.write_chunk(fit).expect("fits: checked against slots");
                    let (x, y) = chunk.as_mut_slices();
                    let k = x.len();
                    x.copy_from_slice(&b[..k]);
                    y.copy_from_slice(&b[k..fit]);
                    chunk.commit_all();
                }
                pushed.set(pushed.get() + fit as u64);
                raw.dropped.fetch_add((b.len() - fit) as u64, Ordering::Relaxed);
                raw.high.fetch_max((cap - producer.slots()) as u64, Ordering::Relaxed);
            };
            let mut feed = |b: &[u8]| {
                raw.bytes_in.fetch_add(b.len() as u64, Ordering::Relaxed);
                let joined;
                let b = match frame {
                    Some(rs) => {
                        let mut pend = pend.borrow_mut();
                        pend.extend_from_slice(b);
                        let whole = pend.len() / rs * rs;
                        joined = pend.drain(..whole).collect::<Vec<u8>>();
                        &joined[..]
                    }
                    None => b,
                };
                // a device's bytes are let go while every type is paused (a gap)
                if !b.is_empty() && !paused() {
                    put(b, false);
                }
            };
            // a connection ended: a frame it cut short is kept as it came, and the next connection starts a part
            let link_ended = || {
                if frame.is_none() {
                    return;
                }
                let cut = std::mem::take(&mut *pend.borrow_mut());
                if !cut.is_empty() && !paused() {
                    put(&cut, true);
                }
                raw.cuts.lock().unwrap().push_back(pushed.get());
            };
            let held: Vec<&Counters> = all.iter().map(|c| &**c).collect();
            let r = match &endpoint {
                Endpoint::Tcp(a) => linked(
                    |first| {
                        // with Reconnect one try: a tab opens on it, reconnecting, and the tries go on there
                        if first && !opts.reconnect {
                            connect_tcp(a, &stop, &opts, &held)
                        } else {
                            connect_tcp_until(a, &stop, None, || ())
                        }
                    },
                    |s| {
                        let r = pump(s, &stop, &mut feed);
                        link_ended();
                        r
                    },
                    &stop,
                    &opts,
                    &held,
                ),
                Endpoint::Serial { port, baud } => linked(
                    |_| open_serial(port, *baud),
                    |s| {
                        let r = pump(&mut **s, &stop, &mut feed);
                        link_ended();
                        r
                    },
                    &stop,
                    &opts,
                    &held,
                ),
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
                let (mut consumed, mut part_start) = (0u64, 0u64);
                loop {
                    let ended = raw.ingest_ended.load(Ordering::Acquire);
                    let mut n = consumer.slots();
                    if n == 0 {
                        if ended {
                            break;
                        }
                        thread::sleep(Duration::from_millis(1));
                        continue;
                    }
                    // the next connection's bytes start its part (one opened only once a byte of it has come)
                    let (reached, next) = {
                        let mut cuts = raw.cuts.lock().unwrap();
                        let mut reached = false;
                        while cuts.front().is_some_and(|c| *c <= consumed) {
                            cuts.pop_front();
                            reached = true;
                        }
                        (reached, cuts.front().copied())
                    };
                    // a connection that brought nothing leaves its part as it is
                    if reached && consumed > part_start {
                        file.sync_data()?;
                        file = next_part(&raw, consumed, copy.as_ref())?;
                        part_start = consumed;
                    }
                    if let Some(c) = next {
                        n = n.min((c - consumed) as usize);
                    }
                    let chunk = consumer.read_chunk(n).expect("available: checked against slots");
                    let (a, b) = chunk.as_slices();
                    file.write_all(a)?;
                    file.write_all(b)?;
                    chunk.commit_all();
                    consumed += n as u64;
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
            let r = match decoding {
                Decoding::Packets(mut demux) => follow(&raw, &mut |b| demux.feed(b, &mut rings), &mut || {}),
                Decoding::Plugin(p, lent) => {
                    follow_plugin(&raw, p.as_ref(), &lent, &mut rings[0], GROWTH_POLL, REDECODE_EVERY)
                }
                Decoding::Fixed(rs) => {
                    // whole frames go on; a frame cut at the end waits for the rest, and what never comes is malformed
                    let rest = std::cell::RefCell::new(Vec::with_capacity(rs));
                    let cut_off = std::cell::Cell::new(0u64);
                    let r = follow(
                        &raw,
                        &mut |b| {
                            let mut rest = rest.borrow_mut();
                            let ring = &mut rings[0];
                            ring.counters.bytes_in.fetch_add(b.len() as u64, Ordering::Relaxed);
                            let mut b = b;
                            if !rest.is_empty() {
                                let take = (rs - rest.len()).min(b.len());
                                rest.extend_from_slice(&b[..take]);
                                b = &b[take..];
                                if rest.len() < rs {
                                    return;
                                }
                                ring.push_always(&rest);
                                rest.clear();
                            }
                            let whole = b.len() / rs * rs;
                            ring.push_always(&b[..whole]);
                            rest.extend_from_slice(&b[whole..]);
                        },
                        // a part's trailing partial frame (a connection cut it short) is left out, as the reader does
                        &mut || {
                            let mut rest = rest.borrow_mut();
                            cut_off.set(cut_off.get() + rest.len() as u64);
                            rest.clear();
                        },
                    );
                    let left = cut_off.get() + rest.borrow().len() as u64;
                    rings[0].counters.malformed.fetch_add(left, Ordering::Relaxed);
                    r
                }
            };
            if let Err(e) = r {
                fail_all(&all, &e);
            }
            for c in &all {
                c.ended.store(true, Ordering::Release);
            }
        })?
    };
    Ok((raw, vec![ingest, capture, decode]))
}

/// Opens the recording's next part (`<stem>-2.<ext>`…), starting at `at` in the stream, with its descriptor copy.
fn next_part(raw: &Raw, at: u64, copy: Option<&Descriptor>) -> io::Result<File> {
    let mut parts = raw.parts.lock().unwrap();
    let first = &raw.file;
    let stem = first.file_stem().unwrap_or_default().to_string_lossy().into_owned();
    let ext = first.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let name = format!("{stem}-{}{ext}", parts.len() + 1);
    let path = first.with_file_name(&name);
    let file = File::options().write(true).create_new(true).open(&path)?;
    if let (Some(d), Some(dir)) = (copy, path.parent()) {
        write_decoder(dir, d, &name, None)?;
    }
    parts.push((path, at));
    Ok(file)
}

impl Raw {
    /// The recording's files, part by part.
    pub fn files(&self) -> Vec<PathBuf> {
        self.parts.lock().unwrap().iter().map(|p| p.0.clone()).collect()
    }
}

/// Reads the raw file as the capture writes it, part by part, handing each new piece to `feed` (and calling `boundary`
/// where a part ends and the next starts), until the capture is done and everything it wrote has been read.
fn follow(raw: &Raw, feed: &mut dyn FnMut(&[u8]), boundary: &mut dyn FnMut()) -> io::Result<()> {
    let mut f = File::open(&raw.file)?;
    let mut part = 0;
    let mut buf = vec![0u8; 1 << 20];
    let mut at = 0u64;
    loop {
        let done = raw.done.load(Ordering::Acquire);
        let written = raw.written.load(Ordering::Acquire);
        // the capture lists a part before writing past its start
        let next = raw.parts.lock().unwrap().get(part + 1).cloned();
        if let Some((path, start)) = &next
            && at == *start
        {
            f = File::open(path)?;
            part += 1;
            boundary();
            continue;
        }
        let ready = next.map_or(written, |(_, start)| start.min(written)) - at;
        if ready == 0 {
            if done && at == written {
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

/// How often a plugin that follows growth is asked again while the file grows.
const GROWTH_POLL: Duration = Duration::from_millis(20);
/// A plugin that doesn't follow growth decodes the whole file again at most this often.
const REDECODE_EVERY: Duration = Duration::from_secs(1);
/// A plugin that can't open the file yet (its start isn't all there) fails once this much has come and it still can't.
const OPEN_WITHIN: u64 = 1 << 20;
/// Rows asked of a plugin at a time.
const PLUGIN_ROWS: u32 = 65_536;

/// The `.tlm` layout of a plugin's rows: a time in ns (when timed), then its channels in its order.
pub(crate) fn plugin_layout(name: &str, schema: &PluginSchema) -> Descriptor {
    let plain = |name: &str, dtype: DType, offset: u64, unit: Option<String>| Field {
        name: name.into(),
        dtype,
        offset,
        unit,
        scale: 1.0,
        value_offset: 0.0,
        category: None,
        bits: None,
        plugin: None,
        size: 0,
        params: None,
    };
    let mut d = Descriptor {
        schema: tlmbench_decode::descriptor::SCHEMA,
        name: Some(name.into()),
        files: Vec::new(),
        endian: Default::default(),
        header_size: 0,
        record_size: 0,
        sequence: None,
        time: TimeSpec::Index,
        fields: Vec::new(),
        packets: None,
        packet_types: Vec::new(),
        events: Vec::new(),
        companion: None,
    };
    let mut at = 0;
    if schema.timed {
        let time = crate::time_field_name(schema.channels.iter().map(|c| c.name.as_str()));
        d.fields.push(plain(&time, DType::I64, 0, None));
        d.time = TimeSpec::Field { field: time, unit: TimeUnit::Ns, t0_ns: 0, channel: false };
        at = 8;
    }
    for c in &schema.channels {
        d.fields.push(plain(&c.name, c.dtype, at, c.unit.clone()));
        at += c.dtype.size();
    }
    d.record_size = at.max(1);
    d
}

/// A plugin's rows on their way to the live view: laid out as [`plugin_layout`], time held where it goes back.
struct Rows {
    sizes: Vec<usize>,
    timed: bool,
    last: Option<i64>,
    /// Rows handed on: a plugin that decodes the whole file again skips these.
    given: u64,
    out: Vec<u8>,
}

impl Rows {
    fn new(schema: &PluginSchema) -> Rows {
        let sizes = schema.channels.iter().map(|c| c.dtype.size() as usize).collect();
        Rows { sizes, timed: schema.timed, last: None, given: 0, out: Vec::new() }
    }

    /// Hands `chunk`'s rows from `from` on to `ring`; a chunk that doesn't match the schema is the plugin's error.
    fn give(
        &mut self,
        who: &str,
        c: &tlmbench_decode::plugin::Chunk,
        from: usize,
        ring: &mut Ring,
    ) -> Result<(), String> {
        if c.columns.len() != self.sizes.len()
            || c.columns.iter().zip(&self.sizes).any(|(col, s)| col.len() != c.rows * s)
            || (self.timed && c.time.len() != c.rows)
        {
            return Err(format!("{who}: a chunk doesn't match its schema"));
        }
        self.out.clear();
        for i in from..c.rows {
            if self.timed {
                let mut t = c.time[i];
                // time that goes back is held, as the file reopens
                match self.last {
                    Some(p) if t < p => {
                        t = p;
                        ring.counters.rows_back.fetch_add(1, Ordering::Relaxed);
                    }
                    _ => self.last = Some(t),
                }
                self.out.extend_from_slice(&t.to_le_bytes());
            }
            for (col, s) in c.columns.iter().zip(&self.sizes) {
                self.out.extend_from_slice(&col[i * s..(i + 1) * s]);
            }
        }
        ring.push_always(&self.out);
        self.given += (c.rows - from) as u64;
        Ok(())
    }
}

/// Decodes the raw file through `plugin` as the capture writes it, until the capture is done and the plugin has
/// given every row of the whole file. The view's layout starts with the plugin's schema, once it can open the file.
///
/// A plugin that follows growth keeps one session: when `next` has nothing more, it is told the file grew and asked
/// again (every `poll` while it grows). One that doesn't is opened again on the whole file, at most every `every`, and
/// the rows it gave before are skipped.
pub(crate) fn follow_plugin(
    raw: &Raw,
    plugin: &dyn DecoderPlugin,
    lent: &Lent,
    ring: &mut Ring,
    poll: Duration,
    every: Duration,
) -> io::Result<()> {
    let who = plugin.info().name.clone();
    let fail = |e: String| io::Error::other(format!("{who}: {e}"));
    let grows = plugin.follows_growth();
    let mut session: Option<Box<dyn DecoderSession>> = None;
    let mut rows: Option<Rows> = None;
    // bytes on disk when the plugin last read, and when it was last opened
    let mut seen = 0u64;
    let mut opened: Option<std::time::Instant> = None;
    loop {
        // `done` before `written`: once done, everything written is counted
        let done = raw.done.load(Ordering::Acquire);
        let written = raw.written.load(Ordering::Acquire);
        let fresh = written > seen;
        let wait = if grows { !fresh } else { !fresh || opened.is_some_and(|t| t.elapsed() < every) };
        if wait && !done {
            thread::sleep(poll.min(every));
            continue;
        }
        if written == 0 {
            // nothing ever came
            return Ok(());
        }
        let following = session.as_mut().filter(|_| grows);
        if let Some(s) = following {
            if fresh || done {
                s.grown();
            }
        } else {
            opened = Some(std::time::Instant::now());
            match plugin.open(&raw.file, lent) {
                Ok(s) => {
                    if rows.is_none() {
                        ring.part(plugin_layout(&who, s.schema()));
                        rows = Some(Rows::new(s.schema()));
                    }
                    session = Some(s);
                }
                // its start isn't all there yet: try again once more has come
                Err(_) if !done && written < OPEN_WITHIN => {
                    seen = written;
                    continue;
                }
                Err(e) => return Err(fail(e)),
            }
        }
        seen = written;
        let (s, r) = (session.as_mut().expect("opened"), rows.as_mut().expect("opened"));
        // a plugin opened again gives its rows from the start: those given before are skipped
        let mut skip = if grows { 0 } else { r.given };
        while let Some(c) = s.next(PLUGIN_ROWS).map_err(fail)? {
            if c.rows == 0 {
                break;
            }
            let from = skip.min(c.rows as u64) as usize;
            skip -= from as u64;
            r.give(&who, &c, from, ring).map_err(io::Error::other)?;
        }
        if !grows {
            session = None;
        }
        if done {
            return Ok(());
        }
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
        assert_eq!(default_extension(&beacon()), "bcn");
        let mut d = beacon();
        d.files = vec!["beacon_*".into(), "*.dat".into()];
        assert_eq!(default_extension(&d), "dat", "the first pattern with an extension");
        d.files.clear();
        assert_eq!(default_extension(&d), "bin");
        assert_eq!(default_extension(&crate::tests_support::desc()), "bin", "fixed-width frames are raw too");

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
        assert_eq!((opened[1].value_at(1, 3, &h), opened[1].time_at(3)), (21.0, 18_500_000)); // t is channel 0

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
        assert_eq!((live.value_at(1, 59, &h), live.time_at(59)), (59.0, 59_000_000)); // t is channel 0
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
        write_decoder(&dir, &d, "source-1.bcn", None).unwrap();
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

    // ---------- a stream a decoder plugin decodes ----------

    use std::sync::Mutex;
    use std::sync::atomic::AtomicUsize;

    use tlmbench_decode::plugin::{Chunk, PluginChannel, Tier, set_plugins};

    /// A decoder plugin for tests: `.tick` files of 12-byte records, a u64 time in µs and an f32 `v`, no header.
    #[derive(Debug)]
    struct Ticks {
        info: PluginInfo,
        grows: bool,
        opens: Arc<AtomicUsize>,
    }

    struct TickSession {
        path: PathBuf,
        len: u64,
        at: u64,
        schema: PluginSchema,
    }

    impl Ticks {
        fn new(grows: bool) -> Arc<Ticks> {
            let info = PluginInfo {
                name: "ticks".into(),
                version: "1".into(),
                tier: Tier::Native,
                description: None,
                files: vec!["*.tick".into()],
                path: PathBuf::new(),
            };
            Arc::new(Ticks { info, grows, opens: Arc::new(AtomicUsize::new(0)) })
        }
    }

    impl DecoderPlugin for Ticks {
        fn info(&self) -> &PluginInfo {
            &self.info
        }
        fn sniff(&self, _: &[u8], _: &str) -> bool {
            false
        }
        fn follows_growth(&self) -> bool {
            self.grows
        }
        fn open(&self, path: &Path, _lent: &Lent) -> Result<Box<dyn DecoderSession>, String> {
            let len = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
            if len < 12 {
                // refused while the start isn't there (the stream comes 7 bytes at a time): not counted as an open (CI, Dec 2)
                return Err("not a whole record yet".into());
            }
            self.opens.fetch_add(1, Ordering::Relaxed);
            let schema = PluginSchema {
                channels: vec![PluginChannel { name: "v".into(), unit: Some("m".into()), dtype: DType::F32 }],
                timed: true,
            };
            Ok(Box::new(TickSession { path: path.to_owned(), len, at: 0, schema }))
        }
    }

    impl DecoderSession for TickSession {
        fn schema(&self) -> &PluginSchema {
            &self.schema
        }
        fn next(&mut self, max_rows: u32) -> Result<Option<Chunk>, String> {
            let n = ((self.len - self.at) / 12).min(max_rows as u64);
            if n == 0 {
                return Ok(None);
            }
            let mut f = File::open(&self.path).map_err(|e| e.to_string())?;
            std::io::Seek::seek(&mut f, std::io::SeekFrom::Start(self.at)).map_err(|e| e.to_string())?;
            let mut b = vec![0u8; n as usize * 12];
            f.read_exact(&mut b).map_err(|e| e.to_string())?;
            self.at += n * 12;
            let (recs, _) = b.as_chunks::<12>();
            let time = recs.iter().map(|r| u64::from_le_bytes(r[..8].try_into().unwrap()) as i64 * 1000).collect();
            let v = recs.iter().flat_map(|r| r[8..].to_vec()).collect();
            Ok(Some(Chunk { rows: n as usize, time, columns: vec![v] }))
        }
        fn grown(&mut self) {
            self.len = std::fs::metadata(&self.path).map_or(self.len, |m| m.len());
        }
    }

    fn ticks(k: std::ops::Range<u32>) -> Vec<u8> {
        k.flat_map(|i| [(i as u64 * 500).to_le_bytes().to_vec(), (i as f32 * 0.5).to_le_bytes().to_vec()].concat())
            .collect()
    }

    /// A session's copy of a plugin's file is found by the name the plugin asks for, and there is one of each.
    #[test]
    fn a_session_keeps_a_decoder_plugins_files_and_never_two_of_a_name() {
        let t = tempfile::tempdir().unwrap();
        let (from, session) = (t.path().join("from"), t.path().join("session"));
        for d in [&from, &session] {
            std::fs::create_dir(d).unwrap();
        }
        let need = |id: &str, name: &str| companion::Need {
            id: id.into(),
            name: name.into(),
            label: id.into(),
            required: false,
        };
        let needs = Needs { files: vec![need("def", "*.def"), need("picked", "")], settings: Vec::new() };
        let lent = |text: &str| {
            std::fs::write(from.join("v3.def"), text).unwrap();
            let places = companion::Places::in_dirs(vec![from.clone()], t.path());
            companion::lend("p", &needs, &companion::UNCHOSEN, None, &places, None).unwrap()
        };
        keep_files(&session, &needs, &lent("one"), false).unwrap();
        keep_files(&session, &needs, &lent("one"), false).unwrap();
        assert_eq!(std::fs::read(session.join("v3.def")).unwrap(), b"one");
        let e = keep_files(&session, &needs, &lent("two"), false).unwrap_err().to_string();
        assert!(e.contains("already holds another v3.def"), "{e}");
        assert_eq!(std::fs::read(session.join("v3.def")).unwrap(), b"one", "the first recording's is as it was");
    }

    /// The settings a folder shared go with the recording: it reads the same from the session's own folder, and a
    /// session never holds two of a plugin's.
    #[test]
    fn a_session_keeps_the_settings_a_folder_shared() {
        let t = tempfile::tempdir().unwrap();
        let (tlm, session) = (t.path().join("runs/.tlmbench"), t.path().join("session"));
        std::fs::create_dir_all(tlm.join(plugin_settings::DIR)).unwrap();
        std::fs::create_dir(&session).unwrap();
        let field = |key: &str| companion::Field {
            key: key.into(),
            label: key.into(),
            help: None,
            kind: companion::FieldKind::Number,
            default: "1".into(),
            personal: false,
        };
        let needs = Needs { files: Vec::new(), settings: vec![field("gain"), field("rate")] };
        let lend = |tlm: &Path| {
            let places = companion::Places::in_dirs(Vec::new(), t.path()).sharing(vec![tlm.to_owned()]);
            companion::lend("My format", &needs, &companion::UNCHOSEN, None, &places, None).unwrap()
        };
        let share = |gain: u32| {
            let text = format!("schema = 1\nplugin = \"My format\"\nsettings = {{ gain = {gain} }}\n");
            std::fs::write(tlm.join("plugin-settings/x.toml"), text).unwrap();
        };
        keep_settings(&session, "My format", &lend(&t.path().join("none"))).unwrap();
        assert!(!session.join(".tlmbench").exists(), "nothing shared, nothing kept");
        share(4);
        let made = lend(&tlm);
        keep_settings(&session, "My format", &made).unwrap();
        keep_settings(&session, "My format", &made).unwrap();
        share(9);
        let again = lend(&session.join(".tlmbench"));
        assert_eq!((again.setting("gain"), again.key()), (Some("4"), made.key()));
        let e = keep_settings(&session, "My format", &lend(&tlm)).unwrap_err().to_string();
        assert!(e.contains("recorded with other settings for My format"), "{e}");
    }

    // the decoder plugin list is process-wide
    static PLUGINS: Mutex<()> = Mutex::new(());

    #[test]
    fn a_plugins_extension_is_its_own_unless_it_reads_its_files_by_their_bytes() {
        let t = Ticks::new(true);
        assert_eq!(plugin_extension(&t.info), "tick");
        assert_eq!(check_plugin_extension(&t.info, ".tick").unwrap(), "tick");
        let e = check_plugin_extension(&t.info, "bin").unwrap_err();
        assert!(e.contains("ticks reads .tick files"), "{e}");
        assert!(check_plugin_extension(&t.info, "tlm").is_err());
        // named otherwise or not at all: it claims its files by their bytes, so any extension will do
        let mut info = t.info.clone();
        info.files = vec!["log_*.dat".into()];
        assert_eq!(
            (plugin_extension(&info), check_plugin_extension(&info, "raw").unwrap()),
            ("bin".into(), "raw".into())
        );
        info.files.clear();
        assert_eq!(check_plugin_extension(&info, "raw").unwrap(), "raw");
    }

    /// Through a plugin that follows growth: the bytes as sent (split anyhow, a record cut across writes), the plugin
    /// opened once and asked again as the file grows, rows in the live view while the stream still runs, and the file
    /// reopening through the plugin with the samples the live view showed.
    #[test]
    fn a_plugin_stream_round_trips_and_is_decoded_as_it_grows() {
        let _g = PLUGINS.lock().unwrap_or_else(|e| e.into_inner());
        let plugin = Ticks::new(true);
        let sent = ticks(0..300);
        let cut = 100 * 12 + 5; // inside a record
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let (root, cache) = (tmp.path().join("Recordings"), tmp.path().join("cache"));
        let mut session = Session::create(&root).unwrap();
        let opts = Options { decoded_root: Some(cache.join("live")), ..Options::default() };
        let source = session.add_plugin_source(Endpoint::Tcp(addr.to_string()), plugin.clone(), &opts).unwrap();
        let file = session.dir().join("source-1.tick");
        assert!(file.is_file());
        assert!(source.decoded_files().is_empty(), "the layout comes with the plugin's schema");

        let (mut s, _) = listener.accept().unwrap();
        for part in sent[..cut].chunks(7) {
            s.write_all(part).unwrap();
        }
        until("the whole records so far", || source.records_written() == 100);
        let live = FixedWidth::open_reference(&source.decoded_files()[0]).unwrap();
        assert_eq!(live.info().samples, 100, "the cut record waits");
        s.write_all(&sent[cut..]).unwrap();
        drop(s);
        let keep = source.scratch();
        let h = source.wait();
        assert!(h.ended && h.error.is_none(), "{h:?}");
        assert_eq!((h.records_written, h.bytes_in, h.bytes_dropped), (300, sent.len() as u64, 0));
        assert_eq!(h.files, std::slice::from_ref(&file));
        assert_eq!(std::fs::read(&file).unwrap(), sent, "the bytes as received");
        assert_eq!(plugin.opens.load(Ordering::Relaxed), 1, "opened once, then followed");

        let mut names: Vec<String> =
            std::fs::read_dir(session.dir()).unwrap().flatten().map(|e| e.file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, [".held", "session.json", "source-1.tick"]);
        let json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(session.dir().join("session.json")).unwrap()).unwrap();
        assert_eq!(json["sources"][0]["plugin"], "ticks");
        assert_eq!(json["sources"][0]["files"], serde_json::json!(["source-1.tick"]));

        // reopened as any file of its kind: through the plugin, the same samples
        set_plugins(vec![plugin.clone() as Arc<dyn DecoderPlugin>]);
        let opened = tlmbench_decode::open(
            &file,
            &tlmbench_decode::OpenOptions { cache_dir: Some(cache.clone()), ..Default::default() },
        );
        set_plugins(Vec::new());
        let opened = opened.unwrap();
        assert_eq!(opened.info().format, "ticks (plugin)");
        let live = FixedWidth::open_reference(&h.decoded[0]).unwrap();
        same_samples(opened.as_ref(), &live);
        let held = Held::default();
        assert_eq!((live.value_at(0, 299, &held), live.time_at(299)), (149.5, 149_500_000));
        drop(keep);
    }

    /// A plugin that doesn't follow growth is opened again on the whole file, at most once a second, and only the rows
    /// it hadn't given go on: none twice, none missing.
    #[test]
    fn a_plugin_that_does_not_follow_growth_decodes_the_whole_file_again_at_most_once_a_second() {
        let plugin = Ticks::new(false);
        let sent = ticks(0..500);
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let mut session = Session::create(tmp.path()).unwrap();
        let opts = Options { decoded_root: Some(tmp.path().join("cache")), ..Options::default() };
        let started = Instant::now();
        let source = session.add_plugin_source(Endpoint::Tcp(addr.to_string()), plugin.clone(), &opts).unwrap();
        let (mut s, _) = listener.accept().unwrap();
        // five batches over two seconds, each ending inside a record
        for k in 0..5 {
            let end = if k == 4 { sent.len() } else { (k + 1) * 1200 + 7 };
            s.write_all(&sent[k * 1200 + if k == 0 { 0 } else { 7 }..end]).unwrap();
            if k == 1 {
                until("rows while the stream runs", || source.records_written() > 0);
            }
            thread::sleep(Duration::from_millis(500));
        }
        drop(s);
        let keep = source.scratch();
        let h = source.wait();
        let secs = started.elapsed().as_secs_f64();
        assert!(h.error.is_none(), "{h:?}");
        assert_eq!(h.records_written, 500);
        let opens = plugin.opens.load(Ordering::Relaxed);
        assert!((2..=secs.ceil() as usize + 1).contains(&opens), "{opens} opens in {secs:.1} s");
        let live = FixedWidth::open_reference(&h.decoded[0]).unwrap();
        let held = Held::default();
        for i in 0..500 {
            assert_eq!((live.time_at(i), live.value_at(0, i, &held)), (i as i64 * 500_000, i as f64 * 0.5), "row {i}");
        }
        drop(keep);
    }

    // ---------- the capture's edges: stale folders, files that can't be written, layouts, rows, and decoders that fail ----------

    use std::collections::VecDeque;

    use tlmbench_decode::plugin::PluginChannel as Chan;

    /// A recording's raw file as the capture would leave it: `parts` (path, where each starts) and what is on disk.
    fn raw_at(file: &Path, parts: Vec<(PathBuf, u64)>, written: u64, done: bool) -> Raw {
        Raw {
            file: file.to_owned(),
            parts: std::sync::Mutex::new(parts),
            cuts: Default::default(),
            cap: 0,
            high: AtomicU64::new(0),
            bytes_in: AtomicU64::new(0),
            dropped: AtomicU64::new(0),
            written: AtomicU64::new(written),
            ingest_ended: AtomicBool::new(true),
            done: AtomicBool::new(done),
        }
    }

    fn ring_with<'a>(c: &'a Counters, p: &'a Parts, rs: usize) -> (Ring<'a>, rtrb::Consumer<u8>) {
        let (producer, consumer) = rtrb::RingBuffer::<u8>::new(1 << 12);
        (Ring { producer, rs, cap: 1 << 12, pushed: 0, counters: c, parts: p, block: false }, consumer)
    }

    fn drain(c: &mut rtrb::Consumer<u8>) -> Vec<u8> {
        let n = c.slots();
        let chunk = c.read_chunk(n).unwrap();
        let (a, b) = chunk.as_slices();
        let v = [a, b].concat();
        chunk.commit_all();
        v
    }

    #[test]
    fn a_scratch_folder_left_by_an_earlier_process_is_replaced_and_one_that_cannot_be_is_an_error() {
        let tmp = tempfile::tempdir().unwrap();
        // every name this process might take next holds something left behind
        let stale = |k: u32| tmp.path().join(format!("raw-{}-{k}", std::process::id()));
        for k in 1..=300 {
            std::fs::create_dir_all(stale(k)).unwrap();
            std::fs::write(stale(k).join("left.tlm"), b"old").unwrap();
        }
        let scratch = Scratch::create(Some(tmp.path())).unwrap();
        assert!((1..=300).any(|k| stale(k) == scratch.dir()), "{:?}", scratch.dir());
        assert!(scratch.dir().join(".held").is_file());
        assert!(!scratch.dir().join("left.tlm").exists(), "what the earlier process left is gone");
        let dir = scratch.dir().to_owned();
        drop(scratch);
        assert!(!dir.exists(), "removed with the last holder");

        // a root that is not a folder can't hold one
        let file = tmp.path().join("file");
        std::fs::write(&file, b"x").unwrap();
        assert!(Scratch::create(Some(&file)).is_err());
        // and a name taken by something that can't be removed as a folder is the error too
        let taken = tempfile::tempdir().unwrap();
        for k in 1..=300 {
            std::fs::write(taken.path().join(format!("raw-{}-{k}", std::process::id())), b"x").unwrap();
        }
        assert!(Scratch::create(Some(taken.path())).is_err());
    }

    #[test]
    fn a_descriptor_copy_that_cannot_be_written_is_an_error() {
        let d = beacon();
        let tmp = tempfile::tempdir().unwrap();
        // `.tlmbench` is a file: no folder for the decoders
        std::fs::write(tmp.path().join(".tlmbench"), b"x").unwrap();
        assert!(write_decoder(tmp.path(), &d, "source-1.bcn", None).is_err());
        // the copy's own name is a folder
        let other = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(other.path().join(".tlmbench").join("decoders").join("source-1.toml")).unwrap();
        assert!(write_decoder(other.path(), &d, "source-1.bcn", None).is_err());
        // and written, it names that file alone, with a header only a file's stream has
        let ok = tempfile::tempdir().unwrap();
        let path = write_decoder(ok.path(), &crate::tests_support::desc(), "source-2.bin", None).unwrap();
        assert_eq!(path, ok.path().join(".tlmbench").join("decoders").join("source-2.toml"));
        let back = Descriptor::parse(&std::fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!((back.files, back.header_size), (vec!["source-2.bin".to_owned()], 0));
    }

    #[test]
    fn a_plugins_rows_are_laid_out_as_its_schema_says_timed_or_not() {
        let chans = || {
            vec![
                Chan { name: "time".into(), unit: None, dtype: DType::F32 },
                Chan { name: "n".into(), unit: Some("m".into()), dtype: DType::I16 },
            ]
        };
        let d = plugin_layout("p", &PluginSchema { channels: chans(), timed: true });
        let fields: Vec<_> = d.fields.iter().map(|f| (f.name.as_str(), f.offset, f.unit.as_deref())).collect();
        assert_eq!(fields, [("time_ns", 0, None), ("time", 8, None), ("n", 12, Some("m"))], "the time named apart");
        assert_eq!(d.record_size, 14);
        assert!(
            matches!(&d.time, TimeSpec::Field { field, unit: TimeUnit::Ns, .. } if field == "time_ns"),
            "{:?}",
            d.time
        );

        let d = plugin_layout("p", &PluginSchema { channels: chans(), timed: false });
        let fields: Vec<_> = d.fields.iter().map(|f| (f.name.as_str(), f.offset)).collect();
        assert_eq!((fields, d.record_size, d.time), (vec![("time", 0), ("n", 4)], 6, TimeSpec::Index));
        assert_eq!(plugin_layout("p", &PluginSchema { channels: Vec::new(), timed: false }).record_size, 1);
    }

    #[test]
    fn a_plugins_rows_hold_time_that_goes_back_and_a_chunk_that_does_not_fit_its_schema_is_refused() {
        let schema =
            |timed| PluginSchema { channels: vec![Chan { name: "v".into(), unit: None, dtype: DType::F32 }], timed };
        let f = |x: f32| x.to_le_bytes().to_vec();
        let (c, p) = (Counters::default(), Parts::default());
        let (mut ring, mut out) = ring_with(&c, &p, 12);
        let mut rows = Rows::new(&schema(true));
        let chunk = Chunk { rows: 3, time: vec![10, 5, 20], columns: vec![[f(1.0), f(2.0), f(3.0)].concat()] };
        rows.give("ticks", &chunk, 0, &mut ring).unwrap();
        let got = drain(&mut out);
        let times: Vec<i64> = got.chunks(12).map(|r| i64::from_le_bytes(r[..8].try_into().unwrap())).collect();
        let values: Vec<f32> = got.chunks(12).map(|r| f32::from_le_bytes(r[8..].try_into().unwrap())).collect();
        assert_eq!((times, values), (vec![10, 10, 20], vec![1.0, 2.0, 3.0]), "the 5 is held at 10");
        assert_eq!((c.rows_back.load(Ordering::Relaxed), rows.given), (1, 3));
        // from the third row on
        rows.give("ticks", &chunk, 2, &mut ring).unwrap();
        assert_eq!((drain(&mut out).len(), rows.given), (12, 4));

        let bad = |rows, time: Vec<i64>, columns: Vec<Vec<u8>>| {
            let mut r = Rows::new(&schema(true));
            r.give("ticks", &Chunk { rows, time, columns }, 0, &mut ring_with(&c, &p, 12).0)
        };
        let why = "ticks: a chunk doesn't match its schema";
        assert_eq!(bad(1, vec![0], vec![]).unwrap_err(), why, "a column too few");
        assert_eq!(bad(1, vec![0], vec![vec![0; 3]]).unwrap_err(), why, "a column of the wrong size");
        assert_eq!(bad(1, vec![], vec![f(1.0)]).unwrap_err(), why, "a time too few");

        // not timed: the values alone, and a time vector is not asked for
        let (mut ring, mut out) = ring_with(&c, &p, 4);
        let mut rows = Rows::new(&schema(false));
        rows.give(
            "ticks",
            &Chunk { rows: 2, time: Vec::new(), columns: vec![[f(7.0), f(8.0)].concat()] },
            0,
            &mut ring,
        )
        .unwrap();
        assert_eq!(drain(&mut out), [f(7.0), f(8.0)].concat());
    }

    #[test]
    fn follow_reads_each_part_and_says_where_it_cannot() {
        let tmp = tempfile::tempdir().unwrap();
        let (a, b) = (tmp.path().join("s.bin"), tmp.path().join("s-2.bin"));
        std::fs::write(&a, b"12345").unwrap();
        std::fs::write(&b, b"678").unwrap();
        // two parts: what each holds, with the boundary between them
        let raw = raw_at(&a, vec![(a.clone(), 0), (b.clone(), 5)], 8, true);
        let log = std::cell::RefCell::new(Vec::<String>::new());
        follow(&raw, &mut |x| log.borrow_mut().push(String::from_utf8_lossy(x).into_owned()), &mut || {
            log.borrow_mut().push("|".into())
        })
        .unwrap();
        assert_eq!(*log.borrow(), ["12345", "|", "678"]);

        let not_found = |e: io::Error| e.kind() == io::ErrorKind::NotFound;
        // the first file gone
        let raw = raw_at(&tmp.path().join("gone.bin"), vec![(tmp.path().join("gone.bin"), 0)], 3, true);
        assert!(not_found(follow(&raw, &mut |_| {}, &mut || {}).unwrap_err()));
        // a part that was listed but is not there
        let raw = raw_at(&a, vec![(a.clone(), 0), (tmp.path().join("gone-2.bin"), 5)], 8, true);
        assert!(not_found(follow(&raw, &mut |_| {}, &mut || {}).unwrap_err()));
        // a file shorter than the capture says it wrote
        let raw = raw_at(&b, vec![(b.clone(), 0)], 50, true);
        assert_eq!(follow(&raw, &mut |_| {}, &mut || {}).unwrap_err().kind(), io::ErrorKind::UnexpectedEof);
    }

    /// A decode that fails (here: the raw file is not where the capture says) is every type's error, and they all end.
    #[test]
    fn a_decoder_that_cannot_read_the_raw_file_fails_every_type_and_ends_them() {
        let tmp = tempfile::tempdir().unwrap();
        let held = File::create(tmp.path().join("held.bin")).unwrap();
        let (counters, parts) = (Arc::new(Counters::default()), Arc::new(Parts::default()));
        let (producer, _consumer) = rtrb::RingBuffer::<u8>::new(1 << 12);
        let ends = vec![(producer, 1 << 12, counters.clone(), parts, 8usize)];
        let (raw, handles) = start(
            Endpoint::File(tmp.path().join("nothing.dat")),
            &tmp.path().join("gone.bin"),
            held,
            1 << 12,
            Decoding::Fixed(8),
            ends,
            vec![counters.clone()],
            Arc::new(AtomicBool::new(false)),
            &Options::default(),
            None,
        )
        .unwrap();
        handles.into_iter().for_each(|h| h.join().unwrap());
        assert!(counters.ended.load(Ordering::Acquire));
        assert!(counters.error.lock().unwrap().is_some());
        assert_eq!((raw.bytes_in.load(Ordering::Relaxed), raw.files()), (0, vec![tmp.path().join("gone.bin")]));
    }

    /// A plugin with a script: it refuses to open until it has been asked `opens_after` times, then gives what is in
    /// `script`, one answer for each `next`.
    type Script = Arc<Mutex<VecDeque<Result<Option<Chunk>, String>>>>;

    #[derive(Debug)]
    struct Scripted {
        info: PluginInfo,
        attempts: AtomicUsize,
        opens_after: usize,
        script: Script,
    }

    struct ScriptedSession {
        schema: PluginSchema,
        script: Script,
    }

    impl Scripted {
        fn new(opens_after: usize, script: Vec<Result<Option<Chunk>, String>>) -> Arc<Scripted> {
            let info = PluginInfo {
                name: "scripted".into(),
                version: "1".into(),
                tier: Tier::Native,
                description: None,
                files: Vec::new(),
                path: PathBuf::new(),
            };
            Arc::new(Scripted {
                info,
                attempts: AtomicUsize::new(0),
                opens_after,
                script: Arc::new(Mutex::new(script.into())),
            })
        }
    }

    impl DecoderPlugin for Scripted {
        fn info(&self) -> &PluginInfo {
            &self.info
        }
        fn sniff(&self, _: &[u8], _: &str) -> bool {
            false
        }
        fn follows_growth(&self) -> bool {
            true
        }
        fn open(&self, _: &Path, _: &Lent) -> Result<Box<dyn DecoderSession>, String> {
            if self.attempts.fetch_add(1, Ordering::SeqCst) < self.opens_after {
                return Err("the start isn't here yet".into());
            }
            let schema =
                PluginSchema { channels: vec![Chan { name: "v".into(), unit: None, dtype: DType::F32 }], timed: true };
            Ok(Box::new(ScriptedSession { schema, script: self.script.clone() }))
        }
    }

    impl DecoderSession for ScriptedSession {
        fn schema(&self) -> &PluginSchema {
            &self.schema
        }
        fn next(&mut self, _: u32) -> Result<Option<Chunk>, String> {
            self.script.lock().unwrap().pop_front().unwrap_or(Ok(None))
        }
        fn grown(&mut self) {}
    }

    fn one_row(t: i64) -> Chunk {
        Chunk { rows: 1, time: vec![t], columns: vec![1.0f32.to_le_bytes().to_vec()] }
    }

    #[test]
    fn a_plugin_that_fails_to_open_or_to_decode_ends_the_stream_with_its_own_words() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("s.bin");
        std::fs::write(&file, [0u8; 24]).unwrap();
        let (c, p) = (Counters::default(), Parts::default());
        let run = |raw: &Raw, plugin: &Scripted| {
            let (mut ring, mut out) = ring_with(&c, &p, 12);
            let r = follow_plugin(
                raw,
                plugin,
                &Lent::default(),
                &mut ring,
                Duration::from_millis(1),
                Duration::from_secs(1),
            );
            (r, drain(&mut out))
        };

        // nothing ever came
        let (r, out) = run(&raw_at(&file, vec![(file.clone(), 0)], 0, true), &Scripted::new(0, vec![]));
        assert!(r.is_ok() && out.is_empty());
        // it can't open the file even with everything there
        let (r, _) = run(&raw_at(&file, vec![(file.clone(), 0)], 24, true), &Scripted::new(100, vec![]));
        assert_eq!(r.unwrap_err().to_string(), "scripted: the start isn't here yet");
        // it fails on the rows
        let boom = Scripted::new(0, vec![Err("boom".into())]);
        let (r, _) = run(&raw_at(&file, vec![(file.clone(), 0)], 24, true), &boom);
        assert_eq!(r.unwrap_err().to_string(), "scripted: boom");
        // an empty chunk ends the asking for now; the row after it is not asked for
        let empty = Scripted::new(0, vec![Ok(Some(Chunk::default())), Ok(Some(one_row(1)))]);
        let (r, out) = run(&raw_at(&file, vec![(file.clone(), 0)], 24, true), &empty);
        assert!(r.is_ok() && out.is_empty());
        assert_eq!(empty.script.lock().unwrap().len(), 1);
        // a chunk that doesn't fit its schema
        let bad = Scripted::new(0, vec![Ok(Some(Chunk { rows: 1, time: vec![], columns: vec![vec![0; 4]] }))]);
        let (r, _) = run(&raw_at(&file, vec![(file.clone(), 0)], 24, true), &bad);
        assert_eq!(r.unwrap_err().to_string(), "scripted: a chunk doesn't match its schema");
    }

    /// A plugin that can't open the file while its start is missing is tried again as more comes, not failed.
    #[test]
    fn a_plugin_whose_start_has_not_all_come_is_tried_again_when_more_has() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("s.bin");
        std::fs::write(&file, [0u8; 5]).unwrap();
        let raw = Arc::new(raw_at(&file, vec![(file.clone(), 0)], 5, false));
        let plugin = Scripted::new(1, vec![Ok(Some(one_row(7)))]);
        let (r2, p2) = (raw.clone(), plugin.clone());
        let worker = thread::spawn(move || {
            let (c, p) = (Counters::default(), Parts::default());
            let (mut ring, mut out) = ring_with(&c, &p, 12);
            let r =
                follow_plugin(&r2, &*p2, &Lent::default(), &mut ring, Duration::from_millis(1), Duration::from_secs(1));
            (r, drain(&mut out))
        });
        until("the first try", || plugin.attempts.load(Ordering::SeqCst) >= 1);
        raw.written.store(24, Ordering::Release);
        raw.done.store(true, Ordering::Release);
        let (r, out) = worker.join().unwrap();
        assert!(r.is_ok(), "{r:?}");
        assert_eq!((plugin.attempts.load(Ordering::SeqCst), out.len()), (2, 12));
        assert_eq!(i64::from_le_bytes(out[..8].try_into().unwrap()), 7);
    }

    /// A datagram that doesn't fit the ring whole is dropped whole and counted, never cut: what fits after it is kept.
    #[test]
    fn a_datagram_too_big_for_the_ring_is_dropped_whole_and_the_next_one_is_kept() {
        let d = beacon();
        let tmp = tempfile::tempdir().unwrap();
        let mut session = Session::create(tmp.path()).unwrap();
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = crate::tests_support::free_addr().to_string();
        let small = stream(&d, 1..2);
        assert!(small.len() < 100, "{}", small.len());
        let opts = Options {
            ring_bytes: Some(128),
            idle_end: Some(Duration::from_millis(500)),
            decoded_root: Some(tmp.path().join("cache")),
            ..Options::default()
        };
        let sources = session.add_sources(Endpoint::Udp(addr.clone()), Some(&d), &opts).unwrap();
        let big = vec![0xAAu8; 300];
        // the source binds on its own thread: send until the big datagram has been seen
        let t = Instant::now();
        while sources[0].health().bytes_dropped == 0 {
            assert!(t.elapsed() < Duration::from_secs(10), "{:?}", sources[0].health());
            sock.send_to(&big, &addr).unwrap();
            thread::sleep(Duration::from_millis(10));
        }
        let t = Instant::now();
        while sources[0].records_written() == 0 {
            assert!(t.elapsed() < Duration::from_secs(10), "{:?}", sources[0].health());
            sock.send_to(&small, &addr).unwrap();
            thread::sleep(Duration::from_millis(10));
        }
        let health: Vec<_> = sources.into_iter().map(|s| s.wait()).collect();
        let h = &health[0];
        assert!(h.error.is_none(), "{h:?}");
        assert!(h.bytes_dropped >= 300, "the big datagram was counted dropped: {}", h.bytes_dropped);
        let kept = std::fs::read(&h.files[0]).unwrap();
        assert!(!kept.is_empty() && kept.len() % small.len() == 0, "{} bytes", kept.len());
        assert!(kept.chunks(small.len()).all(|c| c == &small[..]), "only the small packets are in the file");
        assert_eq!(h.bytes_in, h.bytes_dropped + kept.len() as u64);
    }

    /// A second part that can't be started (its file exists, or its descriptor copy can't be written) is the source's
    /// error, and the first part's bytes stay as they came.
    #[test]
    fn a_part_that_cannot_be_started_after_a_reconnect_is_the_sources_error() {
        use crate::tests_support::desc;
        for how in ["the file exists", "the copy's name is a folder"] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let tmp = tempfile::tempdir().unwrap();
            let mut session = Session::create(tmp.path()).unwrap();
            let dir = session.dir().to_owned();
            if how == "the file exists" {
                std::fs::write(dir.join("source-1-2.bin"), b"taken").unwrap();
            } else {
                std::fs::create_dir_all(dir.join(".tlmbench").join("decoders").join("source-1-2.toml")).unwrap();
            }
            let (first, second) = (vec![1u8; 80], vec![2u8; 80]);
            let (f2, s2) = (first.clone(), second.clone());
            let sender = thread::spawn(move || {
                for bytes in [f2, s2] {
                    let (mut s, _) = listener.accept().unwrap();
                    s.write_all(&bytes).unwrap();
                }
            });
            let opts = Options { reconnect: true, ..Options::default() };
            let src = session.add_source(Endpoint::Tcp(addr.to_string()), Some(&desc()), &opts).unwrap();
            until(how, || src.health().error.is_some());
            sender.join().unwrap();
            let h = src.stop();
            assert!(h.error.is_some(), "{how}: {h:?}");
            assert_eq!(std::fs::read(dir.join("source-1.bin")).unwrap(), first, "{how}");
        }
    }

    /// A fixed-width frame that arrives in pieces (datagrams cut across frames) is put together by the decoder: no
    /// frame is lost or counted malformed.
    #[test]
    fn a_frame_that_arrives_in_pieces_is_put_together_by_the_decoder() {
        use crate::tests_support::desc;
        let tmp = tempfile::tempdir().unwrap();
        let mut session = Session::create(tmp.path()).unwrap();
        let sock = std::net::UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = crate::tests_support::free_addr().to_string();
        let src = session.add_source(Endpoint::Udp(addr.clone()), Some(&desc()), &Options::default()).unwrap();
        // whole frames (8 bytes) until the source is listening
        let t = Instant::now();
        while src.records_written() == 0 {
            assert!(t.elapsed() < Duration::from_secs(10), "{:?}", src.health());
            sock.send_to(&[0u8; 8], &addr).unwrap();
            thread::sleep(Duration::from_millis(10));
        }
        // the decoder has read everything so far once the frames written equal the whole frames received
        until("the whole frames decoded", || {
            let h = src.health();
            h.records_written * 8 == h.bytes_in
        });
        let before = src.records_written();
        let seen = || src.counters.bytes_in.load(Ordering::Relaxed);
        let base = seen();
        for (k, piece) in [3usize, 2, 3].into_iter().enumerate() {
            sock.send_to(&vec![0u8; piece], &addr).unwrap();
            let want = base + [3, 5, 8][k];
            until("the decoder to read the piece", || seen() == want);
        }
        until("the frame", || src.records_written() == before + 1);
        let h = src.stop();
        assert_eq!((h.records_written, h.malformed_bytes, h.error.as_deref()), (before + 1, 0, None), "{h:?}");
    }
}
