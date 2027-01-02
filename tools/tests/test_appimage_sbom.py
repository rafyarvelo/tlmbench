"""tools/appimage_sbom.py: each file of an AppImage to its Ubuntu package, and the list written from that. The machine it
runs on is made up (a folder with installed files and dpkg's answers), but for the last test, which asks the real dpkg."""
import json
import shutil
import struct
import subprocess
import sys
from pathlib import Path

import pytest

TOOLS = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(TOOLS))
import appimage_sbom as tool  # noqa: E402

LIB = "usr/lib/x86_64-linux-gnu"


def elf(build_id: str, rest: bytes = b"", before: bytes = b"", bits: int = 2) -> bytes:
    """A 64-bit ELF file that is a header, one note segment (`before`, then the build ID) and `rest`."""
    notes = before
    if build_id:
        raw = bytes.fromhex(build_id)
        notes += struct.pack("<III", 4, len(raw), 3) + b"GNU\0" + raw + b"\0" * (-len(raw) % 4)
    head = struct.pack("<4sBBB9xHHIQQQIHHHHHH", b"\x7fELF", bits, 1, 1, 3, 62, 1, 0, 64, 0, 0, 64, 56, 1, 64, 0, 0)
    return head + struct.pack("<IIQQQQQQ", 4, 4, 120, 0, 0, len(notes), len(notes), 4) + notes + rest


def put(root: Path, files: dict) -> None:
    for name, data in files.items():
        p = root / name
        p.parent.mkdir(parents=True, exist_ok=True)
        p.write_bytes(data if isinstance(data, bytes) else data.encode())


