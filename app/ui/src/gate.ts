// The gates, run in the release app with a scripted sweep; the report goes to stdout and the app exits 0 (pass)
// or 1. WebKit rounds the page's clocks to 1 ms, so frames are judged by missed vsyncs rather than percentiles of
// 16.7 ms: a frame is missed when its interval exceeds 1.5 refresh periods. A run during which the window was
// hidden (display asleep, another app in front) is reported as invalid.
//
// Phase 1, "100M points at 60 fps" (`just gate`): a 30-second sweep over one channel (zoom from the whole file to
// 1 s and back, and pans), then the IPC cost alone. Pass: at most 1% of frames missed and no interval over 3
// refresh periods; the core reduces a view of at most 1M samples in p95 < 5 ms, timed in Rust.
//
// Phase 2, "10 GB first paint under 1 s" (`just gate2`), in one of two modes:
// - reopen: the pyramid is cached and the file's pages were evicted. Gated: the whole view's first paint (coarse
//   views count: they hide no extreme and are labelled) within 1 s of asking to open. Reported: when the exact
//   view replaced it, and the same sweep as Phase 1 over every channel (the 20-trace target).
// - first: nothing is cached. Reported: when axes and build progress showed, and how long the build took.
// A mode may name the layout a new file opens with, `reopen:table` or `first:starter` (Settings' choice is put back
// after), and both report how long closing a pane takes in the owner's rc.4 layout of a wide file (four tables of a
// quarter of the channels each, and a chart).
//
// Phase 3, "4M samples/s with no drops", the app's half (`just gate3 app`): a live tab follows a TCP source
// (`tlmbench-gen --send`) with a 10 s window until the stream ends. Gated here, as the Roadmap's decision words it:
// at most 1% of frames missed while it follows, nothing dropped by the ring buffer or missing by sequence, the ring
// at most half full; the longest frame is reported. ci/gate3.py then checks the recording record by record against
// the sender. Also reported, and gated when the sender stamped its start (`tlmbench-gen --start-stamp`): the display
// latency, from the time a sample was due at the sender to the frame that drew it (D-live-10, under 50 ms), and how
// often the drawn data advanced (D-live-12).
//
// Perf (`ci/perf_app.py`): measurements that need the release app's real window: a table scrolled by script, and a
// Gauges pane of 100+ widgets with the view moving.

import { invoke } from './busy.svelte';

import type { QueryStats, RecordingInfo } from './app';

export interface GateApi {
  readonly file: null | { id: number; info: RecordingInfo; first: bigint; last: bigint };
  readonly panes: number[][];
  widthPx(): number;
  setView(t0: bigint, t1: bigint): void;
  draw(): void;
  open(path: string): Promise<void>;
  onQuery: ((q: QueryStats) => void) | null;
  readonly drawMs: number[];
  /** The runs of the sets on the file in front: when each began (performance.now) and its parts (ms). */
  readonly checkPasses: { at: number; env: number; run: number; after: number }[];
  onPaint: ((p: { coarse: boolean; complete: boolean }) => void) | null;
  built(): Promise<void>;
  /** Phase 3: connects a live source in a tab of its own, following now. */
  connect(endpoint: string, descriptor: string): Promise<void>;
  liveWindow(seconds: number): void;
  /** Called after every frame's draw (null to stop). */
  onDraw: (() => void) | null;
  /** The time (ns) of the newest point the panes hold, which the last draw put on screen. */
  drawnEdge(): bigint | null;
  /** The live source's health as last polled (null before the first poll). */
  liveHealth(): LiveHealth | null;
  stopLive(): Promise<LiveHealth | null>;
}

export interface LiveHealth {
  records_written: number;
  records_dropped: number;
  sequence_missing: number;
  sequence_repeated: number;
  ring_bytes: number;
  ring_high_water_bytes: number;
  ended: boolean;
  error: string | null;
  files: string[];
  seconds: number;
}

const DURATION_MS = 30_000;
const NS = 1e9;

interface Stats {
  n: number;
  mean: number;
  p50: number;
  p95: number;
  p99: number;
  max: number;
}

function stats(xs: number[]): Stats {
  const s = [...xs].sort((a, b) => a - b);
  const q = (p: number) => (s.length ? s[Math.min(s.length - 1, Math.floor(p * s.length))] : NaN);
  const round = (v: number) => Math.round(v * 1000) / 1000;
  return {
    n: s.length,
    mean: round(s.reduce((a, b) => a + b, 0) / (s.length || 1)),
    p50: round(q(0.5)),
    p95: round(q(0.95)),
    p99: round(q(0.99)),
    max: round(s.length ? s[s.length - 1] : NaN),
  };
}

