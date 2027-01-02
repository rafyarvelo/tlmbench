"""`Recording.show()`: the page it serves, what it opens, what a notebook gets, and that nothing is left behind. No browser
is started: `webbrowser.open` is replaced, and the tests ask for the files as a browser would. That the page draws in a
real one is `app/ui/tests/t_pyshow.js`."""

import base64
import gzip
import hashlib
import html
import http.client
import json
import os
import re
import signal
import subprocess
import sys
import textwrap
import threading
import time
import urllib.error
import urllib.request
import webbrowser
from pathlib import Path

import pytest

import tlmbench
from tlmbench import _show


@pytest.fixture()
def csv(tmp_path: Path) -> Path:
    p = tmp_path / "flight.csv"
    p.write_text("time,rpm [rpm],temp [C]\n" + "".join(f"{i / 100},{i % 97},{20 + i / 300}\n" for i in range(6000)))
    return p


@pytest.fixture()
def rec(csv: Path, tmp_path: Path) -> tlmbench.Recording:
    return tlmbench.open(csv, cache=str(tmp_path / "cache"), config=[])


@pytest.fixture(autouse=True)
def _viewer(rec: tlmbench.Recording, tmp_path: Path):
    """These need the viewer in the package (`just viewer` before it is built). The wheels must have it."""
    rec.export_html(str(tmp_path / "probe"), channels=["rpm"])
    if not (tmp_path / "probe/index.html").exists():
        if os.environ.get("TLMBENCH_NEED_VIEWER"):
            pytest.fail("this package was built without the viewer")
        pytest.skip("this build has no viewer (just viewer, then build the package)")


@pytest.fixture(autouse=True)
def opened(monkeypatch, tmp_path: Path):
    """The addresses `show()` opened. A script's surroundings: a display, no notebook, a temporary folder of its own."""
    seen: list[str] = []
    monkeypatch.setattr(webbrowser, "open", lambda url: seen.append(url) or True)
    monkeypatch.setenv("DISPLAY", ":0")
    for name in ("COLAB_RELEASE_TAG", "KAGGLE_KERNEL_RUN_TYPE", "JUPYTERHUB_USER", "CODESPACES", "DATABRICKS_RUNTIME_VERSION", "SSH_CONNECTION"):
        monkeypatch.delenv(name, raising=False)
    temp = tmp_path / "temp"
    temp.mkdir()
    monkeypatch.setattr("tempfile.tempdir", str(temp))
    yield seen
    _show._close_all()
    assert list(temp.iterdir()) == []


class ZMQInteractiveShell:
    """Stands in for the shell of a notebook's kernel."""


@pytest.fixture()
def notebook(monkeypatch):
    # a subclass, as Colab's is
    shell = type("Shell", (ZMQInteractiveShell,), {})()
    monkeypatch.setattr("builtins.get_ipython", lambda: shell, raising=False)


def get(url: str) -> tuple[bytes, dict[str, str]]:
    with urllib.request.urlopen(url, timeout=10) as r:
        return r.read(), dict(r.headers)


def status(url: str, path: str, method: str = "GET") -> int:
    """The answer to `path` exactly as written (urllib would tidy `..` away)."""
    c = http.client.HTTPConnection(url.split("/")[2], timeout=10)
    c.request(method, path)
    s = c.getresponse().status
    c.close()
    return s


def manifest(view: tlmbench.View) -> dict:
    return json.loads(get(view.url + "export.json")[0])


def load(url: str) -> None:
    """Asks for what the page asks for as it opens."""
    m = json.loads(get(url + "export.json")[0])
    for name in ["", "tlmbench_web.wasm", *m["checksums"]]:
        get(url + name)


