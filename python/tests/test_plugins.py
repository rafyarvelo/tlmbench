"""Plugins in the Python API, as on the command line: WASM decoder and payload plugins load from your plugins folder (or
`plugins=`) and the `plugins/` of the `config` folders you name, sandboxed as in the app; native plugins stay off until
`native_plugins` names them; `tlmbench.plugins()` lists what loaded and why the rest didn't.

The plugins are the repo's templates, built here for wasm32-wasip2 (the first run adds about a minute)."""

import os
import shutil
import struct
import subprocess
import sys
from pathlib import Path

import pytest

import tlmbench

ROOT = Path(__file__).resolve().parents[2]
DLL = {"darwin": "dylib", "win32": "dll"}.get(sys.platform, "so")


def build(name: str, wasm: str) -> Path:
    """Builds a plugin crate under `plugins/` (rust-toolchain.toml brings the wasm32-wasip2 target)."""
    cargo = shutil.which("cargo") or str(Path.home() / ".cargo" / "bin" / "cargo")
    if not Path(cargo).exists() and not shutil.which("cargo"):
        pytest.skip("building the test plugins needs cargo")
    env = {k: v for k, v in os.environ.items() if k not in ("CARGO_TARGET_DIR", "RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS")}
    d = ROOT / "plugins" / name
    r = subprocess.run([cargo, "build", "--release", "--target", "wasm32-wasip2", "--quiet"], cwd=d, env=env, capture_output=True, text=True)
    assert r.returncode == 0, f"building {name}: {r.stderr}"
    return d / "target" / "wasm32-wasip2" / "release" / wasm


@pytest.fixture(scope="session")
def decoder_wasm() -> Path:
    return build("template-decoder", "my_decoder.wasm")


@pytest.fixture(scope="session")
def payload_wasm() -> Path:
    return build("template-payload", "my_payload.wasm")


def demo_file(path: Path) -> Path:
    """A DEMO file (the decoder template's format): 3 records of (µs, f32, i16)."""
    b = b"DEMO" + struct.pack("<I", 3)
    for i in range(3):
        b += struct.pack("<Qfh", i * 500, i + 0.5, i)
    path.write_bytes(b)
    return path


# A fixed-width file whose `pos` field the payload template decodes (a 3-byte big-endian integer).
BENCH = """schema = 1
record_size = 4
time = { source = "rate", rate_hz = 100.0 }
fields = [
  { name = "volts", type = "u8", offset = 0 },
  { name = "pos", type = "f32", offset = 1, plugin = "demo-payload", size = 3, unit = "m" },
]
"""


def bench_file(folder: Path) -> tuple[Path, Path]:
    data = bytearray()
    for i in range(1000):
        data.append(i % 200)
        data += (-i & 0xFFFFFF).to_bytes(3, "big")
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "bench.bin").write_bytes(bytes(data))
    (folder / "bench.toml").write_text(BENCH)
    return folder / "bench.bin", folder / "bench.toml"


def test_a_wasm_decoder_in_the_plugins_folder_opens_its_files(tmp_path: Path, decoder_wasm: Path):
    own = tmp_path / "plugins"
    own.mkdir()
    shutil.copy(decoder_wasm, own / "my_decoder.wasm")
    f = demo_file(tmp_path / "run.demo")
    cache, empty = str(tmp_path / "cache"), tmp_path / "empty"
    empty.mkdir()
    # without the plugin the file is unknown
    with pytest.raises(RuntimeError):
        tlmbench.open(f, cache=cache, config=[], plugins=empty)
    rec = tlmbench.open(f, cache=cache, config=[], plugins=own)
    assert rec.format == "demo (plugin)"
    assert rec.samples == 3
    assert rec.channels[0].name == "volts"
    assert rec.read(["volts"])["volts"].tolist() == [0.5, 1.5, 2.5]
    # a list of folders works the same
    assert tlmbench.open(f, cache=cache, config=[], plugins=[empty, own]).samples == 3


def test_a_payload_plugin_named_by_a_descriptor(tmp_path: Path, payload_wasm: Path):
    own = tmp_path / "plugins"
    own.mkdir()
    shutil.copy(payload_wasm, own / "my_payload.wasm")
    f, desc = bench_file(tmp_path / "data")
    rec = tlmbench.open(f, descriptor=desc, cache=str(tmp_path / "cache"), config=[], plugins=own)
    assert [c.name for c in rec.channels] == ["volts", "pos"]
    pos = rec.read(["pos"])["pos"]
    assert len(pos) == 1000 and pos[333] == -333.0


