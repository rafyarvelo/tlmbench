# Security

## Reporting a problem

Please report a vulnerability privately through GitHub: the repository's **Security** tab › **Report a vulnerability**
(a private advisory). Don't open a public issue for it. Say what an attacker can do, and how to reproduce it (a file, a
plugin, an export or a page that shows it helps most). You'll get an answer within a week; a fix ships in a patch
release, and the advisory names you unless you'd rather it didn't.

## Supported versions

The latest release gets security fixes.

## What TelemetryBench defends against

What a stranger can hand you is treated as hostile: recordings and descriptor files (the decoders are fuzzed), a
folder's shared `.tlmbench/` (layouts, checks, widgets, icons, plugins), WASM plugins (a sandbox: no network,
environment or clock, no files but the ones the app lends; a time and memory limit per call), and HTML exports, which escape every name and label and pass
user SVG through a sanitiser. Shared code widgets and shared plugins wait until you trust their folder. Native plugins
are ordinary code with your rights: they load only from your own plugins folder, and only once you turn each one on.

HDF5 files (`.h5`, `.hdf5`, and MATLAB v7.3 `.mat`) are read by the HDF5 C library (version 2.3.0). The app and the
command line run it in a process of its own, one per file: a file that crashes the library fails to open and nothing
else happens. On Linux and macOS that process has no network, can start no program nor have the system open one for it,
and can write only its own cache entry. On Linux it can read only the file's folder; on macOS nothing else in people's folders (`/Users`) or on other
disks (`/Volumes`), while the system's own files stay readable. On Windows it can start no program. The Python package runs the library in your
script's process, as h5py does: there, treat an HDF5 file from a stranger as you would any document. A file is read only
when you open or import it, never by listing its folder. MATLAB v5 and v7 files are read by TelemetryBench's own reader, which is fuzzed. Every
push and a weekly run check the dependencies against the RustSec and npm advisory databases (`just advisories`).

Where each guard lives, and the risks accepted for v1 with the reason, are in
[`docs/developers/security.md`](docs/developers/security.md).
