#!/usr/bin/env python3
"""Writes THIRD_PARTY_LICENSES.md and sbom.cdx.json (UTF-8, the same bytes on every OS): every crate and npm package the
shipped code is built from, with its licence and the licence texts it ships, and the same list as a software bill of
materials (CycloneDX 1.6 JSON: package URLs, versions, SPDX licence expressions, repositories). Plain Python 3; needs
`cargo` and the UI's node_modules (npm ci in app/ui).

    python3 tools/third_party.py           write them
    python3 tools/third_party.py --check   fail if either is out of date (a dependency changed)

It also keeps copies in python/ of the licences and the notices, which the wheels and the sdist ship, and of the bill of
materials, which python.yml puts in the wheels (neither PEP 639's license-files nor maturin takes a file from outside the
package's folder).

Crates: what the workspace's members (the app, the CLI, the core crates) and the WASM crates (crates/web,
crates/web-parquet: the viewer and browser-only mode) and the Python extension reach through normal dependencies, on any
platform; build scripts' and tests' dependencies are not shipped. npm: the UI's `dependencies` (what Vite bundles into
the app, the viewer and the browser page), with what they depend on, and the devDependencies whose code ends up in the
bundles too (BUNDLED_DEV). Files vendored into the repository rather than installed (VENDORED: the IBM Plex fonts) are
listed by hand, with their licence texts.
"""
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "THIRD_PARTY_LICENSES.md"
SBOM = ROOT / "sbom.cdx.json"
NAMES = ("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")
# crates whose Cargo.toml names a licence file instead of an SPDX expression: the licence that file holds (its text is
# shipped from that file). hdf5-metno-src builds the HDF5 C library into the binaries (BSD-3-Clause, notice required).
LICENSE_FILES = {"hdf5-metno-src": "BSD-3-Clause"}
# devDependencies whose code is compiled into the bundles (Dec 8 licence audit): the Svelte runtime and what it imports
# at run time (clsx, esm-env; its compiler's dependencies don't ship), and Vite's module-preload helper
BUNDLED_DEV = ("svelte", "clsx", "esm-env", "vite")
# files vendored into the repository: (name, version) -> (licence, repository, folder, its licence files), every file
# of the folder whose name is listed shipped as a licence text
VENDORED = {
    ("IBM Plex Sans and IBM Plex Mono (fonts)", "Google Fonts subsets"):
        ("OFL-1.1", "https://github.com/IBM/plex", "app/ui/src/fonts", ("OFL.txt",)),
    # the printable check report's, embedded in the PDFs it writes: the package's WOFF files as they are
    ("IBM Plex Sans Regular and SemiBold (fonts, @ibm/plex-sans)", "2.0.0"):
        ("OFL-1.1", "https://github.com/IBM/plex", "crates/export/fonts", ("OFL.txt",)),
}
# each one's package URL in the bill of materials
VENDORED_PURL = {("IBM Plex Sans Regular and SemiBold (fonts, @ibm/plex-sans)", "2.0.0"): "pkg:npm/%40ibm/plex-sans@2.0.0"}


def texts(folder: Path, license_file: str = "", names: tuple = ()) -> list[tuple[str, str]]:
    found = []
    if names:  # a vendored folder: exactly these files
        return [(n, (folder / n).read_text(encoding="utf-8").strip()) for n in names]
    files = sorted(folder.iterdir()) if folder.is_dir() else []
    if license_file and (folder / license_file).is_file() and (folder / license_file).parent != folder:
        files.append(folder / license_file)  # a licence file in a subfolder (a bundled C library's)
    for p in files:
        if p.is_file() and p.name.upper().startswith(NAMES):
            try:
                found.append((p.name, p.read_text(encoding="utf-8", errors="replace").strip()))
            except OSError:
                pass
    return found


def crates(manifest: Path) -> dict:
    meta = json.loads(subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked", "--manifest-path", str(manifest)],
        capture_output=True, text=True, encoding="utf-8", check=True, cwd=ROOT).stdout)
    pkgs = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    ours = set(meta["workspace_members"])
    seen, todo = set(), list(ours)
    while todo:
        i = todo.pop()
        if i in seen:
            continue
        seen.add(i)
        for d in nodes[i]["deps"]:
            if any(k["kind"] is None for k in d["dep_kinds"]):
                todo.append(d["pkg"])
    out = {}
    for i in seen - ours:
        p = pkgs[i]
        if p["source"] is None:  # a path crate of this repository (tools, plugins, shims)
            continue
        lic = p.get("license") or LICENSE_FILES.get(p["name"])
        if not lic and p.get("license_file"):
            sys.exit(f"{p['name']}: names only a licence file ({p['license_file']}); add its licence to LICENSE_FILES")
        out[(p["name"], p["version"])] = (lic or "see its texts", p.get("repository") or "", Path(p["manifest_path"]).parent,
                                          p.get("license_file") or "")
    return out


def npm() -> dict:
    ui = ROOT / "app/ui"
    want = list(json.loads((ui / "package.json").read_text(encoding="utf-8")).get("dependencies", {}))
    out, todo = {}, [(n, True) for n in want] + [(n, False) for n in BUNDLED_DEV]
    while todo:
        name, walk = todo.pop()
        d = ui / "node_modules" / name
        pj = d / "package.json"
        if not pj.exists():
            sys.exit(f"{name}: not in app/ui/node_modules (npm ci in app/ui first)")
        m = json.loads(pj.read_text(encoding="utf-8"))
        key = (m["name"], m["version"])
        if key in out:
            continue
        lic = m.get("license") or (m.get("licenses") or [{}])[0].get("type") or "see its texts"
        repo = m.get("repository")
        out[key] = (lic, repo.get("url", "") if isinstance(repo, dict) else (repo or ""), d, "")
        if walk:
            todo += [(n, True) for n in m.get("dependencies", {})]
    return out


