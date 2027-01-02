"""The Python bindings over the same core: what they read, query, check, convert and export is what the app and the
command line do, so the tests compare with known values and with the command line's own export."""

import json
import math
import os
import subprocess
from pathlib import Path

import numpy as np
import pytest

import tlmbench

ROOT = Path(__file__).resolve().parents[2]


@pytest.fixture()
def csv(tmp_path: Path) -> Path:
    p = tmp_path / "bench.csv"
    rows = ["time,rpm [rpm],temp [C]"]
    rows += [f"{i / 100},{math.sin(i / 50)},{20 + i / 300}" for i in range(20000)]
    p.write_text("\n".join(rows) + "\n")
    return p


@pytest.fixture()
def rec(csv: Path, tmp_path: Path) -> tlmbench.Recording:
    return tlmbench.open(csv, cache=str(tmp_path / "cache"), config=[])


def test_info_and_channels(rec: tlmbench.Recording):
    assert rec.samples == 20000
    # the CSV's time column is also a channel, first, in seconds (the unit its name gave it)
    assert [c.name for c in rec.channels] == ["time", "rpm", "temp"]
    assert rec.channels[0].unit == "s"
    assert rec.channels[1].unit == "rpm"
    assert rec.t_first == 0
    assert rec.t_last == 199_990_000_000


def test_read_returns_numpy_with_exact_times(rec: tlmbench.Recording):
    d = rec.read(["rpm"], start="1 s", until="2 s")
    assert d["time_ns"].dtype == np.int64
    assert d["time_ns"][0] == 1_000_000_000
    assert len(d["time_ns"]) == 100
    assert d["rpm"][0] == pytest.approx(math.sin(100 / 50))
    # by index, and everything when no channel is named
    assert list(rec.read([2], start=0, until=0.05)) == ["time_ns", "temp"]
    assert set(rec.read()) == {"time_ns", "time", "rpm", "temp"}  # `time` is the CSV's own time column, as a channel


def test_arrow_table_keeps_units(rec: tlmbench.Recording):
    pa = pytest.importorskip("pyarrow")
    t = rec.to_arrow(["rpm"], until=1)
    assert t.num_rows == 100
    assert t.schema.field("rpm").metadata[b"unit"] == b"rpm"
    assert t.schema.field("time_ns").type == pa.int64()


def test_view_keeps_the_spike(tmp_path: Path):
    p = tmp_path / "spike.csv"
    p.write_text("time,v\n" + "\n".join(f"{i},{25 if i == 5000 else 0}" for i in range(10000)) + "\n")
    r = tlmbench.open(p, cache=str(tmp_path / "c"), config=[])
    t, y = r.view("v", 0, 9999, width=100)
    assert len(t) <= 4 * 100 + 8
    assert y.max() == 25


def test_values_and_stats_are_exact(rec: tlmbench.Recording):
    v = rec.values_at(1.0)
    assert v["time_ns"] == 1_000_000_000
    assert v["rpm"] == pytest.approx(math.sin(100 / 50))
    s = rec.stats(["rpm", "temp"])
    assert s["rpm"]["count"] == 20000
    assert s["rpm"]["max"] == pytest.approx(max(math.sin(i / 50) for i in range(20000)))
    assert s["temp"]["min"] == pytest.approx(20)
    assert s["temp"]["mean"] == pytest.approx(np.mean([20 + i / 300 for i in range(20000)]))


def test_check_runs_a_set(rec: tlmbench.Recording):
    toml = (
        'schema = 1\nname = "T"\nruns_on_any_file = false\n\n[[check]]\nname = "rpm under 0.9"\nkind = "check"\n'
        'group = "Limits"\nexpect = "rpm < 0.9"\nseverity = "fail"\ngrace = 0\nsettle = 0\nenabled = true\n'
    )
    r = rec.check(toml)
    assert r["set"] == "T"
    assert r["rollup"]["verdict"] == "fail"
    with pytest.raises(ValueError):
        rec.check("No such set")