def test_the_page_opens_in_the_browser_and_its_files_answer(rec: tlmbench.Recording, opened: list[str]):
    view = rec.show()
    assert opened == [view.url]
    assert re.fullmatch(r"http://127\.0\.0\.1:\d+/[\w-]{20,}/", view.url)
    assert _show._server.server_address[0] == "127.0.0.1"
    page, head = get(view.url)
    assert b"<title>TelemetryBench</title>" in page
    assert head["Content-Type"] == "text/html; charset=utf-8"
    assert (head["Cache-Control"], head["Referrer-Policy"], head["X-Content-Type-Options"]) == ("no-store", "no-referrer", "nosniff")
    # what the page names is there, as the types a browser insists on
    scripts = re.findall(r'(?:src|href)="\./(assets/[^"]+)"', page.decode())
    assert scripts
    kinds = {name: get(view.url + name)[1]["Content-Type"] for name in [*scripts, "tlmbench_web.wasm", "export.json"]}
    assert {Path(k).suffix: v for k, v in kinds.items()} == {".js": "text/javascript", ".css": "text/css", ".wasm": "application/wasm", ".json": "application/json"}
    m = manifest(view)
    assert m["display"]["locked"] is False  # the person who made it is the one looking
    assert m["layout"] is None and [c["name"] for c in m["files"][0]["channels"]] == ["time", "rpm", "temp"]
    # every data file whole, as the folder holds it
    for name in m["checksums"]:
        body, h = get(view.url + name)
        assert int(h["Content-Length"]) == len(body) > 0
        assert hashlib.sha256(body).digest() == hashlib.sha256(view._files[name].read_bytes()).digest()


def test_only_the_exports_files_answer(rec: tlmbench.Recording, csv: Path):
    view = rec.show()
    token = view.url.split("/")[3]
    outside = ["/", "/index.html", "/wrong/", "/wrong/export.json", f"/{token}/data", f"/{token}/data/", f"/{token}/nope.js", "*"]
    outside += [f"/{token}/../flight.csv", f"/{token}/%2e%2e/%2e%2e/flight.csv", f"/{token}/data/../export.json", f"/{token}/{csv}", f"/{token}//etc/passwd"]
    assert {p: status(view.url, p) for p in outside} == {p: 404 for p in outside}
    assert status(view.url, f"/{token}/export.json?x=1") == 200
    assert status(view.url, f"/{token}/export.json", "POST") == 501


@pytest.mark.skipif(not sys.platform.startswith("linux"), reason="only Linux shows a browser's address to other users")
def test_another_user_who_learns_the_address_gets_nothing(rec: tlmbench.Recording, monkeypatch, tmp_path: Path):
    """`webbrowser` starts the browser with the address as an argument, which any user can read from the process list."""
    monkeypatch.delenv("WSL_DISTRO_NAME", raising=False)
    view = rec.show()
    path = view.url.removeprefix("http://" + view.url.split("/")[2]) + "export.json"
    assert status(view.url, path) == 200
    if os.getuid() == 0:  # a real other user, where the test may become one
        ask = "import sys, urllib.request as u\ntry: print(u.urlopen(sys.argv[1]).status)\nexcept u.HTTPError as e: print(e.code, e.read())"
        r = subprocess.run([sys.executable, "-I", "-c", ask, view.url + "export.json"], user=65534, group=65534, extra_groups=[], capture_output=True, text=True, timeout=20)
        if r.returncode == 0:  # (it can't when Python itself is in a folder of root's)
            assert r.stdout.startswith("403 ") and "rpm" not in r.stdout
    monkeypatch.setattr(os, "getuid", lambda me=os.getuid(): me + 1)
    core = path.replace("export.json", "tlmbench_web.wasm")
    assert [status(view.url, p) for p in (core, "/", "/wrong/")] == [403, 403, 403]
    assert "tlmbench_web.wasm" in view._left  # what is refused doesn't count as loaded
    # WSL: the Windows browser's connections come through root's relay
    monkeypatch.setenv("WSL_DISTRO_NAME", "Ubuntu")
    assert status(view.url, path) == 200
    monkeypatch.delenv("WSL_DISTRO_NAME")
    # a system without the lists has the address alone; one whose lists don't have the connection refuses it
    monkeypatch.setattr(_show, "CONNECTIONS", [("/no/such/list", *_show.CONNECTIONS[0][1:])])
    assert status(view.url, path) == 200
    empty = tmp_path / "tcp"
    empty.write_text("  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n")
    monkeypatch.setattr(_show, "CONNECTIONS", [(str(empty), *_show.CONNECTIONS[0][1:])])
    assert status(view.url, path) == 403