/** The view at `ms` into the sweep, as [t0, t1] offsets in ns from the first sample. */
function viewAt(ms: number, full: number): [number, number] {
  const mid = full / 2;
  const small = Math.min(NS, full / 10); // 1 s window, or less for short files
  const lerpLog = (a: number, b: number, p: number) => a * (b / a) ** p;
  const around = (c: number, w: number): [number, number] => {
    const lo = Math.min(Math.max(0, c - w / 2), Math.max(0, full - w));
    return [lo, lo + w];
  };
  const p = ms / 1000;
  if (p < 10) return around(mid, lerpLog(full, small, p / 10)); // zoom in
  if (p < 15) return around(mid + (p - 10) * 12 * small, small); // pan at 1 s
  if (p < 25) return around(mid + 60 * small, lerpLog(small, full, (p - 15) / 10)); // zoom out
  return around(full * (0.1 + 0.8 * ((p - 25) / 5)), full / 10); // pan at 10%
}

/** The scripted sweep, one view per animation frame, and what it measured. */
async function sweep(api: GateApi) {
  const f = api.file!;
  const full = Number(f.last - f.first);
  const intervals: number[] = [];
  const drawMs: number[] = [];
  const queries: QueryStats[] = [];
  api.onQuery = (q) => queries.push(q);
  let hidden = document.hidden;
  const onVisibility = () => (hidden ||= document.hidden);
  document.addEventListener('visibilitychange', onVisibility);
  await new Promise<void>((done) => {
    let start = -1;
    let prev = -1;
    const frame = (now: number) => {
      if (start < 0) start = now;
      if (prev >= 0) intervals.push(now - prev);
      prev = now;
      const elapsed = now - start;
      if (elapsed >= DURATION_MS) return done();
      const [a, b] = viewAt(elapsed, full);
      api.setView(f.first + BigInt(Math.round(a)), f.first + BigInt(Math.max(1, Math.round(b))));
      const t = performance.now();
      api.draw();
      drawMs.push(performance.now() - t);
      requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  });
  api.onQuery = null;
  document.removeEventListener('visibilitychange', onVisibility);
  const frameStats = stats(intervals);
  const period = frameStats.p50;
  const missed = intervals.filter((i) => i > 1.5 * period).length;
  const zoomed = queries.filter((q) => q.samplesInView <= 1_000_000);
  const whole = queries.filter((q) => q.samplesInView >= f.info.samples / 2);
  return {
    valid: !hidden,
    period,
    missed,
    intervals: intervals.length,
    longest: frameStats.max,
    reduceZoomed: stats(zoomed.map((q) => q.reduceUs / 1000)),
    report: {
      duration_s: DURATION_MS / 1000,
      refresh_hz: Math.round(1000 / period),
      frames: intervals.length,
      missed_frames: missed,
    longest_frame_periods: Math.round((frameStats.max / period) * 10) / 10,
      frame_interval_ms: frameStats,
      draw_ms: stats(drawMs),
      reduce_zoomed_ms: stats(zoomed.map((q) => q.reduceUs / 1000)),
      reduce_all_ms: stats(queries.map((q) => q.reduceUs / 1000)),
      reduce_whole_file_ms: stats(whole.map((q) => q.reduceUs / 1000)),
      round_trip_ms: stats(queries.map((q) => q.ms)),
      points_per_reply: stats(queries.map((q) => q.points)),
      traces_per_reply: stats(queries.map((q) => q.traces)),
    },
  };
}

export async function runGate(api: GateApi): Promise<void> {
  const f = api.file;
  if (!f) {
    await invoke('gate_report', { report: { pass: false, error: 'the gate file did not open' } });
    return;
  }
  const s = await sweep(api);
  const echo: number[] = [];
  for (let i = 0; i < 200; i++) {
    const t = performance.now();
    await invoke<ArrayBuffer>('echo', { bytes: 65_536 });
    echo.push(performance.now() - t);
  }
  const checks = {
    missed_frames_le_1pct: s.missed <= s.intervals / 100,
    no_interval_over_3_periods: s.longest <= 3 * s.period,
    zoomed_reduce_p95_ms_lt_5: s.reduceZoomed.n > 0 && s.reduceZoomed.p95 < 5,
  };
  const report = {
    gate: 'Phase 1: 100M points at 60 fps',
    valid: s.valid,
    note: s.valid ? undefined : 'the window was hidden during the run (display asleep or covered): run it again',
    recording: f.info.path,
    samples: f.info.samples,
    width_px: api.widthPx(),
    ...s.report,
    ipc_echo_64k_ms: stats(echo),
    checks,
    pass: s.valid && Object.values(checks).every(Boolean),
  };
  await invoke('gate_report', { report });
}

/** Closes pane `i` as its button does, and the time (ms) until the stack has drawn without it. */
async function closePaneMs(i: number): Promise<number | null> {
  const count = () => document.querySelectorAll('#stack section.pane').length;
  const was = count();
  const btn = document.querySelector<HTMLElement>(`#stack [data-pane="${i}"] [data-pclose]`);
  if (!btn) return null;
  const t = performance.now();
  btn.click();
  while (count() >= was && performance.now() - t < 20_000) await new Promise((r) => setTimeout(r, 5));
  await new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(r)));
  return Math.round(performance.now() - t);
}

