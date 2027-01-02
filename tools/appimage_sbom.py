#!/usr/bin/env python3
"""Writes the software bill of materials of a Linux AppImage's own libraries (CycloneDX 1.6 JSON): the Ubuntu packages
they come from, each with its exact version, its source package and its licences. sbom.cdx.json has what TelemetryBench is
built from (tools/third_party.py); this has what the bundler copied in from the machine it ran on, whose versions only that
machine knows. So the release build runs it right after the bundler, on the same machine. Plain Python 3; needs dpkg-query.

    python3 tools/appimage_sbom.py APPDIR --appimage FILE.AppImage --version 1.1.0 --out LIST.cdx.json

APPDIR is the AppImage unpacked (`--appimage-extract`). Every file in it must be accounted for, or nothing is written and
the run fails with the files it can't place:

- a program or library (ELF) is the installed file of the same name with the same build ID. The bundler strips a library
  and changes where it looks for others, so its bytes differ from Ubuntu's; the build ID the linker gave it stays;
- any other file (typelibs, settings schemas) is the installed file of the same name with the same bytes;
- OURS, WRITTEN and BUNDLER name the rest: TelemetryBench's own files, what the bundler writes, and the parts it adds.

Ubuntu's security notices go by the release of Ubuntu and the source package. The package URLs carry both, where Grype and
others look; Trivy takes them from an operating-system component and from properties of its own, so those are there too
(without them it finds a flaw only in a package named as its source is).
"""
import argparse
import hashlib
import json
import re
import struct
import subprocess
import sys
from fnmatch import fnmatchcase
from pathlib import Path
from urllib.parse import quote

REPO = "https://github.com/rafyarvelo/tlmbench"
# TelemetryBench's own programs, by their exact paths: any other program or library has to be somebody's
OUR_PROGRAMS = ("usr/bin/tlmbench", "usr/bin/tlmbench-app")
# its other files (`*` takes folders too); a program or library here is not taken for ours
OURS = ("usr/lib/TelemetryBench/*", "usr/share/applications/TelemetryBench.desktop", "usr/share/icons/hicolor/*/apps/tlmbench-app.png",
        "TelemetryBench.png")
# what the bundler writes from the files it copied
WRITTEN = ("AppRun", "usr/lib/gdk-pixbuf-2.0/*/loaders.cache", "usr/lib/gio/modules/giomodule.cache", "usr/lib/gtk-3.0/*/immodules.cache",
           "usr/share/glib-2.0/schemas/gschemas.compiled")
# the parts it adds: file -> (name, licence, repository). They name no version, so the list has their checksums
BUNDLER = {
    "AppRun.wrapped": ("AppRun (AppImageKit)", "MIT", "AppImage/AppImageKit"),
    "apprun-hooks/linuxdeploy-plugin-gtk.sh": ("linuxdeploy-plugin-gtk (start-up script)", "MIT", "linuxdeploy/linuxdeploy-plugin-gtk"),
}
# Debian's short names for licences as SPDX has them; a name that isn't here goes into the list as it is written
SPDX = {
    "0bsd": "0BSD", "afl-2.0": "AFL-2.0", "afl-2.1": "AFL-2.1", "apache-2": "Apache-2.0", "apache-2.0": "Apache-2.0",
    "bitstream-vera": "Bitstream-Vera", "boost-1.0": "BSL-1.0", "bsl-1.0": "BSL-1.0", "bsd-2-clause": "BSD-2-Clause",
    "bsd-3-clause": "BSD-3-Clause", "bsd-4-clause": "BSD-4-Clause", "cc-by-3.0": "CC-BY-3.0", "cc-by-sa-3.0": "CC-BY-SA-3.0",
    "cc0": "CC0-1.0", "cc0-1.0": "CC0-1.0", "expat": "MIT", "mit": "MIT", "isc": "ISC", "libpng": "Libpng", "zlib": "Zlib",
    "mpl-1.1": "MPL-1.1", "mpl-2.0": "MPL-2.0", "ofl-1.1": "OFL-1.1", "sil-ofl-1.1": "OFL-1.1", "unlicense": "Unlicense",
    "zpl-2.1": "ZPL-2.1", "fsfap": "FSFAP", "fsful": "FSFUL", "icu": "ICU", "beerware": "Beerware",
}
GNU = re.compile(r"^(l?gpl|gfdl)-([1-3])(?:\.([0-3]))?(\+)?$")
GNU_VERSIONS = {"GPL": ("1.0", "2.0", "3.0"), "LGPL": ("2.0", "2.1", "3.0"), "GFDL": ("1.1", "1.2", "1.3")}


