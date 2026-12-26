"""What `Recording.show()` stands on: a page (an HTML export in a temporary folder) served to this computer's browser.

One server a process, started by the first `show()`, on 127.0.0.1 and a port the system picks. Each page has a path nobody
can guess, and only the files its export wrote are answered, so web pages open in the browser can't read a recording from
it. Nor can other users of the computer: Linux shows every user the address a browser was started with, so there the
server also checks that a connection is this user's. The page asks for all its data as it opens and then needs the server only to be
reloaded, so a script that ends right after `show()` waits for that and no longer.
"""

from __future__ import annotations

import atexit
import base64
import builtins
import gzip
import html
import os
import secrets
import shutil
import socket
import socketserver
import struct
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler
from pathlib import Path
from urllib.parse import unquote

# Seconds a script that has ended waits for the next request of a page it opened, before it gives the page up
PATIENCE = 30.0
# and how long it stays after the last of the data, for the fonts
LINGER = 0.5

# by extension, not from `mimetypes`: Windows reads that from the registry, where .js is often text/plain, which a
# browser won't run
TYPES = {
    ".html": "text/html; charset=utf-8", ".js": "text/javascript", ".css": "text/css", ".json": "application/json",
    ".wasm": "application/wasm", ".woff2": "font/woff2", ".txt": "text/plain; charset=utf-8",
}

# Linux's lists of the computer's connections, with the user each belongs to: a browser may come by either
CONNECTIONS = (("/proc/net/tcp", socket.AF_INET, ""), ("/proc/net/tcp6", socket.AF_INET6, "::ffff:"))

_lock = threading.Condition()
_views: dict[str, "View"] = {}
_folders: set[str] = set()
_server: "_Server | None" = None


class View:
    """What `Recording.show()` returns. A notebook shows it as the page itself; `url` is the page's address (None when the
    page is held in the notebook), `close()` ends it and `wait()` keeps a script running for it."""

    def __init__(self, folder: str | None = None, page: bytes | None = None, height: int = 640) -> None:
        self.url: str | None = None
        self._height = int(height)
        self._folder = folder
        self._page = page
        self._closed = threading.Event()
        self._files: dict[str, Path] = {}
        # what the page still has to ask for before it can do without the server; its scripts and fonts aren't counted
        # (some load only when they are needed)
        self._left: set[str] = set()
        self._opened = False
        self._last = time.monotonic()
        if folder is not None:
            _folders.add(folder)
            root = Path(folder)
            self._files = {p.relative_to(root).as_posix(): p for p in root.rglob("*") if p.is_file()}
            self._left = {f for f in self._files if f.startswith("data/") or f in ("index.html", "export.json", "tlmbench_web.wasm")}
            self.url = _serve(self)

    def close(self) -> None:
        """Ends the page: its address stops answering and its temporary folder is removed. A page that is open goes on
        working until it is reloaded. Every page is closed when Python ends."""
        with _lock:
            for token in [t for t, v in _views.items() if v is self]:
                del _views[token]
            self._closed.set()
            _lock.notify_all()
        if self._folder is not None:
            _remove(self._folder)

    def wait(self) -> None:
        """Keeps the page answering, for a script that would end: until Ctrl+C, or `close()` from another thread."""
        if self.url is None:
            return
        try:
            # in steps: on Windows Ctrl+C can't interrupt a wait without an end
            while not self._closed.wait(0.5):
                pass
        except KeyboardInterrupt:
            self.close()

    def __repr__(self) -> str:
        state = " (closed)" if self._closed.is_set() else ""
        return f"<tlmbench.View {self.url or 'held in the notebook'}{state}>"

    def _repr_html_(self) -> str:
        size = f'width="100%" height="{self._height}" style="border:0"'
        if self._page is not None:
            return f'<iframe srcdoc="{html.escape(_packed(self._page))}" sandbox="allow-scripts allow-downloads" {size}></iframe>'
        if self._closed.is_set():
            return "<p>This view is closed: run the cell again.</p>"
        return (
            f'<iframe src="{self.url}" {size}></iframe>'
            f'<div style="font-size:12px"><a href="{self.url}" target="_blank" rel="noreferrer">Open in a browser tab</a>'
            " · nothing here? Run the cell again.</div>"
        )

    def _open(self) -> None:
        """Opens the page in the browser, or says where it is when there is none."""
        import webbrowser

        # on Linux without a display `webbrowser` can start a text browser, which takes the terminal over
        ok = sys.platform in ("darwin", "win32") or any(os.environ.get(k) for k in ("DISPLAY", "WAYLAND_DISPLAY", "BROWSER"))
        if ok:
            self._opened, self._last = True, time.monotonic()
            try:
                ok = webbrowser.open(self.url)
            except webbrowser.Error:
                ok = False
        if not ok:
            self._opened = False
            print(
                f"tlmbench: no browser to open here. The page is at {self.url} until this script ends (view.wait() keeps it). "
                'To look at it on another computer, write one file: rec.export_html("flight.html", single_file=True)',
                file=sys.stderr,
            )

    def _sent(self, file: str) -> None:
        with _lock:
            self._left.discard(file)
            self._last = time.monotonic()
            _lock.notify_all()


def _packed(page: bytes) -> str:
    """A one-file export as a small page that unpacks it: about a third of the size in the notebook's file."""
    data = base64.b64encode(gzip.compress(page, mtime=0)).decode()
    return (
        "<!doctype html><meta charset=utf-8><script>(async()=>{"
        f'const b=Uint8Array.from(atob("{data}"),c=>c.charCodeAt(0));'
        'const t=await new Response(new Blob([b]).stream().pipeThrough(new DecompressionStream("gzip"))).text();'
        "document.open();document.write(t);document.close()})()</script>"
    )