/** The owner's rc.4 layout of a wide file (four tables of a quarter of the channels, and a chart), then the time to
 *  close one of its tables. */
async function paneCloseMs(api: GateApi): Promise<number | null> {
  const app = (window as unknown as { __tlmApp: { setPanes(p: unknown): void } }).__tlmApp;
  const n = api.file?.info.channels.length ?? 0;
  const per = Math.ceil(n / 4);
  const tables = Array.from({ length: 4 }, (_, i) => ({ channels: Array.from({ length: Math.max(0, Math.min(per, n - i * per)) }, (_, k) => i * per + k), mode: 'table' }));
  app.setPanes([...tables.filter((p) => p.channels.length), { channels: [0, Math.min(8, n - 1)] }]);
  await new Promise((r) => setTimeout(r, 3000));
  return closePaneMs(1);
}

export async function runGate2(api: GateApi, path: string, modeArg: string): Promise<void> {
  const [modeName, layout] = modeArg.split(':');
  const mode: 'reopen' | 'first' = modeName === 'first' ? 'first' : 'reopen';
  // the layout a new file opens with, for this run only
  const sets = (window as unknown as { __tlmSettings: { get(k: string): unknown; set(k: string, v: unknown): void } }).__tlmSettings;
  // a layout someone saved for the gate's file is set aside for the run: the gate measures what a file opens with,
  // not their panes (Dec 15: three tables saved for gate2-10G.tlm made the sweep run at 23 fps)
  const saved = sets.get('layouts') as Record<string, unknown>;
  const was: Record<string, unknown> = { layouts: saved, ...(layout ? { fileOpen: sets.get('fileOpen') } : {}) };
  if (saved && path in saved) sets.set('layouts', Object.fromEntries(Object.entries(saved).filter(([k]) => k !== path)));
  if (layout) sets.set('fileOpen', layout);
  const restore = () => {
    for (const [k, v] of Object.entries(was)) sets.set(k, v);
  };
  const marks: { axes?: number; firstPaint?: number; firstPaintCoarse?: boolean; exact?: number } = {};
  let started = performance.now();
  api.onPaint = (p) => {
    const t = performance.now() - started;
    marks.axes ??= t;
    if (p.complete && marks.firstPaint == null) {
      marks.firstPaint = t;
      marks.firstPaintCoarse = p.coarse;
    }
    if (p.complete && !p.coarse) marks.exact ??= t;
  };
  started = performance.now();
  await api.open(path);
  const f = api.file;
  if (!f) {
    await invoke('gate_report', { report: { pass: false, error: 'the gate file did not open' } });
    return;
  }
  const base = {
    gate: 'Phase 2: 10 GB first paint under 1 s',
    mode,
    layout: layout ?? 'as in Settings',
    recording: f.info.path,
    channels: f.info.channels.length,
    samples_per_channel: f.info.samples,
    panes: api.panes.length,
    width_px: api.widthPx(),
    since_page_load_ms: Math.round(started),
  };
  if (mode === 'first') {
    await api.built();
    const buildS = (performance.now() - started) / 1000;
    const bytes = f.info.samples * f.info.channels.length * 4;
    api.onPaint = null;
    const close = await paneCloseMs(api);
    restore();
    const report = {
      ...base,
      axes_and_progress_ms: marks.axes,
      axes_and_progress_lt_1s: marks.axes != null && marks.axes < 1000,
      first_paint_ms: marks.firstPaint != null ? Math.round(marks.firstPaint) : null,
      exact_ms: marks.exact != null ? Math.round(marks.exact) : null,
      pane_close_ms: close,
      build_s: Math.round(buildS * 100) / 100,
      build_mb_per_s: Math.round(bytes / buildS / 1e6),
      pass: true, // reported, not gated
    };
    await invoke('gate_report', { report });
    return;
  }
  // reopen: wait for the exact view (or 20 s), then sweep every channel
  const deadline = performance.now() + 20_000;
  while (marks.exact == null && performance.now() < deadline) await new Promise((r) => setTimeout(r, 20));
  api.onPaint = null;
  const s = await sweep(api);
  const close = await paneCloseMs(api);
  restore();
  const checks = { first_paint_lt_1s: marks.firstPaint != null && marks.firstPaint < 1000 };
  const report = {
    ...base,
    valid: s.valid,
    note: s.valid ? undefined : 'the window was hidden during the run (display asleep or covered): run it again',
    first_paint_ms: marks.firstPaint != null ? Math.round(marks.firstPaint) : null,
    first_paint_coarse: marks.firstPaintCoarse,
    exact_ms: marks.exact != null ? Math.round(marks.exact) : null,
    pane_close_ms: close,
    sweep_20_traces: s.report,
    checks,
    pass: s.valid && Object.values(checks).every(Boolean),
  };
  await invoke('gate_report', { report });
}