class Package:
    """An installed package, as dpkg has it."""

    def __init__(self, name: str, version: str, source: str, source_version: str, arch: str):
        self.name, self.version, self.source, self.source_version, self.arch = name, version, source, source_version, arch


def build_id(path: Path) -> str | None:
    """An ELF file's build ID in hex, "" for one without, None for a file that isn't ELF."""
    with open(path, "rb") as f:
        head = f.read(64)
        if head[:4] != b"\x7fELF":
            return None
        if len(head) < 64 or head[4] != 2 or head[5] != 1:  # the AppImage is for x86-64: 64-bit, little-endian
            return ""
        phoff = struct.unpack_from("<Q", head, 32)[0]
        phentsize, phnum = struct.unpack_from("<HH", head, 54)
        for i in range(phnum):
            f.seek(phoff + i * phentsize)
            entry = f.read(56)
            if len(entry) < 56:
                return ""
            kind, _, offset, _, _, size = struct.unpack_from("<IIQQQQ", entry)
            if kind != 4:  # PT_NOTE
                continue
            f.seek(offset)
            notes, at = f.read(size), 0
            align = 8 if struct.unpack_from("<Q", entry, 48)[0] == 8 else 4
            while at + 12 <= len(notes):
                namesz, descsz, note = struct.unpack_from("<III", notes, at)
                desc = (at + 12 + namesz + align - 1) // align * align
                if note == 3 and notes[at + 12:at + 12 + namesz] == b"GNU\0":
                    return notes[desc:desc + descsz].hex()
                at = (desc + descsz + align - 1) // align * align
    return ""


def sha256(path: Path) -> str:
    return hashlib.sha256(path.read_bytes()).hexdigest()


def owners(listing: str) -> dict[str, list[tuple[str, str]]]:
    """`dpkg-query -S '*'` as file name -> [(path, package)], the package as dpkg writes it (`name` or `name:arch`)."""
    out: dict[str, list[tuple[str, str]]] = {}
    for line in listing.splitlines():
        who, sep, path = line.partition(": /")
        if not sep or line.startswith(("diversion by ", "local diversion ")):
            continue
        for p in who.split(", "):
            out.setdefault(path.rsplit("/", 1)[-1], []).append(("/" + path, p))
    return out


def packages(listing: str) -> dict[str, Package]:
    """`dpkg-query -W` in FORMAT as the name dpkg writes -> package."""
    out = {}
    for line in listing.splitlines():
        shown, *rest = line.split("\t")
        out[shown] = Package(*rest)
    return out


FORMAT = "${binary:Package}\t${Package}\t${Version}\t${source:Package}\t${source:Version}\t${Architecture}\n"


def dpkg(*args: str) -> str:
    return subprocess.run(["dpkg-query", *args], capture_output=True, text=True, check=True).stdout


def find(appdir: Path, rel: str, installed: dict, root: Path = Path("/")) -> str | None:
    """The package (as dpkg writes it) whose installed file this is, None when it is nobody's."""
    path = appdir / rel
    want = build_id(path)
    same = (lambda p: build_id(p) == want) if want else (lambda p: sha256(p) == sha256(path))
    found = []
    for where, package in installed.get(path.name, ()):
        there = root / where.lstrip("/")
        if not there.is_file() or not same(there):
            continue
        if there.is_symlink():  # libx.so in libx-dev is a link to libx's own file: that package's, where one has it
            real = there.resolve()
            behind = [(w, p) for w, p in installed.get(real.name, ()) if (root / w.lstrip("/")).resolve() == real]
            found += behind or [(where, package)]
        else:
            found.append((where, package))
    # the same file in two packages: the one installed where the AppImage has it, then the first by name
    return min(found, key=lambda f: (not f[0].endswith("/" + rel), f[1]))[1] if found else None


def spdx(name: str) -> str | None:
    """A licence's SPDX identifier from Debian's short name for it, None when there is no exact one."""
    low = name.lower()
    gnu = GNU.match(low)
    if gnu:
        kind, major, minor, later = gnu[1].upper(), gnu[2], gnu[3] or "0", gnu[4]
        if f"{major}.{minor}" not in GNU_VERSIONS[kind]:
            return None
        return f"{kind}-{major}.{minor}-{'or-later' if later else 'only'}"
    return SPDX.get(low)


def is_spdx(name: str) -> bool:
    return name in SPDX.values() or re.fullmatch(r"(L?GPL|GFDL)-[0-9.]+-(only|or-later)", name) is not None


