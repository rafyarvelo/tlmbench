//! HDF5 files (and MAT v7.3, which is HDF5) are read by the HDF5 C library, so a program that opens other people's files
//! reads them in a second process of itself: a file that crashes the library, or makes it run without end, fails that
//! file and nothing else. The reader is this same program started with [`FLAG`], so there is no other program to ship,
//! find or keep at the same version.
//!
//! - A program that can be its own reader calls [`start`] first thing in `main` (the app and the command line do). One
//!   that doesn't (the Python package, a test) reads in its own process.
//! - The reader takes the file and the cache folder to fill on its command line, and a [`Request`] as one line of JSON
//!   on its standard input. It gives up what it doesn't need ([`crate::confine`]), reads the file, writes the columns
//!   into that folder and answers with a [`Reply`] as JSON on its standard output. It stops when its standard input
//!   closes, so it never outlives the program that started it.
//! - Nothing the reader says is taken on trust: [`check`] holds its answer against the files it wrote before the cache
//!   entry is kept.

use std::ffi::OsString;
use std::fs;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::arrays::Array;
use crate::cache::{self, MANIFEST_VERSION, Manifest, Outside, Source};
use crate::confine;
use crate::descriptor::DType;
use crate::error::{Error, Result, format_err};
use crate::hdf::{self, Heads};
use crate::profile::ImportProfile;

/// The first argument that makes this program the reader.
const FLAG: &str = "__read-hdf5";

/// The most an answer may be: a file's array names are in it, never its values.
const MAX_REPLY: u64 = 256 << 20;

/// The program to start as the reader: this one, once [`start`] has run.
static PROGRAM: OnceLock<PathBuf> = OnceLock::new();

/// Call first thing in `main`. In a process started as the reader this reads the file and exits; in any other it notes
/// that HDF5 files are to be read by a second process of this program from now on.
pub fn start() {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|a| a == FLAG) {
        std::process::exit(serve(args.collect()));
    }
    if let Some(p) = this_program() {
        let _ = PROGRAM.set(p);
    }
}

/// This program's own file. On Linux by its process, which is the running program even after an update replaced the
/// file; elsewhere by its path (an update in between is caught by [`Request::version`]).
fn this_program() -> Option<PathBuf> {
    let own = Path::new("/proc/self/exe");
    if cfg!(target_os = "linux") && own.exists() {
        return Some(own.to_owned());
    }
    std::env::current_exe().ok()
}

/// What the reader is asked for, besides the file and the folder.
#[derive(Debug, Serialize, Deserialize)]
struct Request {
    version: String,
    mat: bool,
    profile: Option<ImportProfile>,
}

#[derive(Debug, Serialize, Deserialize)]
enum Reply {
    /// The columns are in the folder, and this says what they are.
    Built(Box<Manifest>),
    /// The arrays (name, unit, length) with the first values of each as bits (JSON has no NaN).
    Heads(Vec<(String, Option<String>, usize)>, Vec<Vec<u64>>),
    /// The file, or the cache, couldn't be read or written.
    Io(PathBuf, Option<i32>, String),
    /// The file isn't one that can be read, and why.
    Format(PathBuf, String),
}

impl Reply {
    fn error(e: Error, path: &Path) -> Self {
        match e {
            Error::Io { path, source } => Self::Io(as_text(path), source.raw_os_error(), source.to_string()),
            Error::Format { path, msg } => Self::Format(as_text(path), msg),
            e => Self::Format(as_text(path.to_owned()), e.to_string()),
        }
    }
}

/// A path as JSON can hold it: what isn't Unicode in it is replaced.
fn as_text(p: PathBuf) -> PathBuf {
    if p.to_str().is_some() { p } else { p.to_string_lossy().into_owned().into() }
}

// ---- the side that asks ----

/// Decodes `source` into `tmp`: by the reader when this program has one, else here.
pub(crate) fn build(source: &Source, tmp: &Path, mat: bool, profile: Option<&ImportProfile>) -> Result<Manifest> {
    let Some(program) = PROGRAM.get() else { return hdf::build_hdf5(source, tmp, mat, profile) };
    let m = match ask(program, &source.path, Some(tmp), mat, profile)? {
        Reply::Built(m) => *m,
        r => return Err(refused(&source.path, mat, r)),
    };
    check(&m, source, tmp, profile)
        .map_err(|why| format_err(&source.path, format!("{}: the reader's answer doesn't hold ({why})", kind(mat))))?;
    Ok(m)
}