export async function runGate3(api: GateApi, endpoint: string, descriptor: string, seconds: number, stamp: string | null = null): Promise<void> {
  const report: Record<string, unknown> = { gate: 'Phase 3: 4M samples/s with no drops (app)', endpoint, pass: false };
  try {
    await api.connect(endpoint, descriptor);
    if (!api.file) throw new Error(`couldn't connect to ${endpoint}`);
  } catch (e) {
    report.error = String(e);
    await invoke('gate_report', { report });
    return;
  }
  api.liveWindow(10);
  // when the sender's schedule started (its record n is due n / rate seconds later), on this machine's clock
  let startMs: number | null = null;
  for (let k = 0; stamp && startMs == null && k < 50; k++) {
    try {
      startMs = (await invoke<{ start_unix_ms: number }>('gate_manifest', { path: stamp })).start_unix_ms;
    } catch {
      await new Promise((r) => setTimeout(r, 100));
    }
  }
  const age: number[] = [];
  /** Each age's minute of the run, for latency by minute (reported: to tell a slow stretch from a drift). */
  const ageMin: number[] = [];
  // the page's clock against the system's, at the start and the end: the ages use the page's, the sender's start the
  // system's, so a drift between them over a long run would read as latency (reported)
  const clockGap = () => Math.round((Date.now() - (performance.timeOrigin + performance.now())) * 10) / 10;
  const gapAtStart = clockGap();
  const t0 = performance.now();
  const advances: number[] = [];
  let lastEdge: bigint | null = null;
  let lastAdvance = 0;
  const first = api.file.first;
  api.onDraw = () => {
    const edge = api.drawnEdge();
    const now = performance.timeOrigin + performance.now();
    if (edge == null || now - performance.timeOrigin < 2000) return;
    if (edge !== lastEdge) {
      if (lastEdge != null) advances.push(now - lastAdvance);
      lastEdge = edge;
      lastAdvance = now;
    }
    // how old the newest sample on screen is: now, less the time it was due at the sender
    if (startMs != null) {
      age.push(now - (startMs + Number(edge - first) / 1e6));
      ageMin.push(Math.floor((performance.now() - t0) / 60_000));
    }
  };
  const intervals: number[] = [];
  const queries: QueryStats[] = [];
  /** Frames over 40 ms, when they came, and the query before each (reported, to see what stalled). */
  const long: { at_s: number; ms: number; last_query: QueryStats | null }[] = [];
  api.onQuery = (q) => queries.push(q);
  let hidden = document.hidden;
  const onVisibility = () => (hidden ||= document.hidden);
  document.addEventListener('visibilitychange', onVisibility);
  // the app's own follow loop draws each frame; this only times them, from a second after the tab opened (as Gate 1
  // starts after the first paint) until the stream ends
  let start = -1;
  await new Promise<void>((done) => {
    let prev = -1;
    const frame = (now: number) => {
      if (start < 0) start = now;
      if (prev >= 0 && now - start > 1000) {
        intervals.push(now - prev);
        if (now - prev > 40) long.push({ at_s: Math.round(now - start) / 1000, ms: Math.round(now - prev), last_query: queries[queries.length - 1] ?? null });
      }
      prev = now;
      if (api.liveHealth()?.ended || now - start > (seconds + 10) * 1000) return done();
      requestAnimationFrame(frame);
    };
    requestAnimationFrame(frame);
  });
  api.onQuery = null;
  api.onDraw = null;
  document.removeEventListener('visibilitychange', onVisibility);
  const health = await api.stopLive();
  const frameStats = stats(intervals);
  const period = frameStats.p50;
  const missed = intervals.filter((i) => i > 1.5 * period).length;
  const ok = {
    missed_frames_le_1pct: missed <= intervals.length / 100,
    // missed frames are counted against the frame rate seen, so a tab drawing steadily at half rate missed "none": it
    // must draw at the display's own rate (Nov 30: a slow join of live tails held a 32-channel tab at ~35 fps on a 60 Hz
    // display, and this gate passed)
    full_frame_rate: 1000 / period >= 50,
    none_dropped: health != null && health.records_dropped === 0,
    none_missing: health != null && health.sequence_missing === 0 && health.sequence_repeated === 0,
    ring_le_half: health != null && health.ring_high_water_bytes <= health.ring_bytes / 2,
    no_error: health != null && health.error == null,
  };
  const ageStats = stats(age);
  // the frame is presented at the next vsync after the draw returns: one refresh period more is the upper bound
  const latency = startMs == null ? null : { ...ageStats, p50_pixel_ub: ageStats.p50 + period, p95_pixel_ub: ageStats.p95 + period, max_pixel_ub: ageStats.max + period };
  if (latency) Object.assign(ok, { latency_p95_lt_50ms: latency.p95_pixel_ub < 50 });
  const byMinute: { minute: number; n: number; p50: number; p95: number; max: number }[] = [];
  for (let m = 0; m <= (ageMin.at(-1) ?? -1); m++) {
    const xs = age.filter((_, k) => ageMin[k] === m);
    if (xs.length) {
      const st = stats(xs);
      byMinute.push({ minute: m, n: xs.length, p50: st.p50, p95: st.p95, max: st.max });
    }
  }
  Object.assign(report, {
    latency_draw_ms: latency,
    latency_by_minute: byMinute,
    clock_gap_ms: { start: gapAtStart, end: clockGap() },
    // how often the data on screen moved on (the design's display rate is 30 to 60 Hz)
    data_updates_per_s: Math.round((advances.length / Math.max(1, (seconds - 2))) * 10) / 10,
    data_update_interval_ms: stats(advances),
    valid: !hidden,
    refresh_hz: Math.round(1000 / period),
    frames: intervals.length,
    missed_frames: missed,
    frame_interval_ms: frameStats,
    round_trip_ms: stats(queries.map((q) => q.ms)),
    reduce_ms: stats(queries.map((q) => q.reduceUs / 1000)),
    points_per_reply: stats(queries.map((q) => q.points)),
    // the page's own time: joining live tails to what the panes hold, uploading to the GPU, and each frame's draw
    join_ms: stats(queries.map((q) => q.joinMs ?? 0)),
    upload_ms: stats(queries.map((q) => q.uploadMs ?? 0)),
    draw_ms: stats(api.drawMs.slice()),
    long_frames: long,
    // a live tab runs its sets again every couple of seconds: each run's time, and the slowest ones by when they began
    check_pass_ms: stats(api.checkPasses.map((c) => c.env + c.run + c.after)),
    check_passes_slowest: api.checkPasses
      .filter((c) => c.at >= start)
      .map((c) => ({ at_s: Math.round(c.at - start) / 1000, env_ms: Math.round(c.env), run_ms: Math.round(c.run), after_ms: Math.round(c.after) }))
      .sort((a, b) => b.env_ms + b.run_ms + b.after_ms - (a.env_ms + a.run_ms + a.after_ms))
      .slice(0, 12),
    health,
    recording: health?.files ?? [],
    checks: ok,
    pass: !hidden && Object.values(ok).every(Boolean),
  });
  await invoke('gate_report', { report });
}