@pytest.mark.skipif(sys.byteorder != "little", reason="the rows here are a little-endian computer's")
def test_a_connection_is_found_in_either_list(monkeypatch, tmp_path: Path):
    """A browser's IPv6 socket reaches 127.0.0.1 too, and is in the other list; a row that is only close isn't it."""
    monkeypatch.setattr(sys, "platform", "linux")
    monkeypatch.delenv("WSL_DISTRO_NAME", raising=False)
    monkeypatch.setattr(os, "getuid", lambda: 1000, raising=False)

    class Conn:
        getpeername = staticmethod(lambda: ("127.0.0.1", 50000))
        getsockname = staticmethod(lambda: ("127.0.0.1", 8080))

    end = "00000000:00000000 00:00000000 00000000"
    four, six = tmp_path / "tcp", tmp_path / "tcp6"
    monkeypatch.setattr(_show, "CONNECTIONS", [(str(p), *c[1:]) for p, c in zip((four, six), _show.CONNECTIONS)])
    # the server's own end, and another port's: neither is the browser
    four.write_text(f"  sl  head\n   0: 0100007F:1F90 0100007F:C350 01 {end}  1000 0 1\n   1: 0100007F:C351 0100007F:1F90 01 {end}  1000 0 2\n")
    mapped = "0000000000000000FFFF00000100007F"
    for uid, ours in ((1000, True), (1001, False), (0, False)):
        six.write_text(f"  sl  head\n   0: {mapped}:C350 {mapped}:1F90 01 {end}  {uid} 0 3\n")
        assert _show._from_this_user(Conn) is ours
    monkeypatch.setattr(sys, "platform", "darwin")
    assert _show._from_this_user(Conn)


def test_each_view_has_its_own_page_and_close_ends_one(rec: tlmbench.Recording, tmp_path: Path):
    a, b = rec.show(["rpm"]), rec.show(["temp"])
    assert a.url != b.url and a.url.split("/")[2] == b.url.split("/")[2]
    assert len(list((tmp_path / "temp").iterdir())) == 2
    a.close()
    a.close()  # a second time does nothing
    assert len(list((tmp_path / "temp").iterdir())) == 1
    with pytest.raises(urllib.error.HTTPError):
        get(a.url)
    assert manifest(b)["layout"]["panes"] == [{"channels": ["temp"], "beside": False, "view": "chart"}]
    assert repr(b) == f"<tlmbench.View {b.url}>" and repr(a) == f"<tlmbench.View {a.url} (closed)>"
    assert "run the cell again" in a._repr_html_()


def test_channels_times_and_layouts(rec: tlmbench.Recording):
    m = manifest(rec.show(["temp", 1], start="10 s", until=20))
    assert [p["channels"] for p in m["layout"]["panes"]] == [["temp"], ["rpm"]]
    assert [c["name"] for c in m["files"][0]["channels"]] == ["temp", "rpm"]
    assert m["files"][0]["samples"] == 1000 and m["files"][0]["t_first"] == "10000000000"
    # one channel by its name, not its letters
    assert manifest(rec.show("rpm"))["layout"]["panes"][0]["channels"] == ["rpm"]
    # a layout of your own, as a dict or its JSON; in Light a table keeps the raw samples of what it shows
    layout = {"schema": 1, "name": "Mine", "panes": [{"channels": ["rpm"], "view": "table"}, {"channels": ["temp", "gone"], "view": "chart"}]}
    for given in (layout, json.dumps(layout)):
        m = manifest(rec.show(layout=given, mode="light"))
        assert m["layout"] == layout and m["report"]["mode"] == "light"
        assert {c["name"]: c["raw"] for c in m["files"][0]["channels"]} == {"time": False, "rpm": True, "temp": False}
    # so does a spectrum, or a spectrogram: both are worked out from the samples in the page
    for view in ("spectrum", "spectrogram"):
        m = manifest(rec.show(layout={"schema": 1, "name": "Mine", "panes": [{"channels": ["temp"], "view": view}]}, mode="light"))
        assert {c["name"]: c["raw"] for c in m["files"][0]["channels"]}["temp"] is True


