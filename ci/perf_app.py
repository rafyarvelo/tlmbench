#!/usr/bin/env python3
"""Release-app measurements that need the real window (the design's budgets; docs/developers/gates.md, "Perf").

    python3 ci/perf_app.py table  [--file F]   scroll a table of a million rows by script: 60 fps (S4.2-17)
    python3 ci/perf_app.py gauges [--file F]   a Gauges pane of 100 widgets, the view moving: under 2 ms a frame (S5.4-12)
    python3 ci/perf_app.py ram    [--file F]   the app's memory when idle, every process of it (D-perf-02)

Each writes a recording first if no --file is given (into $TLMBENCH_DATA, deleted afterwards), runs the release app
(target/release/tlmbench-app) with the window visible and caffeinate holding the display awake, and prints its JSON
report. The exit code is 0 on a pass. A run with the window hidden is reported as invalid."""
import argparse, json, os, shutil, subprocess, sys, tempfile, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = os.path.join(ROOT, "target", "release")


def gen(out, name, args):
    subprocess.run([os.path.join(BIN, "tlmbench-gen"), *args, "--out", out, "--name", name], check=True, stdout=subprocess.DEVNULL)
    return os.path.join(out, name + ".tlm")


def run_gate(mode, file):
    env = dict(os.environ, TLMBENCH_GATEPERF=file, TLMBENCH_GATEPERF_MODE=mode)
    out = subprocess.run(["caffeinate", "-d", os.path.join(BIN, "tlmbench-app")], env=env, capture_output=True, text=True).stdout
    try:
        return json.loads(out[out.index("{"):])
    except ValueError:
        return {"pass": False, "error": "no report from the app", "output": out[-2000:]}


def tree_rss_mb(pid):
    """Resident memory (MB) of a process and all its descendants (the webview's helpers are children of the app)."""
    rows = subprocess.run(["ps", "-axo", "pid=,ppid=,rss="], capture_output=True, text=True).stdout.split("\n")
    kids, rss = {}, {}
    for r in rows:
        p = r.split()
        if len(p) == 3:
            kids.setdefault(int(p[1]), []).append(int(p[0]))
            rss[int(p[0])] = int(p[2])
    todo, total, procs = [pid], 0, 0
    while todo:
        q = todo.pop()
        total += rss.get(q, 0)
        procs += q in rss
        todo += kids.get(q, [])
    return total / 1024, procs


def webkit_rss_mb(pid):
    """WebKit's helper processes belong to the app's XPC services, not its process tree: sum those started since."""
    out = subprocess.run(["ps", "-axo", "pid=,rss=,comm="], capture_output=True, text=True).stdout.split("\n")
    return sum(int(r.split(None, 2)[1]) for r in out if "com.apple.WebKit." in r and r.strip()) / 1024


def ram(file):
    env = dict(os.environ)
    app = subprocess.Popen([os.path.join(BIN, "tlmbench-app"), *([file] if file else [])], env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        before = webkit_rss_mb(app.pid)
        samples = []
        time.sleep(15)  # settle: the window, the webview, the first session
        for _ in range(12):
            time.sleep(5)
            mb, n = tree_rss_mb(app.pid)
            samples.append({"app_mb": round(mb), "app_processes": n, "webkit_mb": round(webkit_rss_mb(app.pid))})
        return {"gate": "Perf: idle memory", "file_open": bool(file), "samples": samples,
                "webkit_before_launch_mb": round(before)}
    finally:
        app.terminate()


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("mode", choices=["table", "gauges", "ram"])
    ap.add_argument("--file")
    ap.add_argument("--zoom", help="gauges: page zoom to hold (default: zoomed out until all 100 cards are on screen); table: all puts every channel in the table, not 8")
    a = ap.parse_args()
    data = os.environ.get("TLMBENCH_DATA", os.path.expanduser("~/tlmbench-data"))
    os.makedirs(data, exist_ok=True)
    tmp = tempfile.mkdtemp(prefix="perf-", dir=data)
    try:
        if a.mode == "ram":
            report = ram(a.file)
            print(json.dumps(report, indent=2))
            return
        file = a.file or (gen(tmp, "perf-table", ["--samples", "5M", "--channels", "20", "--format", "tlm"]) if a.mode == "table"
                          else gen(tmp, "perf-gauges", ["--samples", "2M", "--channels", "100", "--format", "tlm"]))
        report = run_gate(a.mode + (f":{a.zoom}" if a.zoom else ""), file)
        print(json.dumps(report, indent=2))
        sys.exit(0 if report.get("pass") else 1)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    main()
