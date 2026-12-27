//! What the system can refuse a source that starts: a thread (here: every one, since none gets the stack it asks for).
//! The source says so, and leaves no recording that never was. Linux only (see `disk`).
#![cfg(target_os = "linux")]

#[path = "../../decode/tests/disk/mod.rs"]
mod disk;

use tlmbench_decode::descriptor::Descriptor;
use tlmbench_live::{Endpoint, Options, Session};

const FRAMES: &str = "schema = 1\nrecord_size = 4\ntime = { source = \"rate\", rate_hz = 1000.0 }\nfields = [{ name = \"n\", type = \"u32\", offset = 0 }]\n";
const PACKETS: &str = r#"
schema = 1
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

#[test]
fn a_source_the_system_gives_no_thread_is_refused_and_leaves_nothing() {
    let no_threads = |exe: &str| {
        let mut c = std::process::Command::new(exe);
        c.env("RUST_MIN_STACK", (1u64 << 46).to_string());
        c
    };
    if !disk::alone("a_source_the_system_gives_no_thread_is_refused_and_leaves_nothing", no_threads) {
        return;
    }
    assert!(std::thread::Builder::new().spawn(|| ()).is_err(), "no thread starts here");
    let dir = tempfile::tempdir().unwrap();
    let opts = Options { decoded_root: Some(dir.path().join("live")), ..Default::default() };
    let mut session = Session::create(&dir.path().join("recordings")).unwrap();
    let device = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let tcp = Endpoint::Tcp(device.local_addr().unwrap().to_string());
    let csv = dir.path().join("log.csv");
    std::fs::write(&csv, "time,x\n0,1\n").unwrap();
    for (what, at, d) in
        [("frames", tcp.clone(), Some(FRAMES)), ("packets", tcp, Some(PACKETS)), ("a file", Endpoint::File(csv), None)]
    {
        let d = d.map(|d| Descriptor::parse(d).unwrap());
        let e = session.add_sources(at, d.as_ref(), &opts).unwrap_err();
        assert_eq!(e.kind(), std::io::ErrorKind::WouldBlock, "{what}: {e}");
        let left: Vec<_> = std::fs::read_dir(session.dir())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with("source-"))
            .collect();
        assert_eq!(left, [""; 0], "{what}");
    }
    assert_eq!(session.sources(), 0);
    let scratch = std::fs::read_dir(dir.path().join("live")).unwrap().count();
    assert_eq!(scratch, 0, "nor a view's folder");
}
