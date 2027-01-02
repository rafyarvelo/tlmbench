# Installing TelemetryBench

Every release on the [Releases page](https://github.com/rafyarvelo/tlmbench/releases) has the app for macOS, Windows and
Linux, the `tlmbench` command line on its own, a software bill of materials and a `SHA256SUMS` file. `<version>` below is the release's number, for
example `1.1.0`.

| You have | Download |
| --- | --- |
| A Mac (Apple silicon or Intel) | `TelemetryBench-<version>-macos-universal.dmg` |
| Windows 10 or 11 (x64) | `TelemetryBench-<version>-windows-x64-setup.exe` (or the `.msi`, or the `-portable.zip` to run without installing) |
| Linux x86_64, Debian or Ubuntu | `TelemetryBench-<version>-linux-amd64.deb` |
| Linux x86_64, any distribution | `TelemetryBench-<version>-linux-x86_64.AppImage` |
| Only the command line | `tlmbench-<version>-<os>-<arch>.tar.gz` (`.zip` on Windows): macos-arm64, macos-x86_64, windows-x64, linux-x86_64, linux-arm64 |
| Python | `pip install tlmbench` |
| No install at all | `tlmbench-<version>-browser-site.zip`: browser-only mode, served from any static host ([browser-only mode](manual/18-browser-only.md#hosting-it)) |

The app carries the command line too: the Windows installers and the `.deb` put `tlmbench` on your PATH; elsewhere,
Help › Install command-line tool… does.

## System requirements

| | Needs |
| --- | --- |
| **macOS** | macOS 12 (Monterey) or later, Apple silicon or Intel (one universal app). Nothing else to install. |
| **Windows** | Windows 10 or 11, x64. Microsoft Edge WebView2, which Windows 11 and an up-to-date Windows 10 already have; the setup.exe fetches it if not. |
| **Linux** | x86_64 with glibc 2.35 or later and WebKitGTK 4.1 with libsoup 3: Ubuntu 22.04 or Debian 12 or later. The `.deb` installs what it needs. |
| **Command line only** | The same systems, plus Linux arm64 (glibc 2.35 or later). No other libraries. |
| **Python** | Python 3.10 or later and numpy 2; pyarrow 20 for `to_arrow()` (`pip install tlmbench[arrow]`). Wheels for macOS (universal2), Windows x64 and Linux (manylinux 2_28, x86_64). |
| **Browser-only mode and HTML exports** | A current Chrome, Edge, Firefox or Safari. Browser-only mode and a folder export are served from a web address (not `file://`); a one-file export opens from anywhere. Open folder… needs a Chromium browser. |
| **Graphics** | WebGL 2 where there is one; without it (old drivers, remote desktops) charts draw with Canvas 2D, slower but the same. |
| **Memory and disk** | Measured on an 8 GB MacBook Air. Recordings aren't loaded into memory: the app maps them and keeps summaries in its cache, about 11% of a recording's size, capped at 20 GB by default (Settings › Cache). |

## What it's built from

[`THIRD_PARTY_LICENSES.md`](../THIRD_PARTY_LICENSES.md) lists every open-source package the app, the command line, the
Python package and the browser builds ship, with its version and licence, and the C libraries built in (HDF5, zlib,
Zstandard). The app, the archives, the wheels, the container image (`/usr/share/doc/tlmbench/`) and the browser-only site
each carry it. The same list is a
software bill of materials, [`sbom.cdx.json`](../sbom.cdx.json) (CycloneDX 1.6: package URLs, versions, licences), for
scanners and audits; each release has it as `TelemetryBench-<version>-sbom.cdx.json`. Both are written from the lock
files by `tools/third_party.py`, and CI fails if either falls behind a dependency.

The Linux AppImage also carries Ubuntu 22.04's builds of WebKitGTK, GTK and what they need. They have a software bill of
materials of their own, `TelemetryBench-<version>-linux-appimage-sbom.cdx.json` in each release after 1.1.0: every Ubuntu
package inside, with its exact version, its source package, its licences and the files it brought. To see what is known
of them today, give it to a scanner, such as `grype sbom:<file>` or `trivy sbom <file>`. They get no updates from your
system, only from the next release, so prefer the `.deb` where you can: it uses the system's own.

## macOS

1. Open the `.dmg` and drag **TelemetryBench** to **Applications**.
2. Open it from Applications. The first time, macOS says it can't check the app for malicious software, because v1 is
   ad-hoc signed and not notarised by Apple (that costs a yearly fee). Click **Done** (or **Cancel**), then:
   - **macOS 15 (Sequoia) and later:** System Settings › Privacy & Security, scroll down to "TelemetryBench was
     blocked", click **Open Anyway**, and confirm with your password.
   - **macOS 14 (Sonoma) and earlier:** right-click (or Control-click) TelemetryBench in Applications › **Open**, then
     **Open** in the dialog.
   - **Any version, in Terminal:** remove the flag macOS puts on downloaded apps, then open it as usual:
     ```
     xattr -dr com.apple.quarantine /Applications/TelemetryBench.app
     ```

   You do this once; afterwards it opens like any app. (Check the download first if you like: [Checking a
   download](#checking-a-download).)
3. To use `tlmbench` in Terminal: Help › Install command-line tool…. It goes to `~/.local/bin`; if that folder isn't on
   your PATH, the dialog shows the line to add to `~/.zprofile` (Copy the line).

`.tlm` files open in TelemetryBench when double-clicked; CSV, TSV, Parquet, HDF5 (`.h5`, `.hdf5`) and MAT files offer it
under right-click › Open With.

**The command line alone:** unpack the archive, then remove the download flag macOS puts on it and move it onto your
PATH:

```
tar xzf tlmbench-<version>-macos-arm64.tar.gz
xattr -d com.apple.quarantine tlmbench-<version>-macos-arm64/tlmbench
mv tlmbench-<version>-macos-arm64/tlmbench ~/.local/bin/
```

**Uninstall:** drag TelemetryBench from Applications to the Bin. Its cache and settings are in
`~/Library/Caches/tlmbench` and `~/Library/Application Support/io.github.rafyarvelo.tlmbench`; Settings › Reset app clears them first if you
want them gone.

## Windows

1. Run `TelemetryBench-<version>-windows-x64-setup.exe`. Windows builds aren't code-signed
   ([Code signing policy](code-signing-policy.md)), so Windows SmartScreen may say "Windows protected your PC": click
   **More info**, then **Run anyway**. It asks again for each new version. A managed work PC may not allow unsigned
   apps at all: ask your IT department, or use the [browser-only mode](https://rafyarvelo.github.io/tlmbench/app/).
2. The installer adds TelemetryBench to the Start menu. It needs Microsoft Edge WebView2, which Windows 10 and 11
   already have; on an older system the installer fetches it.
3. The installer puts the app's folder on your user PATH, so a new terminal finds `tlmbench`; the uninstall takes it
   off again. (With a user PATH over 1,000 characters it leaves PATH alone: Help › Install command-line tool… adds it.)

The `.msi` installs the same app for every user of the machine (for managed machines) and puts its folder on the system
PATH. The `-portable.zip` runs without installing: unpack it anywhere
and run `TelemetryBench.exe`; `tlmbench.exe` is beside it.

**Uninstall:** Settings › Apps › TelemetryBench › Uninstall.

## Linux

**Debian or Ubuntu (`.deb`):**

```
sudo apt install ./TelemetryBench-<version>-linux-amd64.deb
```

It appears in your applications menu; `tlmbench` is installed with it. Remove it with
`sudo apt remove "$(dpkg-deb -f TelemetryBench-<version>-linux-amd64.deb Package)"`.

**Any distribution (AppImage):**

```
chmod +x TelemetryBench-<version>-linux-x86_64.AppImage
./TelemetryBench-<version>-linux-x86_64.AppImage
```

An AppImage needs FUSE 2. If it says it can't mount itself, install `libfuse2` (Ubuntu 22.04: `sudo apt install
libfuse2`; 24.04 and later: `sudo apt install libfuse2t64`), or run it with `--appimage-extract-and-run`.

The app uses WebKitGTK; where WebGL2 isn't available (a virtual machine without 3D acceleration, a remote desktop), it
draws with Canvas 2D instead.

**The command line alone:** `tar xzf tlmbench-<version>-linux-x86_64.tar.gz` (or `linux-arm64`) and move `tlmbench` onto
your PATH. A container image is published too: `docker run --rm -v "$PWD:/data" ghcr.io/rafyarvelo/tlmbench:<version>
info /data/flight.tlm`.

## Checking a download

Each file is listed in `SHA256SUMS` with its checksum, and has a build-provenance attestation that ties it to the
workflow run that built it. To check that what you downloaded is what was built, download `SHA256SUMS` into the same
folder as the file, then in a terminal in that folder:

**macOS and Linux:**

```
cd ~/Downloads
shasum -a 256 -c SHA256SUMS --ignore-missing
```

It prints a line for each file of the list that's in the folder, such as
`TelemetryBench-<version>-macos-universal.dmg: OK` (`--ignore-missing` skips the files you didn't download). **FAILED**
means the file is damaged or not the one released: download it again. No output at all means `SHA256SUMS` isn't in
the same folder as the file.

**Windows (PowerShell):**

```
cd ~\Downloads
$f = "TelemetryBench-<version>-windows-x64-setup.exe"
(Get-FileHash $f).Hash.ToLower() -eq ((Select-String -Path SHA256SUMS -Pattern $f -SimpleMatch).Line -split '\s+')[0]
```

`True` means it matches; `False` means download it again.

**Any system, with the GitHub CLI:** `gh attestation verify <file> --repo rafyarvelo/tlmbench` also checks that the file
was built by this repository's release workflow.