def _remove(folder: str) -> None:
    shutil.rmtree(folder, ignore_errors=True)
    if not os.path.exists(folder):  # on Windows a file still being sent stays: `_close_all` tries again
        _folders.discard(folder)


def _from_this_user(conn: socket.socket) -> bool:
    """Whether the program at the other end of `conn` runs as this user. On Linux `webbrowser`
    hands the browser the address as an argument, which any user can read from the process list. macOS doesn't, and
    Windows doesn't show it, so True is the answer there. So it is in WSL, one person's machine, where the Windows browser
    comes through a program of root's."""
    if not sys.platform.startswith("linux") or os.environ.get("WSL_DISTRO_NAME"):
        return True
    ends = (conn.getpeername(), conn.getsockname())  # as the other end has them: its own address first
    listed = False
    for path, family, prefix in CONNECTIONS:
        # an address is 32-bit words as the processor holds them, in hexadecimal, then the port
        want = [
            "".join(f"{w:08X}" for (w,) in struct.iter_unpack("=I", socket.inet_pton(family, prefix + ip))) + f":{port:04X}"
            for ip, port in ends
        ]
        try:
            with open(path) as f:
                for row in map(str.split, f):
                    if row[1:3] == want:
                        return int(row[7]) == os.getuid()
            listed = True
        except OSError:  # no IPv6 here, or no /proc
            pass
    # a system that keeps no such list is left with the address nobody can guess
    return not listed


class _Server(socketserver.ThreadingTCPServer):
    daemon_threads = True
    request_queue_size = 64

    def handle_error(self, request, client_address) -> None:
        # a tab closed while it loads is no error of the script's
        if not isinstance(sys.exc_info()[1], ConnectionError):
            super().handle_error(request, client_address)


class _Page(BaseHTTPRequestHandler):
    server_version = "tlmbench"
    sys_version = ""
    timeout = 30

    def do_GET(self) -> None:
        if not _from_this_user(self.connection):
            return self.send_error(403, "Only the user who started this page can open it")
        # "/<the view's token>/<file>"
        token, name = (self.path.partition("?")[0].split("/", 2) + ["", ""])[1:3]
        view = _views.get(token)
        name = unquote(name) or "index.html"
        path = view._files.get(name) if view else None
        try:
            f = path.open("rb") if path else None
        except OSError:  # closed a moment ago
            f = None
        if view is None or path is None or f is None:
            return self.send_error(404)
        with f:
            self.send_response(200)
            self.send_header("Content-Type", TYPES.get(path.suffix, "application/octet-stream"))
            self.send_header("Content-Length", str(os.fstat(f.fileno()).st_size))
            # the recording doesn't stay in the browser's cache, and the address goes nowhere
            self.send_header("Cache-Control", "no-store")
            self.send_header("Referrer-Policy", "no-referrer")
            self.send_header("X-Content-Type-Options", "nosniff")
            self.end_headers()
            shutil.copyfileobj(f, self.wfile, 1 << 20)
        view._sent(name)

    def log_message(self, format: str, *args) -> None:
        pass


def _serve(view: View) -> str:
    global _server
    token = secrets.token_urlsafe(16)
    with _lock:
        if _server is None:
            _server = _Server(("127.0.0.1", 0), _Page)
            threading.Thread(target=_server.serve_forever, name="tlmbench-show", daemon=True).start()
            # not a daemon: the interpreter waits for it, and still starts the threads that answer requests meanwhile
            threading.Thread(target=_until_loaded, name="tlmbench-show-end").start()
        _views[token] = view
        return f"http://127.0.0.1:{_server.server_address[1]}/{token}/"


def _until_loaded() -> None:
    """Once the script has ended: waits until the pages it opened in the browser have all their data, then ends them."""
    threading.main_thread().join()
    waited = False
    with _lock:
        for v in [v for v in _views.values() if v._opened]:
            while v._left and not v._closed.is_set():
                waited = True
                left = v._last + PATIENCE - time.monotonic()
                if left <= 0:
                    print(f"tlmbench: the browser stopped loading {v.url}, so the page is closed", file=sys.stderr)
                    break
                _lock.wait(left)
    if waited:
        time.sleep(LINGER)
    _close_all()


@atexit.register
def _close_all() -> None:
    for v in list(_views.values()):
        v.close()
    for f in list(_folders):
        _remove(f)


def _after_fork() -> None:
    """A forked child has neither the server's thread nor a claim on the parent's folders."""
    global _server, _lock
    if _server is not None:
        _server.socket.close()
    _server, _lock = None, threading.Condition()
    _views.clear()
    _folders.clear()


if hasattr(os, "register_at_fork"):
    os.register_at_fork(after_in_child=_after_fork)


def notebook() -> bool:
    """Whether this runs in a notebook's kernel (Jupyter, VS Code, Colab...), which shows what a cell returns."""
    shell = getattr(builtins, "get_ipython", lambda: None)()
    return any(c.__name__ == "ZMQInteractiveShell" for c in type(shell).__mro__)


def remote() -> bool:
    """Whether the kernel looks to run on another computer than the browser, where 127.0.0.1 is not this one."""
    names = ("COLAB_RELEASE_TAG", "KAGGLE_KERNEL_RUN_TYPE", "JUPYTERHUB_USER", "CODESPACES", "DATABRICKS_RUNTIME_VERSION", "SSH_CONNECTION")
    return any(os.environ.get(n) for n in names)
