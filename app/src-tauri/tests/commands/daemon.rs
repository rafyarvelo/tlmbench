//! A daemon of the test's own, and the page's side of its socket.

use std::io::{BufRead, BufReader};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tungstenite::{Message, WebSocket};

/// Longer than anything here takes on a busy machine: a daemon that never answers fails the test.
const TIMEOUT: Duration = Duration::from_secs(60);

pub struct Daemon {
    pub dir: tempfile::TempDir,
    child: Child,
    addr: String,
    page: Option<Client>,
}

/// One page connected to the daemon (a window of its own).
pub struct Client {
    socket: WebSocket<TcpStream>,
    next: u32,
    pub label: String,
    /// Events that came while something else was awaited.
    events: Vec<Value>,
    /// Channel messages, by the channel's number.
    messages: Vec<(u32, Value)>,
}

impl Daemon {
    pub fn start() -> Daemon {
        Daemon::with(|_, _| {})
    }

    /// Starts one after `setup` has put what it needs into the home folder or the environment.
    pub fn with(setup: impl FnOnce(&Path, &mut Command)) -> Daemon {
        let dir = tempfile::tempdir().unwrap();
        // the folder as the system names it (macOS: /private/var), so paths in replies compare equal
        let home = dir.path().canonicalize().unwrap().join("home");
        std::fs::create_dir_all(&home).unwrap();
        Daemon::run(dir, home, Command::new(env!("CARGO_BIN_EXE_tlmbench-app")), setup)
    }

    /// As [`Daemon::with`], with a copy of the app in a folder of its own, as an installed one has.
    pub fn installed(setup: impl FnOnce(&Path, &mut Command)) -> Daemon {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (home, bin) = (root.join("home"), root.join("bin"));
        std::fs::create_dir_all(&home).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        let (from, to) = (env!("CARGO_BIN_EXE_tlmbench-app"), bin.join("tlmbench-app"));
        if std::fs::hard_link(from, &to).is_err() {
            std::fs::copy(from, &to).unwrap();
        }
        Daemon::run(dir, home, Command::new(to), |_, c| setup(&bin, c))
    }

    /// One whose disk can fill up ([`Daemon::room`]).
    #[cfg(target_os = "linux")]
    pub fn on_a_small_disk() -> Daemon {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().canonicalize().unwrap().join("home");
        std::fs::create_dir_all(&home).unwrap();
        let app = crate::disk::ignoring_the_signal(env!("CARGO_BIN_EXE_tlmbench-app"));
        Daemon::run(dir, home, app, |_, _| {})
    }

    /// From now on no file the app writes can grow past `bytes` (None: there is room again).
    #[cfg(target_os = "linux")]
    pub fn room(&self, bytes: Option<u64>) {
        crate::disk::room_of(self.child.id(), bytes);
    }

    fn run(dir: tempfile::TempDir, home: PathBuf, mut c: Command, setup: impl FnOnce(&Path, &mut Command)) -> Daemon {
        c.args(["--daemon", "--port", "0", "--token", "t", "--once"])
            .current_dir(&home)
            .env("HOME", &home)
            .env("USER", "tester")
            .env("TLMBENCH_CACHE", home.join("cache"))
            .env("XDG_CONFIG_HOME", home.join("config"))
            .env("XDG_DATA_HOME", home.join("data"))
            .env("XDG_CACHE_HOME", home.join("os-cache"))
            .env_remove("TLMBENCH_RECORDINGS")
            .stdout(Stdio::piped());
        setup(&home, &mut c);
        let mut child = c.spawn().unwrap();
        let mut url = String::new();
        BufReader::new(child.stdout.take().unwrap()).read_line(&mut url).unwrap();
        let addr = url.trim().strip_prefix("http://").and_then(|u| u.split('/').next()).unwrap_or_default().to_owned();
        assert!(!addr.is_empty(), "the daemon prints its address: {url:?}");
        let mut d = Daemon { dir, child, addr, page: None };
        d.page = Some(d.connect());
        d
    }

    /// Another page.
    pub fn connect(&self) -> Client {
        let stream = TcpStream::connect(&self.addr).unwrap();
        stream.set_read_timeout(Some(TIMEOUT)).unwrap();
        let (socket, _) = tungstenite::client(format!("ws://{}/ws?token=t", self.addr), stream).unwrap();
        Client::greeted(socket)
    }

