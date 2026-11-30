# Code signing policy

Free code signing provided by [SignPath.io](https://about.signpath.io), certificate by
[SignPath Foundation](https://signpath.org).

## What is signed

The Windows files of each [release](https://github.com/rafyarvelo/tlmbench/releases), and only files built from this
repository's source:

- the app, `TelemetryBench.exe`, and the command line, `tlmbench.exe` (on their own and in the portable zip);
- the installer, `TelemetryBench-<version>-windows-x64-setup.exe`;
- the Windows Installer package, `TelemetryBench-<version>-windows-x64.msi`.

Every signed file carries the product name TelemetryBench and the release's version.

## How a release is signed

The files are built by the release workflow, [`.github/workflows/release.yml`](../.github/workflows/release.yml), on
GitHub-hosted runners when a version tag (`v*`) is pushed. The workflow sends the built files to SignPath, which checks
that they come from that workflow run on this repository, and signs them only after an approver has approved the request.
Every release is approved by hand. A release signs in two requests: the app and the command line first, then the
installer and the `.msi` built around the signed app, so every program a user runs is signed.

Third-party libraries built into the app are listed with their licences in
[`THIRD_PARTY_LICENSES.md`](../THIRD_PARTY_LICENSES.md); they are compiled from source into our files, and no upstream
project's own binaries are signed with this certificate.

## Team roles

- Committers and reviewers: [rafyarvelo](https://github.com/rafyarvelo) (the maintainer); changes from anyone else come
  as pull requests, which the maintainer reviews before they are merged.
- Approvers: [rafyarvelo](https://github.com/rafyarvelo).

Everyone in these roles uses multi-factor authentication for GitHub and SignPath.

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

If you believe a signed file was not built from this repository, or was signed against this policy, open an
[issue](https://github.com/rafyarvelo/tlmbench/issues) or write to SignPath at support@signpath.io.