def licences(copyright_file: str) -> list[str]:
    """The licences a Debian copyright file names, for the package's whole source: its `License:` fields (the
    machine-readable form), else the texts it points at in /usr/share/common-licenses. Empty when it has neither."""
    if re.match(r"\s*Format(-Specification)?:", copyright_file, re.I):
        said = re.findall(r"^License:[ \t]*(\S.*?)[ \t]*$", copyright_file, re.M | re.I)
        names = [n for s in said for n in re.split(r",?\s+(?:and/or|and|or)\s+|,\s+(?:and\s+)?|\s*\|\s*", s, flags=re.I)]
    else:
        # "LGPL-2.1" there is a file's name, which doesn't say "or later": kept as Debian's name, not an SPDX identifier
        names = [f"{n} (Debian's common-licenses)" for n in re.findall(r"/usr/share/common-licenses/([A-Za-z]+(?:-[0-9.]*[0-9])?)", copyright_file)]
    return sorted({spdx(n) or n for n in names if n}, key=str.lower)


def runtime(appimage: Path) -> tuple[bytes, str]:
    """The program in front of the AppImage's file system, which mounts it, and the commit it says it was built from."""
    with open(appimage, "rb") as f:
        head = f.read(64)
        if head[:4] != b"\x7fELF":
            sys.exit(f"{appimage}: not an AppImage")
        size = struct.unpack_from("<Q", head, 40)[0] + struct.unpack_from("<H", head, 58)[0] * struct.unpack_from("<H", head, 60)[0]
        f.seek(0)
        program = f.read(size)
    commit = re.search(rb"AppImage/type2-runtime/commit/([0-9a-f]{7,40})", program)
    return program, commit[1].decode() if commit else ""


def purl(p: Package, distro: str) -> str:
    """The package URL: `upstream` is the source package, with its version where that differs."""
    upstream = p.source if p.source_version == p.version else f"{p.source}@{p.source_version}"
    return (f"pkg:deb/ubuntu/{quote(p.name, safe='')}@{quote(p.version, safe='')}"
            f"?arch={p.arch}&distro={distro}&upstream={quote(upstream, safe='')}")


def source_properties(p: Package) -> list[dict]:
    """The source package as Trivy reads it back: its version in Debian's parts, [epoch:]upstream[-revision]."""
    epoch, colon, rest = p.source_version.rpartition(":")
    upstream, dash, revision = rest.rpartition("-")
    parts = {"SrcName": p.source, "SrcVersion": upstream if dash else rest, "SrcRelease": revision if dash else "", "SrcEpoch": epoch if colon else ""}
    return [{"name": f"aquasecurity:trivy:{k}", "value": v} for k, v in parts.items() if v]


def classify(appdir: Path, installed: dict, root: Path = Path("/")) -> tuple[dict[str, list[str]], list[str]]:
    """Package (as dpkg writes it) -> its files in the AppImage, and the files that are nobody's."""
    held: dict[str, list[str]] = {}
    nobody = []
    # in the order of their names as written here: a path's own order differs between systems
    for path in sorted(appdir.rglob("*"), key=lambda p: p.relative_to(appdir).as_posix()):
        if path.is_symlink() or not path.is_file():
            continue
        rel = path.relative_to(appdir).as_posix()
        if fnmatchcase(rel, "usr/share/doc/*/copyright") or rel in BUNDLER or rel in OUR_PROGRAMS:
            continue
        if any(fnmatchcase(rel, p) for p in OURS + WRITTEN) and build_id(path) is None:
            continue
        who = find(appdir, rel, installed, root)
        if who:
            held.setdefault(who, []).append(rel)
        else:
            nobody.append(rel)
    return held, nobody


