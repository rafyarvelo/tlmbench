"""tools/appimage_scan.py: Grype's findings on an AppImage's list as a summary, and the scans it doesn't believe."""
import json
import os
import subprocess
import sys
from pathlib import Path

TOOLS = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(TOOLS))
import appimage_scan as tool  # noqa: E402

LISTED = {"metadata": {"component": {"name": "TelemetryBench AppImage", "version": "1.2.0"}}, "components": [
    {"name": "ubuntu", "version": "22.04", "type": "operating-system"},
    {"name": "liba", "version": "1-1", "purl": "pkg:deb/ubuntu/liba@1-1"},
    {"name": "libb", "version": "2-1", "purl": "pkg:deb/ubuntu/libb@2-1"},
    {"name": "AppImage runtime", "version": "fedfad5", "purl": "pkg:github/appimage/type2-runtime@fedfad5"}]}


def match(name, version, cve, severity, state="not-fixed", to=()):
    return {"vulnerability": {"id": cve, "severity": severity, "fix": {"state": state, "versions": list(to)}}, "artifact": {"name": name, "version": version, "type": "deb"}}


def scan(*matches, distro="ubuntu"):
    return {"distro": {"name": distro, "version": "22.04"}, "matches": list(matches)}


def test_what_a_rebuild_takes_comes_first_and_the_worst_on_top():
    text, fixable = tool.report(LISTED, scan(
        match("liba", "1-1", "CVE-1", "Low", "fixed", ["1-2"]), match("libb", "2-1", "CVE-2", "High", "fixed", ["2-3"]),
        match("libb", "2-1", "CVE-3", "Medium", "fixed", ["2-3"]), match("liba", "1-1", "CVE-4", "Medium"), match("libb", "2-1", "CVE-4", "Medium"),
        match("libb", "2-1", "CVE-5", "Negligible", "wont-fix")))
    assert fixable == 2
    assert "fixed 3 of the findings, in 2 of its 2 packages" in text
    rows = [line for line in text.splitlines() if line.startswith("| lib")]
    assert rows == ["| libb | 2-1 | 2-3 | High | CVE-2, CVE-3 |", "| liba | 1-1 | 1-2 | Low | CVE-1 |"]
    # the same flaw in two packages is one
    assert "2 more are known with no fix from Ubuntu for this release (1 medium, 1 negligible)." in text


def test_nothing_found():
    text, fixable = tool.report(LISTED, scan())
    assert fixable == 0 and "Nothing in its 2 packages has a fix" in text and "|" not in text


def run(tmp_path, found, **env):
    (tmp_path / "l").write_text(json.dumps(LISTED))
    (tmp_path / "f").write_text(json.dumps(found))
    return subprocess.run([sys.executable, str(TOOLS / "appimage_scan.py"), str(tmp_path / "l"), str(tmp_path / "f")], capture_output=True, text=True, env=env or None)


def test_findings_report_and_dont_fail(tmp_path):
    env = {k: v for k, v in os.environ.items() if k != "GITHUB_ACTIONS"}
    found = scan(match("liba", "1-1", "CVE-1", "Critical", "fixed", ["1-2"]))
    done = run(tmp_path, found, **env)
    assert done.returncode == 0 and "CVE-1" in done.stdout and "::warning" not in done.stderr
    done = run(tmp_path, found, **env, GITHUB_ACTIONS="true")
    assert done.returncode == 0 and "::warning title=AppImage::Ubuntu has fixes for 1 " in done.stderr and "::" not in done.stdout


def test_a_scan_that_cant_be_believed_fails(tmp_path):
    done = run(tmp_path, scan(distro=""))
    assert done.returncode == 1 and "not Ubuntu" in done.stderr and not done.stdout
    done = run(tmp_path, scan(match("libz", "9", "CVE-9", "Low")))
    assert done.returncode == 1 and "libz 9" in done.stderr