def shipped() -> tuple[dict, dict]:
    rust = {}
    for manifest in ("Cargo.toml", "crates/web/Cargo.toml", "crates/web-parquet/Cargo.toml", "python/Cargo.toml"):
        rust.update(crates(ROOT / manifest))
    return rust, npm()


def spdx(lic: str) -> str:
    """Cargo's older `MIT/Apache-2.0` as the SPDX expression it means."""
    return " OR ".join(p.strip() for p in lic.split("/")) if "/" in lic else lic


def sbom(rust: dict, js: dict) -> str:
    """The shipped packages as a CycloneDX 1.6 bill of materials (no timestamp or serial number: the same bytes for the
    same dependencies, so `--check` can hold it current)."""
    version = re.search(r'\[workspace\.package\][^\[]*?^version = "([^"]+)"', (ROOT / "Cargo.toml").read_text(encoding="utf-8"), re.M).group(1)

    def lic(l: str) -> list:
        return [{"license": {"name": l}}] if l == "see its texts" else [{"expression": spdx(l)}]

    def comp(purl: str, n: str, v: str, l: str, repo: str) -> dict:
        c = {"type": "library", "bom-ref": purl, "name": n, "version": v, "purl": purl, "licenses": lic(l)}
        if repo:
            c["externalReferences"] = [{"type": "vcs", "url": repo.removeprefix("git+")}]
        return c

    comps = [comp(f"pkg:cargo/{n}@{v}", n, v, l, r) for (n, v), (l, r, *_) in sorted(rust.items())]
    comps += [comp(f"pkg:npm/{n.replace('@', '%40', 1) if n.startswith('@') else n}@{v}", n, v, l, r) for (n, v), (l, r, *_) in sorted(js.items())]
    comps += [comp(VENDORED_PURL.get((n, v), "pkg:github/ibm/plex"), n, v, l, r) for (n, v), (l, r, *_) in sorted(VENDORED.items())]
    bom = {
        "bomFormat": "CycloneDX",
        "specVersion": "1.6",
        "version": 1,
        "metadata": {
            "tools": {"components": [{"type": "application", "name": "tools/third_party.py"}]},
            "component": {
                "type": "application",
                "bom-ref": f"pkg:github/rafyarvelo/tlmbench@v{version}",
                "name": "TelemetryBench",
                "version": version,
                "licenses": [{"expression": "MIT OR Apache-2.0"}],
                "externalReferences": [{"type": "vcs", "url": "https://github.com/rafyarvelo/tlmbench"}],
            },
        },
        "components": comps,
    }
    return json.dumps(bom, indent=1, ensure_ascii=False) + "\n"


def render(rust: dict, js: dict) -> str:
    lines = [
        "# Third-party licences",
        "",
        "TelemetryBench is licensed under the MIT License (`LICENSE-MIT`) or the Apache License 2.0 (`LICENSE-APACHE`),",
        "at your choice. It is built with the open-source software below; each is listed with its licence and the licence",
        "texts it ships. Written by `tools/third_party.py`.",
        "",
        "| Package | Version | Licence |",
        "| --- | --- | --- |",
    ]
    for (n, v), (lic, *_) in sorted(rust.items()):
        lines.append(f"| {n} (Rust) | {v} | {lic} |")
    for (n, v), (lic, *_) in sorted(js.items()):
        lines.append(f"| {n} (npm) | {v} | {lic} |")
    for (n, v), (lic, *_) in sorted(VENDORED.items()):
        lines.append(f"| {n} | {v} | {lic} |")
    # each distinct text once, with the packages that ship it
    by_text: dict[str, list[str]] = {}
    for kind, table in (("Rust", rust), ("npm", js)):
        for (n, v), (_, _, folder, license_file) in sorted(table.items()):
            for _, t in texts(folder, license_file):
                by_text.setdefault(t, []).append(f"{n} {v}")
    for (n, v), (_, _, folder, names) in sorted(VENDORED.items()):
        for _, t in texts(ROOT / folder, names=names):
            by_text.setdefault(t, []).append(n)
    lines += ["", "## Licence texts", ""]
    for t, who in sorted(by_text.items(), key=lambda x: x[1][0].lower()):
        lines += [f"### {', '.join(who)}", "", "```", t, "```", ""]
    return "\n".join(lines).rstrip() + "\n"


def main() -> int:
    rust, js = shipped()
    notices = render(rust, js)
    bom = sbom(rust, js)
    files = {OUT: notices, SBOM: bom, ROOT / "python" / OUT.name: notices, ROOT / "python" / SBOM.name: bom}
    for name in ("LICENSE-MIT", "LICENSE-APACHE"):
        files[ROOT / "python" / name] = (ROOT / name).read_bytes().decode("utf-8")
    if "--check" in sys.argv:
        stale = [str(p.relative_to(ROOT)) for p, text in files.items() if not p.exists() or p.read_bytes().decode("utf-8") != text]
        if stale:
            print(f"{', '.join(stale)} out of date: python3 tools/third_party.py")
            return 1
        return 0
    for p, text in files.items():
        p.write_bytes(text.encode("utf-8"))  # UTF-8 and \n on every OS
        print(f"wrote {p.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