def bom(appdir: Path, appimage: Path, version: str, held: dict, known: dict[str, Package], distro: str, root: Path = Path("/")) -> dict:
    comps = []
    for shown, files in held.items():
        p = known[shown]
        ref = purl(p, distro)
        text = root / f"usr/share/doc/{p.name}/copyright"
        # without a name to give: where the text is
        where = f"see usr/share/doc/{p.name}/copyright" + ("" if (appdir / f"usr/share/doc/{p.name}/copyright").is_file() else " in Ubuntu's package")
        named = licences(text.read_text(encoding="utf-8", errors="replace")) if text.is_file() else []
        comps.append({
            "type": "library",
            "bom-ref": ref,
            "name": p.name,
            "version": p.version,
            "licenses": [{"license": {"id" if is_spdx(n) else "name": n}} for n in named]
            or [{"license": {"name": where}}],
            "purl": ref,
            "externalReferences": [{"type": "source-distribution", "url": f"https://launchpad.net/ubuntu/+source/{quote(p.source)}/{quote(p.source_version, safe=':+~')}"}],
            "evidence": {"occurrences": [{"location": f} for f in files]},
            "properties": source_properties(p),
        })
    comps.sort(key=lambda c: c["purl"])
    program, commit = runtime(appimage)
    at = f"@{commit}" if commit else ""
    added = [("AppImage runtime", commit, "MIT", "AppImage/type2-runtime", hashlib.sha256(program).hexdigest(), at,
              "The program in front of the AppImage that mounts it, with musl, libfuse, squashfuse, Zstandard, zlib and mimalloc built in")]
    added += [(name, "", lic, repo, sha256(appdir / rel), "", f"{rel}, added by the bundler") for rel, (name, lic, repo) in BUNDLER.items() if (appdir / rel).is_file()]
    for name, v, lic, repo, digest, suffix, what in added:
        ref = f"pkg:github/{repo.lower()}{suffix}"
        comps.append({
            "type": "application", "bom-ref": ref, "name": name, **({"version": v} if v else {}), "description": what,
            "hashes": [{"alg": "SHA-256", "content": digest}], "licenses": [{"license": {"id": lic}}], "purl": ref,
            "externalReferences": [{"type": "vcs", "url": f"https://github.com/{repo}"}],
        })
    system, release = distro.split("-", 1)
    comps.insert(0, {"type": "operating-system", "bom-ref": distro, "name": system, "version": release,
                     "description": "The system these packages are from; the AppImage has only the packages listed"})
    return {
        "bomFormat": "CycloneDX",
        "specVersion": "1.6",
        "version": 1,
        "metadata": {
            "tools": {"components": [{"type": "application", "name": "tools/appimage_sbom.py"}]},
            "component": {
                "type": "application",
                "bom-ref": f"TelemetryBench-{version}-linux-x86_64.AppImage",
                "name": "TelemetryBench AppImage",
                "version": version,
                "description": "What the Linux AppImage takes from Ubuntu and its bundler. What TelemetryBench itself is built from is in the release's "
                               "other list. A package's licences are those its copyright file names for the whole source, its tests and build scripts too.",
                "hashes": [{"alg": "SHA-256", "content": sha256(appimage)}],
                "externalReferences": [{"type": "bom", "url": f"{REPO}/releases/download/v{version}/TelemetryBench-{version}-sbom.cdx.json"}],
            },
        },
        "components": comps,
    }


def distro_of(os_release: str) -> str:
    """`ubuntu-22.04` from /etc/os-release."""
    said = dict(re.findall(r'^(\w+)="?([^"\n]*)"?$', os_release, re.M))
    if said.get("ID") != "ubuntu":
        sys.exit(f"the AppImage's list needs the Ubuntu machine it was built on; this is {said.get('PRETTY_NAME', 'another system')}")
    return f"ubuntu-{said['VERSION_ID']}"


def main() -> int:
    a = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    a.add_argument("appdir", type=Path, help="the AppImage unpacked")
    a.add_argument("--appimage", type=Path, required=True, help="the AppImage itself")
    a.add_argument("--version", required=True, help="TelemetryBench's version")
    a.add_argument("--out", type=Path, required=True, help="the file to write")
    o = a.parse_args()
    if not o.appdir.is_dir():
        sys.exit(f"{o.appdir}: no such folder")
    distro = distro_of(Path("/etc/os-release").read_text(encoding="utf-8"))
    held, nobody = classify(o.appdir, owners(dpkg("-S", "*")))
    if nobody:
        print(f"{len(nobody)} of the AppImage's files belong to no installed package, so the list would leave them out:", file=sys.stderr)
        for f in nobody:
            print(f"  {f}", file=sys.stderr)
        print("A file of TelemetryBench's or the bundler's goes into OURS, WRITTEN or BUNDLER in tools/appimage_sbom.py.", file=sys.stderr)
        return 1
    if not held:
        sys.exit(f"{o.appdir}: nothing of Ubuntu's in there; is it the AppImage unpacked?")
    known = packages(dpkg("-W", "-f", FORMAT))
    out = bom(o.appdir, o.appimage, o.version, held, known, distro)
    o.out.write_bytes((json.dumps(out, indent=1, ensure_ascii=False) + "\n").encode("utf-8"))
    libs = sum(1 for files in held.values() for f in files if build_id(o.appdir / f) is not None)
    print(f"wrote {o.out.name}: {len(held)} Ubuntu packages ({libs} programs and libraries, {sum(map(len, held.values())) - libs} other files)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