def test_check_reads_the_folders_limits(csv: Path, tmp_path: Path):
    # a folder's channels.toml gives rpm a warn limit, which past_warn() in a check needs (rc.6)
    cfg = tmp_path / ".tlmbench"
    cfg.mkdir()
    (cfg / "channels.toml").write_text('schema = 1\n\n[channels.rpm]\nwarn_high = 0.5\n')
    r = tlmbench.open(csv, cache=str(tmp_path / "cache"), config=[str(cfg)])
    toml = (
        'schema = 1\nname = "W"\nruns_on_any_file = false\n\n[[check]]\nname = "rpm under warn"\nkind = "check"\n'
        'group = "Limits"\nexpect = "past_warn(rpm) == 0"\nseverity = "fail"\ngrace = 0\nsettle = 0\nenabled = true\n'
    )
    assert r.check(toml)["rollup"]["verdict"] == "fail"


@pytest.mark.parametrize("fmt,ext", [("hdf5", "h5"), ("mat", "mat")])
def test_hdf5_and_mat_files_open(rec: tlmbench.Recording, tmp_path: Path, fmt: str, ext: str):
    out, rows = rec.convert(str(tmp_path / f"o.{ext}"), fmt, ["rpm"])
    back = tlmbench.open(out, cache=str(tmp_path / "cache"), config=[])
    data = back.read(["rpm"])
    assert len(data["rpm"]) == rows == 20000
    assert abs(data["rpm"][123] - math.sin(123 / 50)) < 1e-12


def test_convert_writes_the_file(rec: tlmbench.Recording, tmp_path: Path):
    out, rows = rec.convert(str(tmp_path / "o.csv"), "csv", ["rpm"], until=1)
    assert rows == 100
    assert Path(out).read_text().splitlines()[0].startswith("time")
    with pytest.raises(ValueError):
        rec.convert(str(tmp_path / "x"), "xlsx")


def test_convert_makes_the_folder(rec: tlmbench.Recording, tmp_path: Path):
    """As the command line's --out (1.0.0 said "No such file or directory" for the example in the docs)."""
    out, rows = rec.convert(str(tmp_path / "new" / "deeper" / "o.csv"), "csv", ["rpm"], until=1)
    assert rows == 100
    assert Path(out).is_file()


def test_errors_name_what_is_wrong(rec: tlmbench.Recording):
    with pytest.raises(KeyError):
        rec.read(["nope"])
    with pytest.raises(IndexError):
        rec.read([7])
    with pytest.raises(RuntimeError):
        tlmbench.open("/no/such/file.csv")


def test_export_html_matches_the_command_line(csv: Path, rec: tlmbench.Recording, tmp_path: Path):
    mine = tmp_path / "py"
    rep = rec.export_html(str(mine), layout={"schema": 1, "name": "L", "panes": [{"channels": ["rpm"]}]}, channels=["rpm"])
    assert rep["mode"] == "full"
    m = json.loads((mine / "export.json").read_text())
    assert m["layout"]["name"] == "L" and m["files"][0]["samples"] == 20000
    cli = next((p for p in (ROOT / "target/release/tlmbench", ROOT / "target/debug/tlmbench") if p.exists()), None)
    if cli is None:
        pytest.skip("no command line built to compare with")
    theirs = tmp_path / "cli"
    layout = tmp_path / "l.json"
    layout.write_text(json.dumps({"schema": 1, "name": "L", "panes": [{"channels": ["rpm"]}]}))
    env = {**os.environ, "TLMBENCH_CACHE": str(tmp_path / "cache2")}
    subprocess.run([cli, "export", "html", str(csv), "--layout", str(layout), "--no-viewer", "--out", str(theirs)], check=True, env=env, capture_output=True)
    # the same data, byte for byte (the checksum manifest)
    assert json.loads((theirs / "export.json").read_text())["checksums"] == m["checksums"]