/// The arrays of the file at `path` and the first values of each: by the reader when this program has one, else here.
pub(crate) fn heads(path: &Path, mat: bool) -> Result<Heads> {
    let Some(program) = PROGRAM.get() else { return hdf::read_heads(path, mat) };
    match ask(program, path, None, mat, None)? {
        Reply::Heads(list, first) if list.len() == first.len() => Ok((
            list.into_iter().map(|(name, unit, len)| Array { name, unit, len }).collect(),
            first.into_iter().map(|v| v.into_iter().map(f64::from_bits).collect()).collect(),
        )),
        r => Err(refused(path, mat, r)),
    }
}

fn kind(mat: bool) -> &'static str {
    if mat { "MAT" } else { "HDF5" }
}

/// The error a reply stands for (an answer to another question is one too).
fn refused(path: &Path, mat: bool, r: Reply) -> Error {
    match r {
        Reply::Io(at, code, msg) => {
            Error::Io { path: at, source: code.map_or_else(|| io::Error::other(msg), io::Error::from_raw_os_error) }
        }
        Reply::Format(at, msg) => format_err(at, msg),
        Reply::Built(_) | Reply::Heads(..) => {
            format_err(path, format!("{}: the reader answered something else", kind(mat)))
        }
    }
}

/// Starts the reader for one file and waits for its answer.
fn ask(program: &Path, path: &Path, dir: Option<&Path>, mat: bool, profile: Option<&ImportProfile>) -> Result<Reply> {
    let fail = |why: String| format_err(path, format!("{}: {why}", kind(mat)));
    let mut cmd = Command::new(program);
    cmd.arg(FLAG).arg(path).args(dir);
    cmd.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
    // the library would load filter plugins (native code) from a system folder when a file names one
    cmd.env("HDF5_PLUGIN_PRELOAD", "::");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn().map_err(|e| fail(format!("couldn't start the reader: {e}")))?;
    let request = Request { version: env!("CARGO_PKG_VERSION").into(), mat, profile: profile.cloned() };
    let mut line = serde_json::to_vec(&request).expect("requests serialize");
    line.push(b'\n');
    // kept open until the answer is in: the reader stops when it closes. A reader that is already gone is told by its
    // exit below, not by this write
    let mut stdin = child.stdin.take().expect("piped");
    let _ = stdin.write_all(&line);
    let mut out = Vec::new();
    let read = child.stdout.take().expect("piped").take(MAX_REPLY).read_to_end(&mut out);
    drop(stdin);
    let status = child.wait().map_err(|e| fail(format!("lost the reader: {e}")))?;
    if !status.success() {
        return Err(fail(ended(status)));
    }
    read.map_err(|e| fail(format!("lost the reader: {e}")))?;
    serde_json::from_slice(&out).map_err(|e| fail(format!("the reader's answer can't be read: {e}")))
}

/// Why the reader ended without an answer, as the person who opened the file needs it.
fn ended(status: ExitStatus) -> String {
    match status.code() {
        Some(confine::TOO_LONG) => {
            "gave up reading it, since it took far longer than a file of its size should. It is probably damaged.".into()
        }
        Some(OTHER_VERSION) => "TelemetryBench was updated while it was running. Start it again to open this file.".into(),
        _ => "the HDF5 library stopped while reading it. The file is damaged, or needs more memory than this computer has."
            .into(),
    }
}

/// Holds a manifest against the files in `tmp`, since a file could have made the reader say anything: the columns are
/// the ones a decode writes, each as long as the rows say, and the times are in order.
fn check(
    m: &Manifest,
    source: &Source,
    tmp: &Path,
    profile: Option<&ImportProfile>,
) -> std::result::Result<(), String> {
    if m.version != MANIFEST_VERSION || m.source_size != source.len {
        return Err("it is for another file".into());
    }
    let size = m.rows.checked_mul(8).ok_or("too many rows")? as u64;
    if !m.outside.as_ref().is_some_and(Outside::is_whole) {
        return Err("the files it read".into());
    }
    // plain files only: a link would have the app read something else
    let whole = |name: &str| fs::symlink_metadata(tmp.join(name)).is_ok_and(|f| f.is_file() && f.len() == size);
    for (k, c) in m.channels.iter().enumerate() {
        if c.file != format!("c{k}.f64") || c.dtype != DType::F64 || !c.labels.is_empty() || !whole(&c.file) {
            return Err(format!("channel {}", k + 1));
        }
    }
    let files = fs::read_dir(tmp).map_err(|e| e.to_string())?.count();
    if files != m.channels.len() + usize::from(m.time.is_some()) {
        return Err("files it doesn't name".into());
    }
    if m.rate.is_some_and(|r| m.time.is_some() || profile.and_then(ImportProfile::rate_hz) != Some(r.hz)) {
        return Err("another rate".into());
    }
    if m.time.is_some() {
        if !whole("t.i64") {
            return Err("the time".into());
        }
        let map = crate::bytes::map(&tmp.join("t.i64")).map_err(|e| e.to_string())?;
        let t: &[i64] = bytemuck::cast_slice(&map);
        if !t.is_sorted() || (m.t_first, m.t_last) != (t.first().copied(), t.last().copied()) {
            return Err("times out of order".into());
        }
    }
    Ok(())
}

