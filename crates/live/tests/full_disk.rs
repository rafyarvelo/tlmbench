//! A disk that fills up while a source is recorded: what was received until then is on disk as it came, the source says
//! why it stopped, and the session still lists and records again once there is room. Linux only (see `disk`).
#![cfg(target_os = "linux")]

#[path = "../../decode/tests/disk/mod.rs"]
mod disk;

use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use disk::{FULL, own_process, room_of, with_room};
use tlmbench_decode::descriptor::Descriptor;
use tlmbench_live::{Endpoint, Options, Session, Source, list_sessions};

/// A counter and a value, 1,000 a second.
const FRAMES: &str = "schema = 1\nrecord_size = 8\ntime = { source = \"rate\", rate_hz = 1000.0 }\nsequence = \"n\"\nfields = [\n  { name = \"n\", type = \"u32\", offset = 0 },\n  { name = \"v\", type = \"f32\", offset = 4 },\n]\n";

const PACKETS: &str = r#"
schema = 1
name = "plain"
[packets]
sync = "EB90"
header_size = 6
length = { offset = 2, type = "u16" }
id = { offset = 4, type = "u8" }

[[packet_types]]
id = 1
name = "imu"
record_size = 9
time = { source = "field", field = "t", unit = "us" }
fields = [{ name = "t", type = "u64", offset = 6 }, { name = "count", type = "u8", offset = 14 }]
"#;

fn frames(n: std::ops::Range<u32>) -> Vec<u8> {
    n.flat_map(|i| [i.to_le_bytes(), (i as f32).to_le_bytes()].concat()).collect()
}

/// A device: the endpoint, and each connection made to it.
fn device() -> (Endpoint, mpsc::Receiver<TcpStream>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let at = Endpoint::Tcp(l.local_addr().unwrap().to_string());
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || l.incoming().flatten().take_while(|_| true).try_for_each(|s| tx.send(s)));
    (at, rx)
}

