//! The core as a daemon: the app's commands served to browser tabs over a local WebSocket (design: Daemon and clients).
//!
//! The commands are the ones the desktop UI calls, run by the same handlers: a request is a command name and its
//! arguments as JSON, and each client gets a hidden window of its own, so everything a window owns (holds on files,
//! its handoff, its view link) is per client. Replies, channel messages (build progress) and events come back as
//! binary frames: `[kind u8][id u32 LE][payload]`, kind 0 a JSON reply, 1 a raw reply (the viewport format),
//! 2 an error, 3 and 4 a JSON or raw channel message (payload: `[index u32 LE]` then the message), 5 an event
//! (`{"event", "payload"}`). The page and its scripts are served from a folder; the socket asks for the session's
//! token, and only listens on the loopback address.

use super::*;
use std::io::Write;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use tauri::ipc::{CallbackFn, InvokeBody, InvokeResponse, InvokeResponseBody};
use tauri::webview::InvokeRequest;
use tauri::{EventId, Listener, Runtime, WebviewUrl, WebviewWindowBuilder};
use tungstenite::handshake::server::{ErrorResponse, Request, Response as Handshake};
use tungstenite::protocol::Role;
use tungstenite::{Message, WebSocket};

/// Browser access of the desktop app: the clients and the server while it is on.
pub struct Browser {
    pub clients: Arc<Clients>,
    server: Mutex<Option<Server>>,
}

impl Browser {
    pub fn new(clients: Arc<Clients>) -> Browser {
        Browser { clients, server: Mutex::default() }
    }
}

/// Browser access: turns it on or off (none: asks), and returns the page's address while it is on. The page is the
/// app's own bundle; the address carries a token made for the session.
#[tauri::command]
pub fn browser_access<R: Runtime>(
    on: Option<bool>,
    app: tauri::AppHandle<R>,
    browser: State<'_, Browser>,
) -> Result<Option<String>, String> {
    let mut server = browser.server.lock().unwrap();
    match on {
        Some(true) if server.is_none() => {
            let resolver = app.asset_resolver();
            let assets: Assets =
                Arc::new(move |rel| resolver.get(rel.to_string()).map(|a| (a.bytes.to_vec(), a.mime_type)));
            *server = Some(
                serve(app.clone(), browser.clients.clone(), 0, None, Some(assets), false).map_err(|e| e.to_string())?,
            );
        }
        Some(false) => {
            if let Some(s) = server.take() {
                s.stop(&app, &browser.clients);
            }
        }
        _ => {}
    }
    Ok(server.as_ref().map(|s| s.url()))
}

/// What `tlmbench-app --daemon` was asked for.
pub struct Args {
    port: u16,
    ui: Option<PathBuf>,
    once: bool,
    token: Option<String>,
}

impl Args {
    /// The daemon's options, when the command line asks for it: `--daemon [--port N] [--ui DIR] [--token T] [--once]`.
    pub fn from_env() -> Option<Args> {
        let mut it = std::env::args().skip(1);
        let mut a = Args { port: 0, ui: None, once: false, token: None };
        let mut daemon = false;
        while let Some(arg) = it.next() {
            match arg.as_str() {
                "--daemon" => daemon = true,
                "--port" => a.port = it.next().and_then(|v| v.parse().ok()).unwrap_or(0),
                "--ui" => a.ui = it.next().map(PathBuf::from),
                "--token" => a.token = it.next(),
                "--once" => a.once = true,
                _ => {}
            }
        }
        daemon.then_some(a)
    }
}

type Socket = Arc<Mutex<WebSocket<TcpStream>>>;

/// Where the page comes from: a path inside the UI bundle to its bytes and type.
pub type Assets = Arc<dyn Fn(&str) -> Option<(Vec<u8>, String)> + Send + Sync>;

/// The page from a folder (the daemon on its own).
pub fn assets_from(dir: PathBuf) -> Assets {
    Arc::new(move |rel| {
        let f = dir.join(rel);
        std::fs::read(&f).ok().map(|b| (b, mime(&f).to_string()))
    })
}

/// How many events a client may have waiting; past it, its events are dropped (D-arch-08).
const EVENT_QUEUE: usize = 64;

/// One connected client: its socket, and the queue its events wait in for a thread of its own to write them.
struct Client {
    socket: Socket,
    events: std::sync::mpsc::SyncSender<Vec<u8>>,
}

/// The connected clients, by window name.
#[derive(Default)]
pub struct Clients(Mutex<HashMap<String, Client>>);

fn frame(kind: u8, id: u32, payload: &[u8]) -> Vec<u8> {
    let mut f = Vec::with_capacity(5 + payload.len());
    f.push(kind);
    f.extend_from_slice(&id.to_le_bytes());
    f.extend_from_slice(payload);
    f
}

fn send(socket: &Socket, frame: Vec<u8>) {
    let _ = socket.lock().unwrap().send(Message::Binary(frame.into()));
}

