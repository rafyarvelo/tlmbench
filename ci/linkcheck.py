#!/usr/bin/env python3
"""Checks the links in the repository's Markdown files (`git ls-files '*.md'`).

Fails (exit 1) when a relative link, `[text](path#anchor)` or `[x]: path`, points at a file or folder that doesn't
exist, or at a `#anchor` that matches no heading in the target Markdown file (GitHub's slug rules). A path starting
with `/` is taken from the repository root. Links in fenced code blocks and inline code are skipped.

http(s) and mailto links are skipped unless --external is given: then each http(s) link gets a HEAD request (a GET if
that fails), 10 s timeout; a 429 counts as fine.

Usage: python3 ci/linkcheck.py [--external]
"""
import re
import subprocess
import sys
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
INLINE = re.compile(r"\[(?:[^\]\\]|\\.)*\]\(\s*(<[^>]*>|[^)\s]*)[^)]*\)")
REFDEF = re.compile(r"^ {0,3}\[[^\]]+\]:\s*(<[^>]*>|\S+)")
HEADING = re.compile(r"^ {0,3}#{1,6}\s+(.*?)(?:\s+#+)?\s*$")
FENCE = re.compile(r"^ {0,3}(`{3,}|~{3,})")


def slug(text):
    text = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", text)  # links keep their text
    # HTML tags go, as GitHub drops them; inside a code span `<name>` is text and stays
    parts = re.split(r"(`+[^`]*`+)", text.strip().lower())
    text = "".join(x if x.startswith("`") else re.sub(r"<[^>]+>", "", x) for x in parts).replace("`", "").replace("*", "")
    return re.sub(r"[^\w\- ]", "", text).replace(" ", "-")


def scan(path):
    """Returns (links as (line, target), anchors) for one Markdown file."""
    links, anchors, seen, fence = [], set(), {}, None
    for n, line in enumerate(path.read_text(encoding="utf-8", errors="replace").splitlines(), 1):
        m = FENCE.match(line)
        if m:
            if fence is None:
                fence = m.group(1)[0]
            elif m.group(1)[0] == fence:
                fence = None
            continue
        if fence:
            continue
        h = HEADING.match(line)
        if h:
            s = slug(h.group(1))
            k = seen.get(s, 0)
            seen[s] = k + 1
            anchors.add(s if k == 0 else f"{s}-{k}")
        plain = re.sub(r"(`+).*?\1", "", line)
        for m in INLINE.finditer(plain):
            links.append((n, m.group(1)))
        m = REFDEF.match(plain)
        if m:
            links.append((n, m.group(1)))
    return links, anchors


def check_external(url):
    for method in ("HEAD", "GET"):
        req = urllib.request.Request(url, method=method, headers={"User-Agent": "tlmbench-linkcheck"})
        try:
            with urllib.request.urlopen(req, timeout=10):
                return None
        except urllib.error.HTTPError as e:
            if e.code == 429:
                return None
            err = f"HTTP {e.code}"
        except Exception as e:  # DNS, timeout, TLS
            err = str(getattr(e, "reason", e))
    return err


def main():
    external = "--external" in sys.argv[1:]
    files = subprocess.check_output(
        # the CI container runs as another user than owns the checkout: git refuses it unless told it's safe
        ["git", "-c", "safe.directory=*", "ls-files", "*.md"], cwd=ROOT, text=True
    ).split("\n")
    files = [ROOT / f for f in files if f and (ROOT / f).is_file()]
    cache, bad, total = {}, [], 0

    def info(p):
        if p not in cache:
            cache[p] = scan(p)
        return cache[p]

    for md in files:
        rel = md.relative_to(ROOT)
        for n, target in info(md)[0]:
            target = target.strip("<>")
            if not target:
                continue
            total += 1
            if re.match(r"https?://", target):
                if external and (why := check_external(target)):
                    bad.append(f"{rel}:{n}: {target} ({why})")
                continue
            if re.match(r"[a-z][a-z0-9+.-]*:", target, re.I):  # mailto:, etc.
                continue
            path, _, anchor = target.partition("#")
            path = urllib.parse.unquote(path)
            dest = md if not path else (ROOT / path.lstrip("/") if path.startswith("/") else md.parent / path)
            if not dest.exists():
                bad.append(f"{rel}:{n}: {target} (no such file)")
            elif anchor and dest.suffix == ".md" and dest.is_file():
                if urllib.parse.unquote(anchor).lower() not in info(dest)[1]:
                    bad.append(f"{rel}:{n}: {target} (no such heading)")
    print("\n".join(bad))
    print(f"linkcheck: {len(files)} files, {total} links, {len(bad)} broken")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