def test_a_mistake_leaves_nothing_behind(rec: tlmbench.Recording, tmp_path: Path, opened: list[str], monkeypatch):
    for wrong, kind in [({"channels": ["nope"]}, KeyError), ({"mode": "best"}, ValueError), ({"layout": "{"}, ValueError)]:
        with pytest.raises(kind):
            rec.show(**wrong)
    # a package built without the viewer says so
    monkeypatch.setattr(rec, "_export", lambda out, **_: {})
    with pytest.raises(RuntimeError, match="just viewer"):
        rec.show()
    assert opened == [] and list((tmp_path / "temp").iterdir()) == []


def test_an_export_carries_events_and_shared_widgets(csv: Path, tmp_path: Path):
    cfg = csv.parent / ".tlmbench"
    (cfg / "widgets/dial").mkdir(parents=True)
    (cfg / "widgets/dial/widget.toml").write_text('schema = 1\nname = "Dial"\nkind = "svg"\nentry = "widget.svg"\n')
    (cfg / "widgets/dial/widget.svg").write_text('<svg viewBox="0 0 10 10" onload="x()"><circle r="4"/></svg>')
    (cfg / "events").mkdir()
    (cfg / "events/flight.toml").write_text(
        'schema = 1\nrecording = "flight.csv"\nidentity = ""\n\n[[event]]\nid = "ev-start"\nname = "Start"\nstart = 5000000000\nduration = 0\nchannels = ["rpm"]\n'
    )
    rec = tlmbench.open(csv, cache=str(tmp_path / "cache"))
    e = rec.add_event("Spike", "30 s", duration="2 s")
    m = manifest(rec.show(["rpm"], mode="light"))
    assert m["events"][0]["file"] == 0
    assert [(x["id"], x["name"], x["start"]) for x in m["events"][0]["events"]] == [("ev-start", "Start", "5000000000"), (e["id"], "Spike", "30000000000")]
    (w,) = m["widgets"]
    assert w["name"] == "Dial" and "circle" in w["svg"] and "onload" not in w["svg"]
    # Light keeps the raw samples around each event: 30 s, their middles at 5 s and 31 s
    assert m["files"][0]["channels"][0]["raw_chunks"] == [[0, 4600]]


def test_one_html_file(rec: tlmbench.Recording, tmp_path: Path):
    out = tmp_path / "one/flight.html"
    r = rec.export_html(str(out), channels=["rpm"], start=0, until="5 s", single_file=True)
    folder = tmp_path / "folder"
    rec.export_html(str(folder))
    assert json.loads((folder / "export.json").read_text())["display"] == {"locked": True}
    assert r["mode"] == "full" and [p.name for p in out.parent.iterdir()] == ["flight.html"]
    page = out.read_bytes()
    assert b"window.__tlmFiles={" in page and b'"export.json":"' in page
    with pytest.raises(RuntimeError, match="limit"):
        rec.export_html(str(tmp_path / "two.html"), single_file=True, budget=1 << 20)
    assert not (tmp_path / "two.html").exists()


def test_a_notebook_gets_the_page_as_a_frame(rec: tlmbench.Recording, notebook, opened: list[str]):
    view = rec.show(["rpm"], height=300)
    shown = view._repr_html_()
    assert f'<iframe src="{view.url}" width="100%" height="300"' in shown and f'<a href="{view.url}"' in shown
    assert opened == [] and get(view.url)[0]
    rec.show(browser=True)
    assert len(opened) == 1


