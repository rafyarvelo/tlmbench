#!/usr/bin/env python3
"""The app's self-test in its real window (D-test-05; app/ui/src/selftest.ts), as `just app-selftest` runs it.

Writes a small recording, starts the app with TLMBENCH_SELFTEST naming it (Linux without a display: under xvfb-run),
waits up to 5 minutes, prints each check and the webview it ran in, and exits 0 when every check passed.

Usage: python3 tools/selftest.py [path of tlmbench-app]   (default: target/debug/tlmbench-app[.exe])
Plain Python 3, no packages.
"""
import json
import math
import os
import platform
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def main(argv):
    app = Path(argv[0]) if argv else next((p for p in (ROOT / "target/debug/tlmbench-app", ROOT / "target/debug/tlmbench-app.exe") if p.exists()), None)
    if app is None or not app.exists():
        print("selftest: no app (build it with `just app-build`)")
        return 2
    with tempfile.TemporaryDirectory() as d:
        csv = Path(d) / "selftest.csv"
        rows = ["time,volts [V],amps [A],temp [C]"]
        rows += [f"{i / 100:.2f},{12 + math.sin(i / 40):.4f},{2 + math.cos(i / 23):.4f},{20 + i / 1000:.3f}" for i in range(20000)]
        csv.write_text("\n".join(rows) + "\n")
        cmd = [str(app)]
        if platform.system() == "Linux" and not os.environ.get("DISPLAY") and shutil.which("xvfb-run"):
            cmd = ["xvfb-run", "-a", *cmd]
        env = {**os.environ, "TLMBENCH_SELFTEST": str(csv)}
        try:
            out = subprocess.run(cmd, env=env, capture_output=True, text=True, timeout=300)
        except subprocess.TimeoutExpired as e:
            print("FAIL the self-test took over 5 minutes")
            print((e.stdout or b"").decode(errors="replace") if isinstance(e.stdout, bytes) else (e.stdout or ""))
            return 1
    # the report is the JSON object gate_report prints last
    text = out.stdout
    start = text.rfind("\n{\n") + 1 if "\n{\n" in text else text.find("{")
    try:
        report = json.loads(text[start:])
    except ValueError:
        print(f"FAIL no report (exit {out.returncode})\n--- stdout\n{text}\n--- stderr\n{out.stderr[-4000:]}")
        return 1
    for c in report["checks"]:
        print(f"{'ok  ' if c['ok'] else 'FAIL'} {c['name']} ({c['ms']} ms){'' if c['ok'] else ': ' + json.dumps(c.get('detail'))}")
    print(f"webview: {report['userAgent']}\nrenderer: {report['renderer']}")
    ok = report["pass"] and out.returncode == 0
    print("self-test passed" if ok else f"self-test failed (exit {out.returncode})")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