def link(path: Path, to: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    try:
        path.symlink_to(to)
    except OSError:
        pytest.skip("this system doesn't let a test make links")


@pytest.fixture
def machine(tmp_path):
    """An AppImage's folder, the machine's root, and dpkg's file list."""
    app, root = tmp_path / "app", tmp_path / "root"
    app.mkdir(), root.mkdir()
    return app, root


def test_build_id_is_read_and_told_from_none(tmp_path):
    other = struct.pack("<III", 4, 4, 1) + b"GNU\0" + b"\1\0\0\0"  # an ABI note in front of it, as Ubuntu's files have
    put(tmp_path, {"lib": elf("ab" * 20), "second": elf("cd" * 20, before=other), "none": elf(""), "text": "hello", "short": b"\x7fELF", "empty": b"",
                   "small": elf("ab" * 20, bits=1)})
    got = {n: tool.build_id(tmp_path / n) for n in ("lib", "second", "none", "text", "short", "empty", "small")}
    assert got == {"lib": "ab" * 20, "second": "cd" * 20, "none": "", "text": None, "short": "", "empty": None, "small": ""}


def test_dpkg_answers():
    got = tool.owners("liba:amd64: /usr/lib/liba.so.1\nliba:amd64, liba:i386: /usr/share/doc/liba/copyright\n"
                      "diversion by dash from: /bin/sh\nlocal diversion from: /bin/x\nodd: no path\n")
    assert got == {"liba.so.1": [("/usr/lib/liba.so.1", "liba:amd64")],
                   "copyright": [("/usr/share/doc/liba/copyright", "liba:amd64"), ("/usr/share/doc/liba/copyright", "liba:i386")]}
    p = tool.packages("liba:amd64\tliba\t1:1.0-1\tasrc\t1.0-1\tamd64\n")["liba:amd64"]
    assert (p.name, p.version, p.source, p.source_version, p.arch) == ("liba", "1:1.0-1", "asrc", "1.0-1", "amd64")


def test_a_library_the_bundler_changed_is_still_its_packages(machine):
    app, root = machine
    put(app, {"usr/lib/liba.so.1": elf("aa" * 20, b"stripped, with another search path")})
    put(root, {f"{LIB}/liba.so.1": elf("aa" * 20, b"as Ubuntu built it")})
    held, nobody = tool.classify(app, tool.owners(f"liba:amd64: /{LIB}/liba.so.1"), root)
    assert (held, nobody) == ({"liba:amd64": ["usr/lib/liba.so.1"]}, [])


def test_what_is_nobodys_is_named(machine):
    app, root = machine
    put(app, {
        "usr/lib/liba.so.1": elf("aa" * 20),  # another build than the one installed
        "usr/lib/libgone.so.2": elf("bb" * 20),  # no package has one
        "usr/lib/libnoid.so": elf("", b"x"),  # without a build ID the bytes decide
        "usr/lib/TelemetryBench/plugins/libhidden.so": elf("cc" * 20),  # a library in our folder isn't ours for that
        "usr/lib/girepository-1.0/A-1.0.typelib": "changed",
        "usr/share/new/file": "new",
    })
    put(root, {f"{LIB}/liba.so.1": elf("ee" * 20), f"{LIB}/libnoid.so": elf("", b"y"), f"{LIB}/girepository-1.0/A-1.0.typelib": "original"})
    listing = f"liba:amd64: /{LIB}/liba.so.1\nlibnoid: /{LIB}/libnoid.so\ngir-a: /{LIB}/girepository-1.0/A-1.0.typelib\nliblost: /{LIB}/libgone.so.2"
    held, nobody = tool.classify(app, tool.owners(listing), root)
    assert held == {}
    assert nobody == ["usr/lib/TelemetryBench/plugins/libhidden.so", "usr/lib/girepository-1.0/A-1.0.typelib", "usr/lib/liba.so.1", "usr/lib/libgone.so.2",
                      "usr/lib/libnoid.so", "usr/share/new/file"]


def test_ours_and_the_bundlers_are_told_apart(machine):
    app, root = machine
    put(app, {
        "usr/bin/tlmbench": elf("11" * 20), "usr/bin/tlmbench-app": elf("22" * 20), "usr/lib/TelemetryBench/plugins/template/src/lib.rs": "//",
        "usr/share/applications/TelemetryBench.desktop": "x", "usr/share/icons/hicolor/1024x1024/apps/tlmbench-app.png": "x", "TelemetryBench.png": "x",
        "AppRun": "#!", "AppRun.wrapped": elf(""), "apprun-hooks/linuxdeploy-plugin-gtk.sh": "#!",
        "usr/lib/gtk-3.0/3.0.0/immodules.cache": "x", "usr/share/glib-2.0/schemas/gschemas.compiled": "x", "usr/share/doc/liba/copyright": "x",
    })
    assert tool.classify(app, {}, root) == ({}, [])
    put(app, {"usr/bin/helper": elf("33" * 20), "apprun-hooks/other.sh": "#!"})
    assert tool.classify(app, {}, root) == ({}, ["apprun-hooks/other.sh", "usr/bin/helper"])


def test_a_dev_packages_link_is_the_librarys_own_package(machine):
    app, root = machine
    put(app, {"usr/lib/liba.so": elf("aa" * 20)})
    put(root, {f"{LIB}/liba.so.1.0": elf("aa" * 20)})
    link(root / LIB / "liba.so", "liba.so.1.0")
    link(app / "usr/lib/liba.so.9", "liba.so")  # links inside the AppImage aren't files of their own
    listing = f"liba-dev:amd64: /{LIB}/liba.so\nliba1:amd64: /{LIB}/liba.so.1.0"
    assert tool.classify(app, tool.owners(listing), root) == ({"liba1:amd64": ["usr/lib/liba.so"]}, [])
    # a link to a file that no package has stays the link's package
    assert tool.classify(app, tool.owners(listing.split("\n")[0]), root) == ({"liba-dev:amd64": ["usr/lib/liba.so"]}, [])


def test_the_same_file_in_two_packages(machine):
    app, root = machine
    put(app, {"usr/share/glib-2.0/schemas/a.xml": "same"})
    put(root, {"usr/share/a/a.xml": "same", "usr/share/glib-2.0/schemas/a.xml": "same"})
    listing = "aaa: /usr/share/a/a.xml\nzzz: /usr/share/glib-2.0/schemas/a.xml"
    assert tool.classify(app, tool.owners(listing), root)[0] == {"zzz": ["usr/share/glib-2.0/schemas/a.xml"]}


@pytest.mark.parametrize("debian, want", [
    ("LGPL-2.1+", "LGPL-2.1-or-later"), ("LGPL-2+", "LGPL-2.0-or-later"), ("GPL-3", "GPL-3.0-only"), ("GPL-2.0+", "GPL-2.0-or-later"), ("GFDL-1.3", "GFDL-1.3-only"),
    ("GFDL-3", None), ("Expat", "MIT"), ("BSD-3-clause", "BSD-3-Clause"), ("GPL-3+ with Autoconf exception", None), ("Chromium", None),
])
def test_debians_names_in_spdx(debian, want):
    assert tool.spdx(debian) == want
    assert want is None or tool.is_spdx(want)


def test_licences_of_a_copyright_file():
    machine_readable = "Format: https://www.debian.org/doc/x/\n\nFiles: *\nLicense: LGPL-2.1+ or MPL-1.1\n\nFiles: a\nLicense: Expat\n text\n\nLicense:\n text\n" \
                       "Files: b\nLicense: libpng OR Apache-2.0, and Odd-one\n"
    assert tool.licences(machine_readable) == ["Apache-2.0", "LGPL-2.1-or-later", "Libpng", "MIT", "MPL-1.1", "Odd-one"]
    assert tool.licences("It is free.\nSee /usr/share/common-licenses/LGPL-2.1.\nand `/usr/share/common-licenses/GPL'") == [
        "GPL (Debian's common-licenses)", "LGPL-2.1 (Debian's common-licenses)"]
    assert tool.licences("Permission is granted") == []


def appimage(path: Path, commit: str = "fedfad5") -> bytes:
    """A file with the runtime's program (a header that says where it ends, and its text) and something behind it."""
    text = f"https://github.com/AppImage/type2-runtime/commit/{commit}\0".encode() if commit else b"nothing\0"
    head = struct.pack("<4sBBB9xHHIQQQIHHHHHH", b"\x7fELF", 2, 1, 1, 3, 62, 1, 0, 0, 64 + len(text), 0, 64, 56, 0, 64, 2, 0)
    program = head + text + b"\0" * 128
    path.write_bytes(program + b"hsqs the file system")
    return program


def test_the_list(machine, tmp_path):
    app, root = machine
    program = appimage(tmp_path / "a.AppImage")
    put(app, {"AppRun.wrapped": elf(""), "usr/lib/liba.so.1": elf("aa" * 20)})
    put(root, {"usr/share/doc/liba1/copyright": "Format: x\nLicense: LGPL-2.1+\nLicense: Odd"})
    known = {"liba1:amd64": tool.Package("liba1", "2:1.0+b-3ubuntu1", "liba", "2:1.0+b-3ubuntu1", "amd64"),
             "libudev:amd64": tool.Package("libudev", "1:237-2build1", "libudev-src", "237", "amd64")}
    got = tool.bom(app, tmp_path / "a.AppImage", "1.2.3", {"libudev:amd64": ["usr/lib/u"], "liba1:amd64": ["usr/lib/liba.so.1"]}, known, "ubuntu-22.04", root)
    assert got["metadata"]["component"]["hashes"][0]["content"] == tool.sha256(tmp_path / "a.AppImage")
    assert got["metadata"]["component"]["externalReferences"][0]["url"].endswith("/v1.2.3/TelemetryBench-1.2.3-sbom.cdx.json")
    system, a, u, runtime, apprun = got["components"]
    assert (system["type"], system["name"], system["version"]) == ("operating-system", "ubuntu", "22.04")
    assert a["purl"] == "pkg:deb/ubuntu/liba1@2%3A1.0%2Bb-3ubuntu1?arch=amd64&distro=ubuntu-22.04&upstream=liba"
    assert a["licenses"] == [{"license": {"id": "LGPL-2.1-or-later"}}, {"license": {"name": "Odd"}}]
    assert a["evidence"]["occurrences"] == [{"location": "usr/lib/liba.so.1"}]
    assert {p["name"].rsplit(":", 1)[1]: p["value"] for p in a["properties"]} == {"SrcName": "liba", "SrcVersion": "1.0+b", "SrcRelease": "3ubuntu1", "SrcEpoch": "2"}
    # a source of another version is in the package URL with it; one without a revision has none
    assert u["purl"].endswith("&upstream=libudev-src%40237")
    assert {p["name"].rsplit(":", 1)[1]: p["value"] for p in u["properties"]} == {"SrcName": "libudev-src", "SrcVersion": "237"}
    assert u["licenses"] == [{"license": {"name": "see usr/share/doc/libudev/copyright in Ubuntu's package"}}]
    assert (runtime["version"], runtime["purl"]) == ("fedfad5", "pkg:github/appimage/type2-runtime@fedfad5")
    assert runtime["hashes"][0]["content"] == tool.hashlib.sha256(program).hexdigest()
    assert apprun["hashes"][0]["content"] == tool.sha256(app / "AppRun.wrapped") and "version" not in apprun
    # one whose text is in the AppImage points there
    put(app, {"usr/share/doc/libudev/copyright": "Permission is granted"})
    u = tool.bom(app, tmp_path / "a.AppImage", "1.2.3", {"libudev:amd64": ["usr/lib/u"]}, known, "ubuntu-22.04", root)["components"][1]
    assert u["licenses"] == [{"license": {"name": "see usr/share/doc/libudev/copyright"}}]
    refs = [c["bom-ref"] for c in got["components"]]
    assert len(refs) == len(set(refs))


def test_a_runtime_that_names_no_commit(tmp_path):
    appimage(tmp_path / "a.AppImage", "")
    assert tool.runtime(tmp_path / "a.AppImage")[1] == ""
    (tmp_path / "b").write_bytes(b"not one" * 20)
    with pytest.raises(SystemExit):
        tool.runtime(tmp_path / "b")


def test_only_on_ubuntu():
    assert tool.distro_of('NAME="Ubuntu"\nID=ubuntu\nVERSION_ID="22.04"\n') == "ubuntu-22.04"
    with pytest.raises(SystemExit, match="Debian"):
        tool.distro_of('PRETTY_NAME="Debian 13"\nID=debian\nVERSION_ID="13"\n')


def real_library() -> tuple[str, str] | None:
    """A library this machine has from a package, and the package: zlib, which every Ubuntu has."""
    if not shutil.which("dpkg-query") or "ID=ubuntu" not in Path("/etc/os-release").read_text():
        return None
    got = subprocess.run(["dpkg-query", "-S", "*/libz.so.1"], capture_output=True, text=True).stdout.splitlines()
    return (got[0].split(": ")[1], got[0].split(":")[0]) if got else None


def test_with_the_real_dpkg(tmp_path):
    lib = real_library()
    if not lib:
        pytest.skip("needs Ubuntu")
    app, out = tmp_path / "app", tmp_path / "list.json"
    put(app, {"usr/lib/libz.so.1": Path(lib[0]).read_bytes()})
    if shutil.which("strip"):  # what the bundler does to it
        subprocess.run(["strip", app / "usr/lib/libz.so.1"], check=True)
    appimage(tmp_path / "a.AppImage")
    run = [sys.executable, str(TOOLS / "appimage_sbom.py"), str(app), "--appimage", str(tmp_path / "a.AppImage"), "--version", "1.0.0", "--out", str(out)]
    done = subprocess.run(run, capture_output=True, text=True)
    assert done.returncode == 0, done.stderr
    names = [c["name"] for c in json.loads(out.read_text())["components"]]
    assert names == ["ubuntu", lib[1], "AppImage runtime"]
    # one library more than the packages have: it says which and writes nothing
    out.unlink()
    put(app, {"usr/lib/libextra.so": elf("99" * 20)})
    done = subprocess.run(run, capture_output=True, text=True)
    assert done.returncode == 1 and "usr/lib/libextra.so" in done.stderr and not out.exists()