fn until(what: &str, mut f: impl FnMut() -> bool) {
    let t = Instant::now();
    while !f() {
        assert!(t.elapsed() < Duration::from_secs(20), "timed out waiting for {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

fn why(s: &Source) -> Option<String> {
    s.health().error
}

fn size(p: &Path) -> u64 {
    p.metadata().map_or(0, |m| m.len())
}

#[test]
fn a_stream_keeps_what_came_before_the_disk_was_full_and_says_why_it_stopped() {
    if !own_process("a_stream_keeps_what_came_before_the_disk_was_full_and_says_why_it_stopped") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let opts = Options { decoded_root: Some(dir.path().join("live")), ..Default::default() };
    let d = Descriptor::parse(FRAMES).unwrap();
    let recordings = dir.path().join("recordings");
    let mut session = Session::create(&recordings).unwrap();
    let (at, connections) = device();
    let source = session.add_source(at.clone(), Some(&d), &opts).unwrap();
    let mut s = connections.recv().unwrap();
    s.write_all(&frames(0..1000)).unwrap();
    until("the first frames", || source.records_written() == 1000);
    let file = source.files()[0].clone();
    assert_eq!(size(&file), 8000);

    room_of(std::process::id(), Some(9001));
    s.write_all(&frames(1000..2000)).unwrap();
    until("the source to stop", || source.health().ended);
    let e = why(&source).unwrap();
    assert!(e.contains(FULL), "{e}");
    // what fitted is there as it came, to the byte, and a view of it reads the whole frames
    let kept = std::fs::read(&file).unwrap();
    assert!(kept.len() >= 8000 && kept.len() <= 9001, "{}", kept.len());
    assert_eq!(kept, frames(0..2000)[..kept.len()]);
    assert!(source.records_written() >= 1000 && source.records_written() <= 1125, "{}", source.records_written());
    // no byte left: the session's list of files can't be written, and the one that is there stays
    assert!(with_room(0, || session.update(0, &source)).unwrap_err().to_string().contains(FULL));
    let listed = list_sessions(&recordings);
    assert_eq!((listed.len(), listed[0].files.len()), (1, 1), "{listed:?}");
    drop(source.stop());

    // there is room again: the same session records its next source
    room_of(std::process::id(), None);
    let next = session.add_source(at, Some(&d), &opts).unwrap();
    let mut s = connections.recv().unwrap();
    s.write_all(&frames(0..2000)).unwrap();
    drop(s);
    let h = next.wait();
    assert_eq!((h.error, h.records_written), (None, 2000));
    assert_eq!(std::fs::read(&h.files[0]).unwrap(), frames(0..2000));
    assert_eq!(list_sessions(&recordings)[0].files.len(), 2);
}

#[test]
fn a_view_that_no_longer_fits_the_disk_leaves_the_recording_whole() {
    if !own_process("a_view_that_no_longer_fits_the_disk_leaves_the_recording_whole") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let opts = Options { decoded_root: Some(dir.path().join("live")), ..Default::default() };
    let mut session = Session::create(&dir.path().join("recordings")).unwrap();
    let (at, connections) = device();
    let source = session.add_source(at, Some(&Descriptor::parse(FRAMES).unwrap()), &opts).unwrap();
    // the recording's file fits to the byte; the view's, with its header before the same frames, doesn't
    let sent = frames(0..4000);
    room_of(std::process::id(), Some(sent.len() as u64));
    let mut s = connections.recv().unwrap();
    for part in sent.chunks(1000) {
        s.write_all(part).unwrap();
    }
    drop(s);
    let h = source.wait();
    room_of(std::process::id(), None);
    assert!(h.error.as_ref().is_some_and(|e| e.contains(FULL)), "{h:?}");
    assert!(h.records_written < 4000, "{h:?}");
    assert_eq!(std::fs::read(&h.files[0]).unwrap(), sent);
}

#[test]
fn a_followed_file_and_a_replay_say_so_too() {
    if !own_process("a_followed_file_and_a_replay_say_so_too") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let opts = Options {
        decoded_root: Some(dir.path().join("live")),
        idle_end: Some(Duration::from_millis(300)),
        ..Default::default()
    };
    let text = "time,x\n".to_owned() + &(0..2000).map(|i| format!("{},{i}\n", i as f64 / 1e4)).collect::<String>();
    let csv = dir.path().join("log.csv");
    std::fs::write(&csv, &text).unwrap();
    let mut session = Session::create(&dir.path().join("recordings")).unwrap();
    room_of(std::process::id(), Some(6000));
    let h = session.add_source(Endpoint::File(csv.clone()), None, &opts).unwrap().wait();
    assert!(h.error.as_ref().is_some_and(|e| e.contains(FULL)), "{h:?}");
    assert_eq!(std::fs::read_to_string(&h.files[0]).unwrap(), text[..6000]);
    // a replay's records: the recording it plays is as it was
    let replay = format!("replay://{}?speed=1000", csv.display()).parse().unwrap();
    let h = session.add_source(replay, None, &opts).unwrap().wait();
    assert!(h.error.as_ref().is_some_and(|e| e.contains(FULL)), "{h:?}");
    room_of(std::process::id(), None);
    assert_eq!(std::fs::read_to_string(&csv).unwrap(), text);
}

#[test]
fn nothing_starts_on_a_full_disk_and_a_reconnect_there_keeps_the_part_before() {
    if !own_process("nothing_starts_on_a_full_disk_and_a_reconnect_there_keeps_the_part_before") {
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let opts = Options { decoded_root: Some(dir.path().join("live")), reconnect: true, ..Default::default() };
    let recordings = dir.path().join("recordings");
    let e = with_room(0, || Session::create(&recordings)).unwrap_err();
    assert!(e.to_string().contains(FULL), "{e}");
    assert!(list_sessions(&recordings).is_empty(), "a session that couldn't start isn't listed");

    let mut session = Session::create(&recordings).unwrap();
    let (at, connections) = device();
    let packets = Descriptor::parse(PACKETS).unwrap();
    let fixed = Descriptor::parse(FRAMES).unwrap();
    for d in [&packets, &fixed] {
        let e = with_room(0, || session.add_sources(at.clone(), Some(d), &opts)).unwrap_err();
        assert!(e.to_string().contains(FULL), "{e}");
    }
    let left: Vec<_> = std::fs::read_dir(session.dir())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("source-"))
        .collect();
    assert_eq!(left, [""; 0], "no recording that never was");

    // a device whose link drops: its next part can't be started, and the first is whole
    while connections.try_recv().is_ok() {}
    let source = session.add_source(at, Some(&fixed), &opts).unwrap();
    let mut s = connections.recv().unwrap();
    s.write_all(&frames(0..1000)).unwrap();
    until("the first part", || source.records_written() == 1000);
    room_of(std::process::id(), Some(0));
    drop(s);
    let mut s = connections.recv().unwrap();
    s.write_all(&frames(1000..1100)).unwrap();
    until("the source to stop", || source.health().ended);
    let h = source.stop();
    room_of(std::process::id(), None);
    assert!(h.error.as_ref().is_some_and(|e| e.contains(FULL)), "{h:?}");
    assert_eq!(std::fs::read(&h.files[0]).unwrap(), frames(0..1000));
}