// ---- the reader ----

/// The exit code of a reader asked by another version of the program.
const OTHER_VERSION: i32 = 72;

/// Reads the file named by `args` (the file, and the folder to fill when it is to be decoded) and answers. Returns the
/// exit code: anything but 0 means there is no answer.
fn serve(args: Vec<OsString>) -> i32 {
    let mut args = args.into_iter().map(PathBuf::from);
    let (Some(path), dir) = (args.next(), args.next()) else { return 2 };
    let mut line = String::new();
    let mut stdin = BufReader::new(io::stdin());
    if stdin.read_line(&mut line).is_err() {
        return 2;
    }
    let version = |line: &str| -> Option<String> {
        serde_json::from_str::<serde_json::Value>(line).ok()?.get("version")?.as_str().map(str::to_owned)
    };
    if version(&line).is_some_and(|v| v != env!("CARGO_PKG_VERSION")) {
        return OTHER_VERSION;
    }
    let Ok(req) = serde_json::from_str::<Request>(&line) else { return 2 };

    cache::keep_here();
    #[cfg(all(debug_assertions, target_os = "macos"))]
    ask_for_an_app("open an app first");
    confine::enter(&path, dir.as_deref());
    // from here on nothing is started or opened, no address reached, and only the file's folder and `dir` are in reach
    std::thread::spawn(move || {
        let _ = io::copy(&mut stdin, &mut io::sink());
        std::process::exit(2);
    });
    confine::no_more_processes();
    #[cfg(debug_assertions)]
    fault();
    #[cfg(all(debug_assertions, target_os = "macos"))]
    ask_for_an_app("open an app");

    let reply = match &dir {
        Some(dir) => Source::open(&path)
            .and_then(|s| hdf::build_hdf5(&s, dir, req.mat, req.profile.as_ref()))
            .map(|m| Reply::Built(Box::new(m))),
        None => hdf::read_heads(&path, req.mat).map(|(list, first)| {
            Reply::Heads(
                list.into_iter().map(|a| (a.name, a.unit, a.len)).collect(),
                first.into_iter().map(|v| v.into_iter().map(f64::to_bits).collect()).collect(),
            )
        }),
    }
    .unwrap_or_else(|e| Reply::error(e, &path));
    let mut out = io::stdout().lock();
    let sent = serde_json::to_writer(&mut out, &reply).map_err(io::Error::from).and_then(|()| out.flush());
    if sent.is_ok() { 0 } else { 2 }
}

/// A debug build's reader fails on request, so the tests can show what each failure does to the program that asked
/// (`cli/tests/hdf5_reader.rs`); a release build has none of this.
#[cfg(debug_assertions)]
fn fault() {
    fn deep(n: u64) -> u64 {
        std::hint::black_box([n; 512])[0] + if n == u64::MAX { 0 } else { deep(n + 1) }
    }
    match std::env::var("TLMBENCH_READER_FAULT").as_deref() {
        // SAFETY: none: the bad write is what is asked for.
        Ok("segfault") => unsafe { std::ptr::without_provenance_mut::<u8>(8).write_volatile(1) },
        Ok("abort") => std::process::abort(),
        Ok("overflow") => drop(std::hint::black_box(deep(0))),
        Ok("panic") => panic!("asked to"),
        Ok("spin") => loop {
            std::hint::spin_loop();
        },
        Ok("silent") => std::process::exit(0),
        Ok("garbage") => {
            println!("{{\"Built\":");
            std::process::exit(0)
        }
        Ok("escape") => {
            let open = Reply::Format("reader".into(), format!("can still: {}", within_reach().join(", ")));
            println!("{}", serde_json::to_string(&open).unwrap());
            std::process::exit(0)
        }
        _ => {}
    }
}