    /// The answer to a page that asks for the socket with this query and from this site (none: refused).
    pub fn knock(&self, query: &str, origin: Option<&str>) -> Option<Client> {
        use tungstenite::client::IntoClientRequest;
        let mut r = format!("ws://{}/ws?{query}", self.addr).into_client_request().unwrap();
        if let Some(o) = origin {
            r.headers_mut().insert("origin", o.parse().unwrap());
        }
        let stream = TcpStream::connect(&self.addr).unwrap();
        stream.set_read_timeout(Some(TIMEOUT)).unwrap();
        tungstenite::client(r, stream).ok().map(|(socket, _)| Client::greeted(socket))
    }

    fn page(&mut self) -> &mut Client {
        self.page.as_mut().unwrap()
    }

    pub fn home(&self) -> PathBuf {
        self.dir.path().canonicalize().unwrap().join("home")
    }

    /// A folder for recordings, outside the home folder.
    pub fn data(&self) -> PathBuf {
        let d = self.dir.path().canonicalize().unwrap().join("data");
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    pub fn write(&self, name: &str, bytes: impl AsRef<[u8]>) -> String {
        let p = self.data().join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, bytes).unwrap();
        p.to_str().unwrap().to_owned()
    }

    pub fn ask(&mut self, cmd: &str, args: Value) -> Result<Value, String> {
        self.page().ask(cmd, args)
    }

    /// The reply of a command that has to work.
    pub fn ok(&mut self, cmd: &str, args: Value) -> Value {
        self.ask(cmd, args).unwrap_or_else(|e| panic!("{cmd}: {e}"))
    }

    /// The message of a command that has to be refused.
    pub fn refused(&mut self, cmd: &str, args: Value) -> String {
        match self.ask(cmd, args) {
            Err(e) => e,
            Ok(v) => panic!("{cmd} was expected to be refused, and answered {v}"),
        }
    }

    pub fn raw(&mut self, cmd: &str, args: Value) -> Vec<u8> {
        self.page().raw(cmd, args)
    }

    pub fn event(&mut self, name: &str) -> Value {
        self.page().event(name)
    }

    /// The channel's messages so far.
    pub fn messages(&self, channel: u32) -> Vec<&Value> {
        self.page.as_ref().unwrap().messages.iter().filter(|m| m.0 == channel).map(|m| &m.1).collect()
    }

    /// Opens a file and waits for its summaries (exact statistics need them); the reply.
    pub fn open(&mut self, path: &str) -> Value {
        self.open_with(json!({ "path": path }))
    }

    pub fn open_with(&mut self, mut args: Value) -> Value {
        args["progress"] = json!("__CHANNEL__:7");
        let o = self.ok("open", args);
        self.built(&o);
        o
    }

    /// Waits until the file's summaries are built (its statistics are exact from then on).
    pub fn built(&mut self, o: &Value) {
        let range = &o["range"];
        if range.is_null() {
            return;
        }
        let span = json!({ "t0": range[0], "t1": range[1] });
        self.until("the file is built", |d| {
            !d.ok("stats", json!({ "file": o["id"], "channels": [0], "span": span })).is_null()
        });
    }