impl Clients {
    /// An event to every client, each separately: it goes into the client's queue, and a client that has stopped
    /// reading (a full queue) misses it, instead of holding up the sender and the clients that do read.
    fn broadcast(&self, frame: &[u8]) {
        let queues: Vec<_> = self.0.lock().unwrap().values().map(|c| c.events.clone()).collect();
        for q in queues {
            let _ = q.try_send(frame.to_vec());
        }
    }

    /// Adds a client; its events are written by a thread that ends with it.
    fn add(&self, label: &str, socket: Socket) {
        let (events, queue) = std::sync::mpsc::sync_channel::<Vec<u8>>(EVENT_QUEUE);
        let out = socket.clone();
        std::thread::spawn(move || {
            for frame in queue {
                send(&out, frame);
            }
        });
        self.0.lock().unwrap().insert(label.to_string(), Client { socket, events });
    }

    pub fn count(&self) -> usize {
        self.0.lock().unwrap().len()
    }
}

/// Channel messages (a file's build progress) go to the client whose window opened the channel.
pub fn interceptor<R: Runtime>(
    clients: Arc<Clients>,
) -> impl Fn(&tauri::Webview<R>, CallbackFn, usize, &InvokeResponseBody) -> bool {
    move |webview, callback, index, body| {
        let socket = clients.0.lock().unwrap().get(webview.label()).map(|c| c.socket.clone());
        let Some(socket) = socket else { return false };
        let (kind, bytes) = match body {
            InvokeResponseBody::Json(s) => (3, s.as_bytes().to_vec()),
            InvokeResponseBody::Raw(b) => (4, b.clone()),
        };
        let mut payload = (index as u32).to_le_bytes().to_vec();
        payload.extend_from_slice(&bytes);
        send(&socket, frame(kind, callback.0, &payload));
        true
    }
}

/// The page's address and the session's token.
pub struct Server {
    pub addr: SocketAddr,
    pub token: String,
    /// While off, new connections are turned away.
    active: Arc<AtomicBool>,
    /// The runtime's events passed on to the clients.
    events: Vec<EventId>,
}

impl Server {
    /// The page's address, with the token.
    pub fn url(&self) -> String {
        format!("http://{}/?token={}", self.addr, self.token)
    }

    /// Turns the clients away and closes the ones connected. Their events end too: turned on again, a server passes them on
    /// itself, and each client would get every event twice.
    pub fn stop<R: Runtime>(&self, app: &tauri::AppHandle<R>, clients: &Clients) {
        self.active.store(false, Ordering::Release);
        for &e in &self.events {
            app.unlisten(e);
        }
        for c in clients.0.lock().unwrap().values() {
            let _ = c.socket.lock().unwrap().close(None);
        }
        // the listener ends at its next connection: make one
        let _ = TcpStream::connect(self.addr);
    }
}

/// A session token from the OS's random source. Without one there is no daemon: a token of zeros anyone could guess
/// would let any local program drive the app (R6).
fn new_token() -> std::io::Result<String> {
    let mut b = [0u8; 16];
    getrandom::fill(&mut b)
        .map_err(|e| std::io::Error::other(format!("no random source for the session token: {e}")))?;
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// Whether a requested path stays inside the page's folder: no `..` or empty segment, and nothing a Windows path would
/// read as a separator, a drive or a stream (`\`, `:`), so `dir.join` can't leave the folder (R6).
fn inside(rel: &str) -> bool {
    !rel.contains(['\\', ':']) && !rel.split('/').any(|p| p == ".." || p.is_empty())
}

/// Starts serving on `127.0.0.1:port` (0: any free port) from a thread of its own. `ui` is the folder the page comes
/// from; `once` ends the process when the last client leaves.
pub fn serve<R: Runtime>(
    app: tauri::AppHandle<R>,
    clients: Arc<Clients>,
    port: u16,
    token: Option<String>,
    ui: Option<Assets>,
    once: bool,
) -> std::io::Result<Server> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    let addr = listener.local_addr()?;
    let token = match token {
        Some(t) => t,
        None => new_token()?,
    };
    // events reach every client (the windows of the app take them from the runtime itself)
    let events = [
        "settings-changed",
        "view-linked",
        "table-progress",
        "html-export-progress",
        "check-report-progress",
        "folder-changed",
        "folder-listing",
        "plugins-changed",
        "menu-action",
        "plugin-choices",
        "live-waiting",
    ]
    .map(|name| {
        let clients = clients.clone();
        app.listen_any(name, move |e| {
            clients.broadcast(&frame(5, 0, format!("{{\"event\":\"{name}\",\"payload\":{}}}", e.payload()).as_bytes()));
        })
    })
    .to_vec();
    let t = token.clone();
    let active = Arc::new(AtomicBool::new(true));
    let on = active.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            if !on.load(Ordering::Acquire) {
                break;
            }
            let (app, clients, token, ui) = (app.clone(), clients.clone(), t.clone(), ui.clone());
            std::thread::spawn(move || {
                let _ = connection(stream, app, clients, token, ui, once);
            });
        }
    });
    Ok(Server { addr, token, active, events })
}