def test_a_config_folder_you_name_lends_its_plugins_and_the_nearest_one_waits_for_your_ok(tmp_path: Path, payload_wasm: Path):
    f, desc = bench_file(tmp_path / "data")
    shared = tmp_path / "data" / ".tlmbench"
    (shared / "plugins").mkdir(parents=True)
    shutil.copy(payload_wasm, shared / "plugins" / "my_payload.wasm")
    none = tmp_path / "none"
    none.mkdir()
    cache = str(tmp_path / "cache")
    # named: trusted, as the CLI's --config
    rec = tlmbench.open(f, descriptor=desc, cache=cache, config=[shared], plugins=none)
    assert rec.read(["pos"])["pos"][10] == -10.0
    # found as the nearest .tlmbench/: listed, not loaded, and the error says how to load it
    with pytest.raises(tlmbench.PluginError) as e:
        tlmbench.open(f, descriptor=desc, cache=str(tmp_path / "cache2"), plugins=none)
    msg = str(e.value)
    assert "demo-payload" in msg and "my_payload.wasm" in msg and "config=" in msg, msg


def test_an_unknown_or_failing_plugin_is_a_plugin_error(tmp_path: Path):
    own = tmp_path / "plugins"
    own.mkdir()
    (own / "junk.wasm").write_bytes(b"not a component")
    f, desc = bench_file(tmp_path / "data")
    with pytest.raises(tlmbench.PluginError) as e:
        tlmbench.open(f, descriptor=desc, cache=str(tmp_path / "cache"), config=[], plugins=own)
    msg = str(e.value)
    assert "demo-payload" in msg and "junk.wasm" in msg, msg
    assert issubclass(tlmbench.PluginError, RuntimeError)
    # a plugins folder that isn't there
    with pytest.raises(FileNotFoundError):
        tlmbench.open(f, descriptor=desc, cache=str(tmp_path / "cache"), config=[], plugins=tmp_path / "missing")
    # junk is listed with why
    (p,) = tlmbench.plugins(own)
    assert (p.file, p.status, p.kind) == ("junk.wasm", "failed", None)
    assert p.error


def test_native_plugins_stay_off_unless_named(tmp_path: Path):
    own = tmp_path / "plugins"
    own.mkdir()
    native = f"libgone.{DLL}"
    (own / native).write_bytes(b"never opened unless named")
    (p,) = tlmbench.plugins(own)
    assert (p.file, p.tier, p.status, p.error) == (native, "native", "off", None)
    # named, it is opened: this one isn't a library, so it fails, and says so
    with pytest.raises(tlmbench.PluginError) as e:
        tlmbench.plugins(own, native_plugins=[native])
    assert native in str(e.value)
    # a name that isn't in the folder
    with pytest.raises(tlmbench.PluginError) as e:
        tlmbench.plugins(own, native_plugins="libnope." + DLL)
    assert "libnope" in str(e.value)
    # opening a file loads it the same way
    f = tmp_path / "a.csv"
    f.write_text("time,v\n0,1\n1,2\n")
    assert tlmbench.open(f, cache=str(tmp_path / "cache"), config=[], plugins=own).samples == 2
    with pytest.raises(tlmbench.PluginError):
        tlmbench.open(f, cache=str(tmp_path / "cache"), config=[], plugins=own, native_plugins=native)


def test_plugins_lists_what_loaded(tmp_path: Path, decoder_wasm: Path, payload_wasm: Path):
    own, shared = tmp_path / "own", tmp_path / "shared" / ".tlmbench"
    own.mkdir()
    (shared / "plugins").mkdir(parents=True)
    shutil.copy(decoder_wasm, own / "my_decoder.wasm")
    shutil.copy(payload_wasm, shared / "plugins" / "my_payload.wasm")
    found = {p.file: p for p in tlmbench.plugins(own, config=[shared])}
    d, p = found["my_decoder.wasm"], found["my_payload.wasm"]
    assert (d.name, d.kind, d.tier, d.version, d.status, d.shared) == ("demo", "decoder", "wasm", "0.1.0", "loaded", False)
    assert d.files == ["*.demo"]
    assert (p.name, p.kind, p.status, p.shared, p.files) == ("demo-payload", "payload", "loaded", True, [])
    assert "demo-payload" in repr(p)
    # nothing to list in an empty folder
    empty = tmp_path / "empty"
    empty.mkdir()
    assert tlmbench.plugins(empty) == []