def unpack(shown: str) -> bytes:
    """The page a notebook's output holds."""
    frame = html.unescape(re.search(r'srcdoc="([^"]*)"', shown).group(1))
    return gzip.decompress(base64.b64decode(re.search(r'atob\("([^"]*)"\)', frame).group(1)))


def test_a_notebook_on_another_computer_holds_the_page(rec: tlmbench.Recording, notebook, opened: list[str], monkeypatch, tmp_path: Path):
    monkeypatch.setenv("JUPYTERHUB_USER", "rafy")
    view = rec.show(["rpm"])
    assert view.url is None and repr(view) == "<tlmbench.View held in the notebook>"
    assert list((tmp_path / "temp").iterdir()) == [] and opened == []
    shown = view._repr_html_()
    # it runs its scripts and saves files, with no reach into the notebook around it
    assert 'sandbox="allow-scripts allow-downloads"' in shown
    page = unpack(shown)
    assert len(shown) < len(page) / 2
    held = json.loads(re.search(rb"window\.__tlmFiles=(\{[^}]*\})", page).group(1))
    m = json.loads(base64.b64decode(held["export.json"]))
    assert m["layout"]["panes"][0]["channels"] == ["rpm"] and set(m["checksums"]) < set(held)
    view.wait()  # nothing to wait for
    view.close()
    # you can say otherwise, either way
    assert rec.show(embed=False).url
    monkeypatch.delenv("JUPYTERHUB_USER")
    assert rec.show().url
    assert rec.show(embed=True).url is None


def test_without_a_browser_it_says_where_the_page_is(rec: tlmbench.Recording, opened: list[str], monkeypatch, capsys):
    monkeypatch.setattr(sys, "platform", "linux")
    for name in ("DISPLAY", "WAYLAND_DISPLAY", "BROWSER"):
        monkeypatch.delenv(name, raising=False)
    view = rec.show()
    said = capsys.readouterr().err
    assert opened == [] and view.url in said and "single_file=True" in said
    assert rec.show(browser=False).url and capsys.readouterr().err == ""

    # and when there should be one but it doesn't start
    def broken(url):
        raise webbrowser.Error("none")

    monkeypatch.setenv("DISPLAY", ":0")
    for no in (broken, lambda url: False):
        monkeypatch.setattr(webbrowser, "open", no)
        view = rec.show()
        assert view.url in capsys.readouterr().err and not view._opened


def test_wait_returns_when_the_view_closes(rec: tlmbench.Recording, monkeypatch):
    view = rec.show()
    threading.Timer(0.2, view.close).start()
    view.wait()
    view = rec.show()

    def ctrl_c(_):
        raise KeyboardInterrupt

    monkeypatch.setattr(view._closed, "wait", ctrl_c)
    view.wait()
    assert view._closed.is_set() and not Path(view._folder).exists()


def test_a_folder_that_is_in_use_goes_later(rec: tlmbench.Recording, monkeypatch):
    """Windows keeps a file that is being sent: the page is closed, and its folder goes when Python ends."""
    view = rec.show()
    with monkeypatch.context() as m:
        m.setattr(_show.shutil, "rmtree", lambda *_, **__: None)
        view.close()
    assert Path(view._folder).exists()
    _show._close_all()
    assert not Path(view._folder).exists()


def test_a_file_that_went_is_not_found(rec: tlmbench.Recording):
    view = rec.show()
    view._files["export.json"].unlink()
    assert status(view.url, "/" + view.url.split("/")[3] + "/export.json") == 404


def test_a_tab_closed_while_it_loads_says_nothing(capfd, rec: tlmbench.Recording):
    server = (rec.show(), _show._server)[1]
    try:
        raise BrokenPipeError
    except BrokenPipeError:
        server.handle_error(None, ("127.0.0.1", 1))
    assert capfd.readouterr().err == ""
    try:
        raise ValueError("a mistake of ours")
    except ValueError:
        server.handle_error(None, ("127.0.0.1", 1))
    assert "a mistake of ours" in capfd.readouterr().err