fn mime(path: &std::path::Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript",
        Some("css") => "text/css",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("woff2") => "font/woff2",
        Some("json") => "application/json",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// What the page may load and reach: itself and its own socket, as the app's window does (`csp` in `tauri.conf.json`). The
/// page can ask the core to read and write files, so nothing a recording or a shared folder puts on it may run or call out.
const PAGE_POLICY: &str = "default-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; \
     connect-src 'self' ws://127.0.0.1:* ws://localhost:*; frame-src tlmwidget: http://tlmwidget.localhost; \
     object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

fn respond(mut s: TcpStream, status: &str, kind: &str, body: &[u8]) {
    let _ = write!(
        s,
        "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\n\
         Content-Security-Policy: {PAGE_POLICY}\r\nX-Content-Type-Options: nosniff\r\nReferrer-Policy: no-referrer\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    let _ = s.write_all(body);
}

fn query_of<'a>(target: &'a str, key: &str) -> Option<&'a str> {
    target.split_once('?')?.1.split('&').find_map(|kv| kv.strip_prefix(key)?.strip_prefix('='))
}

fn connection<R: Runtime>(
    stream: TcpStream,
    app: tauri::AppHandle<R>,
    clients: Arc<Clients>,
    token: String,
    ui: Option<Assets>,
    once: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    // the head of the request, without taking it from the stream (the WebSocket handshake reads it again)
    let mut buf = vec![0u8; 8192];
    let mut head = String::new();
    for _ in 0..200 {
        let n = stream.peek(&mut buf)?;
        head = String::from_utf8_lossy(&buf[..n]).into_owned();
        if head.contains("\r\n\r\n") {
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    let target = head.lines().next().and_then(|l| l.split(' ').nth(1)).unwrap_or("/").to_string();
    if !head.to_ascii_lowercase().contains("upgrade: websocket") {
        // the page: the folder's files, nothing outside it (the request is read first, or closing resets the connection)
        let _ = std::io::Read::read(&mut &stream, &mut buf);
        let path = target.split('?').next().unwrap_or("/");
        let rel = if path == "/" { "index.html" } else { path.trim_start_matches('/') };
        let found = ui.filter(|_| inside(rel)).and_then(|f| f(rel));
        match found {
            Some((bytes, kind)) => respond(stream, "200 OK", &kind, &bytes),
            None => respond(stream, "404 Not Found", "text/plain", b"not found"),
        };
        return Ok(());
    }
    let want = query_of(&target, "window").map(str::to_string);
    #[allow(clippy::result_large_err)] // the handshake's own error type
    let ok = move |req: &Request, resp: Handshake| -> Result<Handshake, ErrorResponse> {
        let t = req.uri().to_string();
        let local = |o: &str| {
            ["http://127.0.0.1", "http://localhost"].iter().any(|h| o == *h || o.starts_with(&format!("{h}:")))
        };
        let origin_ok = req.headers().get("origin").and_then(|o| o.to_str().ok()).is_none_or(local);
        if query_of(&t, "token") == Some(token.as_str()) && origin_ok {
            Ok(resp)
        } else {
            Err(tungstenite::http::Response::builder().status(403).body(Some("no".into())).unwrap())
        }
    };
    let reader_stream = stream.try_clone()?;
    let mut reader = tungstenite::accept_hdr(stream, ok)?;
    let writer: Socket = Arc::new(Mutex::new(WebSocket::from_raw_socket(reader_stream, Role::Server, None)));

    // this client's window: the one a "new window" made for it, or a hidden window of its own
    let files = app.state::<Files>();
    let (label, made) = match want.filter(|l| app.get_webview_window(l).is_some()) {
        Some(l) => (l, false),
        None => {
            let l = if app.get_webview_window("main").is_none() {
                "main".to_string()
            } else {
                format!("win-{}", files.next_window.fetch_add(1, Ordering::Relaxed))
            };
            (l, true)
        }
    };
    let window = match app.get_webview_window(&label) {
        Some(w) => w,
        None => WebviewWindowBuilder::new(&app, &label, WebviewUrl::External("about:blank".parse().unwrap()))
            .visible(false)
            .build()?,
    };
    clients.add(&label, writer.clone());
    writer.lock().unwrap().send(Message::text(format!("{{\"hello\":{{\"label\":\"{label}\"}}}}")))?;

    loop {
        match reader.read() {
            Ok(Message::Text(t)) => {
                let Ok(req) = serde_json::from_str::<serde_json::Value>(&t) else { continue };
                let id = req["id"].as_u64().unwrap_or(0) as u32;
                let request = InvokeRequest {
                    cmd: req["cmd"].as_str().unwrap_or_default().to_string(),
                    callback: CallbackFn(0),
                    error: CallbackFn(1),
                    // the address the app's own pages have, so the commands are the local ones (Windows serves it over https)
                    url: if cfg!(windows) { "https://tauri.localhost/" } else { "tauri://localhost/" }.parse().unwrap(),
                    body: InvokeBody::Json(req["args"].clone()),
                    headers: tauri::http::HeaderMap::new(),
                    invoke_key: app.invoke_key().to_string(),
                };
                let (webview, out) = (window.as_ref().clone(), writer.clone());
                std::thread::spawn(move || {
                    webview.on_message(
                        request,
                        Box::new(move |_w, _cmd, response, _cb, _err| {
                            send(
                                &out,
                                match response {
                                    InvokeResponse::Ok(InvokeResponseBody::Json(s)) => frame(0, id, s.as_bytes()),
                                    InvokeResponse::Ok(InvokeResponseBody::Raw(b)) => frame(1, id, &b),
                                    InvokeResponse::Err(e) => frame(2, id, e.0.to_string().as_bytes()),
                                },
                            );
                        }),
                    );
                });
            }
            Ok(Message::Close(_)) | Err(_) => break,
            Ok(_) => {}
        }
    }
    clients.0.lock().unwrap().remove(&label);
    if made {
        // (the runtime may not announce the window going; what it held is let go here)
        release_window(&label, &files);
        let _ = window.destroy();
    }
    if once && clients.count() == 0 {
        std::process::exit(0);
    }
    Ok(())
}

/// The core with no window system: the app's commands on the mock runtime, a window per client.
pub fn core(clients: Arc<Clients>) -> tauri::App<tauri::test::MockRuntime> {
    // under the app's identifier: its settings file and cache are the app's
    let mut context = tauri::test::mock_context(tauri::test::noop_assets());
    context.config_mut().identifier = "io.github.rafyarvelo.tlmbench".into();
    tauri::test::mock_builder()
        .manage(new_files())
        .manage(crate::install::Opening::default())
        .manage(Browser::new(clients.clone()))
        .on_window_event(|w, ev| {
            if let tauri::WindowEvent::Destroyed = ev
                && let Some(files) = w.try_state::<Files>()
            {
                release_window(w.label(), &files);
            }
        })
        .invoke_handler(commands!())
        .channel_interceptor(interceptor(clients))
        .build(context)
        .expect("the daemon failed to start")
}

/// `tlmbench-app --daemon`: the core without a window, until it is stopped (or, with `--once`, until its last client
/// leaves).
pub fn run(args: Args) {
    let clients = Arc::new(Clients::default());
    let app = core(clients.clone());
    let saved = crate::settings_path(app.handle()).ok().and_then(|p| std::fs::read_to_string(p).ok());
    crate::plugins::start(app.handle(), saved, app.state::<crate::Files>().plugins.clone());
    let ui = args
        .ui
        .or_else(|| std::env::var_os("TLMBENCH_UI").map(PathBuf::from))
        .or_else(|| Some(PathBuf::from("app/ui/dist")).filter(|p| p.exists()));
    let server = serve(app.handle().clone(), clients, args.port, args.token, ui.map(assets_from), args.once)
        .expect("the daemon couldn't listen");
    println!("{}", server.url());
    loop {
        std::thread::park();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_is_served_from_its_folder_only() {
        // R6: what Windows would read as a separator, a drive or a stream is refused like `..`
        for ok in ["index.html", "assets/app.js", "a.b/c.css"] {
            assert!(inside(ok), "{ok}");
        }
        for bad in ["../x", "a/../../x", "a//b", "a\\..\\..\\x", "C:/Windows/win.ini", "x.html:stream", ""] {
            assert!(!inside(bad), "{bad}");
        }
        assert_eq!(new_token().unwrap().len(), 32);
    }

    /// A daemon on a free port in this process, with the commands of the app.
    fn start(ui: Option<PathBuf>) -> (Server, tauri::App<tauri::test::MockRuntime>, Arc<Clients>) {
        let clients = Arc::new(Clients::default());
        let app = core(clients.clone());
        let server =
            serve(app.handle().clone(), clients.clone(), 0, Some("tok".into()), ui.map(assets_from), false).unwrap();
        (server, app, clients)
    }

    type Client = tungstenite::WebSocket<TcpStream>;

    fn connect(server: &Server, query: &str) -> Result<Client, tungstenite::Error> {
        let stream = TcpStream::connect(server.addr).unwrap();
        let url = format!("ws://{}/ws?{query}", server.addr);
        tungstenite::client(url, stream).map(|(c, _)| c).map_err(|e| match e {
            tungstenite::HandshakeError::Failure(e) => e,
            _ => unreachable!(),
        })
    }

    fn ask(c: &mut Client, id: u32, cmd: &str, args: serde_json::Value) -> (u8, Vec<u8>) {
        c.send(Message::text(serde_json::json!({ "id": id, "cmd": cmd, "args": args }).to_string())).unwrap();
        loop {
            if let Message::Binary(b) = c.read().unwrap() {
                let (kind, rid) = (b[0], u32::from_le_bytes(b[1..5].try_into().unwrap()));
                if rid == id && kind <= 2 {
                    return (kind, b[5..].to_vec());
                }
            }
        }
    }

    #[test]
    fn a_client_needs_the_token_and_gets_a_window_of_its_own() {
        let (server, _app, clients) = start(None);
        assert!(connect(&server, "token=nope").is_err(), "a wrong token is refused");
        assert!(connect(&server, "").is_err(), "so is none");
        let mut a = connect(&server, "token=tok").unwrap();
        let hello = a.read().unwrap().into_text().unwrap();
        assert!(hello.contains("\"label\":\"main\""), "{hello}");
        let mut b = connect(&server, "token=tok").unwrap();
        let hello = b.read().unwrap().into_text().unwrap();
        assert!(hello.contains("win-2"), "{hello}");
        assert_eq!(clients.count(), 2);
    }

    #[test]
    fn commands_run_as_in_the_app() {
        let (server, _app, _clients) = start(None);
        let mut c = connect(&server, "token=tok").unwrap();
        c.read().unwrap();
        // a raw reply (the viewport's format) comes back as bytes
        let (kind, body) = ask(&mut c, 1, "echo", serde_json::json!({ "bytes": 64 }));
        assert_eq!((kind, body.len()), (1, 64));
        // a JSON reply, and an error for a command that is not there
        let (kind, body) = ask(&mut c, 2, "holders", serde_json::json!({ "file": 7 }));
        assert_eq!((kind, String::from_utf8(body).unwrap()), (0, "[]".to_string()));
        let (kind, _) = ask(&mut c, 3, "no_such_command", serde_json::json!({}));
        assert_eq!(kind, 2);
    }

    /// D-arch-08: events go to each client separately. A client that never reads makes its own queue overflow (it drops
    /// events); the sender isn't held up by it and the client that reads gets every event, in order, at the rate sent.
    #[test]
    fn a_slow_client_drops_events_and_the_others_keep_receiving() {
        use tauri::Emitter;
        const EVENTS: usize = 200;
        let (server, app, clients) = start(None);
        let mut slow = connect(&server, "token=tok").unwrap();
        slow.read().unwrap(); // its hello; nothing after it is read until the others are done
        let mut fast = connect(&server, "token=tok").unwrap();
        fast.read().unwrap();
        assert_eq!(clients.count(), 2);
        let reader = std::thread::spawn(move || {
            let mut seen = Vec::new();
            while seen.len() < EVENTS {
                if let Message::Binary(b) = fast.read().unwrap()
                    && b[0] == 5
                {
                    let v: serde_json::Value = serde_json::from_slice(&b[5..]).unwrap();
                    seen.push(v["payload"]["n"].as_u64().unwrap());
                }
            }
            seen
        });
        // 128 KB events, 2 ms apart: far more than the slow client's socket and queue can hold
        let (done, sent) = std::sync::mpsc::channel();
        let handle = app.handle().clone();
        let started = std::time::Instant::now();
        std::thread::spawn(move || {
            let pad = "x".repeat(128 * 1024);
            for n in 0..EVENTS {
                handle.emit("folder-changed", serde_json::json!({ "n": n, "pad": pad })).unwrap();
                std::thread::sleep(Duration::from_millis(2));
            }
            let _ = done.send(());
        });
        assert!(
            sent.recv_timeout(Duration::from_secs(20)).is_ok(),
            "the sender is held up by the client that doesn't read"
        );
        let took = started.elapsed();
        let seen = reader.join().unwrap();
        assert_eq!(seen, (0..EVENTS as u64).collect::<Vec<_>>(), "the reading client got every event, in order");
        assert!(took < Duration::from_secs(10), "at the rate sent: {took:?}");
        // the slow client, reading at last, finds that it missed some
        slow.get_ref().set_read_timeout(Some(Duration::from_millis(500))).unwrap();
        let mut got = 0;
        while let Ok(m) = slow.read() {
            if matches!(&m, Message::Binary(b) if b[0] == 5) {
                got += 1;
            }
        }
        assert!(got > 0 && got < EVENTS, "it got {got} of {EVENTS}: some were dropped");
    }

    /// Connect with nothing listening: the page hears so at the first try that fails, before the reply that gives up.
    #[test]
    fn connect_says_nothing_answers_while_it_keeps_trying() {
        let dir = tempfile::tempdir().unwrap();
        let desc = dir.path().join("frames.toml");
        std::fs::write(
            &desc,
            "schema = 1\nname = \"Frames\"\nfiles = [\"*.frames\"]\nendian = \"little\"\nrecord_size = 12\n\
             [time]\nsource = \"field\"\nfield = \"t\"\nunit = \"us\"\n\
             [[fields]]\nname = \"t\"\ntype = \"u64\"\noffset = 0\n\
             [[fields]]\nname = \"x\"\ntype = \"f32\"\noffset = 8\n",
        )
        .unwrap();
        let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let endpoint = format!("tcp://127.0.0.1:{port}");
        let (server, _app, _clients) = start(None);
        let mut c = connect(&server, "token=tok").unwrap();
        c.read().unwrap();
        let mut args = serde_json::json!({ "args": {
            "endpoint": endpoint, "descriptor": desc.to_string_lossy(), "dir": dir.path().to_string_lossy(),
        } });
        let asked = std::time::Instant::now();
        c.send(Message::text(serde_json::json!({ "id": 1, "cmd": "live_connect", "args": args }).to_string())).unwrap();
        let mut said = Vec::new();
        let why = loop {
            if let Message::Binary(b) = c.read().unwrap() {
                match b[0] {
                    5 => {
                        let v: serde_json::Value = serde_json::from_slice(&b[5..]).unwrap();
                        said.push((v["event"].clone(), v["payload"]["endpoint"].clone(), asked.elapsed()));
                    }
                    2 => break String::from_utf8_lossy(&b[5..]).into_owned(),
                    k => assert_ne!(k, 0, "it can't connect"),
                }
            }
        };
        let waiting: Vec<_> = said.iter().filter(|s| s.0 == "live-waiting").collect();
        assert_eq!(waiting.len(), 1, "once: {said:?} {why}");
        assert_eq!(waiting[0].1, endpoint.as_str());
        assert!(waiting[0].2 + Duration::from_millis(500) < asked.elapsed(), "well before it gives up: {said:?}");
        assert!(why.contains(&format!("nothing is listening at 127.0.0.1:{port}")), "{why}");

        // with Reconnect the tab opens on the first try that fails, not after the 3 s, with no sample yet (Windows
        // takes a second for that try)
        args["args"]["reconnect"] = true.into();
        let asked = std::time::Instant::now();
        let (kind, reply) = ask(&mut c, 2, "live_connect", args);
        assert_eq!(kind, 0, "{}", String::from_utf8_lossy(&reply));
        assert!(asked.elapsed() < Duration::from_secs(3), "{:?}", asked.elapsed());
        let opened: serde_json::Value = serde_json::from_slice(&reply).unwrap();
        assert!(opened["range"].is_null(), "{opened}");
        let (kind, state) = ask(&mut c, 3, "live_stop", serde_json::json!({ "file": opened["id"] }));
        assert_eq!(kind, 0, "{}", String::from_utf8_lossy(&state));
    }

    #[test]
    fn files_are_held_by_the_client_that_opened_them() {
        let dir = tempfile::tempdir().unwrap();
        let csv = dir.path().join("a.csv");
        let body: String = (0..2000).map(|i| format!("{i},{}\n", i % 7)).collect();
        std::fs::write(&csv, format!("time,x\n{body}")).unwrap();
        let (server, _app, _clients) = start(None);
        let mut a = connect(&server, "token=tok").unwrap();
        a.read().unwrap();
        let mut b = connect(&server, "token=tok").unwrap();
        b.read().unwrap();
        // a file opened by one client: its reply, and its build progress through the channel it passed
        let args = serde_json::json!({ "path": csv.to_string_lossy(), "progress": "__CHANNEL__:7" });
        a.send(Message::text(serde_json::json!({ "id": 1, "cmd": "open", "args": args }).to_string())).unwrap();
        let (mut reply, mut channel) = (None, false);
        while reply.is_none() || !channel {
            if let Message::Binary(f) = a.read().unwrap() {
                let id = u32::from_le_bytes(f[1..5].try_into().unwrap());
                match (f[0], id) {
                    (0, 1) => reply = Some(serde_json::from_slice::<serde_json::Value>(&f[5..]).unwrap()),
                    (2, 1) => panic!("{}", String::from_utf8_lossy(&f[5..])),
                    (3, 7) => channel = true,
                    _ => {}
                }
            }
        }
        let id = reply.unwrap()["id"].as_u64().unwrap();
        let (_, others) = ask(&mut b, 2, "holders", serde_json::json!({ "file": id }));
        assert_eq!(others, b"[\"main\"]".to_vec(), "the other window holds it");
        // the other client takes a hold too; the first leaving doesn't close the file
        let (kind, _) = ask(&mut b, 3, "hold", serde_json::json!({ "file": id }));
        assert_eq!(kind, 0);
        drop(a);
        std::thread::sleep(Duration::from_millis(300));
        let (kind, view) = ask(&mut b, 4, "values_at", serde_json::json!({ "file": id, "channels": [0], "t": "5" }));
        assert_eq!(kind, 0, "{}", String::from_utf8_lossy(&view));
        let (_, others) = ask(&mut b, 5, "holders", serde_json::json!({ "file": id }));
        assert_eq!(others, b"[]".to_vec(), "the closed client let go of its hold");
    }

    /// A table's summary: a column over a span of its samples, or over the rows a filter keeps, in one file and in a tab
    /// of two, where the second file's column is held at the first's rows.
    #[test]
    fn a_table_summary_covers_a_span_or_the_rows_kept() {
        use serde_json::{Value, json};
        let dir = tempfile::tempdir().unwrap();
        let (server, _app, _clients) = start(None);
        let mut c = connect(&server, "token=tok").unwrap();
        c.read().unwrap();
        let mut n = 0;
        let mut send = |cmd: &str, args: Value| {
            n += 1;
            let (kind, body) = ask(&mut c, n, cmd, args);
            (kind != 2).then(|| serde_json::from_slice::<Value>(&body).unwrap()).ok_or(String::from_utf8(body).unwrap())
        };
        // 10 s at 100 Hz: x counts the rows; the second file has a value every second, 0 to 9, times ten
        let write = |name: &str, rows: usize, line: &dyn Fn(usize) -> String| {
            let path = dir.path().join(name);
            std::fs::write(&path, format!("time,x\n{}", (0..rows).map(line).collect::<String>())).unwrap();
            json!({ "path": path.to_string_lossy(), "progress": "__CHANNEL__:7" })
        };
        let a = send("open", write("a.csv", 1000, &|i| format!("{},{i}\n", i as f64 / 100.0))).unwrap();
        let b = send("open", write("b.csv", 10, &|i| format!("{i},{}\n", i * 10))).unwrap();
        let names =
            |o: &Value| o["info"]["channels"].as_array().unwrap().iter().map(|c| c["name"].clone()).collect::<Vec<_>>();
        let (cols, x) = (names(&a).len(), names(&a).iter().position(|n| n == "x").unwrap());
        let ns = |s: f64| ((s * 1e9) as i64).to_string();
        let summary = |file: &Value, channel: usize, query: Value| json!({ "file": file, "channel": channel, "span": { "t0": ns(1.0), "t1": ns(2.0) }, "query": query, "percentiles": [0.5, 0.9], "token": 50 });
        // rows 100 to 199
        let s = send("table_summary", summary(&a["id"], x, Value::Null)).unwrap();
        assert_eq!(
            (&s["count"], &s["min"], &s["max"], &s["mean"]),
            (&json!(100), &json!(100.0), &json!(199.0), &json!(149.5))
        );
        assert_eq!((&s["minT"], &s["maxT"]), (&json!(ns(1.0)), &json!(ns(1.99))));
        assert_eq!(s["percentiles"][0], 149.5);
        assert!((s["percentiles"][1].as_f64().unwrap() - 189.1).abs() < 1e-9);
        // the rows a filter keeps, in another order and of the whole file
        let query = |file: &Value, token: u32| {
            let filters = json!([{ "col": format!("c{x}"), "expr": ">= 950" }]);
            let sort = json!([{ "col": format!("c{x}"), "desc": true }]);
            json!({ "file": file, "span": { "t0": "0", "t1": ns(10.0) }, "filters": filters, "sort": sort, "token": token, "dropToken": null })
        };
        assert_eq!(send("table_query", query(&a["id"], 1)).unwrap()["matched"], 50);
        let s = send("table_summary", summary(&a["id"], x, json!(1))).unwrap();
        assert_eq!((&s["count"], &s["min"], &s["minT"]), (&json!(50), &json!(950.0), &json!(ns(9.5))));
        assert_eq!(s["percentiles"][0], 974.5);
        // both files in one tab: b's own samples in the span, or its held value at each row kept
        let members = json!([{ "file": a["id"], "knots": [] }, { "file": b["id"], "knots": [] }]);
        let g = send("group_set", json!({ "group": null, "members": members, "progress": "__CHANNEL__:8" })).unwrap();
        let s = send("table_summary", summary(&g["id"], cols + x, Value::Null)).unwrap();
        assert_eq!((&s["count"], &s["max"], &s["maxT"]), (&json!(1), &json!(10.0), &json!(ns(1.0))));
        send("table_query", query(&g["id"], 2)).unwrap();
        let s = send("table_summary", summary(&g["id"], cols + x, json!(2))).unwrap();
        assert_eq!(
            (&s["count"], &s["min"], &s["minT"], &s["percentiles"][0]),
            (&json!(50), &json!(90.0), &json!(ns(9.5)), &json!(90.0))
        );
        // the summaries give the same at once (`stats`, null until the file is read), places included, in one file and in both
        for (file, channel) in [(&a["id"], x), (&g["id"], x), (&g["id"], cols + x)] {
            let ask = json!({ "file": file, "channels": [channel], "span": { "t0": ns(1.0), "t1": ns(2.0) } });
            let quick = (0..100)
                .find_map(|_| {
                    let got = send("stats", ask.clone()).unwrap();
                    got.is_null().then(|| std::thread::sleep(std::time::Duration::from_millis(50)));
                    (!got.is_null()).then(|| got[0].clone())
                })
                .unwrap();
            let read = send("table_summary", summary(file, channel, Value::Null)).unwrap();
            for k in ["count", "min", "minT", "max", "maxT", "mean"] {
                assert_eq!(quick[k], read[k], "{k} of {channel}");
            }
        }
        // what isn't there says so
        let refused = send("table_summary", summary(&a["id"], x, json!(9))).unwrap_err();
        assert!(refused.contains("that query is gone"), "{refused}");
        let refused = send("table_summary", summary(&a["id"], 99, Value::Null)).unwrap_err();
        assert!(refused.contains("no column 99"), "{refused}");
    }

    #[test]
    fn save_report_writes_the_file_chosen_and_tells_its_progress() {
        let dir = tempfile::tempdir().unwrap();
        let (server, _app, _clients) = start(None);
        let mut c = connect(&server, "token=tok").unwrap();
        c.read().unwrap();
        c.get_ref().set_read_timeout(Some(Duration::from_secs(20))).unwrap();
        let out = dir.path().join("report.pdf");
        // a set that is gone since the report was made: it is named, and its file listed as not checked
        let args = |out: &std::path::Path, format: &str, paper: &str, charts: &str| {
            let options = serde_json::json!({ "format": format, "charts": charts, "paper": paper, "root": dir.path(), "unreached": 2 });
            serde_json::json!({
                "entries": [{ "path": dir.path().join("a.csv"), "sets": ["no such set"] }],
                "adjust": null, "options": options, "out": out,
            })
        };
        for (id, format, paper, charts, want) in [
            (1, "pdf", "a4", "all", "/MediaBox[0 0 595.28 "),
            (2, "pdf", "letter", "none", "/MediaBox[0 0 612 "),
            (3, "html", "letter", "failing", "<!doctype html>"),
        ] {
            let args = args(&out, format, paper, charts);
            let ask = serde_json::json!({ "id": id, "cmd": "save_check_report", "args": args });
            c.send(Message::text(ask.to_string())).unwrap();
            // its progress is told as events, which don't wait for the reply nor it for them
            let (mut reply, mut told) = (None, false);
            while reply.is_none() || !told {
                if let Message::Binary(b) = c.read().unwrap() {
                    let body = String::from_utf8(b[5..].to_vec()).unwrap();
                    match b[0] {
                        5 => told |= body.contains("check-report-progress") && body.contains("\"total\":2"),
                        kind => reply = Some((kind, body)),
                    }
                }
            }
            let (kind, body) = reply.unwrap();
            assert!(kind == 0 && body.contains("\"pages\":1"), "{body}");
            let made = String::from_utf8_lossy(&std::fs::read(&out).unwrap()).into_owned();
            assert!(made.contains(want) && made.starts_with("%PDF-1.7") == (format == "pdf"), "{format} {paper}");
            if format == "html" {
                for want in ["Not complete", "Not in this report: no such set.", "2 of 3 files weren't checked."] {
                    assert!(made.contains(want), "{want}: {made}");
                }
            }
        }
        // a folder that isn't there: the reason, and nothing written
        let (kind, why) =
            ask(&mut c, 4, "save_check_report", args(&dir.path().join("no/r.pdf"), "pdf", "letter", "none"));
        let why = String::from_utf8(why).unwrap();
        assert!(kind == 2 && why.contains("r.pdf"), "{why}");
    }

    #[test]
    fn the_page_is_served_from_its_folder_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("index.html"), "<p>hi</p>").unwrap();
        std::fs::write(dir.path().join("app.js"), "1").unwrap();
        let (server, _app, _clients) = start(Some(dir.path().to_path_buf()));
        let get = |path: &str| {
            let mut s = TcpStream::connect(server.addr).unwrap();
            write!(s, "GET {path} HTTP/1.1\r\nHost: x\r\n\r\n").unwrap();
            let mut out = String::new();
            std::io::Read::read_to_string(&mut s, &mut out).unwrap();
            out
        };
        assert!(get("/?token=tok").starts_with("HTTP/1.1 200") && get("/").contains("<p>hi</p>"));
        assert!(get("/app.js").contains("text/javascript"));
        assert!(get("/../Cargo.toml").starts_with("HTTP/1.1 404"));
        assert!(get("/nothing").starts_with("HTTP/1.1 404"));
        // the page has the window's policy: no script but its own files', and nothing reached but this server
        let page = get("/?token=tok");
        let policy = page.lines().find_map(|l| l.strip_prefix("Content-Security-Policy: ")).unwrap();
        let rule = |name: &str| policy.split("; ").find_map(|r| r.trim().strip_prefix(name)).unwrap_or_default().trim();
        assert_eq!((rule("default-src"), rule("script-src")), ("'self'", ""), "{policy}");
        assert_eq!(rule("connect-src"), "'self' ws://127.0.0.1:* ws://localhost:*");
        let conf: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        for r in conf["app"]["security"]["csp"].as_str().unwrap().split("; ").filter(|r| !r.starts_with("connect-src"))
        {
            assert!(policy.contains(r), "the window's own policy has {r}, this one {policy}");
        }
        assert!(page.contains("X-Content-Type-Options: nosniff") && page.contains("Referrer-Policy: no-referrer"));
    }

    #[test]
    fn turned_off_and_on_again_each_event_comes_once() {
        use tauri::Emitter;
        let (first, app, clients) = start(None);
        first.stop(app.handle(), &clients);
        let again = serve(app.handle().clone(), clients, 0, Some("tok".into()), None, false).unwrap();
        let mut c = connect(&again, "token=tok").unwrap();
        c.read().unwrap(); // its hello
        for n in 0..3 {
            app.handle().emit("settings-changed", serde_json::json!({ "n": n })).unwrap();
        }
        app.handle().emit("menu-action", "last").unwrap();
        let mut seen = Vec::new();
        loop {
            if let Message::Binary(b) = c.read().unwrap() {
                let v: serde_json::Value = serde_json::from_slice(&b[5..]).unwrap();
                match v["event"].as_str().unwrap() {
                    "menu-action" => break,
                    _ => seen.push(v["payload"]["n"].as_u64().unwrap()),
                }
            }
        }
        assert_eq!(seen, [0, 1, 2]);
    }
}