def test_derive_makes_a_new_recording_with_the_channel(rec: tlmbench.Recording):
    d = rec.derive("double", "rpm * 2", unit="rpm2")
    assert [c.name for c in d.channels] == ["time", "rpm", "temp", "double"]
    assert d.channels[3].unit == "rpm2"
    got = d.read(["rpm", "double"], until=1)
    assert got["double"] == pytest.approx(got["rpm"] * 2)
    # the recording it came from is untouched
    assert [c.name for c in rec.channels] == ["time", "rpm", "temp"]
    # several at once, and a recipe that doesn't apply is an error that says why
    two = rec.derive(recipes=[{"name": "a", "expr": "rpm + 1"}, {"name": "b", "expr": "temp - 1"}])
    assert [c.name for c in two.channels][3:] == ["a", "b"]
    with pytest.raises(ValueError, match="nope"):
        rec.derive("bad", "nope + 1")
    with pytest.raises(ValueError):
        rec.derive("only_a_name")


def test_events_are_kept_in_the_cache_and_come_back(csv: Path, tmp_path: Path):
    cache = str(tmp_path / "cache")
    rec = tlmbench.open(csv, cache=cache, config=[])
    assert rec.events() == []
    e = rec.add_event("Spike", "1 s", duration="0.5 s", category="alarm", channels=["rpm"])
    assert (e["start"], e["duration"]) == (1_000_000_000, 500_000_000)
    again = tlmbench.open(csv, cache=cache, config=[]).events()
    assert [(x["name"], x["start"], x["duration"], x["category"], x["channels"]) for x in again] == [("Spike", 1_000_000_000, 500_000_000, "alarm", ["rpm"])]
    early = rec.add_event("Early", 0.25, note="Hand launch.\nSecond try. ")
    assert early["note"] == "Hand launch.\nSecond try." and "note" not in e
    assert [x["name"] for x in rec.events()] == ["Early", "Spike"]
    rec.delete_event(e["id"])
    assert [x["name"] for x in rec.events()] == ["Early"]
    with pytest.raises(ValueError):
        rec.add_event("  ", 1)
    with pytest.raises(RuntimeError, match="10000 characters"):
        rec.add_event("Long", 1, note="x" * 10_001)
    assert [x["name"] for x in rec.events()] == ["Early"]
    # nothing was written beside the recording
    assert sorted(p.name for p in csv.parent.iterdir() if p.is_file()) == ["bench.csv"]


def test_the_folders_configuration_reads_as_objects(csv: Path, tmp_path: Path):
    folder = tmp_path / "runs"
    (folder / ".tlmbench" / "recipes").mkdir(parents=True)
    (folder / ".tlmbench" / "recipes" / "extra.toml").write_text('schema = 1\n[[recipe]]\nname = "half"\nexpr = "rpm / 2"\n')
    data = folder / "bench.csv"
    data.write_text(csv.read_text())
    cfg = tlmbench.config(data)
    assert cfg.dir is not None and cfg.dir.endswith(".tlmbench")
    assert [o.name for o in cfg.recipes] == ["half"]
    assert cfg.recipes[0].data["recipe"][0]["expr"] == "rpm / 2"
    assert cfg.problems == [] and cfg.checks == [] and cfg.views == []
    assert tlmbench.config(tmp_path / "elsewhere").dir is None
    # the recording opened from that folder derives the shared recipes without being told them
    rec = tlmbench.open(data, cache=str(tmp_path / "cache"))
    d = rec.derive()
    assert [c.name for c in d.channels] == ["time", "rpm", "temp", "half"]