    /// Asks again until `done` says so.
    pub fn until(&mut self, what: &str, mut done: impl FnMut(&mut Daemon) -> bool) {
        let started = Instant::now();
        while !done(self) {
            assert!(started.elapsed() < TIMEOUT, "waited for: {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Client {
    /// The daemon's first message names the page's window.
    fn greeted(mut socket: WebSocket<TcpStream>) -> Client {
        let hello: Value = serde_json::from_str(socket.read().unwrap().to_text().unwrap()).unwrap();
        let label = hello["hello"]["label"].as_str().unwrap().to_owned();
        Client { socket, next: 0, label, events: Vec::new(), messages: Vec::new() }
    }

    fn read(&mut self) -> (u8, u32, Vec<u8>) {
        loop {
            if let Message::Binary(b) = self.socket.read().expect("the daemon answers") {
                return (b[0], u32::from_le_bytes(b[1..5].try_into().unwrap()), b[5..].to_vec());
            }
        }
    }

    /// Keeps an event or a channel message for whoever asks for it.
    fn keep(&mut self, kind: u8, id: u32, body: &[u8]) {
        match kind {
            3 => self.messages.push((id, serde_json::from_slice(&body[4..]).unwrap())),
            5 => self.events.push(serde_json::from_slice(body).unwrap()),
            _ => {}
        }
    }

    fn call(&mut self, cmd: &str, args: Value) -> (u8, Vec<u8>) {
        self.next += 1;
        let want = self.next;
        let text = json!({ "id": want, "cmd": cmd, "args": args }).to_string();
        self.socket.send(Message::text(text)).unwrap();
        loop {
            let (kind, id, body) = self.read();
            if kind <= 2 && id == want {
                return (kind, body);
            }
            self.keep(kind, id, &body);
        }
    }

    pub fn ask(&mut self, cmd: &str, args: Value) -> Result<Value, String> {
        match self.call(cmd, args) {
            (0, b) => Ok(serde_json::from_slice(&b).unwrap()),
            (2, b) => Err(serde_json::from_slice::<String>(&b).unwrap_or_else(|_| String::from_utf8(b).unwrap())),
            _ => panic!("{cmd} answered bytes"),
        }
    }

    pub fn raw(&mut self, cmd: &str, args: Value) -> Vec<u8> {
        match self.call(cmd, args) {
            (1, b) => b,
            (_, b) => panic!("{cmd}: {}", String::from_utf8_lossy(&b)),
        }
    }

    /// The payload of the next event called `name`.
    pub fn event(&mut self, name: &str) -> Value {
        loop {
            if let Some(k) = self.events.iter().position(|e| e["event"] == name) {
                return self.events.remove(k)["payload"].take();
            }
            let (kind, id, body) = self.read();
            self.keep(kind, id, &body);
        }
    }
}

impl Drop for Daemon {
    /// The page leaves, and the daemon ends by itself (`--once`); one that doesn't is stopped.
    fn drop(&mut self) {
        if let Some(mut p) = self.page.take() {
            let _ = p.socket.close(None);
            let _ = p.socket.flush();
        }
        let started = Instant::now();
        while started.elapsed() < Duration::from_secs(10) {
            if let Ok(Some(_)) = self.child.try_wait() {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A flight: 1,000 rows at 100 Hz. `ramp` counts rows, `mode` steps 0, 1, 2 at rows 0, 400 and 700, `temp` is 20 with
/// a spike of 95 in rows 500 to 509 and is empty in rows 100 to 149.
pub fn flight() -> String {
    let mut s = String::from("time,ramp,mode,temp [degC]\n");
    for i in 0..1000 {
        let mode = if i < 400 {
            0
        } else if i < 700 {
            1
        } else {
            2
        };
        let temp = match i {
            100..150 => String::new(),
            500..510 => "95".into(),
            _ => "20".into(),
        };
        s += &format!("{:.2},{i},{mode},{temp}\n", i as f64 / 100.0);
    }
    s
}

/// The number of the channel called `name`.
pub fn channel(o: &Value, name: &str) -> usize {
    let all = o["info"]["channels"].as_array().unwrap();
    all.iter().position(|c| c["name"] == name).unwrap_or_else(|| panic!("no channel {name} in {all:?}"))
}

/// Seconds as the nanosecond text the commands take.
pub fn ns(seconds: f64) -> String {
    format!("{}", (seconds * 1e9).round() as i64)
}

/// A `rows` reply taken apart.
pub struct Rows {
    pub first: u64,
    pub total: u64,
    pub times: Vec<i64>,
    /// Each row's sample number (query replies only).
    pub index: Vec<u64>,
    pub columns: Vec<Vec<f64>>,
}

pub fn rows(b: &[u8]) -> Rows {
    assert_eq!(&b[..4], b"TLMR");
    let u32_at = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    let u64_at = |o: usize| u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
    let (channels, k, query) = (u32_at(4) as usize, u32_at(24) as usize, u32_at(28) == 1);
    let words: Vec<u64> = (32..b.len()).step_by(8).map(u64_at).collect();
    assert_eq!(words.len(), k * (1 + usize::from(query) + channels), "every row has its columns");
    let mut parts = words.chunks(k.max(1)).map(<[u64]>::to_vec);
    let times = parts.next().unwrap_or_default().into_iter().map(|t| t as i64).collect();
    let index = if query { parts.next().unwrap_or_default() } else { Vec::new() };
    let columns = parts.map(|c| c.into_iter().map(f64::from_bits).collect()).collect();
    Rows { first: u64_at(8), total: u64_at(16), times, index, columns }
}
