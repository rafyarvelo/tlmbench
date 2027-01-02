#!/usr/bin/env python3
"""Says what Grype found in the AppImage's list of Ubuntu packages (tools/appimage_sbom.py), for a person to read: which
packages Ubuntu has a fix for, which a rebuild of the AppImage takes, and how many findings have none yet. It reports and
never fails: the AppImage of a release can't be changed, and the next one is built with Ubuntu's updates.

    grype sbom:LIST.cdx.json -o json > FOUND.json
    python3 tools/appimage_scan.py LIST.cdx.json FOUND.json

Prints Markdown (the Advisories workflow shows it as the run's summary) and, on GitHub, a warning when there is a fix to
take. It does fail when the scan can't be believed: Grype read other packages than the list has, or didn't take them for
Ubuntu's. `just appimage-advisories LIST.cdx.json` runs both.
"""
import json
import os
import sys
from pathlib import Path

RANK = ("Critical", "High", "Medium", "Low", "Negligible", "Unknown")


def rank(severity: str) -> int:
    return RANK.index(severity) if severity in RANK else len(RANK) - 1


def packages(listed: dict) -> set[tuple[str, str]]:
    """The list's Ubuntu packages: (name, version)."""
    return {(c["name"], c["version"]) for c in listed["components"] if c.get("purl", "").startswith("pkg:deb/")}


def check(listed: dict, found: dict) -> str:
    """Why the scan can't be believed, "" when it can."""
    distro = found.get("distro") or {}
    if distro.get("name") != "ubuntu":
        return f"Grype took the list for {distro.get('name') or 'no system it knows'}, not Ubuntu: nothing was compared with Ubuntu's notices"
    other = sorted({(m["artifact"]["name"], m["artifact"]["version"]) for m in found["matches"] if m["artifact"]["type"] == "deb"} - packages(listed))
    if other:
        return f"Grype found something in {other[0][0]} {other[0][1]}, which the list doesn't have"
    return ""


def report(listed: dict, found: dict) -> tuple[str, int]:
    """The findings as Markdown, and how many packages have a fix in Ubuntu."""
    fixed: dict[tuple[str, str], dict] = {}
    waiting: dict[str, set[str]] = {}
    for m in found["matches"]:
        v, a = m["vulnerability"], m["artifact"]
        fix = v.get("fix") or {}
        if fix.get("state") == "fixed":
            row = fixed.setdefault((a["name"], a["version"]), {"ids": {}, "to": set()})
            row["ids"][v["id"]] = v.get("severity", "Unknown")
            row["to"].update(fix.get("versions") or [])
        else:
            waiting.setdefault(v.get("severity", "Unknown"), set()).add(v["id"])
    of = listed["metadata"]["component"]
    debs = len(packages(listed))
    lines = [f"## The AppImage's Ubuntu packages: {of['name']} {of['version']}", ""]
    if fixed:
        n = len({i for r in fixed.values() for i in r["ids"]})
        lines += [f"Ubuntu has fixed {n} of the findings, in {len(fixed)} of its {debs} packages. An AppImage built now takes them.", "",
                  "| Package | In the AppImage | Fixed in | Worst | Findings |", "| --- | --- | --- | --- | --- |"]
        for (name, version), r in sorted(fixed.items(), key=lambda x: (min(rank(s) for s in x[1]["ids"].values()), x[0])):
            worst = min(r["ids"].values(), key=rank)
            lines.append(f"| {name} | {version} | {', '.join(sorted(r['to'])) or 'a newer one'} | {worst} | {', '.join(sorted(r['ids']))} |")
    else:
        lines.append(f"Nothing in its {debs} packages has a fix in Ubuntu that the AppImage lacks.")
    if waiting:
        n = len(set().union(*waiting.values()))
        by = ", ".join(f"{len(waiting[s])} {s.lower()}" for s in sorted(waiting, key=rank))
        lines += ["", f"{n} more are known with no fix from Ubuntu for this release ({by})."]
    return "\n".join(lines) + "\n", len(fixed)


def main() -> int:
    if len(sys.argv) != 3:
        sys.exit(__doc__)
    listed, found = (json.loads(Path(p).read_text(encoding="utf-8")) for p in sys.argv[1:])
    wrong = check(listed, found)
    if wrong:
        print(wrong, file=sys.stderr)
        return 1
    text, fixable = report(listed, found)
    print(text, end="")
    if fixable and os.environ.get("GITHUB_ACTIONS"):
        print(f"::warning title=AppImage::Ubuntu has fixes for {fixable} of the packages in the AppImage; the next build takes them", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
