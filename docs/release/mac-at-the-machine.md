# The macOS pass: what needs someone at the Mac

Written Dec 20, 2026. Of the 139 items in `test-plan-macos.md`, 92 are covered by automated tests that run in CI on
every push (`test-plan-auto.toml` names them); the 47 below need the real app on a Mac, plus the menu bar check of
ledger row D-ui-32, which has no item yet. They are in the order to do them, grouped so that each group shares its
setup. The guided runner (`just testplan-runner mac`) shows the same items with "Items that need you".

Each step says who can do it:

- **Either:** someone driving the Mac by computer use can do it and judge it from a screenshot.
- **Your eye:** computer use can do the steps, but the verdict is about how it feels or looks over time; you judge it.
- **Yours:** a security prompt, a system setting, a decision, or a file only you have.

Setup, once: download the candidate's `.dmg` and `SHA256SUMS`, run `python3 make.py big` (test plan section 0).

## 1. Install (before anything else)

1. **1.1** Checksum of the download in Terminal. Either.
2. **1.2** Drag to Applications and open; Privacy & Security › Open Anyway. Yours (it changes a security setting).
3. **1.7** Start page; Help › User manual opens the PDF; Help › Online manual opens the browser. Either.
4. **1.8** About TelemetryBench: version, licences. Either.
5. **1.9** Help › Install command-line tool…, then `tlmbench --version` in a new terminal. Yours to approve (it adds a
   link in `~/.local/bin`), then either.
6. **D-ui-32** The menu bar: each menu, and ⌘O, ⇧⌘O, ⌘S, ⌘Z and ⇧⌘Z (in the app and in a text field), ⌘D, ⇧⌘N,
   ⌘. and ⌘,; ⌘C in a table. Either.

## 2. Finder and the window (folder `tlmbench-testdata/flights`)

7. **2.2** Open `flight-1.csv`; in Finder, nothing new beside it. Either.
8. **2.7** Quit; double-click `bench.tlm` in Finder: the app opens it in front; again while it runs: a new tab. Either.
9. **2.8** Right-click `flight-1.csv` › Open With lists TelemetryBench. Either.
10. **2.9** Drag `flight-gap.csv`, then the `flights` folder, from Finder onto the window. Either.
11. **4.1**, **4.2** Drag channels and chips with the mouse: outlines, edges, Option to copy. Either.
12. **14.12** Drag a chip onto a pane cut off at the top of a scrolled stack. Either.
13. **4.9** Panes taller than the window: the scroll bar shows before scrolling. Either.
14. **13.4** A pane's view menu: the checked row highlighted full width. Either.

## 3. How it looks and feels

15. **3.1** Zoom, pan, Box zoom, Back, Fit. Your eye.
16. **5.1** A chip › Display: line width, dashed, steps drawn as set. Either.
17. **5.2** Warn and alarm limits on `battery_v`: dashed lines and shading. Either.
18. **3.7**, **13.1** Light and dark, the whole app walked once for anything clipped, blurry or misaligned. Your eye.
19. **4.7** Quiet interface: should it be on by default? Yours (a decision).
20. **13.2** Reduce motion on in System Settings: zooms and menus don't animate; turn it off after. Yours to change
    the setting, then either.

## 4. Widgets, exports and files

21. **7.2** The folder's code widget asks first, then runs. Either.
22. **7.5** A Gauges pane of every channel while playing: every widget keeps moving. Your eye.
23. **10.2** Export CSV and Parquet; they open in another tool (Numbers, Python). Either.
24. **10.3** Export to HTML (one file); double-click it in Finder: opens Locked. Either.
25. **10.4** Save image (PNG) beside the window: same layout, every view. Either.
26. **10.5** Export `wide/wide-58M.bin` as HTML; the viewer's band beside the app's at the same zoom. Either.
27. **10.6** A read-only disk image of `flights`: the app on it offers Export instead of Share. Either.
28. **14.19** Help › Third-party licences opens the file. Either.
29. **15.19** A MATLAB v7.3 `.mat` saved by MATLAB. Yours (the file; skip without MATLAB).

## 5. Live (Terminal: `python3 make.py send`)

30. **8.1** Connect › TCP `127.0.0.1:5555` with `bench.toml`: LIVE, charts follow. Either.
31. **8.3** Stop and restart the sender: RECONNECTING, then LIVE. Either.
32. **8.6** Watch the right end for a minute, zoom, End. Your eye.
33. **14.21** Connect with nothing listening, then start the sender. Either.

## 6. Big files (`big/`, `wide/`)

34. **9.1** `big-100M.tlm`: hatching while it builds, then smooth zoom to single samples. Your eye.
35. **9.2** The spikes stay visible at every zoom. Either.
36. **9.3** `wide-58M.bin` with Starter charts: under about a second. Your eye.
37. **9.4** One table of every channel; scroll fast. Your eye.
38. **14.10** Every channel, One pane each, stacked: a few seconds at most. Your eye.
39. **9.7** `TLMBENCH_SLOW_BUILD=200` from Terminal: the build to watch. Your eye.
40. **9.6** *(optional, 11 GB free)* `wide-10G.bin`. Your eye.

## 7. Windows, quitting, last

41. **11.1** Drag a tab out to a new window and back. Either.
42. **11.2** Two windows, ⌘Q, reopen: both come back where they were. Either.
43. **11.5** Two windows, close each with its button: the app quits; the last one comes back. Either.
44. **4.8** Quit and reopen: tabs, layout and settings as left. Either.
45. **13.3** Two screenshots for the manual: the menu bar with View open, two windows side by side. Either.
46. **14.22** Windows only: write – on the Mac.