/// Asks the system to open the app `TLMBENCH_READER_APP` when the fault asked for is `when` ("open an app first": before
/// the reader gives anything up, which shows that the asking works), and answers with what the system said.
#[cfg(all(debug_assertions, target_os = "macos"))]
fn ask_for_an_app(when: &str) {
    if std::env::var("TLMBENCH_READER_FAULT").is_ok_and(|f| f == when) {
        let app = PathBuf::from(std::env::var_os("TLMBENCH_READER_APP").expect("an app to open"));
        let said = Reply::Format("reader".into(), format!("the system said {}", confine::open_app(&app)));
        println!("{}", serde_json::to_string(&said).unwrap());
        std::process::exit(0)
    }
}

/// What a reader taken over by a file could still do, tried one by one: `TLMBENCH_READER_OUTSIDE` names a folder that is
/// neither the file's nor the cache entry, with a file `there` in it.
#[cfg(debug_assertions)]
fn within_reach() -> Vec<&'static str> {
    let outside = PathBuf::from(std::env::var_os("TLMBENCH_READER_OUTSIDE").expect("a folder to try"));
    let args: Vec<PathBuf> = std::env::args_os().skip(2).map(PathBuf::from).collect();
    let denied = |e: io::Error| e.kind() == io::ErrorKind::PermissionDenied;
    let tcp = std::net::TcpStream::connect(("127.0.0.1", 9)).err().is_some_and(denied);
    let udp = std::net::UdpSocket::bind(("127.0.0.1", 0)).err().is_some_and(denied);
    let tries = [
        ("connect", !tcp),
        ("open a port", !udp),
        (
            "start a program",
            Command::new(if cfg!(windows) { "cmd" } else { "/bin/sh" }).arg("-c").arg("").spawn().is_ok(),
        ),
        ("have more processes", confine::more_processes()),
        ("reach another process", confine::touches_another()),
        ("read outside", fs::read(outside.join("there")).is_ok()),
        ("write outside", fs::write(outside.join("new"), b"x").is_ok()),
        ("write beside the file", fs::write(args[0].with_extension("new"), b"x").is_ok()),
        ("read the file", fs::read(&args[0]).is_ok()),
        ("write the entry", args.get(1).is_some_and(|d| fs::write(d.join("probe"), b"x").is_ok())),
    ];
    tries.into_iter().filter(|t| t.1).map(|t| t.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cache::{ManifestChannel, ManifestRate};
    use crate::error::io_err;
    use crate::profile::RateChoice;

    /// A decode's folder with two channels and a time, its manifest, and the source it came from.
    fn decoded(dir: &Path) -> (Source, PathBuf, Manifest) {
        let src = dir.join("a.h5");
        fs::write(&src, b"not read here").unwrap();
        let tmp = dir.join("entry");
        fs::create_dir(&tmp).unwrap();
        let put = |name: &str, v: &[u8]| fs::write(tmp.join(name), v).unwrap();
        put("t.i64", bytemuck::cast_slice(&[1i64, 2, 3]));
        put("c0.f64", bytemuck::cast_slice(&[1.0f64, 2.0, 3.0]));
        put("c1.f64", bytemuck::cast_slice(&[4.0f64, 5.0, 6.0]));
        let ch = |k: usize| ManifestChannel {
            name: format!("ch{k}"),
            unit: None,
            category: None,
            file: format!("c{k}.f64"),
            dtype: DType::F64,
            labels: Vec::new(),
        };
        let m = Manifest {
            version: MANIFEST_VERSION,
            source_size: 13,
            rows: 3,
            skipped_rows: 0,
            time: Some("time".into()),
            channels: vec![ch(0), ch(1)],
            skipped_columns: Vec::new(),
            t_first: Some(1),
            t_last: Some(3),
            rate: None,
            backwards: Default::default(),
            notes: Vec::new(),
            outside: Some(Outside::of(&src)),
            mark: None,
        };
        (Source::open(&src).unwrap(), tmp, m)
    }

    /// What a hostile file could make the reader answer is refused before the entry is kept: a column file outside the
    /// entry, a link, a file shorter than its rows, times that go back, files nobody named, another file's size.
    #[test]
    fn an_answer_that_doesnt_match_the_files_is_refused() {
        type Spoil = fn(&mut Manifest, &Path);
        let cases: &[(&str, Spoil)] = &[
            ("outside the entry", |m, _| m.channels[0].file = "../../secret".into()),
            ("another column's file", |m, _| m.channels[1].file = "c0.f64".into()),
            ("another type", |m, _| m.channels[0].dtype = DType::F32),
            ("labels", |m, _| m.channels[0].labels.push("on".into())),
            ("more rows than values", |m, _| m.rows = 4),
            ("rows past any file", |m, _| m.rows = usize::MAX),
            ("a file missing", |_, d| fs::remove_file(d.join("c1.f64")).unwrap()),
            ("a time file by another name", |_, d| fs::rename(d.join("t.i64"), d.join("t.i32")).unwrap()),
            ("a file nobody names", |_, d| fs::write(d.join("extra"), b"x").unwrap()),
            ("another file's size", |m, _| m.source_size = 1),
            ("another version's", |m, _| m.version = 1),
            ("no word of other files", |m, _| m.outside = None),
            ("another file by half its path", |m, _| {
                let half = r#"{"folder":"/d","files":{"raw.h5":[1,2]}}"#;
                m.outside = Some(serde_json::from_str(half).unwrap());
            }),
            ("a first time that isn't", |m, _| m.t_first = Some(0)),
            ("times out of order", |m, d| {
                fs::write(d.join("t.i64"), bytemuck::cast_slice(&[1i64, 9, 3])).unwrap();
                m.t_last = Some(3);
            }),
            ("a rate nobody asked for", |m, d| {
                fs::remove_file(d.join("t.i64")).unwrap();
                (m.time, m.rate) = (None, Some(ManifestRate { t0: 0, hz: 5.0 }));
            }),
        ];
        for (what, spoil) in cases {
            let dir = tempfile::tempdir().unwrap();
            let (source, tmp, mut m) = decoded(dir.path());
            check(&m, &source, &tmp, None).unwrap_or_else(|e| panic!("the answer itself: {e}"));
            spoil(&mut m, &tmp);
            assert!(check(&m, &source, &tmp, None).is_err(), "{what} was taken");
        }
        #[cfg(unix)]
        {
            let dir = tempfile::tempdir().unwrap();
            let (source, tmp, m) = decoded(dir.path());
            fs::rename(tmp.join("c1.f64"), dir.path().join("elsewhere")).unwrap();
            std::os::unix::fs::symlink(dir.path().join("elsewhere"), tmp.join("c1.f64")).unwrap();
            assert!(check(&m, &source, &tmp, None).is_err(), "a link was taken");
        }
    }

    /// The rate is the profile's own, so an answer with it holds.
    #[test]
    fn an_answer_with_the_profiles_rate_holds() {
        let dir = tempfile::tempdir().unwrap();
        let (source, tmp, mut m) = decoded(dir.path());
        fs::remove_file(tmp.join("t.i64")).unwrap();
        (m.time, m.rate) = (None, Some(ManifestRate { t0: 0, hz: 50.0 }));
        let p = ImportProfile { rate: RateChoice::Assume { hz: 50.0 }, ..Default::default() };
        check(&m, &source, &tmp, Some(&p)).unwrap();
    }

    /// How a reader ended says what the person can do about it.
    #[cfg(unix)]
    #[test]
    fn a_readers_end_is_told_in_words() {
        use std::os::unix::process::ExitStatusExt;
        let said = |code: i32| ended(ExitStatus::from_raw(code << 8));
        assert!(said(confine::TOO_LONG).contains("took far longer"));
        assert!(said(OTHER_VERSION).contains("was updated while it was running. Start it again"));
        // stopped by a fault, and by the system (out of memory) with a signal
        for s in [said(70), ended(ExitStatus::from_raw(9))] {
            assert!(s.contains("the HDF5 library stopped"), "{s}");
        }
    }

    /// The reader's errors arrive as the errors they were, so what looks at an error's kind still can.
    #[test]
    fn an_error_crosses_as_itself() {
        let p = Path::new("/d/a.h5");
        let there = |e: Error| {
            let json = serde_json::to_vec(&Reply::error(e, p)).unwrap();
            refused(p, false, serde_json::from_slice(&json).unwrap())
        };
        let e = there(io_err("/d/x")(io::Error::from_raw_os_error(2)));
        assert!(matches!(&e, Error::Io { source, .. } if source.kind() == io::ErrorKind::NotFound), "{e}");
        assert!(there(io_err("/d/x")(io::Error::other("odd"))).to_string().ends_with("/d/x: odd"));
        assert_eq!(there(format_err(p, "HDF5: no")).to_string(), "/d/a.h5: HDF5: no");
        assert_eq!(there(Error::Descriptor("d".into())).to_string(), "/d/a.h5: descriptor: d");
        let odd = refused(p, true, Reply::Heads(Vec::new(), Vec::new())).to_string();
        assert!(odd.contains("MAT: the reader answered something else"), "{odd}");
    }
}
