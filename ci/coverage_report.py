#!/usr/bin/env python3
"""Rust coverage per crate, as a Markdown table, from the JSON of `cargo llvm-cov report --json` (`just coverage rust`).

    python3 ci/coverage_report.py rust.json            lines per crate, and the files with the most lines no test ran
    python3 ci/coverage_report.py rust.json --lines    also the numbers of those lines, for every file (or: --lines PATH)
"""
import json
import sys
from collections import defaultdict
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def crate(path):
    parts = path.split("/")
    return parts[1] if parts[0] == "crates" else "/".join(parts[:2]) if parts[0] == "tools" else parts[0]


def missed(segments):
    """The lines no test ran: from a segment [line, column, count, has count, is entry, is gap] of count 0 to the next."""
    lines = set()
    for a, b in zip(segments, segments[1:]):
        if a[3] and not a[5] and a[2] == 0:
            lines.update(range(a[0], max(a[0] + 1, b[0])))
    return sorted(lines)


def ranges(lines):
    out = []
    for n in lines:
        if out and n == out[-1][1] + 1:
            out[-1][1] = n
        else:
            out.append([n, n])
    return ", ".join(str(a) if a == b else f"{a}-{b}" for a, b in out)


def main(argv):
    if not argv:
        sys.exit(__doc__)
    files = {}
    for f in json.loads(Path(argv[0]).read_text())["data"][0]["files"]:
        name = Path(f["filename"])
        name = name.relative_to(ROOT) if name.is_relative_to(ROOT) else name
        files[name.as_posix()] = (f["summary"]["lines"]["covered"], f["summary"]["lines"]["count"], f["segments"])
    crates = defaultdict(lambda: [0, 0])
    for name, (covered, count, _) in files.items():
        for k in (crate(name), "**all**"):
            crates[k][0] += covered
            crates[k][1] += count
    print("Rust coverage: lines\n\n| Crate | Covered | Lines |\n| --- | --- | --- |")
    for k, (covered, count) in sorted(crates.items(), key=lambda c: (c[0] == "**all**", c[0])):
        print(f"| {k} | {100 * covered / max(count, 1):.1f}% | {covered:,} of {count:,} |")
    worst = sorted(files.items(), key=lambda f: f[1][0] - f[1][1])
    if "--lines" in argv:
        only = argv[argv.index("--lines") + 1:]
        print()
        for name, (covered, count, segments) in worst:
            if covered < count and (not only or any(name.startswith(p) for p in only)):
                print(f"- `{name}` ({count - covered}): {ranges(missed(segments))}")
        return
    print("\n| File | Covered | Lines no test ran |\n| --- | --- | --- |")
    for name, (covered, count, _) in worst[:10]:
        if covered < count:
            print(f"| `{name}` | {100 * covered / count:.1f}% | {count - covered} |")


if __name__ == "__main__":
    main(sys.argv[1:])
