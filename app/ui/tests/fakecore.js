// A fake of the app's core for the UI tests: it answers the Tauri commands the UI calls (launch, open, close,
// view, values_at, stats, rows, the dialog and the drag-and-drop events) from synthetic recordings, and encodes view
// batches in the core's wire format (crates/core/src/wire.rs; t_wire checks it against the core's golden file).
//
// Loaded before the page (an init script), it installs window.__TAURI_INTERNALS__ the way Tauri's mockIPC does.
// Tests drive it through window.__tlmFake: `files` (path → recording), `launch` (a file opened at start), `pick`
// (what Open… returns; a file spec's `cold` makes exact views slow, `exactMs` of them, 800 by default; `built: false, readByReply: true` sends its whole build's progress before the reply; `zeroFirst` sends "0 of n" before a built file's reply, as browser-only mode does), `drop(paths)`, `build(path, fraction)` (build progress; a tab of several files hears when its last file is read), `groupReadByReply` (a tab's whole build progress sent before `group_set`'s reply), `calls` (commands seen).
// In Node, require() it for the encoder alone (globalThis.__tlmFakeCore).
(() => {
  'use strict';

  // ---------- wire format ----------

  const HEADER = 40;
  const TRACE_HEADER = 32;
  const BATCH_HEADER = 16;
  const BATCH_ENTRY = 16;
  const up8 = (n) => (n + 7) & ~7;

  const bucketNs = (vp) => {
    const b = (BigInt(vp.t1) - BigInt(vp.t0)) / BigInt(Math.max(1, vp.widthPx));
    return b < 1n ? 1n : b;
  };

  /** One reply: `traces` are { channel, kind: 'raw'|'m4', coarse, fromPyramid, reduceUs, t: bigint[], y: number[] }. */
  function encode(generation, vp, builtUntil, traces) {
    const size = HEADER + traces.reduce((a, t) => a + TRACE_HEADER + 8 * t.t.length + up8(4 * (t.dashed?.length ?? 0)), 0);
    const buf = new ArrayBuffer(size);
    const v = new DataView(buf);
    const t0 = BigInt(vp.t0);
    const t1 = BigInt(vp.t1);
    const scale = Number(bucketNs(vp));
    [...'TLMV'].forEach((c, i) => v.setUint8(i, c.charCodeAt(0)));
    v.setUint16(4, 3, true);
    v.setUint16(6, builtUntil != null ? 1 : 0, true);
    v.setUint32(8, generation, true);
    v.setUint32(12, traces.length, true);
    v.setBigInt64(16, t0, true);
    v.setFloat64(24, scale, true);
    v.setBigInt64(32, builtUntil != null ? BigInt(builtUntil) : 0x7fffffffffffffffn, true);
    let o = HEADER;
    for (const t of traces) {
      let lo = Infinity;
      let hi = -Infinity;
      t.t.forEach((ts, i) => {
        const y = Math.fround(t.y[i]);
        if (!Number.isNaN(y) && ts >= t0 && ts < t1) [lo, hi] = [Math.min(lo, y), Math.max(hi, y)];
      });
      if (lo > hi) lo = hi = NaN;
      const n = t.t.length;
      v.setUint32(o, t.channel, true);
      v.setUint32(o + 4, n, true);
      v.setUint32(o + 8, (t.kind === 'm4' ? 1 : 0) | (t.coarse ? 2 : 0) | (t.fromPyramid ? 4 : 0), true);
      v.setUint32(o + 12, t.reduceUs ?? 0, true);
      v.setFloat32(o + 16, lo, true);
      v.setFloat32(o + 20, hi, true);
      v.setUint32(o + 24, t.dashed?.length ?? 0, true);
      const d = o + TRACE_HEADER;
      t.t.forEach((ts, i) => v.setFloat32(d + 4 * i, Number(ts - t0) / scale, true));
      t.y.forEach((y, i) => v.setFloat32(d + 4 * n + 4 * i, y, true));
      (t.dashed ?? []).forEach((k, i) => v.setUint32(d + 8 * n + 4 * i, k, true));
      o += TRACE_HEADER + 8 * n + up8(4 * (t.dashed?.length ?? 0));
    }
    return buf;
  }

  /** Frames replies as a batch: `parts` are [id, ArrayBuffer]. */
  function encodeBatch(generation, parts) {
    const table = BATCH_HEADER + BATCH_ENTRY * parts.length;
    const size = parts.reduce((a, [, m]) => a + up8(m.byteLength), table);
    const out = new Uint8Array(size);
    const v = new DataView(out.buffer);
    [...'TLMB'].forEach((c, i) => v.setUint8(i, c.charCodeAt(0)));
    v.setUint16(4, 1, true);
    v.setUint32(8, generation, true);
    v.setUint32(12, parts.length, true);
    let at = table;
    parts.forEach(([id, m], k) => {
      const e = BATCH_HEADER + BATCH_ENTRY * k;
      v.setUint32(e, id, true);
      v.setUint32(e + 8, at, true);
      v.setUint32(e + 12, m.byteLength, true);
      out.set(new Uint8Array(m), at);
      at += up8(m.byteLength);
    });
    return out.buffer;
  }

  globalThis.__tlmFakeCore = { encode, encodeBatch };
  if (typeof window === 'undefined') return;

  // ---------- synthetic recordings ----------

  const T0 = 1767225600000000000n; // 2026-01-01T00:00:00Z
  /** A recording: `rate` Hz for `samples` samples; channel k is a few sines, with NaNs where `gaps` says. It starts
   *  on 2026-01-01, or at 0 when `relative`; `time: 'index'` is a file with no time (a sample a second, as the core).
   *  `start` (ms since 1970) starts it elsewhere.
   *  `timeColumn` names the channel that is also the file's time column (a CSV's, since rc.6): the info says so. */
  function recording(path, { channels = ['accel_x', 'accel_y', 'roll', 'pitch', 'motor_rpm', 'motor_rpm_target'], units, samples = 200000, rate = 1000, built = true, relative = false, time = 'rate', labels, timeColumn, start } = {}) {
    const chans = channels.map((name, k) => ({ name, unit: units?.[k] ?? (name.includes('rpm') ? 'rpm' : name.startsWith('accel') ? 'g' : 'deg'), dtype: 'f32', ...(labels?.[name] ? { labels: labels[name] } : {}) }));
    const index = time === 'index';
    return { path, chans, samples, rate: index ? 1 : rate, built, done: built ? samples : 0, progress: null, t0: start ? BigInt(start) * 1000000n : index || relative ? 0n : T0, index, timeCol: timeColumn };
  }
  // several files in one tab: a group is a composite recording (channels slot after slot, `·n` on the later files)
  // whose views, values and stats route to each file through its time map, as the core's `Group` does
  const kn = (knots) => (knots ?? []).map(([a, b]) => [BigInt(a), BigInt(b)]);
  function knotsAt(knots, x, back = false) {
    const k = kn(knots).map(([a, b]) => (back ? [b, a] : [a, b]));
    if (!k.length) return x;
    if (k.length === 1) return x - k[0][0] + k[0][1];
    let i = k.findIndex((p) => p[0] > x);
    i = i < 0 ? k.length - 1 : Math.max(1, i);
    return k[i - 1][1] + ((x - k[i - 1][0]) * (k[i][1] - k[i - 1][1])) / (k[i][0] - k[i - 1][0]);
  }
  function groupOut(id, o) {
    const g = o.group;
    let first = 0;
    const slots = g.members.map((m) => {
      const r = fake.open.get(m.file).r;
      const out = { file: m.file, first, count: r.chans.length, knots: m.knots, own: [String(timeAt(r, 0)), String(timeAt(r, r.samples - 1))] };
      first += r.chans.length;
      return out;
    });
    const a = slots.map((s) => knotsAt(s.knots, BigInt(s.own[0])));
    const b = slots.map((s) => knotsAt(s.knots, BigInt(s.own[1])));
    const lo = a.reduce((x, y) => (y < x ? y : x));
    const hi = b.reduce((x, y) => (y > x ? y : x));
    const p = fake.open.get(g.members[0].file).r;
    const info = { path: p.path, format: 'tlm', samples: p.samples, time: { kind: 'rate', hz: p.rate }, channels: o.r.chans, skipped: [] };
    return { id, info, range: [String(lo), String(hi)], status: { state: 'built' }, slots };
  }
  // a cell of a table's row `i`: in a tab of several files another file's channel holds its last sample, as the core's does
  function cellValue(file, r, ch, i) {
    const o = fake.open.get(file);
    const route = o?.group ? groupRoute(o, ch) : null;
    if (!route || route.m === o.group.members[0]) return valueAt(r, ch, i);
    return heldAt(r, route, i);
  }
  /** Another file's last sample at row `i` of file 1, through that file's time map (none before its first). */
  function heldAt(r, { m, r: own, local }, i) {
    const j = Number((knotsAt(m.knots, timeAt(r, i), true) - timeAt(own, 0)) / dtNs(own));
    return j < 0 || knotsAt(m.knots, timeAt(r, i), true) < timeAt(own, 0) ? NaN : valueAt(own, local, Math.min(own.samples - 1, j));
  }
  // a table column's value at row `i`, as the core reads it for a filter or sort: the time in seconds from the file's
  // first sample ("> 60"), `n` the sample number (a Time filter with unit "samples"), else the channel's cell
  const colValue = (file, r) => (col, i) => (col === 't' ? (Number(timeAt(r, i)) - Number(timeAt(r, 0))) / 1e9 : col === 'n' ? i : cellValue(file, r, Number(col.slice(1)), i));
  function groupRoute(o, ch) {
    let first = 0;
    for (let i = 0; i < o.group.members.length; i++) {
      const m = o.group.members[i];
      const r = fake.open.get(m.file).r;
      if (ch < first + r.chans.length) return { m, r, local: ch - first };
      first += r.chans.length;
    }
    return null;
  }
  // a stand-in for the core's parser: enough to tell a finished expression from a broken one, and which names it reads
  const FNS = new Set(['abs', 'sqrt', 'ln', 'log', 'log10', 'exp', 'pow', 'min', 'max', 'clamp', 'round', 'floor', 'ceil', 'sign', 'sin', 'cos', 'tan', 'delta', 'prev', 'pct_change', 'rate', 'cumsum', 'integral', 'sma', 'ema', 'rolling_std', 'median', 'p95', 'p99', 'lowpass', 'highpass', 'bandpass', 'mean', 'std', 'first', 'last', 'count', 'sum', 'if', 'interp', 'pi', 'e']);
  function exprError(expr) {
    let depth = 0;
    for (let i = 0; i < expr.length; i++) {
      if (expr[i] === '(') depth++;
      if (expr[i] === ')' && --depth < 0) return { msg: 'Unexpected ")"', at: i };
    }
    if (depth > 0) return { msg: 'Expected ")"', at: expr.length };
    if (/[+\-*/^%]\s*$/.test(expr)) return { msg: 'The expression ends too soon', at: expr.length };
    if (!expr.trim()) return { msg: 'The expression ends too soon', at: 0 };
    for (const m of expr.matchAll(/([A-Za-z_][A-Za-z0-9_.]*)\s*\(/g)) if (!FNS.has(m[1].toLowerCase())) return { msg: `There's no function called ${m[1].toLowerCase()}`, at: m.index };
    return null;
  }
  const exprNames = (expr) => [...expr.matchAll(/"([^"]+)"|\b([A-Za-z_][A-Za-z0-9_.]*)\b(?!\s*\()/g)].map((m) => m[1] ?? m[2]).filter((n) => !FNS.has(n) && !/^\d/.test(n));
  /** The library's recipes that apply to a recording (automatic, or attached by name) as channels after its own. */
  /** A channel adjusted with a missing rule has 7 samples (7 ms) missing, so the badge and Measure have something to show. */
  function missingOf(r, adjust) {
    r.missing = (adjust ?? [])
      .filter((a) => a.values?.length || a.lo != null || a.hi != null || a.when)
      .map((a) => ({ channel: r.chans.findIndex((c) => c.name === a.channel), count: 7, ns: 7e6 }))
      .filter((m) => m.channel >= 0);
    return r.missing;
  }
  /** A condition with "bad" in it is a mistake the core names. */
  function badWhen(adjust) {
    const w = (adjust ?? []).find((a) => /bad/.test(a.when ?? ''));
    if (w) throw `Missing when: There's no channel called bad (at 0)`;
  }
  function applyRecipes(r, attached, exclude = [], extra = []) {
    const named = [...new Set(attached)].map((n) => fake.recipes.find((x) => x.name === n)).filter(Boolean);
    const picked = named.concat(fake.recipes.filter((x) => x.automatic && !exclude.includes(x.name) && !named.includes(x)));
    const skipped = attached.filter((n) => !fake.recipes.some((x) => x.name === n)).map((name) => ({ name, why: 'There is no recipe with that name' }));
    const derived = [];
    for (const x of picked) {
      const missing = exprNames(x.expr).find((n) => !r.base.some((c) => c.name === n) && !extra.includes(n) && !fake.recipes.some((y) => y.name === n));
      if (missing) {
        if (attached.includes(x.name)) skipped.push({ name: x.name, why: `There's no channel called ${missing}` });
        continue;
      }
      (r.place ??= {})[x.name] ??= r.base.length + Object.keys(r.place).length;
      r.chans.push({ name: x.name, unit: x.unit ?? null, dtype: 'f64', ...(x.category ? { category: x.category } : {}) });
      derived.push({ channel: r.chans.length - 1, name: x.name, expr: x.expr, automatic: !!x.automatic });
    }
    return { derived, skipped };
  }
  const dtNs = (r) => BigInt(Math.round(1e9 / r.rate));
  /** What a check gets: its entry in `fake.checkOutcomes`, else a pass (a rule: no events). The core's wire shapes. */
  const outcomeOf = (r, k) => {
    // an entry can be a function of the recording as it is open now (its scales, the library's recipes)
    const given = fake.checkOutcomes[k.name];
    const o = (typeof given === 'function' ? given(r) : given) ?? {};
    const runs = (o.runs ?? []).map(([a, b]) => ({ start: String(timeAt(r, 0) + BigInt(Math.round(a * 1e9))), end: String(timeAt(r, 0) + BigInt(Math.round(b * 1e9))) }));
    const verdict = !k.enabled ? 'off' : (o.verdict ?? (k.kind === 'rule' ? 'mark' : 'pass'));
    const names = [...new Set([...(k.expect + ' ' + (k.when ?? '')).matchAll(/"[^"]+"|[A-Za-z_][A-Za-z0-9_]*/g)].map((m) => m[0].replace(/"/g, '')).filter((n) => r.chans.some((c) => c.name === n)))];
    return { name: k.name, verdict, count: runs.length, secs: runs.reduce((a, x) => a + Number(BigInt(x.end) - BigInt(x.start)) / 1e9, 0), runs, channels: o.channels ?? names, ...(o.worst != null ? { worst: o.worst, worst_t: runs[0]?.start } : {}), ...(o.value != null ? { value: o.value, function: o.function, limit: o.limit } : {}), ...(o.at ? { at: { start: String(timeAt(r, 0) + BigInt(Math.round(o.at[0] * 1e9))), end: String(timeAt(r, 0) + BigInt(Math.round(o.at[1] * 1e9))) } } : {}), ...(o.message ? { message: o.message } : {}) };
  };
  const RANK = { fail: 5, warn: 4, err: 3, cant: 2, pass: 1, na: 0, mark: 0, off: 0 };
  /** The same roll-up as the core's. */
  function rollupOf(set, outs) {
    const groups = [];
    set.check.forEach((k, i) => (groups.find((g) => g.name === k.group) ?? groups[groups.push({ name: k.group, os: [] }) - 1]).os.push(outs[i]));
    const worst = (vs) => vs.reduce((a, b) => (RANK[b] > RANK[a] ? b : a), 'pass');
    const rolls = groups.map(({ name, os }) => {
      const counted = os.map((o) => o.verdict).filter((v) => !['na', 'mark', 'off'].includes(v));
      const n = (v) => os.filter((o) => o.verdict === v).length;
      const verdict = counted.length ? worst(counted) : os.some((o) => o.verdict === 'mark') ? 'mark' : os.length && os.every((o) => o.verdict === 'off') ? 'off' : 'na';
      return { name, verdict, events: os.filter((o) => o.verdict === 'mark').reduce((a, o) => a + o.count, 0), info: set.info_groups.includes(name), total: counted.length, failed: n('fail'), warned: n('warn'), passed: n('pass') };
    });
    const main = rolls.filter((g) => !g.info && !['na', 'mark', 'off'].includes(g.verdict));
    return { groups: rolls, verdict: main.length ? worst(main.map((g) => g.verdict)) : rolls.some((g) => g.verdict === 'mark') ? 'mark' : 'na', failed: outs.filter((o) => o.verdict === 'fail').length, warned: outs.filter((o) => o.verdict === 'warn').length, events: rolls.reduce((a, g) => a + g.events, 0), applies: outs.some((o) => !['cant', 'err', 'off'].includes(o.verdict)) };
  }
  function checkRun(r, set) {
    const outcomes = set.check.map((k) => outcomeOf(r, k));
    const events = [];
    set.check.forEach((k, i) =>
      outcomes[i].runs.forEach((s, n) => events.push({ id: `${k.kind}:${set.name}/${k.name}:${n}`, name: k.name, start: s.start, duration: String(BigInt(s.end) - BigInt(s.start)), category: k.kind === 'rule' ? (k.category ?? '') : 'check', source: k.kind === 'rule' ? 'rule' : 'check', channels: outcomes[i].channels })),
    );
    events.sort((a, b) => (BigInt(a.start) < BigInt(b.start) ? -1 : 1));
    return { set: set.name, result: { set: set.name, outcomes, rollup: rollupOf(set, outcomes) }, events };
  }
  const timeAt = (r, i) => (r.t0 ?? T0) + BigInt(i) * dtNs(r);
  // a derived channel keeps its own values when one before it goes (`r.place`: recipe name to the k its waves come from), and
  // a scale and offset change a channel's values, as in the core (`r.adj`, by channel name)
  const valueAt = (r, ch, i) => {
    const s = i / r.rate;
    const name = r.place || r.adj ? r.chans[ch]?.name : null;
    const k = r.place?.[name] ?? ch;
    const v = Math.fround((k + 1) * Math.sin(s * (0.05 + 0.031 * k)) + 0.3 * Math.sin(s * (1.7 + k)));
    const a = r.adj?.[name];
    return a ? v * (a.scale ?? 1) + (a.offset ?? 0) : v;
  };
  /** The scales and offsets a file is opened (again) with. */
  function adjustTo(r, adjust) {
    const on = (adjust ?? []).filter((a) => a.scale != null || a.offset != null);
    r.adj = on.length ? Object.fromEntries(on.map((a) => [a.channel, a])) : null;
  }
  /** The core shows a file with derived channels, or adjusted again, as another recording: what Apply to charts left out
   *  of the one before goes with it. */
  function shownAs(file, r, derived, fresh) {
    if (r.derivedOn || derived.length || fresh)
      for (const k of [...fake.maskFile].filter(([, f]) => f === file).map(([k]) => k)) [fake.masks, fake.maskRuns, fake.maskBits, fake.maskFile].forEach((m) => m.delete(k));
    r.derivedOn = derived.length > 0;
  }
  const indexAt = (r, t) => Number((BigInt(t) - (r.t0 ?? T0)) / dtNs(r));
  const clampI = (r, i) => Math.max(0, Math.min(r.samples - 1, i));
  /** Whether tab `tab`'s masks (Apply to charts) leave sample `i` out: only that tab's, never another's. */
  const hidden = (tab) => {
    const bits = [...fake.maskBits].filter(([k]) => k.startsWith(`${tab}:`)).map(([, v]) => v);
    return (i) => bits.some((b) => b[i] === 1);
  };

  /** One channel over a viewport: raw samples (and one neighbour each side) up to 4W, else M4 per pixel column. */
  function reduce(r, ch, vp, upTo) {
    const lim = Math.min(r.samples, upTo);
    const a = clampI(r, indexAt(r, vp.t0));
    const b = Math.min(lim - 1, Math.max(a, Math.ceil(Number(BigInt(vp.t1) - (r.t0 ?? T0)) / Number(dtNs(r)))));
    const t = [];
    const y = [];
    if (lim <= 0 || a >= lim) return { kind: 'raw', t, y };
    if (b - a + 1 <= Math.max(4 * vp.widthPx, vp.rawMax ?? 0)) {
      for (let i = a; i <= b; i++) [t[t.length], y[y.length]] = [timeAt(r, i), valueAt(r, ch, i)];
      return { kind: 'raw', t, y };
    }
    // buckets on the global grid (floor(t / bucket)), whole, as the core's: a view that moves at a fixed zoom keeps them
    const bw = (BigInt(vp.t1) - BigInt(vp.t0)) / BigInt(vp.widthPx) || 1n;
    const fdiv = (x, d) => (x >= 0n ? x / d : -((-x + d - 1n) / d));
    const dt = dtNs(r);
    const first = (t) => {
      const d = t - (r.t0 ?? T0);
      return Math.min(lim, d <= 0n ? 0 : Number((d + dt - 1n) / dt));
    };
    for (let k = fdiv(BigInt(vp.t0), bw); k <= fdiv(BigInt(vp.t1) - 1n, bw); k++) {
      const i0 = first(k * bw);
      const i1 = first((k + 1n) * bw) - 1;
      if (i1 < i0) continue;
      let lo = i0;
      let hi = i0;
      const step = Math.max(1, Math.floor((i1 - i0) / 16));
      for (let i = i0; i <= i1; i += step) {
        if (valueAt(r, ch, i) < valueAt(r, ch, lo)) lo = i;
        if (valueAt(r, ch, i) > valueAt(r, ch, hi)) hi = i;
      }
      for (const i of [...new Set([i0, Math.min(lo, hi), Math.max(lo, hi), i1])]) [t[t.length], y[y.length]] = [timeAt(r, i), valueAt(r, ch, i)];
    }
    return { kind: 'm4', t, y };
  }

  /** The fake's one time jump, as the core shows it: a NaN before the jump, or the line joined and the join listed. */
  /** Following live (`since`, D-live-09): only the points from the start of since's bucket on (raw: from since), as the
   *  core's `m4::tail_from`. */
  function tail(e, tr) {
    if (e.since == null) return tr;
    const bw = (BigInt(e.t1) - BigInt(e.t0)) / BigInt(e.widthPx) || 1n;
    const s = BigInt(e.since);
    const cut = tr.kind === 'm4' ? (s >= 0n ? s / bw : -((-s + bw - 1n) / bw)) * bw : s;
    const k = tr.t.findIndex((t) => BigInt(t) >= cut);
    const from = k < 0 ? tr.t.length : k;
    return { ...tr, t: tr.t.slice(from), y: tr.y.slice(from), dashed: tr.dashed?.filter((d) => d >= from).map((d) => d - from) };
  }
  /** The whole view of one channel (no `since`), as the core would reduce it now: for comparing with what a pane holds. */
  function wholeView(file, ch, t0, t1, widthPx) {
    const r = fake.open.get(file).r;
    const tr = gaps(r, { t0, t1, widthPx }, reduce(r, ch, { t0, t1, widthPx }, r.done || 0));
    return { kind: tr.kind, t: tr.t.map(String), y: Array.from(tr.y) };
  }
  function gaps(r, e, tr) {
    if (fake.gapAt == null) return tr;
    const at = timeAt(r, fake.gapAt);
    const t = [];
    const y = [];
    const dashed = [];
    tr.t.forEach((ts, i) => {
      if (i && tr.t[i - 1] < at && ts >= at) {
        if (e.connectGaps) dashed.push(t.length);
        else [t[t.length], y[y.length]] = [tr.t[i - 1] + 1n, NaN];
      }
      [t[t.length], y[y.length]] = [ts, tr.y[i]];
    });
    return { ...tr, t, y, dashed };
  }

  // ---------- IPC ----------

  const fake = {
    folderHeld: [],
    releaseFolderRun: () => fake.folderHeld.shift()?.(),
    /** Windows the app opened (name, what they open with, where). */
    windows: [],
    cache: [{ bytes: 900 * 2 ** 20, open: false }, { bytes: 300 * 2 ** 20, open: false }, { bytes: 64 * 2 ** 20, open: true }],
    files: {},
    launch: null,
    pick: null,
    /** What Open folder returns, and folders that exist without recordings. */
    pickFolder: null,
    folders: [],
    unopenable: [],
    /** Live sources by endpoint: a recording spec, plus `already` (seconds recorded when it connects). */
    sources: {},
    /** What the live commands were asked: connects, and triggers armed. A trigger fires this long after it is armed (ms). */
    liveConnects: [],
    triggers: [],
    triggerAfter: 1000,
    /** Records the live sources report dropped. */
    liveDropped: 0,
    calls: [],
    /** Shared views by folder and file, folders that can't be written, what Save… dialogs return, exports written. */
    views: {},
    readOnly: [],
    savePick: null,
    exported: [],
    dataExports: [],
    htmlExports: [],
    saved_files: [],
    exportFails: null,
    /** Rows each `rows` call returned. */
    rowsAsked: [],
    queries: new Map(),
    /** Samples each mask leaves out, by `<tab>:<owner>` (each tab masks only its own requests). */
    masks: new Map(),
    /** The runs of time each mask leaves out, [t0, t1] ns, by `<tab>:<owner>`. */
    maskRuns: new Map(),
    /** Each mask's left-out samples (1 = left out), by `<tab>:<owner>`. */
    maskBits: new Map(),
    maskFile: new Map(),
    /** The tab each view, stats and values_at call named (`view:3`, `stats:3`, ...). */
    tabsAsked: [],
    marksAsked: [],
    maskCalls: [],
    queriesRun: [],
    /** A table's summary: the full reads asked for, and the reads stopped (by token). */
    summaries: [],
    cancelled: new Set(),
    /** The precision each `view` asked for. */
    precisions: [],
    /** Each pane's part of each view call: its span, width, `since` (following live) and the points sent. */
    views: [],
    wholeView,
    /** A time jump the fake recording has (a sample index: the line breaks before it), and each view entry's connectGaps. */
    gapAt: null,
    connectAsked: [],
    open: new Map(),
    /** The recipe library (name, expr, unit, category, decimals, automatic); every recipe_save, derive_apply, check and spectrum asked. */
    recipes: [],
    recipeSaves: [],
    derivedApplied: [],
    /** Events by file path, and every event saved. */
    events: {},
    eventSaves: [],
    /** What saving an event fails with, when set. */
    eventSaveFails: null,
    /** The core's check sets, what each check gets on a file (by check name: { verdict, runs: [[from, to] seconds after the start], worst, value, function, limit, message, channels }), the runs and previews it was asked for. */
    fileStatReads: [],
    fileStatsHeld: [],
    fileStatsStopped: new Set(),
    releaseFileStats: () => fake.fileStatsHeld.shift()?.go(),
    checkSets: [],
    /** Several files in one tab: each group_set's files, group_map and align_estimate calls, and what a method returns instead of the default (`{ knots, residuals, quality, note, channel }`, or an Error to fail). */
    /** Shared configuration: the Share dialog's rows (`cfgRows`), what the folder gives (`cfgFrom`: categories and widgets; `cfgPull`: what Use brings back), the commands seen, and the saved time maps. */
    cfgRows: [],
    cfgWritable: true,
    cfgGit: false,
    cfgProblems: [],
    cfgFrom: { categories: [], widgets: [] },
    cfgRecipes: [],
    cfgChecks: [],
    cfgPull: { from: { categories: [], widgets: [] }, views: [] },
    cfgCalls: [],
    timemaps: [],
    savedMaps: {},
    groupSets: [],
    groupMaps: [],
    aligns: [],
    alignResults: {},
    checkOutcomes: {},
    checkRuns: [],
    checkPreviews: [],
    checkSetSaves: [],
    /** The adjustments (scale, offset, missing) each open or adjust_apply was given. */
    adjusts: [],
    /** The file each adjust_apply reopened. */
    adjustFiles: [],
    checks: [],
    spectra: [],
    /** Every spectrogram asked for. `spectrogramAs`: 'short' (too few samples), 'blank' (none in view), 'uneven' or 'absent' (blank for that), 'flat' (a channel that never changes) or 'fails';
     *  `spectrogramRead`: the share of the view that was read; `spectrogramUneven`: the share left out as unevenly sampled. */
    spectrograms: [],
    spectrogramAs: null,
    spectrogramRead: 1,
    spectrogramUneven: 0,
    /** What every widgets_frame and xy_points call asked for. */
    frames: [],
    xyAsks: [],
    /** Values by channel name that replace the synthetic ones in widgets_frame (a state, a heading), as a function of the sample. */
    frameValue: {},
    /** CSV files the import dialog sees, by path: `fake.csv(path, names, opts)`; the profiles saved by header, what
     * each open was given, and every profile_save. */
    csvs: {},
    sharedRenames: [],
    previewReads: 0,
    /** What the preview of a file says of its first sample ([channel, value], as the core reads it), when a test sets it. */
    firstValues: null,
    fileEvents: {},
    fileEventsAsked: [],
    descriptorEvents: {},
    renamesApplied: [],
    profiles: {},
    openedWith: [],
    saved: [],
    csv(path, names, o = {}) {
      const time = o.time === undefined ? 0 : o.time;
      const columns = names.map((n, i) => ({ source: n, name: n, unit: o.units?.[n] ?? null, kind: i === time ? 'time' : (o.text ?? []).includes(n) ? 'text' : 'number', texts: (o.text ?? []).includes(n) ? (o.texts?.[n] ?? 4) : undefined }));
      fake.csvs[path] = { header_key: [...names].sort().join('\u0000'), delimiter: o.delimiter ?? ',', columns, time, time_unit: time == null ? null : (o.unit ?? 's'), preview: [], rows: o.rows ?? 1000, rows_exact: true, rate_hz: time == null ? null : (o.rate ?? 10) };
    },
    /** An HDF5 or MAT file the import dialog sees, by path: `fake.arrays(path, [[name, len, unit?], …], o)`; the
     * time is `o.time` (an index, or null), the format `o.format` ('MAT' unless said). */
    arrays(path, list, o = {}) {
      const time = o.time === undefined ? null : o.time;
      const columns = list.map(([n, len, unit], i) => ({ source: n, name: n, unit: unit ?? null, kind: i === time ? 'time' : 'number', len }));
      const names = list.map(([n]) => n);
      const lens = list.map(([, l]) => l);
      const rows = time == null ? lens.sort((a, b) => lens.filter((x) => x === b).length - lens.filter((x) => x === a).length)[0] : list[time][1];
      fake.csvs[path] = { header_key: [...names].sort().join('\u0000'), delimiter: ',', columns, time, time_unit: time == null ? null : (o.unit ?? 's'), preview: [], rows, rows_exact: true, rate_hz: time == null ? null : (o.rate ?? 10), format: o.format ?? 'MAT' };
    },
    /** Binary files for the descriptor form, by path: `fake.bin(path)` is a logger's 24-byte frames (sync A55A, a
     * counter, a µs clock, three readings, CRC-16); descriptors saved to the cache and shared to folders; every
     * descriptor_preview and descriptor_save the page sent. The fake decodes a little (fixed frames, integers) so the
     * form has something to show: the real wording and values are the core's, tested in Rust. */
    bins: {},
    decoders: {},
    sharedDecoders: {},
    previewed: [],
    /** Every open: its path and packet type. */
    opened: [],
    savedDescriptors: [],
    /** Every folder_sniff the page sent (its paths): the listing opens no file, Explorer asks about the binary files
     *  nothing names once their folder shows. */
    sniffs: [],
    bin(path, o = {}) {
      const n = o.frames ?? 64;
      const out = new Uint8Array(n * 24);
      const dv = new DataView(out.buffer);
      for (let k = 0; k < n; k++) {
        const at = k * 24;
        out[at] = 0xa5;
        out[at + 1] = 0x5a;
        dv.setUint16(at + 2, k, true);
        dv.setUint32(at + 4, 120000000 + k * 10000, true);
        dv.setUint16(at + 8, 1200 + k, true);
        out[at + 10] = 60 + (k & 7);
        dv.setUint16(at + 14, 24600 - k, true);
        dv.setUint16(at + 22, crc16(out.subarray(at, at + 22)), true);
      }
      fake.bins[path] = { bytes: o.bytes ?? out, spec: o.spec ?? { channels: ['motor_rpm', 'battery_v'], samples: 4000, rate: 100 } };
    },
    recording,
    /** Moves `path`'s pyramid build to `fraction` (1 finishes it), sending progress like the core. */
    build(path, fraction) {
      for (const [id, o] of fake.open) {
        if (o.r.path !== path || !o.progress) continue;
        o.r.done = Math.round(o.r.samples * Math.min(1, fraction));
        o.r.built = o.r.done >= o.r.samples;
        send(o.progress, { done: o.r.done, total: o.r.samples, builtUntil: o.r.done ? String(timeAt(o.r, o.r.done - 1)) : null, error: null });
        // a tab of several files whose build waited for this one goes on once it is read, as the core's does: then the
        // files after it, already read here, at once (the core says nothing while it waits)
        if (!o.r.built) continue;
        for (const [, g] of fake.open) {
          if (!g.groupProgress || !g.group.members.some((m) => m.file === id)) continue;
          const rs = g.group.members.map((m) => fake.open.get(m.file).r);
          if (rs.every((r) => r.built !== false)) {
            const total = rs.reduce((a, r) => a + r.samples, 0);
            send(g.groupProgress, { done: total, total, builtUntil: null, error: null });
          }
        }
      }
    },
    /** Another window saved these shared settings (the event the core sends the others). */
    otherWindowSaved(settings) {
      const text = JSON.stringify(settings);
      fake.sharedSettings = text;
      emit('settings-changed', { from: 'win-2', text });
    },
    /** Another window with Link time view on moved its view. */
    otherWindowTab(tab) {
      emit('tab-incoming', tab);
    },
    otherWindowView(view) {
      emit('view-linked', { from: 'win-2', view });
    },
    /** The OS asked the running app to open files (a double-click on a .tlm, a second launch): the event the core sends. */
    osOpen(paths) {
      emit('open-paths', paths);
    },
    /** The slow folder's listing has found `files` files so far (the event the core sends while it lists). */
    listingProgress(path, files) {
      emit('folder-listing', { path, files });
    },
    /** A file appeared in the watched folder: the core tells the UI. */
    folderChanged(path) {
      emit('folder-changed', { path: path ?? fake.watched });
    },
    /** Another window's Settings chose `choice` for the plugin under `key`: kept, and every window hears of it. */
    chosenElsewhere(key, choice) {
      const put = (list) => (list ?? []).map((p) => (p.choice_key === key ? { ...p, choice } : p));
      [fake.pluginFiles, fake.plugins] = [put(fake.pluginFiles), put(fake.plugins)];
      emit('plugin-choices', { from: 'w2' });
    },
    /** A plugins folder changed and the core read it again (hot reload): the event it sends every window. */
    pluginsChanged() {
      emit('plugins-changed', (fake.plugins ?? []).length);
    },
    /** The window's close button (or ⌘W): the event Tauri sends the page. */
    closeRequested() {
      emit('tauri://close-requested', null);
    },
    /** The native menu bar: a click on item `id`. */
    menuClick(id) {
      emit('menu-action', id);
    },
    drop(paths) {
      for (const ev of ['tauri://drag-enter', 'tauri://drag-drop']) emit(ev, { paths, position: { x: 200, y: 200 } });
    },
  };
  window.__tlmFake = fake;

  const callbacks = new Map();
  let nextCb = 1;
  // ---------- the descriptor form's stand-in for the core ----------
  function crc16(b) {
    let c = 0xffff;
    for (const x of b) {
      c ^= x << 8;
      for (let k = 0; k < 8; k++) c = c & 0x8000 ? ((c << 1) ^ 0x1021) & 0xffff : (c << 1) & 0xffff;
    }
    return c;
  }
  const SIZES = { i8: 1, u8: 1, i16: 2, u16: 2, i32: 4, u32: 4, i64: 8, u64: 8, f32: 4, f64: 8 };
  const globOk = (g, name) => new RegExp('^' + g.split('*').map((x) => x.replace(/[.+?^${}()|[\]\\]/g, '\\$&')).join('.*') + '$').test(name);
  const slug = (n) => (String(n || '').toLowerCase().split(/[^a-z0-9]+/).filter(Boolean).join('-') || 'decoder');
  const dirOf = (p) => p.replace(/\/[^/]*$/, '');
  const nameOf = (p) => p.split('/').pop();
  // the folder's, then the cache's; yours win a name: your copy of a folder's descriptor (the same id) comes before it
  const known = (path) => {
    const own = Object.entries(fake.decoders).map(([id, descriptor]) => ({ id, path: `/cache/decoders/${id}.toml`, shared: false, descriptor }));
    const out = [];
    for (const [id, descriptor] of Object.entries(fake.sharedDecoders[dirOf(path)] ?? {})) {
      const i = own.findIndex((o) => o.id === id);
      // your copy says when the folder's changed since you saved it (the core keeps a hash of it beside the copy)
      if (i >= 0) out.push(...own.splice(i, 1).map((o) => ({ ...o, ...(fake.decoderBases?.[id] != null && fake.decoderBases[id] !== JSON.stringify(descriptor) ? { folder_changed: true } : {}) })));
      out.push({ id, path: `${dirOf(path)}/.tlmbench/decoders/${id}.toml`, shared: true, descriptor });
    }
    return [...out, ...own].map((k) => ({ ...k, claims: (k.descriptor.files ?? []).some((g) => globOk(g, nameOf(path))) }));
  };
  const claimed = (path) => known(path).some((k) => k.claims);
  const problemOf = (d) => {
    const hs = d.packets?.header_size ?? 0;
    const ext = d.record_size + hs;
    if (!(d.record_size >= 1)) return `record_size ${d.record_size} must be between 1 and 1048576 bytes`;
    if (!d.fields.length) return 'no fields';
    for (const f of d.fields) if (f.offset + SIZES[f.type] > ext) return `field "${f.name}" (${f.type} at offset ${f.offset}) runs past the ${ext}-byte ${hs ? 'packet header and record' : 'record'}`;
    for (const f of d.fields) if (f.bits && f.bits.shift + f.bits.width > SIZES[f.type] * 8) return `field "${f.name}": bits shift ${f.bits.shift} and width ${f.bits.width} don't fit in ${SIZES[f.type] * 8} bits`;
    if (d.time.source !== 'rate' && d.time.source !== 'index' && !d.fields.some((f) => f.name === d.time.field)) return `time.field "${d.time.field}" is not one of the fields`;
    return null;
  };
  function previewOf(bytes, d) {
    const toml = `# the fake core's TOML\nname = ${JSON.stringify(d.name)}\n${d.packets ? `[packets]\nsync = ${JSON.stringify(d.packets.sync ?? '')}\n` : ''}`;
    const problem = problemOf(d);
    const out = { toml, problem, error: null, rows: [], stride: 0, start: 0, skipped: 0, bad_checks: 0, checked: false, hex_at: 0, hex: [] };
    if (problem) return out;
    const le = d.endian !== 'big';
    const dv = new DataView(bytes.buffer, bytes.byteOffset, bytes.length);
    const read = (o, t) => ({ i8: () => dv.getInt8(o), u8: () => dv.getUint8(o), i16: () => dv.getInt16(o, le), u16: () => dv.getUint16(o, le), i32: () => dv.getInt32(o, le), u32: () => dv.getUint32(o, le), i64: () => Number(dv.getBigInt64(o, le)), u64: () => Number(dv.getBigUint64(o, le)), f32: () => dv.getFloat32(o, le), f64: () => dv.getFloat64(o, le) })[t]();
    const p = d.packets;
    const hs = p?.header_size ?? 0;
    const cks = { none: 0, sum8: 1, 'crc16-ccitt': 2, crc32: 4 }[p?.checksum ?? 'none'];
    const step = d.record_size + hs + cks;
    const sync = (p?.sync ?? '').match(/../g)?.map((x) => parseInt(x, 16)) ?? [];
    let o = d.header_size;
    while (sync.length && o < bytes.length && !sync.every((x, j) => bytes[o + j] === x)) o++;
    out.skipped = sync.length ? o - d.header_size : 0;
    out.start = o;
    out.stride = step;
    out.checked = cks > 0;
    for (let k = 0; o + step <= bytes.length && k < 8; k++, o += step) {
      const ok = cks ? (le ? dv.getUint16(o + step - 2, true) === crc16(bytes.subarray(o, o + step - 2)) : false) : null;
      const base = o;
      const values = d.fields.map((f) => { const raw = read(base + f.offset, f.type); const v = f.bits ? (raw >> f.bits.shift) & ((1 << f.bits.width) - 1) : raw; return v * (f.scale ?? 1) + (f.value_offset ?? 0); });
      const ti = d.fields.findIndex((f) => f.name === d.time.field);
      const t = d.time.source === 'rate' ? k / d.time.rate_hz : d.time.source === 'index' ? k : d.time.source === 'field' ? (read(base + d.fields[ti].offset, d.fields[ti].type) * { ns: 1e-9, us: 1e-6, ms: 1e-3, s: 1 }[d.time.unit]) : read(base + d.fields[ti].offset, d.fields[ti].type) / d.time.clock_hz;
      out.rows.push({ offset: base, time: t, values, ok });
    }
    if (!out.rows.length) out.error = 'No whole record found in the first bytes: check the framing.';
    out.bad_checks = out.rows.filter((r) => r.ok === false).length;
    out.hex_at = out.rows[0]?.offset ?? 0;
    out.hex = [...bytes.subarray(out.hex_at, out.hex_at + 64)];
    return out;
  }
  // a set's file patterns, as the core's `CheckSet::is_for`: `*` and `?` on the name (with a `/`, the end of the path)
  const forFile = (set, path) => {
    const pats = (set.files ?? []).filter((p) => p.trim());
    const parts = path.split(/[\\/]/).filter(Boolean);
    const glob = (p, t) => new RegExp('^' + p.replace(/[.+^$()|[\]{}\\]/g, (c) => '\\' + c).replace(/\*/g, '.*').replace(/\?/g, '.') + '$', 'i').test(t);
    return !pats.length || pats.some((p) => { const g = p.trim().split('/'); return g.length <= parts.length && g.every((x, i) => glob(x, parts[parts.length - g.length + i])); });
  };
  // the filter language: atoms joined by `and`, groups joined by `or`
  const parseFilter = (text) => {
    const s = String(text || '').trim().toLowerCase();
    if (!s) return { test: () => true };
    const num = '(-?\\d*\\.?\\d+(?:e-?\\d+)?)';
    const atoms = [];
    for (const g of s.split(/\s+or\s+/)) {
      const tests = [];
      for (const part of g.split(/\s+and\s+/)) {
        const x = part.trim();
        let m;
        const same = (v, p) => v === p || (Number.isNaN(v) && Number.isNaN(p));
        if (x === 'blank') tests.push((v) => Number.isNaN(v));
        else if (x === 'changed') tests.push((v, p) => p === undefined || !same(v, p));
        else if (x === 'not changed' || x === '!changed' || x === 'unchanged') tests.push((v, p) => p !== undefined && same(v, p));
        else if ((m = x.match(new RegExp(`^${num}\\s*\\.\\.\\s*${num}$`)))) tests.push((v) => v >= +m[1] && v <= +m[2]);
        else if ((m = x.match(new RegExp(`^(>=|<=|!=|>|<|=)?\\s*${num}$`)))) {
          const a = +m[2];
          const op = m[1] || '=';
          tests.push((v) => ({ '>': v > a, '<': v < a, '>=': v >= a, '<=': v <= a, '=': Math.abs(v - a) < 1e-9, '!=': !Number.isNaN(v) && Math.abs(v - a) >= 1e-9 })[op]);
        } else return { error: `can't read "${x}"` };
      }
      atoms.push(tests);
    }
    // `p`: the row before's value (undefined for the file's first row), for `changed`
    return { test: (v, p) => atoms.some((g) => g.every((t) => t(v, p))) };
  };
  const listeners = new Map();
  const send = (ch, message) => callbacks.get(ch.id)?.({ message, index: ch.next++ });
  const emit = (event, payload) => (listeners.get(event) || []).forEach((h) => callbacks.get(h)?.({ event, id: h, payload }));

  let nextFile = 1;
  const commands = {
    launch: () => ({ file: fake.launch, gate: null, gateMode: null }),
    needs_descriptor: ({ path }) => !!fake.bins[path] && !claimed(path),
    folder_sniff({ paths }) {
      fake.sniffs.push(paths);
      return paths.map((p) => (fake.bins[p] ? true : null));
    },
    descriptor_list: ({ path }) => known(path),
    descriptor_preview({ path, descriptor }) {
      fake.previewed.push(descriptor);
      return previewOf(fake.bins[path].bytes, descriptor);
    },
    descriptor_find_frames({ path }) {
      const b = fake.bins[path].bytes;
      for (let w = 2; w >= 1; w--) for (let stride = 4; stride <= 256; stride++) {
        if (stride * 8 > b.length) break;
        if ([...b.subarray(0, w)].every((x) => x === 0)) continue;
        let ok = true;
        for (let k = 1; k < 8 && ok; k++) for (let j = 0; j < w; j++) ok &&= b[k * stride + j] === b[j];
        if (ok) return { sync: [...b.subarray(0, w)].map((x) => x.toString(16).padStart(2, '0').toUpperCase()).join(''), stride, start: 0 };
      }
      return null;
    },
    descriptor_save({ descriptor, replace, shadow }) {
      const problem = problemOf(descriptor);
      if (problem) throw problem;
      fake.savedDescriptors.push({ descriptor, replace, shadow });
      let id = slug(descriptor.name);
      // your copy of a folder's descriptor keeps its id; one the same as the folder's keeps no copy
      if (shadow) {
        id = nameOf(shadow).replace(/\.toml$/, '');
        const theirs = fake.sharedDecoders[dirOf(dirOf(dirOf(shadow)))]?.[id];
        if (JSON.stringify(theirs) === JSON.stringify(descriptor)) {
          delete fake.decoders[id];
          delete fake.decoderBases?.[id];
          return { id, path: shadow, shared: true, descriptor, claims: false };
        }
        (fake.decoderBases ??= {})[id] = JSON.stringify(theirs);
      } else if (replace && fake.decoders[replace]) {
        if (slug(fake.decoders[replace].name) === id) id = replace;
        else delete fake.decoders[replace];
      } else for (let n = 2; fake.decoders[id]; n++) id = `${slug(descriptor.name)}-${n}`;
      fake.decoders[id] = descriptor;
      return { id, path: `/cache/decoders/${id}.toml`, shared: false, descriptor, claims: false };
    },
    descriptor_share({ path, descriptor, over }) {
      if (fake.readOnly.includes(dirOf(path))) throw `can't write to ${dirOf(path)}/.tlmbench/decoders: Read-only file system (os error 30)`;
      // an edit to the folder's descriptor writes over it, and your copy of it (now the same) goes
      const id = over ? nameOf(over).replace(/\.toml$/, '') : slug(descriptor.name);
      (fake.sharedDecoders[dirOf(path)] ??= {})[id] = descriptor;
      if (JSON.stringify(fake.decoders[id]) === JSON.stringify(descriptor)) delete fake.decoders[id];
      return `${dirOf(path)}/.tlmbench/decoders/${id}.toml`;
    },
    import_inspect({ paths }) {
      return paths.map((path) => {
        const insp = fake.csvs[path];
        if (!insp) return { path, inspection: null, error: 'not a CSV, TSV, TXT, HDF5 or MAT file', found: { exact: null, near: null } };
        const names = insp.columns.map((c) => c.source);
        const exact = fake.profiles[insp.header_key]?.profile ?? null;
        let near = null;
        if (!exact) {
          for (const saved of Object.values(fake.profiles)) {
            const share = names.filter((n) => saved.header.includes(n)).length / Math.max(names.length, saved.header.length);
            if (share >= 0.6 && (!near || share > near[0])) near = [share, saved];
          }
        }
        return { path, inspection: insp, error: null, found: { exact, near } };
      });
    },
    profile_save({ header, profile }) {
      fake.saved.push({ header, profile });
      fake.profiles[[...header].sort().join('\u0000')] = { header, profile };
      return null;
    },
    profile_list: () => Object.values(fake.profiles),
    profile_delete({ header }) {
      delete fake.profiles[[...header].sort().join('\u0000')];
      return null;
    },
    /** Settings › Reset app…: what the core removes from the cache (profiles empty the fake's list). */
    reset_app({ kinds }) {
      (fake.resets ??= []).push(kinds);
      if (kinds.includes('profiles')) fake.profiles = {};
      return kinds;
    },
    // the packet types of the descriptor that names the file (each opens as its own recording)
    packet_parts: ({ path }) => (known(path).find((k) => k.claims)?.descriptor.packet_types ?? []).map((t) => t.name),
    open({ path, profile: given, part, recipes, exclude, adjust, progress }) {
      fake.adjusts.push(adjust ?? []);
      badWhen(adjust);
      fake.opened.push({ path, part: part ?? null });
      // the core applies the header's saved profile when none is given
      const profile = given ?? fake.profiles[fake.csvs[path]?.header_key]?.profile ?? null;
      fake.openedWith.push({ path, profile });
      if (fake.bins[path] && !fake.files[path]) {
        if (!claimed(path)) throw `${path}: not a format tlmbench knows`;
        fake.files[path] = fake.bins[path].spec;
      }
      let spec = fake.files[path];
      const types = known(path).find((k) => k.claims)?.descriptor.packet_types ?? [];
      if (types.length && fake.bins[path]) {
        if (part == null) throw `${path} holds ${types.length} packet types (${types.map((t) => t.name).join(', ')}): say which one to open`;
        spec = fake.bins[path].spec.parts?.[part] ?? fake.bins[path].spec;
      }
      if (!spec) throw `couldn't open ${path}: no such file`;
      const r = recording(path, spec);
      // a profile's names, units and categories land on the channels in order (the core does this when it decodes)
      const numeric = (fake.csvs[path]?.columns ?? []).filter((c) => c.kind === 'number').map((c) => c.source);
      r.chans.forEach((c, k) => {
        const ch = profile?.columns?.find((x) => x.source === numeric[k]);
        if (ch?.name) c.name = ch.name;
        if (ch?.unit != null) c.unit = ch.unit || null;
        if (ch?.category) c.category = ch.category;
      });
      const id = nextFile++;
      const ch = progress && { id: progress.id ?? Number(String(progress).replace(/\D/g, '')), next: 0 };
      fake.open.set(id, { r, progress: ch });
      r.base = r.chans.slice();
      const { derived, skipped } = applyRecipes(r, [...(recipes ?? []), ...(profile?.recipes ?? []).filter((n) => !(recipes ?? []).includes(n) && !(exclude ?? []).includes(n))], exclude ?? []);
      adjustTo(r, adjust);
      r.derivedOn = derived.length > 0;
      const info = { path, ...(part ? { part } : {}), format: path.endsWith('.csv') ? 'csv' : 'tlm', samples: r.samples, time: r.index ? { kind: 'index' } : r.timeCol ? { kind: 'column', name: r.timeCol } : { kind: 'rate', hz: r.rate }, channels: r.chans, skipped: [] };
      const out = { id, info, range: [String(timeAt(r, 0)), String(timeAt(r, r.samples - 1))], status: r.built ? { state: 'built' } : { state: 'building', done: 0, total: r.samples }, derived, skipped, missing: missingOf(r, adjust), ...(profile ? { profile } : {}), event_channels: [...(profile?.event_columns ?? []).map((src) => r.chans[numeric.indexOf(src)]?.name).filter(Boolean), ...(fake.descriptorEvents?.[path] ?? [])] };
      // a small file the core reads before its reply gets here (the desktop app's channel is quicker than the reply):
      // its progress, to the end, comes first
      if (spec.readByReply && ch) {
        r.done = r.samples;
        r.built = true;
        send(ch, { done: r.samples, total: r.samples, builtUntil: String(timeAt(r, r.samples - 1)), error: null });
      }
      // `zeroFirst`: browser-only mode's way: "0 of n" before reading the file whole, a reply that says built, nothing after
      if (spec.zeroFirst && ch) send(ch, { done: 0, total: r.samples, builtUntil: null, error: null });
      return out;
    },
    // derived channels: the library (`recipes`), the recipes each open or apply was given, and what a check or spectrum was asked
    /** The events you added, by file path (the core keeps them per recording in the app cache). */
    events_list({ file }) {
      return fake.events[fake.open.get(file).r.path] ?? [];
    },
    event_save({ file, event }) {
      if (fake.eventSaveFails) throw fake.eventSaveFails;
      const path = fake.open.get(file).r.path;
      const all = (fake.events[path] ?? []).filter((e) => e.id !== event.id).concat({ source: 'user', channels: [], ...event });
      all.sort((a, b) => (BigInt(a.start) < BigInt(b.start) ? -1 : 1));
      fake.events[path] = all;
      fake.eventSaves.push(event);
      return all;
    },
    event_delete({ file, id }) {
      const path = fake.open.get(file).r.path;
      fake.events[path] = (fake.events[path] ?? []).filter((e) => e.id !== id);
      return fake.events[path];
    },
    check_sets_list: () => JSON.parse(JSON.stringify(fake.checkSets)),
    check_set_save({ set, replacing }) {
      fake.checkSetSaves.push({ set: JSON.parse(JSON.stringify(set)), replacing: replacing ?? null });
      const k = fake.checkSets.findIndex((x) => x.name === (replacing ?? set.name));
      if (k >= 0) fake.checkSets[k] = JSON.parse(JSON.stringify(set));
      else fake.checkSets.push(JSON.parse(JSON.stringify(set)));
      return null;
    },
    check_set_delete({ name }) {
      fake.checkSets = fake.checkSets.filter((s) => s.name !== name);
      return null;
    },
    checks_run({ file, sets }) {
      const r = fake.open.get(file).r;
      fake.checkRuns.push({ path: r.path, sets: sets.slice() });
      return sets.map((n) => fake.checkSets.find((s) => s.name === n)).filter((s) => s && forFile(s, r.path)).map((set) => checkRun(r, set));
    },
    /** A file that isn't open, checked by the folder run: its outcomes are `fake.checkFileOutcomes[path][check name]`, else the general ones. */
    // a test can hold the folder run's files (`holdFolderRun`) and let them go one at a time with `releaseFolderRun()`
    checks_run_path(args) {
      if (!fake.holdFolderRun) return commands.checks_run_path_now(args);
      return new Promise((res, rej) => fake.folderHeld.push(() => { try { res(commands.checks_run_path_now(args)); } catch (e) { rej(e); } }));
    },
    checks_run_path_now({ path, sets }) {
      const r = recording(path, fake.files[path] ?? {});
      if (fake.checkFileTimes?.[path]) r.t0 = BigInt(fake.checkFileTimes[path]);
      fake.checkRuns.push({ path, sets: sets.slice(), folder: true });
      const saved = fake.checkOutcomes;
      fake.checkOutcomes = { ...saved, ...(fake.checkFileOutcomes?.[path] ?? {}) };
      try {
        // as the core: a set for other files is left out, and so is one for any file where nothing can run
        const out = sets
          .map((n) => fake.checkSets.find((s) => s.name === n))
          .filter((s) => s && forFile(s, path))
          .map((set) => ({ ...checkRun(r, set), t_first: String(timeAt(r, 0)) }))
          .filter((x) => { const set = fake.checkSets.find((s) => s.name === x.set); return !(set.runs_on_any_file && !x.result.rollup.applies && !x.result.rollup.events); });
        if (fake.checkFileOutcomes?.[path]?.__error) throw fake.checkFileOutcomes[path].__error;
        return out;
      } finally {
        fake.checkOutcomes = saved;
      }
    },
    /** A file's row in File stats, from the file's spec: `nums` (channel → the numbers over it, with its `unit`), `seconds`
     *  it runs, `start` (ms since 1970), `parts` (a spec per packet type) or `broken` (why it can't be read). What was asked is in
     *  `fileStatReads`; a test holds the reads with `holdFileStats` and lets them go one at a time with `releaseFileStats()`. */
    file_stats({ path, channels, token, recipes, adjust }) {
      const one = (spec, part) => {
        const names = spec.channels ?? ['accel_x', 'accel_y'];
        const has = (spec.derived ?? []).concat(names);
        const t0 = spec.start ? BigInt(spec.start) * 1000000n : spec.relative ? 0n : T0;
        const secs = spec.seconds ?? 200;
        return {
          path, ...(part ? { part } : {}), samples: secs * 10, timed: spec.time !== 'index', time: spec.timeColumn,
          t_first: String(t0), t_last: String(t0 + BigInt(Math.round(secs * 1e9))), duration: secs * 1e9,
          channels: names.map((name, k) => ({ name, unit: spec.nums?.[name]?.unit ?? spec.units?.[k], ...(spec.labels?.[name] ? { text: true } : {}) })).concat((spec.derived ?? []).map((name) => ({ name, unit: 'W', derived: true }))),
          stats: channels.filter((c) => has.includes(c)).map((channel) => {
            const n = { min: 0, max: 1, mean: 0.5, std: 0.1, count: secs * 10, missing: 0, ...spec.nums?.[channel] };
            const at = (k) => (n[k] == null ? null : String(t0 + BigInt(Math.round((n[`${k}At`] ?? secs / 2) * 1e9))));
            return { channel, unit: n.unit ?? spec.units?.[names.indexOf(channel)], count: n.count, min: n.min, min_t: at('min'), max: n.max, max_t: at('max'), mean: n.mean, std: n.std, missing: n.missing };
          }),
        };
      };
      const now = () => {
        const spec = fake.files[path] ?? fake.bins[path]?.spec ?? {};
        if (spec.broken) throw spec.broken;
        return spec.parts ? Object.entries(spec.parts).map(([part, x]) => one(x, part)) : [one(spec)];
      };
      if (fake.fileStatsStopped.has(token)) return null;
      fake.fileStatReads.push({ path, channels: [...channels], token, recipes, adjust });
      if (!fake.holdFileStats) return now();
      return new Promise((res, rej) => fake.fileStatsHeld.push({ token, go: (stopped) => { try { res(stopped ? null : now()); } catch (e) { rej(e); } } }));
    },
    /** A read being stopped answers nothing; one stopped before it began never starts. */
    file_stats_stop({ token }) {
      fake.fileStatsStopped.add(token);
      const k = fake.fileStatsHeld.findIndex((h) => h.token === token);
      if (k >= 0) fake.fileStatsHeld.splice(k, 1)[0].go(true);
    },
    /** The core's rule (crates/core/src/odd.rs): over six typical distances from the middle, five values or more. */
    stand_out({ columns }) {
      const median = (v) => { const s = [...v].sort((a, b) => a - b); const n = s.length; return n % 2 ? s[(n - 1) / 2] : (s[n / 2 - 1] + s[n / 2]) / 2; };
      return columns.map((c) => {
        const real = c.filter((x) => x != null);
        if (real.length < 5) return c.map(() => 0);
        const mid = median(real);
        const far = real.map((x) => Math.abs(x - mid));
        const same = median(far) === 0;
        const typical = same ? (far.reduce((a, b) => a + b, 0) / far.length) * 1.2533 : median(far) * 1.4826;
        return c.map((x) => (x == null || Math.abs(x - mid) <= 6 * typical || Math.abs(x - mid) <= (same ? 0.01 : 1e-6) * Math.max(Math.abs(x), Math.abs(mid)) ? 0 : (x - mid) / typical));
      });
    },
    write_text_file({ path, text }) {
      fake.written = { path, text };
      return null;
    },
    check_preview({ file, check }) {
      const r = fake.open.get(file).r;
      fake.checkPreviews.push(JSON.parse(JSON.stringify(check)));
      return outcomeOf(r, check);
    },
    recipes_list: () => fake.recipes.map((r) => ({ ...r })),
    recipe_save({ recipe, replacing }) {
      const bad = exprError(recipe.expr);
      if (bad) throw `${bad.msg} (at ${bad.at})`;
      const k = fake.recipes.findIndex((r) => r.name === (replacing ?? recipe.name));
      if (k >= 0) fake.recipes[k] = { ...recipe };
      else fake.recipes.push({ ...recipe });
      fake.recipeSaves.push({ recipe: { ...recipe }, replacing: replacing ?? null });
      return null;
    },
    recipe_delete({ name }) {
      fake.recipes = fake.recipes.filter((r) => r.name !== name);
      return null;
    },
    recipes_export: ({ names }) => `schema = 1\n${fake.recipes.filter((r) => !names.length || names.includes(r.name)).map((r) => `\n[[recipe]]\nname = "${r.name}"\nexpr = "${r.expr}"\nautomatic = ${r.automatic}\n`).join('')}`,
    recipes_import({ text }) {
      if (!/schema = 1/.test(text)) throw 'recipe file schema is not supported';
      const names = [...text.matchAll(/name = "([^"]+)"\s*\nexpr = "([^"]+)"(?:\s*\n(?:unit = "[^"]*"\s*\n)?automatic = (true|false))?/g)];
      names.forEach((m) => (fake.recipes = fake.recipes.filter((r) => r.name !== m[1]).concat({ name: m[1], expr: m[2], automatic: m[3] !== 'false' })));
      return names.map((m) => m[1]);
    },
    set_expr_env({ labels, limits }) {
      fake.exprEnv = { labels, limits };
      // `holdExprEnv`: the reply waits for `releaseExprEnv()`
      if (fake.holdExprEnv) return new Promise((res) => (fake.releaseExprEnv = () => ((fake.holdExprEnv = false), res(null))));
    },
    /** An open file opened again with other adjustments: every open or apply's list is in `adjusts`. */
    adjust_apply({ file, adjust, recipes, exclude }) {
      const o = fake.open.get(file);
      if (!o) throw 'that file is not open';
      fake.adjusts.push(adjust ?? []);
      fake.adjustFiles.push(file);
      badWhen(adjust);
      const r = o.r;
      adjustTo(r, adjust);
      r.chans = r.base.slice();
      const { derived, skipped } = applyRecipes(r, recipes, exclude ?? []);
      shownAs(file, r, derived, true);
      const info = { path: r.path, format: 'tlm', samples: r.samples, time: r.index ? { kind: 'index' } : { kind: 'rate', hz: r.rate }, channels: r.chans, skipped: [] };
      return { id: file, info, range: [String(timeAt(r, 0)), String(timeAt(r, r.samples - 1))], status: { state: 'built' }, derived, skipped, missing: missingOf(r, adjust) };
    },
    missing_between({ file, channels }) {
      const o = fake.open.get(file);
      if (!o) throw 'that file is not open';
      return channels.filter((c) => (o.r.missing ?? []).some((m) => m.channel === c)).map((c) => ({ channel: c, count: 3, ns: 3e6 }));
    },
    derive_apply({ file, recipes, exclude, group, prefixes, progress }) {
      const o = fake.open.get(file);
      if (!o) throw 'that file is not open';
      const r = o.r;
      r.chans = r.base.slice();
      // the other files of the tab: their channels by the names the tab gives them, and by their file's short name
      const extra = (fake.open.get(group)?.group?.members ?? []).slice(1).flatMap((m, i) => fake.open.get(m.file).r.chans.flatMap((c) => [`${c.name}·${i + 2}`, ...(prefixes?.[i + 1] ? [`${prefixes[i + 1]} ${c.name}`] : [])]));
      const { derived, skipped } = applyRecipes(r, recipes, exclude ?? [], extra);
      shownAs(file, r, derived, false);
      fake.derivedApplied.push({ file, recipes, exclude, group, ...(prefixes ? { prefixes } : {}) });
      const info = { path: r.path, format: 'tlm', samples: r.samples, time: r.index ? { kind: 'index' } : { kind: 'rate', hz: r.rate }, channels: r.chans, skipped: [] };
      return { id: file, info, range: [String(timeAt(r, 0)), String(timeAt(r, r.samples - 1))], status: { state: 'built' }, derived, skipped, missing: r.missing ?? [] };
    },
    derive_check({ file, expr, prefixes }) {
      const o = fake.open.get(file);
      if (!o) throw 'that file is not open';
      fake.checks.push(expr);
      const alias = (o.group?.members ?? []).slice(1).flatMap((m, i) => (prefixes?.[i + 1] ? fake.open.get(m.file).r.chans.map((c) => `${prefixes[i + 1]} ${c.name}`) : []));
      const bad = exprError(expr) ?? exprNames(expr).filter((n) => !o.r.chans.some((c) => c.name === n) && !alias.includes(n)).map((n) => ({ msg: `There's no channel called ${n}`, at: expr.indexOf(n) }))[0];
      if (bad) return { preview: null, error: bad };
      return { preview: { samples: Math.min(o.r.samples, 1048576), values: Math.min(o.r.samples, 1048576), min: -2.5, max: 2.5, mean: 0.1, number: /^\s*(mean|max|min)\(/.test(expr) ? 0.1 : null }, error: null };
    },
    spectrum({ file, channels, t0, t1 }) {
      const o = fake.open.get(file);
      if (!o) throw 'that file is not open';
      fake.spectra.push({ file, channels, t0, t1 });
      if (fake.spectrumNone) return [];
      const n = 1024;
      return channels.map((channel) => ({ channel, df: o.r.rate / n, nyquist: o.r.rate / 2, peak_hz: 12.5 * (channel + 1), peak_amp: 1 + channel, n, mag: Array.from({ length: n / 2 + 1 }, (_, k) => 1 / (1 + k) + (k === 13 * (channel + 1) ? 1 + channel : 0)) }));
    },
    // a Spectrogram pane's picture as the core's bytes (crates/expr/src/spectrogram.rs, `encode`): a tone of amplitude 1 +
    // the channel's number that rises from a tenth to seven tenths of the highest frequency over the recording
    spectrogram({ file, tab, channel, t0, t1, ask }) {
      const o = fake.open.get(file);
      if (!o) throw 'that file is not open';
      fake.spectrograms.push({ file, tab, channel, t0, t1, ask });
      if (fake.spectrogramAs === 'fails') throw 'no such channel';
      const r = o.r;
      const [a, b] = [Number(t0), Number(t1)];
      const n = Math.max(0, Math.round(((b - a) / 1e9) * r.rate));
      const top = r.rate / 2;
      const [lo, hi] = ask.hz ?? [0, top];
      let window = ask.window ?? 16;
      while (!ask.window && window < 4096 && window * window < 16 * n) window *= 2;
      const short = fake.spectrogramAs === 'short' || n < 16;
      const [cols, rows] = short ? [0, 0] : [Math.min(ask.cols, n), Math.min(ask.rows, 1024)];
      const buf = new ArrayBuffer(104 + 4 * cols * rows);
      const v = new DataView(buf);
      [...'TLMG'].forEach((c, k) => v.setUint8(k, c.charCodeAt(0)));
      v.setUint32(4, cols, true);
      v.setUint32(8, rows, true);
      v.setUint32(12, window, true);
      v.setBigInt64(24, BigInt(t0), true);
      v.setBigInt64(32, BigInt(t1), true);
      v.setFloat64(40, r.rate, true);
      v.setFloat64(48, lo, true);
      v.setFloat64(56, hi, true);
      v.setFloat64(64, fake.spectrogramRead, true);
      v.setUint32(20, fake.spectrogramAs === 'absent' ? 1 : 0, true);
      v.setFloat64(96, fake.spectrogramAs === 'uneven' ? 1 : fake.spectrogramUneven, true);
      const amp = new Float32Array(buf, 104);
      const [f0, f1] = [Number(timeAt(r, 0)), Number(timeAt(r, r.samples - 1))];
      let best = null;
      for (let c = 0; c < cols; c++) {
        const t = a + ((c + 0.5) / cols) * (b - a);
        const tone = top * (0.1 + 0.6 * ((t - f0) / (f1 - f0)));
        for (let q = 0; q < rows; q++) {
          const hz = lo + ((q + 0.5) / rows) * (hi - lo);
          const x = ['blank', 'uneven', 'absent'].includes(fake.spectrogramAs) || t < f0 || t > f1 ? NaN : fake.spectrogramAs === 'flat' ? 0 : 1e-4 + (1 + channel) * Math.exp(-(((hz - tone) / (top * 0.02)) ** 2));
          amp[c * rows + q] = x;
          if (x > (best?.x ?? 0)) best = { x, t, hz };
        }
      }
      if (best) {
        v.setUint32(16, 1, true);
        v.setBigInt64(72, BigInt(Math.round(best.t)), true);
        v.setFloat64(80, best.hz, true);
        v.setFloat64(88, best.x, true);
      }
      return buf;
    },
    // a Gauges pane's frame: the value at t, min and max from the start of the view to t, the run start and a trace
    widgets_frame({ file, t, view, widgets }) {
      const r = fake.open.get(file)?.r;
      if (!r) throw 'that file is not open';
      fake.frames.push({ file, t, view, widgets });
      const val = (ch, i) => (fake.frameValue[r.chans[ch]?.name] ? fake.frameValue[r.chans[ch].name](i) : valueAt(r, ch, i));
      const i = clampI(r, indexAt(r, t));
      const a = clampI(r, indexAt(r, view.t0));
      const b = clampI(r, indexAt(r, view.t1));
      return {
        index: i,
        t: String(timeAt(r, i)),
        widgets: widgets.map((w) => {
          const ch = Math.min(w.channel, r.chans.length - 1);
          let [min, max] = [null, null];
          if (w.minmax && r.built) {
            [min, max] = [Infinity, -Infinity];
            for (let k = Math.min(a, i); k <= i; k += Math.max(1, Math.floor((i - a) / 400))) [min, max] = [Math.min(min, val(ch, k)), Math.max(max, val(ch, k))];
          }
          let runStart = null;
          if (w.run) {
            let k = i;
            while (k > 0 && val(ch, k - 1) === val(ch, i)) k--;
            runStart = String(timeAt(r, k));
          }
          const trace = [];
          if (w.trace) for (let q = 0; q < w.trace; q++) trace.push(q / (w.trace - 1), val(ch, Math.round(a + ((b - a) * q) / (w.trace - 1))));
          return { value: val(ch, i), min, max, runStart, trace };
        }),
      };
    },
    // an XY pane's points: pairs by index, thinned to maxPoints; the range of the pairs in the span
    xy_points({ file, span, ask }) {
      const r = fake.open.get(file)?.r;
      if (!r) throw 'that file is not open';
      fake.xyAsks.push({ file, span, ask });
      const a = clampI(r, indexAt(r, span.t0));
      const b = clampI(r, indexAt(r, span.t1));
      const n = Math.max(1, Math.min(ask.maxPoints ?? 100000, b - a + 1));
      const val = (ch, i) => (fake.frameValue[r.chans[ch]?.name] ? fake.frameValue[r.chans[ch].name](i) : valueAt(r, ch, i));
      const series = ask.ys.map((y) => {
        const idx = Array.from({ length: n }, (_, q) => a + Math.round(((b - a) * q) / Math.max(1, n - 1)));
        return { y, t: idx.map((i) => timeAt(r, i)), x: idx.map((i) => val(ask.x, i)), ys: idx.map((i) => val(y, i)) };
      });
      const all = series.flatMap((s) => s.x.map((x, q) => [x, s.ys[q]]));
      const buf = new ArrayBuffer(48 + series.reduce((m, s) => m + 8 + 24 * s.x.length, 0));
      const v = new DataView(buf);
      [...'TLMX'].forEach((c, k) => v.setUint8(k, c.charCodeAt(0)));
      v.setUint32(4, series.length, true);
      v.setUint32(8, (all.length ? 2 : 0) | (ask.maxPoints && b - a + 1 > ask.maxPoints ? 1 : 0), true);
      const rg = all.length ? [Infinity, -Infinity, Infinity, -Infinity] : [NaN, NaN, NaN, NaN];
      for (const [x, y] of all) [rg[0], rg[1], rg[2], rg[3]] = [Math.min(rg[0], x), Math.max(rg[1], x), Math.min(rg[2], y), Math.max(rg[3], y)];
      rg.forEach((x, k) => v.setFloat64(16 + 8 * k, x, true));
      let at = 48;
      for (const s of series) {
        v.setUint32(at, s.y, true);
        v.setUint32(at + 4, s.x.length, true);
        at += 8;
        s.t.forEach((t, q) => v.setBigInt64(at + 8 * q, t, true));
        s.x.forEach((x, q) => v.setFloat64(at + 8 * s.x.length + 8 * q, x, true));
        s.ys.forEach((y, q) => v.setFloat64(at + 16 * s.x.length + 8 * q, y, true));
        at += 24 * s.x.length;
      }
      return buf;
    },
    group_set({ group, members, progress }) {
      const rs = members.map((m) => fake.open.get(m.file)?.r);
      if (rs.some((r) => !r)) throw 'that file is not open';
      const chans = rs.flatMap((r, i) => r.chans.map((c) => ({ ...c, name: i ? `${c.name}·${i + 1}` : c.name })));
      const comp = Object.assign(Object.create(rs[0]), { chans });
      const id = group ?? nextFile++;
      // `groupProgress`: the tab's build progress over its files (as the core's thread sends it); `groupReadByReply`: all
      // of it before the reply, as for a tab whose files were read by then
      const ch = progress && { id: progress.id ?? Number(String(progress).replace(/\D/g, '')), next: 0 };
      const o = { r: comp, group: { members: members.map((m) => ({ file: m.file, knots: m.knots })) }, ...(ch ? { groupProgress: ch } : {}) };
      fake.open.set(id, o);
      fake.groupSets.push(members.map((m) => m.file));
      if (fake.groupReadByReply && ch) {
        const total = rs.reduce((a, r) => a + r.samples, 0);
        send(ch, { done: total, total, builtUntil: null, error: null });
      }
      return groupOut(id, o);
    },
    group_state({ group }) {
      return groupOut(group, fake.open.get(group));
    },
    group_map({ group, slot, knots }) {
      const o = fake.open.get(group);
      o.group.members[slot].knots = knots;
      fake.groupMaps.push({ slot, knots });
      return groupOut(group, o);
    },
    align_estimate({ group, slot, method }) {
      const o = fake.open.get(group);
      fake.aligns.push({ slot, method });
      const rf = fake.open.get(o.group.members[0].file).r;
      const tf = fake.open.get(o.group.members[slot].file).r;
      const rmap = o.group.members[0].knots;
      const res = fake.alignResults[method.method];
      if (res instanceof Error) throw res.message;
      if (res) return { knots: res.knots, residuals: res.residuals ?? [], quality: res.quality ?? 1, note: res.note ?? null, channel: res.channel ?? null };
      switch (method.method) {
        case 'starts': return { knots: [['0', String(knotsAt(rmap, timeAt(rf, 0)) - timeAt(tf, 0))]], residuals: [], quality: 1, note: null, channel: null };
        case 'clock': return { knots: rmap, residuals: [], quality: 1, note: null, channel: null };
        case 'manual': return { knots: [['0', String(knotsAt(rmap, timeAt(rf, 0)) - timeAt(tf, 0) + BigInt(Math.round(method.seconds * 1e9)))]], residuals: [], quality: 1, note: null, channel: null };
        case 'sync': {
          const p = method.pairs.map(([a, b]) => [BigInt(a), BigInt(b)]);
          const knots = p.length === 1 ? [['0', String(p[0][1] - p[0][0])]] : [p[0], p[p.length - 1]].map(([a, b]) => [String(a), String(b)]);
          return { knots, residuals: p.map(([a]) => [String(a), 0]), quality: 1, note: null, channel: null };
        }
        default: throw 'No clear match';
      }
    },
    close({ file }) {
      fake.open.delete(file);
      return null;
    },
    async view({ file, tab, generation, precision, entries }) {
      fake.tabsAsked.push(`view:${tab}`);
      const o = fake.open.get(file);
      if (!o) throw 'that file is not open';
      const r = o.r;
      if (o.group) {
        const parts = entries.map((e) => {
          const traces = e.channels
            .filter((ch) => ch < r.chans.length)
            .map((ch) => {
              const { m, r: pr, local } = groupRoute(o, ch);
              const vp = { ...e, t0: String(knotsAt(m.knots, BigInt(e.t0), true)), t1: String(knotsAt(m.knots, BigInt(e.t1), true)) };
              const tr = gaps(pr, vp, reduce(pr, local, vp, pr.done || 0));
              return { channel: ch, coarse: false, fromPyramid: true, reduceUs: 5, ...tr, t: tr.t.map((t) => knotsAt(m.knots, BigInt(t))) };
            });
          return [e.id, encode(generation, e, null, traces)];
        });
        return encodeBatch(generation, parts);
      }
      const cold = !!fake.files[r.path]?.cold;
      const coarse = precision === 'coarse' && cold;
      fake.precisions.push(precision);
      for (const e of entries) fake.connectAsked.push(!!e.connectGaps);
      // a cold file's exact view reads the file: slow, as in the core
      if (cold && !coarse) await new Promise((ok) => setTimeout(ok, fake.files[r.path]?.exactMs ?? 800));
      const builtUntil = r.built ? null : r.done ? timeAt(r, r.done - 1) : BigInt(entries[0]?.t0 ?? 0);
      const parts = entries.map((e) => {
        const traces = e.channels
          .filter((ch) => ch < r.chans.length)
          .map((ch) => ({ channel: ch, coarse, fromPyramid: true, reduceUs: 5, ...tail(e, gaps(r, e, reduce(r, ch, e, r.done || 0))) }));
        fake.views.push({ id: e.id, channels: e.channels.length, since: e.since ?? null, t0: e.t0, t1: e.t1, widthPx: e.widthPx, points: traces.reduce((a, t) => a + t.t.length, 0), at: performance.now(), polledEnd: fake.polledEnd ?? null });
        if (fake.views.length > 400) fake.views.shift();
        return [e.id, encode(generation, e, builtUntil, traces)];
      });
      return encodeBatch(generation, parts);
    },
    values_at({ file, tab, channels, t }) {
      fake.tabsAsked.push(`values_at:${tab}`);
      const r = fake.open.get(file)?.r;
      if (!r) throw 'that file is not open';
      const og = fake.open.get(file);
      if (og.group) {
        const got = channels.filter((ch) => ch < r.chans.length).map((ch) => {
          const { m, r: pr, local } = groupRoute(og, ch);
          const own = knotsAt(m.knots, BigInt(t), true);
          const i = clampI(pr, Math.round(Number(own - (pr.t0 ?? T0)) / Number(dtNs(pr))));
          return { channel: ch, index: i, t: String(knotsAt(m.knots, timeAt(pr, i))), value: valueAt(pr, local, i) };
        });
        fake.lastValues = Object.fromEntries(got.map((n) => [n.channel, n.value]));
        return got;
      }
      const i = clampI(r, Math.round(Number(BigInt(t) - (r.t0 ?? T0)) / Number(dtNs(r))));
      const hide = hidden(tab);
      const got = channels.filter((ch) => ch < r.chans.length).map((ch) => ({ channel: ch, index: i, t: String(timeAt(r, i)), value: hide(i) ? null : valueAt(r, ch, i) }));
      fake.lastValues = Object.fromEntries(got.map((n) => [n.channel, n.value]));
      return got;
    },
    stats({ file, tab, channels, span }) {
      fake.tabsAsked.push(`stats:${tab}`);
      const r = fake.open.get(file)?.r;
      if (!r) throw 'that file is not open';
      if (!r.built) return null;
      // `fake.statsWait`: how many whole-file asks find the file still being read (it was opened again)
      if (fake.statsWait > 0 && BigInt(span.t1) - BigInt(span.t0) > 60_000_000_000n && fake.statsWait--) return null;
      const a = clampI(r, Math.ceil(Number(BigInt(span.t0) - (r.t0 ?? T0)) / Number(dtNs(r))));
      const b = clampI(r, Math.ceil(Number(BigInt(span.t1) - (r.t0 ?? T0)) / Number(dtNs(r))) - 1);
      return channels.map((ch) => {
        let [n, sum, sq, min, max, minI, maxI] = [0, 0, 0, Infinity, -Infinity, a, a];
        const hide = hidden(tab);
        for (let i = a; i <= b; i++) {
          if (hide(i)) continue;
          const v = valueAt(r, ch, i);
          n++;
          sum += v;
          sq += v * v;
          if (v < min) [min, minI] = [v, i];
          if (v > max) [max, maxI] = [v, i];
        }
        const mean = n ? sum / n : null;
        return { channel: ch, count: n, min: n ? min : null, minT: n ? String(timeAt(r, minI)) : null, max: n ? max : null, maxT: n ? String(timeAt(r, maxI)) : null, mean, std: n ? Math.sqrt(Math.max(0, sq / n - mean * mean)) : null };
      });
    },
    // the raw samples in [t0, t1), rows offset..offset + limit, in the app's rows format
    rows({ file, channels, span, offset, limit, query }) {
      (fake.rowsChannels ??= []).push([...channels]);
      const r = fake.open.get(file)?.r;
      if (!r) throw 'that file is not open';
      if (query != null) {
        const ids = fake.queries.get(query);
        if (!ids) throw 'that query is gone';
        const win = ids.ids.slice(offset, offset + Math.min(limit, 10000));
        const chans = channels.filter((ch) => ch < r.chans.length);
        fake.rowsAsked.push(win.length);
        const n = win.length;
        const buf = new ArrayBuffer(32 + 8 * n * (2 + chans.length));
        const v = new DataView(buf);
        [...'TLMR'].forEach((c, i) => v.setUint8(i, c.charCodeAt(0)));
        v.setUint32(4, chans.length, true);
        v.setBigUint64(16, BigInt(ids.ids.length), true);
        v.setUint32(24, n, true);
        v.setUint32(28, 1, true);
        win.forEach((id, k) => {
          const i = ids.first + id;
          v.setBigInt64(32 + 8 * k, timeAt(r, i), true);
          v.setBigUint64(32 + 8 * n + 8 * k, BigInt(i), true);
          chans.forEach((ch, c) => v.setFloat64(32 + 16 * n + 8 * n * c + 8 * k, cellValue(file, r, ch, i), true));
        });
        return buf;
      }
      const lower = (t) => Math.max(0, Math.min(r.samples, Math.ceil(Number(BigInt(t) - (r.t0 ?? T0)) / Number(dtNs(r)))));
      const a = lower(span.t0);
      const b = Math.max(a, lower(span.t1));
      const start = Math.min(b, a + offset);
      const n = Math.min(b - start, limit, 10000);
      const chans = channels.filter((ch) => ch < r.chans.length);
      fake.rowsAsked.push(n);
      const buf = new ArrayBuffer(32 + 8 * n * (1 + chans.length));
      const v = new DataView(buf);
      [...'TLMR'].forEach((c, i) => v.setUint8(i, c.charCodeAt(0)));
      v.setUint32(4, chans.length, true);
      v.setBigUint64(8, BigInt(start), true);
      v.setBigUint64(16, BigInt(b - a), true);
      v.setUint32(24, n, true);
      for (let k = 0; k < n; k++) v.setBigInt64(32 + 8 * k, timeAt(r, start + k), true);
      const o = fake.open.get(file);
      chans.forEach((ch, c) => {
        // another file of a tab holds its last sample between its own, as the core's table does: this file's rows are counted by file 1
        const route = o.group ? groupRoute(o, ch) : null;
        const own = route && route.m !== o.group.members[0] ? route : null;
        for (let k = 0; k < n; k++) {
          const i = start + k;
          v.setFloat64(32 + 8 * n * (c + 1) + 8 * k, own ? heldAt(r, own, i) : valueAt(r, ch, i), true);
        }
      });
      return buf;
    },
    // table sort and filter: the same language as the core's, over the fake's samples
    filter_check: ({ expr }) => (parseFilter(expr).error ?? null),
    table_cancel({ token }) {
      fake.cancelled.add(token);
    },
    // a table's summary: one column's numbers over the span's rows, or over those a query kept; percentiles between the
    // two samples around them, as the core's. `fake.summaryMs`: how long it reads, with its progress on the way
    async table_summary({ file, channel, span, query, percentiles, token }) {
      const r = fake.open.get(file)?.r;
      if (!r) throw 'that file is not open';
      fake.summaries.push({ channel, span, query, percentiles, token });
      const kept = query == null ? null : fake.queries.get(query);
      if (query != null && !kept) throw 'that query is gone';
      for (let k = 1; fake.summaryMs && k < 4; k++) {
        await new Promise((ok) => setTimeout(ok, fake.summaryMs / 4));
        if (fake.cancelled.has(token)) return null;
        emit('table-progress', { token, done: k / 4 });
      }
      const at = (t) => Math.max(0, Math.min(r.samples, Math.ceil(Number(BigInt(t) - (r.t0 ?? T0)) / Number(dtNs(r)))));
      const rows = kept ? [...kept.ids].sort((x, y) => x - y).map((id) => kept.first + id) : Array.from({ length: Math.max(0, at(span.t1) - at(span.t0)) }, (_, i) => at(span.t0) + i);
      const vs = rows.map((i) => [cellValue(file, r, channel, i), i]).filter(([v]) => !Number.isNaN(v));
      if (!vs.length) return { count: 0, min: null, minT: null, max: null, maxT: null, mean: null, std: null, percentiles: percentiles.map(() => null) };
      const mean = vs.reduce((a, [v]) => a + v, 0) / vs.length;
      const std = Math.sqrt(vs.reduce((a, [v]) => a + (v - mean) ** 2, 0) / vs.length);
      const up = [...vs].sort((x, y) => x[0] - y[0] || x[1] - y[1]);
      const hi = up.find(([v]) => v === up.at(-1)[0]);
      const pick = (q) => { const x = (up.length - 1) * q; const i = Math.floor(x); return up[i][0] + (up[Math.min(i + 1, up.length - 1)][0] - up[i][0]) * (x - i); };
      return { count: vs.length, min: up[0][0], minT: String(timeAt(r, up[0][1])), max: hi[0], maxT: String(timeAt(r, hi[1])), mean, std, percentiles: percentiles.map(pick) };
    },
    table_hit({ file, token, k }) {
      const q = fake.queries.get(token);
      const h = q?.hits[k];
      if (!h) return null;
      const r = fake.open.get(file).r;
      const row = Math.max(0, Number((h[0] - (r.t0 ?? T0)) / dtNs(r)) - q.first);
      const asc = [...q.ids].sort((x, y) => x - y);
      const first = asc.find((id) => id >= row) ?? row;
      return { t0: String(h[0]), t1: String(h[1]), pos: q.ids.indexOf(first) };
    },
    // Apply to charts: the rows the filters don't pass are left out; the fake only counts them
    table_mask({ file, tab, owner, filters }) {
      const r = fake.open.get(file)?.r;
      if (!r) throw 'that file is not open';
      if (tab == null) throw 'a mask belongs to a tab';
      fake.maskCalls.push({ tab, owner, filters });
      const preds = filters.map((f) => [f.col === 't' && f.unit === 'samples' ? 'n' : f.col, parseFilter(f.expr).test]);
      const val = colValue(file, r);
      let kept = 0;
      const runs = [];
      const bits = new Uint8Array(r.samples);
      for (let i = 0; i < r.samples; i++) {
        if (preds.every(([c, t]) => t(val(c, i)))) kept++;
        else bits[i] = 1;
        if (!bits[i]) continue;
        else if (runs.length && runs.at(-1)[2] === i - 1) [runs.at(-1)[1], runs.at(-1)[2]] = [timeAt(r, i), i];
        else runs.push([timeAt(r, i), timeAt(r, i), i]);
      }
      fake.masks.set(`${tab}:${owner}`, r.samples - kept);
      fake.maskRuns.set(`${tab}:${owner}`, runs.map(([a, b]) => [a, b]));
      fake.maskBits.set(`${tab}:${owner}`, bits);
      fake.maskFile.set(`${tab}:${owner}`, file);
      return { matched: kept, total: r.samples, done: true, hits: 0 };
    },
    // what the charts mark: the query's matches and what the masks leave out, in the span
    table_marks({ tab, token, t0, t1, widthPx }) {
      fake.marksAsked.push({ tab, token, t0, t1, widthPx });
      const [a, b] = [BigInt(t0), BigInt(t1)];
      const within = (runs) => runs.filter(([x, y]) => y >= a && x < b).map(([x, y]) => [String(x), String(y)]);
      const mine = [...fake.maskRuns].filter(([k]) => k.startsWith(`${tab}:`)).flatMap(([, v]) => v);
      return { hits: within(fake.queries.get(token)?.hits ?? []), excluded: within(mine) };
    },
    // one table's mask, or (no owner) every mask of a tab that closed
    table_unmask({ tab, owner }) {
      for (const k of [...fake.masks.keys()]) {
        if (owner == null ? k.startsWith(`${tab}:`) : k === `${tab}:${owner}`) {
          fake.masks.delete(k);
          fake.maskRuns.delete(k);
          fake.maskBits.delete(k);
          fake.maskFile.delete(k);
        }
      }
    },
    table_query({ file, span, filters, sort, token, dropToken }) {
      const r = fake.open.get(file)?.r;
      if (!r) throw 'that file is not open';
      fake.queries.delete(dropToken);
      fake.queriesRun.push({ filters, sort, span });
      const lower = (t) => Math.max(0, Math.min(r.samples, Math.ceil(Number(BigInt(t) - (r.t0 ?? T0)) / Number(dtNs(r)))));
      const a = lower(span.t0);
      const b = Math.max(a, lower(span.t1));
      const val = colValue(file, r);
      const preds = filters.map((f) => [f.col === 't' && f.unit === 'samples' ? 'n' : f.col, parseFilter(f.expr).test]);
      let ids = [];
      for (let i = a; i < b; i++) if (preds.every(([c, t]) => t(val(c, i), i > 0 ? val(c, i - 1) : undefined))) ids.push(i - a);
      const cmp = (x, y) => {
        for (const k of sort) {
          const [p, q] = [val(k.col, a + x), val(k.col, a + y)];
          if (Number.isNaN(p) || Number.isNaN(q)) { if (Number.isNaN(p) !== Number.isNaN(q)) return Number.isNaN(p) ? 1 : -1; continue; }
          if (p !== q) return (p < q ? -1 : 1) * (k.desc ? -1 : 1);
        }
        return x - y;
      };
      if (sort.length) ids.sort(cmp);
      // matches as runs of time, those closer than 0.25 s joined
      const hits = [];
      if (preds.length) {
        for (const id of [...ids].sort((x, y) => x - y)) {
          const t = timeAt(r, a + id);
          const last = hits.at(-1);
          if (last && t - last[1] <= 250000000n) last[1] = t;
          else hits.push([t, t]);
        }
      }
      fake.queries.set(token, { first: a, ids, hits });
      return { matched: ids.length, total: b - a, done: true, hits: hits.length };
    },
    // a live source: a recording that grows with the clock at its rate, until stopped. A replay's pause stops its clock;
    // a device's doesn't (the recording goes on, with a gap).
    // a packet stream (`spec.types`): a source per packet type from one connection, the first's tab and the others as
    // siblings (D-ingest-11), recorded raw to one `source-N.<ext>` (owner, Dec 1: `args.ext`, else `spec.rawExt`, else bin)
    // a stream a decoder plugin decodes (`args.plugin`, owner Dec 1): one source, recorded raw to `source-N.<ext>`
    // (`args.ext`, else the plugin's `ext` in `fake.decoderPlugins`, else bin); a plugin that isn't loaded is refused
    async live_connect({ args }) {
      const spec = fake.sources[args.endpoint];
      // `fake.connectTries` (ms): with nothing listening, the core says so at once and keeps trying that long
      if (fake.connectTries && args.endpoint.startsWith('tcp://') && (!spec || spec.listening === false)) {
        emit('live-waiting', { endpoint: args.endpoint });
        await new Promise((ok) => setTimeout(ok, fake.connectTries));
      }
      if (args.plugin) {
        const pl = (fake.plugins ?? []).find((p) => p.kind === 'decoder' && p.name === args.plugin && p.status.state === 'loaded');
        if (!pl) throw `The plugin "${args.plugin}" isn't loaded: Settings › Plugins lists the plugins and why one isn't`;
        const own = fake.decoderPlugins?.[args.plugin]?.ext ?? 'bin';
        const ext = (args.ext || own).replace(/^\.+/, '');
        if (args.ext && fake.decoderPlugins?.[args.plugin]?.ext && ext !== own) throw `${args.plugin} reads .${own} files: use .${own}, so the recording reopens through it`;
        fake.liveConnects.push(JSON.parse(JSON.stringify(args)));
        return commands.live_connect_one({ args: { ...args, descriptor: `plugin:${args.plugin}` }, quiet: true, file: `/rec/session-1/source-1.${ext}` });
      }
      if (!spec?.types) return commands.live_connect_one({ args });
      fake.liveConnects.push(JSON.parse(JSON.stringify(args)));
      const ext = (args.ext || spec.rawExt || 'bin').replace(/^\.+/, '');
      if (ext.toLowerCase() === 'tlm') throw "A raw recording can't be a .tlm file: that's the reference format. Try bin";
      const base = args.name || args.endpoint;
      const all = spec.types.map((t) => {
        fake.sources[`${args.endpoint}#${t}`] = { ...spec, types: undefined };
        const o = commands.live_connect_one({ args: { ...args, endpoint: `${args.endpoint}#${t}`, name: `${base} · ${t}` }, quiet: true, file: `/rec/session-1/source-1.${ext}` });
        return { ...o, name: `${base} · ${t}` };
      });
      return { ...all[0], siblings: all.slice(1) };
    },
    live_connect_one({ args, quiet, file }) {
      const { endpoint, descriptor, name, record, dir, addTo } = args;
      if (!quiet) fake.liveConnects.push(JSON.parse(JSON.stringify(args)));
      const replay = endpoint.startsWith('replay://');
      // every recording is raw (owner, Dec 1): a socket's under the descriptor's extension, a followed file's under its
      // own, a replay's records as bin; `args.ext` wins
      const own = endpoint.startsWith('file://') ? (/\.([A-Za-z0-9_-]+)$/.exec(endpoint)?.[1] ?? 'bin') : replay ? 'bin' : (fake.sources[endpoint]?.rawExt ?? 'bin');
      const rawExt = (args.ext || own).replace(/^\.+/, '');
      let spec = fake.sources[endpoint] ?? (replay ? { rate: 1000, already: 1 } : null);
      // nothing there (owner, Dec 3): with Reconnect a socket or serial port opens at once, reconnecting with no sample
      // until a test sets `listening` (the device comes up); without it TCP says nothing is listening
      if ((!spec || spec.listening === false) && !replay && !endpoint.startsWith('file://')) {
        if (!args.reconnect) throw endpoint.startsWith('tcp://') ? `nothing is listening at ${endpoint.slice(6)}` : `couldn't connect to ${endpoint}: connection refused`;
        spec = fake.sources[endpoint] ??= { channels: ['rpm', 'temp'], rate: 1000, already: 0, listening: false };
      }
      if (!replay && !endpoint.startsWith('file://') && !descriptor) throw `${endpoint} needs a descriptor for its frames`;
      const r = recording(endpoint, { ...spec, samples: 1 });
      r.base = r.chans.slice();
      const t0 = Date.now() - (spec.already ?? 1) * 1000;
      let stopped = null;
      let pausedAt = null;
      let pausedFor = 0;
      let paused = false;
      // the clock the recording grows with: a replay's stops while paused
      const clock = () => (stopped ?? (replay && pausedAt != null ? pausedAt : Date.now())) - (replay ? pausedFor : 0);
      // a source still connecting has no sample; it starts counting when it comes up (`upAt`)
      const n = () => (spec.listening === false ? 0 : Math.max(1, Math.floor(((clock() - (spec.upAt ?? t0)) / 1000) * r.rate)));
      Object.defineProperty(r, 'samples', { get: n });
      Object.defineProperty(r, 'done', { get: n });
      const id = nextFile++;
      const health = () => ({ endpoint, bytes_in: n() * 24, records_in: n(), records_dropped: fake.liveDropped ?? 0, records_written: n(), sequence_missing: 0, sequence_repeated: 0, malformed_bytes: 0, rows_skipped: 0, rows_back_in_time: 0, files: [file ?? `/rec/session-1/source-${addTo != null ? 2 : 1}.${rawExt}`], ring_bytes: 1 << 26, ring_high_water_bytes: 4096, ended: stopped != null, error: null, paused, seconds: (clock() - t0) / 1000, ...(fake.reconnecting?.[endpoint] ? { reconnecting: true, reconnects: fake.reconnecting[endpoint] } : spec.listening === false ? { reconnecting: true, reconnects: 0 } : {}), clock_resets: fake.clockResets?.[endpoint] ?? 0 });
      const live = {
        health,
        name: name || endpoint,
        recording: record !== false,
        stopped: () => stopped != null,
        stop: () => (stopped ??= Date.now()),
        pause: (p) => {
          if (p === paused) return;
          paused = p;
          if (p) pausedAt = Date.now();
          else {
            pausedFor += Date.now() - pausedAt;
            pausedAt = null;
          }
        },
        trigger: null,
      };
      fake.open.set(id, { r, progress: null, live });
      fake.files[endpoint] = spec;
      const info = () => ({ path: endpoint, format: 'tlm', samples: n(), time: { kind: 'rate', hz: r.rate }, channels: r.chans, skipped: [] });
      fake.open.get(id).info = info;
      return { id, info: info(), range: n() ? [String(timeAt(r, 0)), String(timeAt(r, n() - 1))] : null, status: { state: 'built' } };
    },
    live_state({ file }) {
      const o = fake.open.get(file);
      if (!o?.live) throw 'that source is not open';
      const L = o.live;
      const last = timeAt(o.r, o.r.samples - 1);
      // a trigger fires `fake.triggerAfter` ms after it was armed (and again that long after, when it repeats)
      const T = L.trigger;
      if (T?.armed && Date.now() >= T.nextAt) {
        T.count++;
        T.last = String(last);
        T.armed = T.spec.repeat;
        T.nextAt = Date.now() + (fake.triggerAfter ?? 1000);
        const ev = { id: `trigger:${last}`, name: `Trigger: ${T.spec.channel} ${{ rise: 'rises through', fall: 'falls through', above: 'goes above', below: 'goes below' }[T.spec.kind]} ${T.spec.level}`, start: String(last), duration: '0', category: 'trigger', source: 'rule', channels: [T.spec.channel] };
        fake.events[o.r.path] = [...(fake.events[o.r.path] ?? []), ev];
      }
      const trigger = T ? { armed: T.armed, count: T.count, last: T.last, pending: T.last != null && BigInt(T.last) + BigInt(Math.round(T.spec.post * 1e9)) > last, error: null, spec: T.spec, rule: `prev(${T.spec.channel}) < ${T.spec.level} && ${T.spec.channel} >= ${T.spec.level}` } : { armed: false, count: 0, last: null, pending: false, error: null, spec: null, rule: null };
      return { range: o.r.samples ? [String(timeAt(o.r, 0)), String(last)] : null, samples: o.r.samples, part: 1, info: o.info(), session: '/rec/session-1', name: L.name, recording: L.recording, stopped: L.stopped(), health: L.health(), trigger };
    },
    live_stop({ file }) {
      const o = fake.open.get(file);
      o.live.stop();
      return o.live.health();
    },
    live_pause({ file, paused }) {
      fake.open.get(file).live.pause(paused);
      return null;
    },
    live_trigger({ file, spec }) {
      const L = fake.open.get(file).live;
      const chans = fake.open.get(file).r.chans.map((c) => c.name);
      if (!spec) {
        if (L.trigger) L.trigger.armed = false;
      } else {
        if (/cumsum/.test(spec.channel)) throw "This channel needs the whole recording to compute, so it can't trigger live";
        if (!chans.includes(spec.channel) && !/[(+\-*/]/.test(spec.channel)) throw `There's no channel called ${spec.channel}`;
        fake.triggers.push(JSON.parse(JSON.stringify(spec)));
        L.trigger = { spec, armed: true, count: 0, last: null, nextAt: Date.now() + (fake.triggerAfter ?? 1000) };
      }
      const T = L.trigger;
      return T ? { armed: T.armed, count: T.count, last: T.last, pending: false, error: null, spec: T.spec, rule: `prev(${T.spec.channel}) < ${T.spec.level} && ${T.spec.channel} >= ${T.spec.level}` } : { armed: false, count: 0, last: null, pending: false, error: null, spec: null, rule: null };
    },
    live_preview({ endpoint, descriptor, read, plugin }) {
      if (read) fake.previewReads++;
      if (plugin && !/^(replay|file):/.test(endpoint)) {
        if (read) throw "A plugin's stream shows its channels in its tab once connected";
        return { detail: `${plugin} 0.1.0 (plugin), recorded as received`, channels: [], raw_ext: fake.decoderPlugins?.[plugin]?.ext ?? 'bin' };
      }
      const path = endpoint.replace(/^(replay|file):\/\//, '').replace(/\?.*$/, '');
      if (/^(replay|file):/.test(endpoint)) {
        const r = recording(path, fake.files[path] ?? {});
        return { detail: `${path.endsWith('.csv') ? 'CSV' : 'tlm'}, ${r.samples.toLocaleString()} samples`, channels: r.chans.map((c) => [c.name, c.unit]), ...(fake.firstValues ? { values: fake.firstValues } : {}) };
      }
      if (!descriptor) throw "Choose the frames' descriptor to see how they decode";
      const spec = fake.sources[endpoint] ?? { channels: ['rpm', 'temp'] };
      // a packet description's stream is recorded raw: its default extension comes with the preview
      if (spec.types) return { detail: `packets of ${spec.types.length} types (${spec.types.join(', ')}), recorded as received`, channels: [], raw_ext: spec.rawExt ?? 'bin' };
      return { detail: '16 bytes a frame, 1000 Hz', channels: spec.channels.map((c) => [c, null]), raw_ext: spec.rawExt ?? 'bin', ...(read ? { values: spec.channels.map((c, k) => [c, 1500 + k]), seen_hz: 1000 } : {}) };
    },
    'plugin:dialog|open': ({ options }) => ((fake.dialogOpts = options), options?.directory ? fake.pickFolder : fake.pick),
    // ask() is a confirm message: it answers with the label of the button pressed
    'plugin:dialog|message': ({ message, buttons }) => ((fake.asked = message), (fake.answer ?? true) ? (buttons?.ok ?? buttons?.OkCancelCustom?.[0] ?? 'Yes') : (buttons?.cancel ?? buttons?.OkCancelCustom?.[1] ?? 'No')),
    'plugin:dialog|save': () => fake.savePick,
    config_use({ folder }) {
      fake.cfgCalls.push({ cmd: 'use', folder });
      return { dir: folder ? `${folder}/.tlmbench` : null, from: fake.cfgFrom, recipes: fake.cfgRecipes, checks: fake.cfgChecks, problems: [], writable: !fake.readOnly.includes(folder) };
    },
    config_scan({ folder, own }) {
      fake.cfgCalls.push({ cmd: 'scan', folder, own });
      return { rows: fake.cfgRows, problems: fake.cfgProblems, writable: fake.cfgWritable, git: fake.cfgGit };
    },
    // shared events filed under a recording's old name (D-cfg-04): what to offer, and what was applied
    // the events a file's marked columns make: what a test put in fileEvents by path, and what was asked
    file_events({ file, channels }) {
      fake.fileEventsAsked.push({ file, channels });
      const path = fake.open.get(file).r.path;
      return (fake.fileEvents[path] ?? []).map((e) => ({ source: 'file', channels, duration: '0', category: 'mode', ...e }));
    },
    shared_renames: () => fake.sharedRenames.map((r) => ({ ...r })),
    shared_renames_apply({ folder, recordings }) {
      fake.renamesApplied.push({ folder, recordings });
      const n = fake.sharedRenames.length;
      fake.sharedRenames = [];
      return n;
    },
    config_mirror({ own }) {
      fake.cfgCalls.push({ cmd: 'mirror', own });
      return null;
    },
    config_share({ folder, own, keys }) {
      fake.cfgCalls.push({ cmd: 'share', folder, own, keys });
      if (fake.readOnly.includes(folder)) throw `can't write to ${folder}/.tlmbench: Read-only file system (os error 30)`;
      fake.cfgRows = fake.cfgRows.map((r) => (keys.includes(`${r.kind}:${r.key}`) ? { ...r, state: 'same', detail: null } : r));
      return keys.map((k) => k.slice(k.indexOf(':') + 1));
    },
    config_pull({ folder, own, keys }) {
      fake.cfgCalls.push({ cmd: 'pull', folder, own, keys });
      fake.cfgRows = fake.cfgRows.map((r) => (keys.includes(`${r.kind}:${r.key}`) ? { ...r, state: 'same', detail: null } : r));
      return { ...fake.cfgPull, taken: keys };
    },
    config_export({ out, own }) {
      fake.cfgCalls.push({ cmd: 'export', out, own });
      return ['recipes/power.toml', 'categories.toml'];
    },
    // what the OS asked the app to open while it started (file associations), and Install command-line tool…
    opened_take() {
      const p = fake.osAsked ?? [];
      fake.osAsked = [];
      return p;
    },
    // Help › User manual and Online manual (R7)
    manual_open({ online }) {
      (fake.manualOpens ??= []).push(online);
      if (fake.manualError) throw fake.manualError;
      return null;
    },
    // Help › Third-party licences (rc.6)
    notices_open() {
      fake.noticesOpens = (fake.noticesOpens ?? 0) + 1;
      return null;
    },
    cli_install() {
      fake.cliInstalls = (fake.cliInstalls ?? 0) + 1;
      if (fake.cliError) throw fake.cliError;
      return fake.cliResult ?? { at: '/Users/me/.local/bin/tlmbench', onPath: false, pathLine: 'export PATH="$HOME/.local/bin:$PATH"', profile: '~/.zprofile' };
    },
    config_gitignore({ folder, lines }) {
      fake.cfgCalls.push({ cmd: 'gitignore', folder, lines });
      return lines;
    },
    timemap_save({ map }) {
      fake.timemaps = fake.timemaps.filter((m) => !(m.primary === map.primary && m.file === map.file)).concat(map);
      // kept by the pair's files, as the core keeps them by identity: the pair finds it when opened again
      const p = fake.open.get(map.primary)?.r.path;
      const f = fake.open.get(map.file)?.r.path;
      if (p && f) fake.savedMaps[`${p}|${f}`] = { ...map, in_target: map.inTarget };
      return null;
    },
    timemap_find({ primary, file }) {
      const p = fake.open.get(primary)?.r.path;
      const f = fake.open.get(file)?.r.path;
      return fake.timemapsByPath?.[`${p}|${f}`] ?? fake.savedMaps[`${p}|${f}`] ?? null;
    },
    // shared views: `views` is folder → file name → the view (a string: a file that isn't JSON)
    shared_views({ folder }) {
      const vs = fake.views[folder] ?? {};
      return Object.keys(vs)
        .sort()
        .map((file) => (typeof vs[file] === 'string' ? { file, view: null, error: 'expected value at line 1 column 1' } : { file, view: vs[file], error: null }));
    },
    share_view({ folder, file, view }) {
      if (fake.readOnly.includes(folder)) throw `can't write to ${folder}/.tlmbench/views: Read-only file system (os error 30)`;
      (fake.views[folder] ??= {})[file] = { ...view, by: 'tester' };
      return `${folder}/.tlmbench/views/${file}`;
    },
    // Export data…: what the page asked the core to write
    export_data({ req }) {
      fake.dataExports.push(req);
      if (fake.exportFails) throw fake.exportFails;
      return { path: req.out, channelsFile: req.out.replace(/\.[^.]+$/, '.channels.csv'), rows: 1234, bytes: 99999 };
    },
    // Export to HTML…: the sizes it shows, and what the page asked the core to write
    export_html_sizes({ file, channels, raw }) {
      return { full: 1000 * channels.length * (fake.htmlSizeScale ?? 1), light: 100 * channels.length + 900 * raw.length, budget: 250 * 1024 * 1024, overhead: fake.noSingleViewer ? 0 : 3_000_000 };
    },
    async export_html({ req }) {
      fake.htmlExports.push(req);
      // progress as the core sends it: `htmlSteps` steps, `htmlStepMs` apart
      const steps = fake.htmlSteps ?? 0;
      for (let k = 0; k <= steps; k++) {
        emit('html-export-progress', { done: k, total: Math.max(1, steps) });
        if (steps) await new Promise((r) => setTimeout(r, fake.htmlStepMs ?? 150));
      }
      if (fake.exportFails) throw fake.exportFails;
      return { out: req.out, viewer: true, report: { mode: req.mode === 'light' ? 'light' : 'full', bytes: 4_200_000, trimmed: false }, bytes: req.single ? 5_600_000 : 4_200_000 };
    },
    // Save report…: what the page asked the core to write
    async save_check_report(req) {
      (fake.pdfReports ??= []).push(req);
      emit('check-report-progress', { done: 1, total: 2 });
      if (fake.holdPdf) await new Promise((r) => (fake.releasePdf = r));
      if (fake.exportFails) throw fake.exportFails;
      return { path: req.out, pages: fake.pdfPages ?? 3, charts: 2, bytes: 123_456 };
    },
    save_file({ path, bytes }) {
      fake.saved_files.push({ path, bytes });
      return null;
    },
    export_view({ path, view }) {
      fake.exported.push({ path, view });
      return null;
    },
    watch_folder({ path }) {
      fake.watched = path;
      return null;
    },
    paths_are_folders({ paths }) {
      return paths.map((p) => fake.folders.includes(p) || [...Object.keys(fake.files), ...Object.keys(fake.bins)].some((f) => f.startsWith(p.replace(/\/$/, '') + '/')));
    },
    // recorded live sessions for the start page (`fake.recordings`: the core's list, newest first)
    recordings_list({ dir }) {
      (fake.recordingsAsked ??= []).push(dir);
      return structuredClone(fake.recordings ?? []);
    },
    recording_delete({ path, dir }) {
      (fake.recordingDeletes ??= []).push({ path, dir });
      const r = (fake.recordings ?? []).find((x) => x.path === path);
      if (!r) throw `${path}: not a session in the recordings folder`;
      if (r.recording) throw `${path}: still being recorded: stop it first`;
      fake.recordings = fake.recordings.filter((x) => x.path !== path);
      return null;
    },
    async list_folder({ path }) {
      // a slow folder (fake.holdListing): the listing says how many files it has found and waits for releaseListing()
      if (fake.holdListing) {
        emit('folder-listing', { path, files: 120 });
        await new Promise((r) => (fake.releaseListing = r));
        emit('folder-listing', { path, done: true });
      }
      // a folder's tree from the paths of `fake.files` under it (the core lists the disk)
      const files = [...new Set([...Object.keys(fake.files), ...Object.keys(fake.bins)])].filter((p) => p.startsWith(path.replace(/\/$/, '') + '/'));
      if (!files.length && !fake.folders.includes(path)) throw `${path} isn't a folder that can be read`;
      const root = { path, name: path.split('/').pop(), dir: true, bytes: 0, children: [] };
      for (const f of [...files, ...(fake.unopenable ?? []).filter((p) => p.startsWith(path.replace(/\/$/, '') + '/'))].sort()) {
        let node = root;
        const parts = f.slice(path.length + 1).split('/');
        parts.forEach((part, k) => {
          const p = node.path + '/' + part;
          let child = node.children.find((c) => c.path === p);
          if (!child) {
            child = { path: p, name: part, dir: k < parts.length - 1, bytes: k < parts.length - 1 ? 0 : 1234567, openable: !(fake.unopenable ?? []).includes(p), ...(fake.bins[p] && k === parts.length - 1 && !claimed(p) ? { sniff: true } : {}), children: [] };
            node.children.push(child);
          }
          node = child;
        });
      }
      const sort = (n) => {
        n.children.sort((a, b) => b.dir - a.dir || a.name.localeCompare(b.name));
        n.children.forEach(sort);
      };
      sort(root);
      return root;
    },
    'plugin:event|listen'({ event, handler }) {
      // `fake.beforeListen[event]`: runs once just before the subscription takes (t_settingsrace: another window saves
      // between this window's settings_get and its subscription, and that event is lost)
      const before = fake.beforeListen?.[event];
      if (before) delete fake.beforeListen[event], before(fake);
      if (!listeners.has(event)) listeners.set(event, []);
      listeners.get(event).push(handler);
      return handler;
    },
    'plugin:event|unlisten': () => null,
    // the cache: `cache` is its entries (bytes each; open: in use, kept by Clear)
    // `cache` is newest first; `cacheCap` the limit cache_limits last set (bytes), `cacheLimits` every call
    cache_info: () => ({ path: '/Users/me/Library/Caches/tlmbench', bytes: fake.cache.reduce((a, e) => a + e.bytes, 0), cap: fake.cacheCap ?? 20 * 2 ** 30 }),
    // the core's trim: the oldest closed entries go while over the limit; with keepNewest the newest stays
    cache_limits({ capGb, keepNewest, trim }) {
      (fake.cacheLimits ??= []).push({ capGb, keepNewest, trim });
      fake.cacheCap = Math.max(1, capGb) * 2 ** 30;
      if (trim) {
        const newest = keepNewest ? fake.cache[0] : null;
        let total = fake.cache.reduce((a, e) => a + e.bytes, 0);
        for (let i = fake.cache.length - 1; i >= 0 && total > fake.cacheCap; i--) {
          const e = fake.cache[i];
          if (e.open || e === newest) continue;
          total -= e.bytes;
          fake.cache.splice(i, 1);
        }
      }
      return null;
    },
    open_with_system({ path }) {
      (fake.openedWithSystem ??= []).push(path);
      return null;
    },
    reveal_path({ path }) {
      if (fake.revealFails) throw fake.revealFails;
      (fake.revealedPaths ??= []).push(path);
      return null;
    },
    cache_reveal() {
      fake.revealed = (fake.revealed || 0) + 1;
    },
    // Clear cache ignores keep-newest: only open files keep theirs
    cache_clear() {
      const gone = fake.cache.filter((e) => !e.open);
      fake.cache = fake.cache.filter((e) => e.open);
      return { entries: gone.length, bytes: gone.reduce((a, e) => a + e.bytes, 0), keptFiles: fake.cache.length };
    },
    // the core's memory and CPU time: the CPU time grows by a quarter second a second (a load of 25%)
    usage() {
      const now = performance.now() / 1000;
      return { memory: 412 * 2 ** 20, chunks: 96 * 2 ** 20, chunkBudget: 2 * 2 ** 30, cpuSeconds: now * 0.25 };
    },
    // the settings every window shares (null before the first save); a save reaches the other windows as an event
    settings_get: () => fake.sharedSettings ?? null,
    // the native menu bar: the command table the window sends, and the state of its items as it changes
    menu_set({ entries }) {
      fake.menuSet = entries;
      return null;
    },
    menu_state({ updates }) {
      fake.menuState = updates;
      return null;
    },
    // as the core does: the changes a window sends are written over what it has, and the others are told the whole
    settings_save({ changes }) {
      const text = JSON.stringify({ ...JSON.parse(fake.sharedSettings ?? '{}'), ...JSON.parse(changes) });
      fake.sharedSettings = text;
      emit('settings-changed', { from: 'main', text });
      return null;
    },
    // windows: a new one is recorded (with what it opens), the first asks for nothing
    window_new({ handoff, frame, hold }) {
      const label = `win-${fake.windows.length + 2}`;
      fake.windows.push({ label, handoff, frame, hold });
      return label;
    },
    link_send({ view }) {
      fake.linkSent = view;
      return null;
    },
    // the window whose strip is under a point (none unless a test says), and a tab handed to it
    window_at: () => fake.windowAt ?? null,
    tab_send({ to, tab, hold }) {
      fake.sent = { to, tab, hold };
      return null;
    },
    // Browser access: off until asked; the address carries a token
    browser_access({ on }) {
      if (on === true) fake.browserUrl = 'http://127.0.0.1:50123/?token=0123456789abcdef0123456789abcdef';
      if (on === false) fake.browserUrl = null;
      return fake.browserUrl ?? null;
    },
    // plugins: what the folders hold; a native one loads only when turned on
    plugins_list: () => fake.plugins ?? [],
    plugins_scan({ nativeOn, trusted }) {
      fake.nativeOn = nativeOn ?? fake.nativeOn ?? [];
      fake.trustedFolders = trusted ?? fake.trustedFolders ?? [];
      fake.scans = (fake.scans ?? 0) + 1;
      fake.plugins = (fake.pluginFiles ?? []).map((p) => {
        if (p.tier === 'native' && !p.shared) return { ...p, status: fake.nativeOn.includes(p.file) ? { state: 'loaded' } : { state: 'off' } };
        // a folder's sandboxed plugin waits for the person's OK
        if (p.shared && p.tier === 'wasm' && p.waiting) return fake.trustedFolders.includes(p.folder) ? { ...p, kind: p.kindWhenTrusted, status: { state: 'loaded' } } : { ...p, kind: null, status: { state: 'untrusted' } };
        return p;
      });
      return fake.plugins;
    },
    // what is chosen for a plugin's files and settings, kept under its key: the core answers with the plugins read again
    plugin_choose({ key, choice }) {
      if (fake.chooseFails) throw fake.chooseFails;
      (fake.choices ??= []).push({ key, choice });
      fake.pluginFiles = (fake.pluginFiles ?? []).map((p) => (p.choice_key === key ? { ...p, choice } : p));
      fake.plugins = (fake.plugins ?? []).map((p) => (p.choice_key === key ? { ...p, choice } : p));
      return fake.plugins;
    },
    plugins_reveal() {
      fake.pluginsRevealed = (fake.pluginsRevealed ?? 0) + 1;
      return null;
    },
    holders: () => fake.holdersOf ?? [],
    window_take: () => fake.handoff ?? null,
    window_frame: () => fake.frame ?? { x: 10, y: 20, w: 1200, h: 760 },
    window_place({ frame }) {
      fake.placed = frame;
      return null;
    },
    // a window closing itself (onCloseRequested closes it once its handler is done)
    'plugin:window|destroy'({ label }) {
      (fake.destroyed ??= []).push(label ?? 'main');
      return null;
    },
    'plugin:window|set_title'({ value }) {
      fake.title = value;
      return null;
    },
  };

  window.__TAURI_INTERNALS__ = {
    metadata: { currentWindow: { label: 'main' }, currentWebview: { windowLabel: 'main', label: 'main' } },
    async invoke(cmd, args) {
      fake.calls.push(cmd);
      const f = commands[cmd];
      if (!f) throw `the fake core has no command ${cmd}`;
      // when each live_state call came and when its reply went (t_live: the app's own wait between a reply and its next poll)
      const lv = cmd === 'live_state' ? { at: performance.now(), done: 0 } : null;
      if (lv) (fake.livePolls ??= []).push(lv);
      // `fake.slow[cmd]`: that command takes this many ms (the busy line and the tab placeholder)
      // `fake.slowIf(cmd, args)`: ms for one call in particular (t_tableband: one table's rows come late)
      await new Promise((ok) => setTimeout(ok, fake.slowIf?.(cmd, args ?? {}) || fake.slow?.[cmd] || 1));
      const out = f(args ?? {});
      if (lv) lv.done = performance.now();
      // the end the last poll told the page (t_livetail: a view following live may end past it)
      if (lv && out?.range) fake.polledEnd = out.range[1];
      return out;
    },
    transformCallback(cb, once = false) {
      const id = nextCb++;
      callbacks.set(id, (data) => {
        if (once) callbacks.delete(id);
        return cb?.(data);
      });
      return id;
    },
    unregisterCallback: (id) => callbacks.delete(id),
    runCallback: (id, data) => callbacks.get(id)?.(data),
    convertFileSrc: (p) => p,
  };
  // read-only, as Tauri defines it (core.js: Object.defineProperty with no writable): the UI mustn't patch it (it
  // did, and the real app's UI stopped while every test passed; CI's self-test, Nov 30)
  Object.defineProperty(window.__TAURI_INTERNALS__, 'invoke', { writable: false, configurable: false });
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: () => {} };
})();