@pytest.mark.skipif(not hasattr(os, "fork"), reason="no fork here")
@pytest.mark.filterwarnings("ignore::DeprecationWarning")
def test_a_forked_child_leaves_the_parents_pages_alone(rec: tlmbench.Recording):
    view = rec.show()
    pid = os.fork()
    if pid == 0:
        ok = False
        try:
            _show._close_all()  # what its exit would do
            mine = rec.show(["rpm"])  # and it can show pages of its own
            ok = mine.url.split("/")[2] != view.url.split("/")[2] and bool(get(mine.url)[0])
            mine.close()
        finally:
            os._exit(0 if ok else 1)
    assert os.waitstatus_to_exitcode(os.waitpid(pid, 0)[1]) == 0
    assert get(view.url)[0]


# -- a script that ends -------------------------------------------------------------------------------------------------


def script(csv: Path, tmp_path: Path, body: str, **env: str) -> subprocess.Popen:
    """A script of its own: `rec` is open, and a browser that is opened prints the address, for the test to be it."""
    temp = tmp_path / "script-temp"
    temp.mkdir(exist_ok=True)
    head = f"""
        import sys, webbrowser
        webbrowser.open = lambda url: print(url, flush=True) or True
        import tlmbench
        from tlmbench import _show
        rec = tlmbench.open({str(csv)!r}, cache={str(tmp_path / "cache")!r}, config=[])
    """
    clean = {k: v for k, v in os.environ.items() if k not in ("DISPLAY", "WAYLAND_DISPLAY", "BROWSER")}
    return subprocess.Popen(
        [sys.executable, "-c", textwrap.dedent(head) + textwrap.dedent(body)],
        env={**clean, "TMPDIR": str(temp), "TEMP": str(temp), "TMP": str(temp), "DISPLAY": ":0", **env},
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, cwd=tmp_path,
    )


def test_a_script_that_ends_waits_for_the_page_to_load(csv: Path, tmp_path: Path):
    p = script(csv, tmp_path, "rec.show(); rec.show(['temp'])")
    urls = [p.stdout.readline().strip(), p.stdout.readline().strip()]
    time.sleep(1)  # its last line has long run
    assert p.poll() is None
    load(urls[0])
    time.sleep(0.7)
    assert p.poll() is None  # the second page has asked for nothing yet
    load(urls[1])
    out, err = p.communicate(timeout=20)
    assert (p.returncode, out, err) == (0, "", "")
    assert list((tmp_path / "script-temp").iterdir()) == []


def test_a_script_gives_up_on_a_page_nobody_loads(csv: Path, tmp_path: Path):
    p = script(csv, tmp_path, "_show.PATIENCE = 0.5; rec.show()")
    out, err = p.communicate(timeout=20)
    assert p.returncode == 0 and f"stopped loading {out.strip()}" in err
    assert list((tmp_path / "script-temp").iterdir()) == []


def test_a_script_doesnt_wait_for_what_it_didnt_open(csv: Path, tmp_path: Path):
    p = script(csv, tmp_path, "rec.show(browser=False); v = rec.show(); v.close(); sys.exit(3)")
    p.communicate(timeout=20)
    assert p.returncode == 3 and list((tmp_path / "script-temp").iterdir()) == []


@pytest.mark.skipif(os.name == "nt", reason="Ctrl+C can't be sent to one process on Windows")
def test_ctrl_c_ends_a_waiting_script(csv: Path, tmp_path: Path):
    p = script(csv, tmp_path, "rec.show().wait(); print('done')")
    url = p.stdout.readline().strip()
    load(url)
    time.sleep(1)
    load(url)  # still there, for a reload
    p.send_signal(signal.SIGINT)
    out, err = p.communicate(timeout=20)
    assert (p.returncode, out, err) == (0, "done\n", "")
    assert list((tmp_path / "script-temp").iterdir()) == []
