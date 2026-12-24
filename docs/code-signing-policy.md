# Code signing policy

TelemetryBench's releases aren't code-signed with a publisher certificate. Windows builds are unsigned, and macOS builds
are ad-hoc signed but not notarised. That's why the first open needs one extra click on each system:
[`install.md`](install.md) says where.

What you can check instead: every file of a [release](https://github.com/rafyarvelo/tlmbench/releases) is built from
this repository's source by the release workflow, [`.github/workflows/release.yml`](../.github/workflows/release.yml), on
GitHub-hosted runners, when a version tag (`v*`) is pushed. Each file is listed with its checksum in `SHA256SUMS` and has
a build-provenance attestation tying it to that workflow run. [Checking a download](install.md#checking-a-download)
shows how to verify both.

Third-party libraries built into the app are listed with their licences in
[`THIRD_PARTY_LICENSES.md`](../THIRD_PARTY_LICENSES.md). They're compiled from source into our files, with two
exceptions it names: Microsoft's WebView2 loader in the Windows app, and Ubuntu's own builds of WebKitGTK, GTK and what
they need in the Linux AppImage.

## Team roles

- Committers and reviewers: [rafyarvelo](https://github.com/rafyarvelo) (the maintainer). Changes from anyone else come
  as pull requests, which the maintainer reviews before they're merged.
- Releases are tagged and published by the maintainer, who uses multi-factor authentication for GitHub.

## Privacy policy

This program will not transfer any information to other networked systems unless specifically requested by the user or
the person installing or operating it.

What that covers in practice:

- The app has no update check, crash reporting, usage statistics or other telemetry of its own.
- It connects to a network only when you ask: a live source you connect to, a link you open (such as Help › Online
  manual, which opens your browser), or the local address you start the app's daemon on.
- On a Windows system without Microsoft Edge WebView2 (Windows 10 and 11 have it), the installer downloads it from
  Microsoft; that download is covered by [Microsoft's privacy statement](https://privacy.microsoft.com/privacystatement).

## Reporting a problem

If you believe a release file wasn't built from this repository, open an
[issue](https://github.com/rafyarvelo/tlmbench/issues).