def test_arrow_crosses_by_the_c_stream_interface(rec: tlmbench.Recording):
    pa = pytest.importorskip("pyarrow")
    # the PyCapsule interface: pyarrow takes the recording itself, or a stream of some channels
    whole = pa.table(rec)
    assert whole.num_rows == 20000 and whole.column_names == ["time_ns", "time", "rpm", "temp"]
    sub = pa.table(rec.arrow_stream(["rpm"], start="1 s", until="2 s"))
    assert sub.num_rows == 100 and sub.schema.field("rpm").metadata[b"unit"] == b"rpm"
    assert sub.column("time_ns")[0].as_py() == 1_000_000_000
    assert sub.column("rpm").to_pylist() == pytest.approx(rec.read(["rpm"], start="1 s", until="2 s")["rpm"].tolist())
    # to_arrow is the same path
    assert rec.to_arrow(["temp"], until=1).equals(pa.table(rec.arrow_stream(["temp"], until=1)))
    with pytest.raises(IndexError):
        rec.arrow_stream([9])


GOLDEN = ROOT / "cli/tests/golden"


def _same(name: str, got: bytes) -> None:
    """Compares with the stored file `name` (`cli/tests/golden/expected`); `TLMBENCH_BLESS=1` writes it."""
    path = GOLDEN / "expected" / name
    if os.environ.get("TLMBENCH_BLESS"):
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_bytes(got)
        return
    assert path.read_bytes() == got, f"{name} differs from the stored file"


def test_golden_output_is_the_command_lines(tmp_path: Path):
    """D-test-04: what the bindings write is what the command line wrote into the stored files, byte for byte."""
    flights = GOLDEN / "flights"
    good = tlmbench.open(flights / "good.csv", cache=str(tmp_path / "cache"))
    for fmt in ("csv", "parquet"):
        (tmp_path / fmt).mkdir()
        out, _ = good.convert(str(tmp_path / fmt / f"good.{fmt}"), fmt)
        _same(f"convert/{fmt}/good.{fmt}", Path(out).read_bytes())
    # a derived column, two channels, a span: the CLI's `convert -c "battery*,Power" --from 2 --until 4 --expr ...`
    bad = tlmbench.open(flights / "bad.csv", cache=str(tmp_path / "cache"))
    (tmp_path / "some").mkdir()
    out, _ = bad.derive("Power", "battery_v * current_a").convert(str(tmp_path / "some" / "bad.csv"), "csv", ["battery_v", "Power"], start=2, until=4)
    _same("convert/some/bad.csv", Path(out).read_bytes())
    # a check set by name from the folder, and a derived recording, as the bindings return them
    _same("python/check_bad.json", (json.dumps(bad.check("Acceptance"), indent=1, sort_keys=True) + "\n").encode())
    d = good.derive("Power", "battery_v * current_a", unit="W").read(["Power"], until=1)
    _same("python/derive_power.json", (json.dumps({k: v.tolist() for k, v in d.items()}, indent=1) + "\n").encode())


def test_times_as_text_name_their_sample_to_the_nanosecond(tmp_path: Path):
    p = tmp_path / "clock.csv"
    p.write_text("time,v\n" + "".join(f"2026-12-24T10:00:00.{ms:03}Z,{ms}\n" for ms in range(1000)))
    rec = tlmbench.open(p, cache=str(tmp_path / "cache"), config=[])
    first = rec.t_first
    # each sample's own time starts a span at that sample (seconds as a float were off by up to 200 ns)
    assert [rec.ns(f"2026-12-24T10:00:00.{ms:03}Z") - first for ms in range(1000)] == [ms * 1_000_000 for ms in range(1000)]
    got = rec.read(["v"], start="2026-12-24T10:00:00.251Z", until="2026-12-24T10:00:00.254Z")
    assert list(got["v"]) == [251, 252, 253]
    # nanoseconds, an offset, no zone (UTC), no seconds; and a span from the first sample
    assert rec.ns("2026-12-24T10:00:00.000000007Z") == first + 7
    assert rec.ns("2026-12-24T12:30:00+02:30") == rec.ns("2026-12-24 10:00:00") == rec.ns("2026-12-24T10:00") == first
    assert (rec.ns("250 ms"), rec.ns("-1.5"), rec.ns(2)) == (first + 250_000_000, first - 1_500_000_000, first + 2_000_000_000)
    with pytest.raises(ValueError):
        rec.ns("soon")