/** What `ci/gate4.py` asks of one file: its name, how closely it must match, and each channel's expected statistics. */
interface Gate4File {
  name: string;
  path: string;
  /** Relative tolerance (0: the numbers must match exactly). */
  tolerance: number;
  expect: Record<string, { count: number; min: number; max: number; mean: number; std: number }>;
}

/** Gate 4 in the app: every file of the format matrix opens through the app's own open path (a descriptor found by its
 * file patterns where the format needs one) with the same per-channel count, extremes, mean and standard deviation. */
export async function runGate4(api: GateApi, manifest: string): Promise<void> {
  const m = await invoke<{ files: Gate4File[] }>('gate_manifest', { path: manifest });
  const results: Record<string, string> = {};
  const close = (a: number, b: number, tol: number) => a === b || Math.abs(a - b) <= tol * Math.max(1, Math.abs(a), Math.abs(b));
  for (const f of m.files) {
    try {
      await api.open(f.path);
      const file = api.file;
      if (!file || file.info.path !== f.path) {
        results[f.name] = 'did not open';
        continue;
      }
      const names = file.info.channels.map((c) => c.name);
      const wanted = Object.keys(f.expect).filter((n) => names.includes(n));
      if (wanted.length !== Object.keys(f.expect).length) {
        results[f.name] = `channels ${names.join(',')} lack some of ${Object.keys(f.expect).join(',')}`;
        continue;
      }
      // exact statistics come from the finished pyramid: ask until the core has it (it answers nothing before)
      const ask = () => invoke<{ channel: number; count: number; min: number | null; max: number | null; mean: number | null; std: number | null }[] | null>('stats', {
        file: file.id,
        channels: wanted.map((n) => names.indexOf(n)),
        span: { t0: file.first.toString(), t1: (file.last + 1n).toString() },
      });
      let got = await ask();
      for (let k = 0; !got && k < 1200; k++) {
        await new Promise((r) => setTimeout(r, 100));
        got = await ask();
      }
      const bad: string[] = [];
      wanted.forEach((n, i) => {
        const g = got?.[i];
        const e = f.expect[n];
        if (!g) return void bad.push(`${n}: no statistics`);
        if (g.count !== e.count) bad.push(`${n}: count ${g.count} != ${e.count}`);
        for (const k of ['min', 'max', 'mean', 'std'] as const) if (g[k] == null || !close(g[k]!, e[k], k === 'mean' || k === 'std' ? Math.max(f.tolerance, 1e-9) : f.tolerance)) bad.push(`${n}: ${k} ${g[k]} != ${e[k]}`);
      });
      results[f.name] = bad.length ? bad.join('; ') : 'same';
    } catch (e) {
      results[f.name] = `error: ${e}`;
    }
  }
  const failed = Object.entries(results).filter(([, v]) => v !== 'same');
  await invoke('gate_report', { report: { gate: 'Phase 4: formats in the app', results, failures: failed.map(([k, v]) => `${k}: ${v}`), pass: failed.length === 0 && m.files.length > 0 } });
}

