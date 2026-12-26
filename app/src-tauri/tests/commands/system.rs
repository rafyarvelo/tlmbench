//! What the app asks of the system: to open a document or an address, and to show a file in the file manager. Stand-ins
//! answer here (a script in `xdg-open`'s place, a session bus of the test's own with a file manager on it), so no window
//! opens and no program of the machine starts. Linux only: macOS and Windows are asked in ways a test can't stand in for.

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::daemon::{Daemon, flight};

/// Where the app finds what its package brings, beside its program's folder. Tauri names the app `test` when it runs
/// without a window, as here.
const PACKAGE: &str = "lib/test";

/// Puts a stand-in for `xdg-open` in `dir`, which writes what it was asked to open to `asked`.
fn opener(dir: &Path, asked: &Path) -> PathBuf {
    std::fs::create_dir_all(dir).unwrap();
    let script = dir.join("xdg-open");
    std::fs::write(&script, format!("#!/bin/sh\nprintf '%s\\n' \"$1\" >> '{}'\n", asked.display())).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    dir.to_owned()
}

/// What was asked for so far, once there are `n` (the opener runs on its own).
fn asked(file: &Path, n: usize) -> Vec<String> {
    let started = Instant::now();
    loop {
        let all: Vec<String> = std::fs::read_to_string(file).unwrap_or_default().lines().map(str::to_owned).collect();
        if all.len() >= n || started.elapsed() > Duration::from_secs(20) {
            return all;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// A session bus with only what the app asks of one: a file manager, or (`file_manager` false) a desktop that opens a
/// folder and nothing that shows a file in it. Keeps each request with the addresses in it.
struct Bus {
    path: PathBuf,
    calls: Arc<Mutex<Vec<String>>>,
}

impl Bus {
    fn at(path: PathBuf, file_manager: bool) -> Bus {
        let calls: Arc<Mutex<Vec<String>>> = Arc::default();
        let listener = UnixListener::bind(&path).unwrap();
        let kept = calls.clone();
        std::thread::spawn(move || {
            for s in listener.incoming().flatten() {
                let kept = kept.clone();
                std::thread::spawn(move || talk(s, file_manager, &kept));
            }
        });
        Bus { path, calls }
    }

    fn address(&self) -> String {
        format!("unix:path={}", self.path.display())
    }

    fn taken(&self) -> Vec<String> {
        std::mem::take(&mut self.calls.lock().unwrap())
    }
}

/// One connection, in the D-Bus wire format: the greeting in lines of text, then messages of a header (its length, a
/// serial, the fields) and a body. Every method is answered, by its name.
fn talk(mut s: UnixStream, file_manager: bool, kept: &Mutex<Vec<String>>) -> Option<()> {
    let mut one = [0u8];
    s.read_exact(&mut one).ok()?;
    let mut line = String::new();
    while line != "BEGIN\r\n" {
        line.clear();
        while !line.ends_with("\r\n") {
            s.read_exact(&mut one).ok()?;
            line.push(char::from(one[0]));
        }
        let answer = match line.split_whitespace().next() {
            Some("AUTH") => "OK 0123456789abcdef0123456789abcdef\r\n",
            Some("NEGOTIATE_UNIX_FD") => "ERROR\r\n",
            _ => "",
        };
        s.write_all(answer.as_bytes()).ok()?;
    }
    loop {
        let mut head = [0u8; 16];
        s.read_exact(&mut head).ok()?;
        assert_eq!(head[0], b'l', "the machines the tests run on are little-endian");
        let word = |k: usize| u32::from_le_bytes(head[k..k + 4].try_into().unwrap());
        let (body, serial, fields) = (word(4) as usize, word(8), word(12) as usize);
        let mut rest = vec![0u8; fields.next_multiple_of(8) + body];
        s.read_exact(&mut rest).ok()?;
        let says = |name: &str| String::from_utf8_lossy(&rest[..fields]).contains(name);
        let (refused, text) = if says("Hello") {
            (false, Some(":1.1"))
        } else if says("ShowItems") || says("OpenDirectory") {
            let what = if says("ShowItems") { "show" } else { "open" };
            let args = String::from_utf8_lossy(&rest[fields.next_multiple_of(8)..]).into_owned();
            let url = args.split(['\0', '\u{1}']).find(|a| a.contains("file://")).unwrap_or_default();
            let url = &url[url.find("file://").unwrap_or(0)..];
            kept.lock().unwrap().push(format!("{what} {url}"));
            (what == "show" && !file_manager, None)
        } else {
            (!says("Match"), None)
        };
        // a reply (2) or an error (3), to the message with this serial (field 5), an error with its name (field 4) and a
        // text's type (field 8)
        let mut f = vec![5, 1, b'u', 0];
        f.extend(serial.to_le_bytes());
        if refused {
            let name = b"org.freedesktop.DBus.Error.ServiceUnknown";
            f.extend([4, 1, b's', 0]);
            f.extend((name.len() as u32).to_le_bytes());
            f.extend(name);
            f.push(0);
        }
        if text.is_some() {
            f.extend([8, 1, b'g', 0, 1, b's', 0]);
        }
        let body = text.map_or_else(Vec::new, |t| [&(t.len() as u32).to_le_bytes(), t.as_bytes(), &[0]].concat());
        let mut m = vec![b'l', if refused { 3 } else { 2 }, 1, 1];
        for w in [body.len() as u32, serial + 1, f.len() as u32] {
            m.extend(w.to_le_bytes());
        }
        m.extend(&f);
        m.resize(m.len().next_multiple_of(8), 0);
        m.extend(body);
        s.write_all(&m).ok()?;
    }
}

#[test]
fn documents_and_the_manual_open_with_the_systems_own_app() {
    let mut file = PathBuf::new();
    let mut d = Daemon::installed(|bin, c| {
        let root = bin.parent().unwrap();
        file = root.join("asked");
        // the manual and the notices where a package puts them
        let lib = root.join(PACKAGE);
        std::fs::create_dir_all(lib.join("manual")).unwrap();
        std::fs::write(lib.join("manual/TelemetryBench-manual.pdf"), "%PDF").unwrap();
        std::fs::write(lib.join("THIRD_PARTY_LICENSES.md"), "# Licences").unwrap();
        c.env("PATH", opener(&root.join("path"), &file));
    });
    let root = file.parent().unwrap().to_owned();
    let csv = d.write("a run.csv", flight());
    d.ok("open_with_system", json!({ "path": csv }));
    assert_eq!(asked(&file, 1), [csv]);
    d.ok("manual_open", json!({ "online": false }));
    d.ok("manual_open", json!({ "online": true }));
    d.ok("notices_open", json!({}));
    let mut all = asked(&file, 4);
    all[1..].sort();
    let lib = root.join(PACKAGE);
    let manual = lib.join("manual/TelemetryBench-manual.pdf").display().to_string();
    let mut want = [
        manual,
        "https://rafyarvelo.github.io/tlmbench/manual/".to_owned(),
        lib.join("THIRD_PARTY_LICENSES.md").display().to_string(),
    ];
    want.sort();
    assert_eq!(all[1..], want);
    // a file that has gone isn't asked for
    assert!(d.refused("open_with_system", json!({ "path": root.join("gone.csv") })).contains("No such file"));
    assert_eq!(asked(&file, 4).len(), 4);
}

#[test]
fn a_file_or_a_folder_is_shown_in_the_file_manager() {
    let dir = tempfile::tempdir().unwrap();
    let bus = Bus::at(dir.path().join("bus"), true);
    let mut d = Daemon::with(|_, c| {
        c.env("DBUS_SESSION_BUS_ADDRESS", bus.address());
    });
    let csv = d.write("run.csv", flight());
    d.ok("reveal_path", json!({ "path": csv }));
    assert_eq!(bus.taken(), [format!("show file://{csv}")]);
    // the cache and the plugins folder, made if they aren't there yet
    let (cache, plugins) = (d.home().join("cache"), d.home().join("data"));
    let _ = std::fs::remove_dir_all(&cache);
    d.ok("cache_reveal", json!({}));
    assert!(cache.is_dir());
    assert_eq!(bus.taken(), [format!("show file://{}", cache.display())]);
    d.ok("plugins_reveal", json!({}));
    let shown = bus.taken();
    let at = shown[0].strip_prefix("show file://").unwrap();
    assert!(shown.len() == 1 && Path::new(at).is_dir() && Path::new(at).starts_with(&plugins), "{shown:?}");
    // one that has gone is said so, and nobody is asked
    assert!(d.refused("reveal_path", json!({ "path": d.data().join("gone.csv") })).contains("No such file"));
    assert_eq!(bus.taken(), [""; 0]);
}

#[test]
fn a_desktop_without_a_file_manager_opens_the_folder_or_says_why_not() {
    let dir = tempfile::tempdir().unwrap();
    let bus = Bus::at(dir.path().join("bus"), false);
    // nothing opens a Markdown file either: the notices are shown where they are
    let mut d = Daemon::installed(|bin, c| {
        let lib = bin.parent().unwrap().join(PACKAGE);
        std::fs::create_dir_all(&lib).unwrap();
        std::fs::write(lib.join("THIRD_PARTY_LICENSES.md"), "# Licences").unwrap();
        c.env("PATH", dir.path().join("empty")).env("DBUS_SESSION_BUS_ADDRESS", bus.address());
    });
    let csv = d.write("run.csv", flight());
    d.ok("reveal_path", json!({ "path": csv }));
    assert_eq!(bus.taken(), [format!("show file://{csv}"), format!("open file://{csv}")]);
    d.ok("notices_open", json!({}));
    let asked = bus.taken();
    assert!(asked.len() == 2 && asked.iter().all(|a| a.ends_with("lib/test/THIRD_PARTY_LICENSES.md")), "{asked:?}");
    assert!(!d.refused("open_with_system", json!({ "path": csv })).is_empty());
    // no session bus at all (a login without a desktop)
    let mut d = Daemon::with(|_, c| {
        c.env("DBUS_SESSION_BUS_ADDRESS", format!("unix:path={}", dir.path().join("none").display()));
    });
    let csv = d.write("run.csv", flight());
    assert!(!d.refused("reveal_path", json!({ "path": csv })).is_empty());
    assert!(!d.refused("cache_reveal", json!({})).is_empty());
    assert_eq!(d.open(&csv)["info"]["samples"], 1000, "the app goes on");
}