/** Release-app measurements that need the real window (`ci/perf_app.py`): "table" scrolls a table by script, "gauges"
 * moves the view over a Gauges pane of every channel. Frames are judged as in Phase 1 (a vsync missed when an interval
 * is over 1.5 periods) and, as Gate 3 learned, against the display's own rate: a run slower than 50 fps fails. */
export async function runGatePerf(api: GateApi, path: string, modeArg: string): Promise<void> {
  const [mode, zoomArg] = modeArg.split(':');
  const app = (window as unknown as { __tlmApp: Record<string, (...a: never[]) => unknown>; __tlmGauges?: { renderMs: number[]; turns?: { on: boolean }[] } }).__tlmApp;
  const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
  const until = async (f: () => unknown, ms = 30_000) => {
    for (const end = performance.now() + ms; performance.now() < end; await sleep(50)) if (f()) return true;
    return false;
  };
  await api.open(path);
  const f = api.file;
  if (!f) return void (await invoke('gate_report', { report: { pass: false, error: 'the file did not open' } }));
  const chans = f.info.channels.map((_, i) => i);
  const dt = (Number(f.last - f.first) / Math.max(1, f.info.samples - 1)) || 1;
  const frames = (ms: number, step: (elapsed: number, n: number) => void) =>
    new Promise<{ intervals: number[]; at: number[]; hidden: boolean }>((done) => {
      const intervals: number[] = [];
      const at: number[] = [];
      let hidden = document.hidden;
      const onVisibility = () => (hidden ||= document.hidden);
      document.addEventListener('visibilitychange', onVisibility);
      let [start, prev, n] = [-1, -1, 0];
      const frame = (now: number) => {
        if (start < 0) start = now;
        if (prev >= 0) (intervals.push(now - prev), at.push(now - start));
        prev = now;
        if (now - start >= ms) {
          document.removeEventListener('visibilitychange', onVisibility);
          return done({ intervals, at, hidden });
        }
        step(now - start, n++);
        requestAnimationFrame(frame);
      };
      requestAnimationFrame(frame);
    });
  const judge = (xs: number[], at: number[] = []) => {
    const st = stats(xs);
    const missed = xs.filter((i) => i > 1.5 * st.p50).length;
    return { frames: xs.length, fps_p50: Math.round(1000 / st.p50), interval_ms: st, missed, missed_pct: Math.round((missed / (xs.length || 1)) * 1000) / 10, long_frames: xs.map((v, i) => [Math.round(at[i] ?? 0), Math.round(v)]).filter(([, v]) => v > 1.5 * st.p50).slice(0, 40), ok: xs.length > 0 && missed <= xs.length / 100 && st.max <= 3 * st.p50 && 1000 / st.p50 >= 50 };
  };
  const base = { gate: `Perf: ${mode} in the release app`, mode, recording: path, channels: chans.length, samples_per_channel: f.info.samples, width_px: api.widthPx() };
  if (mode === 'table') {
    // a million rows in view (26 px each: the page's scroll height stays under what a webview can scroll)
    const rows = Math.min(f.info.samples, 1_000_000);
    // `table:all`: every channel as a column (the owner's rc.4 file: 773 channels froze the window as it scrolled)
    (app.setPanes as unknown as (p: unknown) => void)([{ channels: zoomArg === 'all' ? chans : chans.slice(0, 8), mode: 'table' }]);
    app.setView(String(f.first) as never, String(f.first + BigInt(Math.round(dt * rows))) as never);
    const scroller = () => document.querySelector<HTMLElement>('[data-table] .tscroll');
    const ready = await until(() => scroller() && scroller()!.scrollHeight > 100_000 && [...document.querySelectorAll('[data-table] [data-row]')].some((r) => /\d/.test(r.textContent ?? '')));
    if (!ready) {
      // what was there instead, to tell a table that never came from one whose rows never filled
      const seen = { tables: document.querySelectorAll('[data-table]').length, scroll_height: scroller()?.scrollHeight ?? null, rows: document.querySelectorAll('[data-table] [data-row]').length, status: document.querySelector('[data-table] [data-tstat]')?.textContent ?? null, panes: document.querySelectorAll('#stack [data-pane]').length, reads: (window as unknown as { __tlmTable?: Record<string, unknown[]> }).__tlmTable?.roundTripMs?.length ?? 0, failures: (window as unknown as { __tlmTable?: Record<string, unknown[]> }).__tlmTable?.failures ?? [] };
      return void (await invoke('gate_report', { report: { ...base, pass: false, error: 'no table with rows', seen } }));
    }
    const sc = scroller()!;
    const ROW = 26;
    const unread = () => {
      const cells = [...sc.querySelectorAll('.tbody [role=gridcell]')];
      return cells.length ? cells.filter((c) => (c.textContent ?? '').trim() === '…').length / cells.length : 0;
    };
    const phases: Record<string, unknown> = {};
    const checks: Record<string, boolean> = {};
    let invalid = false;
    // steady scrolling at three speeds, down then back up, and a flick of whole pages
    for (const [name, perFrame, seconds] of [['1_row_per_frame', 1, 6], ['10_rows_per_frame', 10, 6], ['60_rows_per_frame', 60, 6]] as const) {
      sc.scrollTop = 0;
      await sleep(500);
      const seen: number[] = [];
      const t0 = performance.now();
      const r = await frames(seconds * 1000, (el, n) => {
        const span = sc.scrollHeight - sc.clientHeight;
        const x = ((el / 1000) * 60 * perFrame * ROW) % (2 * span);
        sc.scrollTop = x < span ? x : 2 * span - x;
        if (n % 5 === 0) seen.push(unread());
      });
      invalid ||= r.hidden;
      const j = judge(r.intervals, r.at);
      phases[name] = { ...j, seconds: Math.round((performance.now() - t0) / 100) / 10, frames_with_unread_cells_pct: Math.round((seen.filter((v) => v > 0).length / (seen.length || 1)) * 100), unread_cells_mean_pct: Math.round((seen.reduce((a, b) => a + b, 0) / (seen.length || 1)) * 1000) / 10 };
      checks[`${name}_at_60fps`] = j.ok;
    }
    // jumps (dragging the scrollbar): reported, the cells in between show … by design until their chunk is read
    const r = await frames(6000, (_el, n) => {
      if (n % 30 === 0) sc.scrollTop = Math.random() * (sc.scrollHeight - sc.clientHeight);
    });
    invalid ||= r.hidden;
    phases.jumps_every_half_second = judge(r.intervals, r.at);
    const T = (window as unknown as { __tlmTable?: Record<string, number[]> }).__tlmTable;
    const report = { ...base, valid: !invalid, rows_read_ms: { round_trip: stats(T?.roundTripMs ?? []), decode: stats(T?.decodeMs ?? []), learn_decimals: stats(T?.learnMs ?? []), render_after: stats(T?.renderMs ?? []) }, rows_in_view: rows, row_px: ROW, view_px: [sc.clientWidth, sc.clientHeight], phases, checks, pass: !invalid && Object.values(checks).every(Boolean) };
    await invoke('gate_report', { report });
    return;
  }
  // gauges: every channel as a card, all on screen (the page zoomed out to fit them), the view moving every frame
  const w = ((window as unknown as { __tlmGauges?: { renderMs: number[]; turns?: { on: boolean }[] } }).__tlmGauges ??= { renderMs: [] });
  const renders: number[] = [];
  const push = w.renderMs.push.bind(w.renderMs);
  w.renderMs.push = (...v: number[]) => (renders.push(...v), push(...v));
  // one widget a channel: names that differ only by a number would be grouped into a single bar group
  const small = /s$/.test(zoomArg ?? '');
  const widgets = Object.fromEntries(f.info.channels.map((c) => [c.name, small ? { type: 'arc', size: 'S' } : { type: 'arc' }]));
  (app.setPanes as unknown as (p: unknown) => void)([{ channels: chans, mode: 'gauges', widgets }]);
  await until(() => document.querySelectorAll('#stack [data-gw]').length >= Math.min(100, chans.length));
  const cardsAll = () => [...document.querySelectorAll<HTMLElement>('#stack [data-gw]')];
  const zoomFor = async (z: number) => {
    (document.documentElement.style as unknown as { zoom: string }).zoom = String(z);
    await sleep(1500);
  };
  const onScreen = () => cardsAll().filter((c) => { const r = c.getBoundingClientRect(); return r.width > 0 && r.bottom > 0 && r.top < innerHeight && !c.hidden; }).length;
  let zoom = 1;
  if (zoomArg) await zoomFor((zoom = Number(zoomArg.replace(/s$/, ''))));
  else for (; zoom > 0.15 && onScreen() < Math.min(100, chans.length); zoom = Math.round((zoom - 0.05) * 100) / 100) await zoomFor(zoom);
  await until(() => cardsAll().filter((c) => c.querySelector('svg')).length >= Math.min(100, chans.length) * 0.9, 20_000);
  const cards = cardsAll();
  const span = 1_000_000_000; // a second in view, moving over the file
  const full = Number(f.last - f.first);
  renders.length = 0;
  w.turns = [];
  const warm = await frames(2000, (el) => {
    const a = (el / 1000) * 0.2 * span;
    api.setView(f.first + BigInt(Math.round(a)), f.first + BigInt(Math.round(a + span)));
    api.draw();
  });
  renders.length = 0;
  const sync: number[] = [];
  const r = await frames(15_000, (el) => {
    const t = performance.now();
    const a = (((el / 1000) * 0.3 * span) % Math.max(1, full - 2 * span)) + 0;
    api.setView(f.first + BigInt(Math.round(a)), f.first + BigInt(Math.round(a + span)));
    api.draw();
    sync.push(performance.now() - t);
  });
  void warm;
  await sleep(300);
  const j = judge(r.intervals, r.at);
  const rs = stats(renders);
  const turns = (w.turns ?? []) as { on: boolean }[];
  const checks = { median_widget_frame_lt_2ms: rs.n > 0 && rs.p50 < 2, no_turns: turns.every((t) => !t.on), all_cards_drawn_at_60fps: j.ok };
  const report = {
    ...base,
    valid: !r.hidden,
    page_zoom: zoom,
    cards: cards.length,
    cards_on_screen: onScreen(),
    cards_with_svg: cards.filter((c) => c.querySelector('svg')).length,
    // the page's time to bring every card up to a frame (derive the cards, patch the DOM), one entry per frame the core answered
    widget_frame_ms: rs,
    // of which the pane's own pass (build the cards, patch them), and building them alone; the rest is the widgets' DOM
    widget_derive_ms: stats(((w as unknown as { deriveMs?: number[] }).deriveMs ?? []).slice(-rs.n)),
    widget_build_ms: stats(((w as unknown as { buildMs?: number[] }).buildMs ?? []).slice(-rs.n)),
    frames: j,
    draw_ms: stats(api.drawMs.slice(-j.frames)),
    // the script's own time in each frame (set the view, draw); the rest of the interval is the webview's style, layout and paint
    frame_script_ms: stats(sync),
    turn_passes: turns.length,
    turn_passes_on: turns.filter((t) => t.on).length,
    checks,
    pass: !r.hidden && Object.values(checks).every(Boolean),
  };
  await invoke('gate_report', { report });
}
