<!-- The Gauges pane view: one widget per channel, picked from the unit and name, reading the value at the pointer, the
     playhead, cursor A or the end of the view, in that order. Colours come from the channel's limits. One call to the
     core per change returns every widget's value, min and max in view and where its state began (`widgets_frame`). -->
<script lang="ts">
  import { askText } from '../ask.svelte';
  import { invoke } from '../busy.svelte';
  import { onDestroy, tick, untrack } from 'svelte';

  import { ICONCH, keyText, outcomeOf, violationAt, WORD } from '../checks.svelte';
  import { chCss, chLimits, chName, chUnit, dispOf, type Limits, levelOf, openChannelEditor } from '../display.svelte';
  import { type Ctx, type Extra, type GChan, groupKey, HOLD_TYPES, isBuiltIn, type Layout, layoutOf, LVL_COLOR, memberLabels, MULTI, partRoles, rangeOf, type Reading, targetOf, TYPES, typeName, xyPartner, autoWidget, zonesOf as zonesFor, fr, patch } from '../gauges';
  import { duration, readoutTime } from '../axes';
  import { settings } from '../settings.svelte';
  import { cfg } from '../share.svelte';
  import { fmtMeasure, removeCheckTile, setWidget, stack, tileStatItems, tileStatOf, valueMap, type WidgetCfg } from '../stack.svelte';
  import { actions, revOf, ui } from '../ui.svelte';
  import { tabs } from '../tabs.svelte';
  import { decodeXy } from '../wire';
  import Menu, { type MenuItem } from './Menu.svelte';
  import CodeWidget from './CodeWidget.svelte';
  import Widget from './Widget.svelte';
  import { type CustomWidget, fillTemplate, sanitizeSvg } from '../widgets';
  import { ICON } from '../icons';
  import { openWidgetEditor } from '../customwidgets.svelte';

  let { i }: { i: number } = $props();

  const pane = $derived(stack.panes[i]);
  const customs = $derived(new Map([...cfg.widgets, ...settings.customWidgets].map((w) => [w.id, w])));
  const gchan = (ch: number): GChan => ({ ch, name: ui.channels[ch]?.name ?? '', unit: ui.channels[ch]?.unit ?? '', labelled: Object.keys(valueMap(ui.channels[ch]?.name ?? '', ch) ?? {}).length });
  const chans = $derived((pane?.channels ?? []).map(gchan));
  const lay = $derived(layoutOf(chans, pane?.widgets, (id) => customs.has(id)));
  const cfgOf = (ch: number): WidgetCfg => pane?.widgets?.[ui.channels[ch]?.name ?? ''] ?? {};
  const byName = (n: string) => ui.channels.findIndex((c) => c.name.toLowerCase() === n);

  /** What each channel in play is asked for, by channel. */
  const asks = $derived.by(() => {
    const m = new Map<number, { minmax: boolean; run: boolean; trace: boolean }>();
    const add = (ch: number, p: Partial<{ minmax: boolean; run: boolean; trace: boolean }>) => {
      const o = m.get(ch) ?? { minmax: false, run: false, trace: false };
      m.set(ch, { minmax: o.minmax || !!p.minmax, run: o.run || !!p.run, trace: o.trace || !!p.trace });
    };
    for (const [ch, L] of lay) {
      const hold = HOLD_TYPES[L.type];
      add(ch, { minmax: hold, run: L.type === 'timeline', trace: L.type === 'spark' || L.type === 'timeline' });
      if (L.ref) add(L.ref.ch, { minmax: hold });
      for (const mem of L.members ?? []) add(mem.ch, { minmax: true });
      if (L.type === 'horizon') {
        const p = byName('pitch');
        if (p >= 0) add(p, {});
      }
    }
    return m;
  });

  let readings = $state<Record<number, Reading>>({});
  let traces = $state<Record<number, [number, number | null][]>>({});
  let before = $state<Record<number, number | null>>({});
  let clouds = $state<Record<number, { view: [number, number][]; trail: [number, number][] }>>({});
  let ranges = $state<Record<number, [number, number] | null>>({});
  /** What `ranges` are of (`src`). */
  let rangesOf = '';
  let wrote = false;

  const file = $derived(ui.view.file);
  const readT = $derived(BigInt(ui.readAt ?? ui.view.end));
  /** The file and its values: a scale changes them under the same view. */
  const src = $derived(`${file}|${revOf(file)}`);
  const viewKey = $derived(`${src}|${ui.view.t0}|${ui.view.t1}|${[...asks.keys()].join(',')}|${[...lay].map(([c, l]) => c + l.type).join(',')}`);

  let inflight = false;
  let again = false;
  let lastViewKey = '';
  let timer = 0;
  let retry = 0;
  onDestroy(() => (clearTimeout(timer), clearTimeout(retry)));

  const num = (v: unknown) => (typeof v === 'number' ? v : null);

  async function frame(): Promise<void> {
    if (inflight) {
      again = true;
      return;
    }
    const f = file;
    if (f == null || !asks.size) return;
    inflight = true;
    try {
      const chs = [...asks.keys()];
      const key = viewKey;
      const of = src;
      const wantTrace = key !== lastViewKey;
      const span = { t0: ui.view.t0, t1: ui.view.t1 };
      const t = readT.toString();
      const got = await invoke<{ widgets: { value: number | null; min: number | null; max: number | null; runStart: string | null; trace: (number | null)[] }[] } | null>('widgets_frame', {
        file: f,
        tab: tabs.active,
        t,
        view: span,
        widgets: chs.map((ch) => ({ channel: ch, minmax: asks.get(ch)!.minmax, run: asks.get(ch)!.run, trace: wantTrace && asks.get(ch)!.trace ? 110 : 0 })),
      });
      if (got && f === file) {
        const next: Record<number, Reading> = {};
        const tr = { ...traces };
        chs.forEach((ch, k) => {
          const w = got.widgets[k];
          const pts: [number, number | null][] = [];
          for (let q = 0; q + 1 < w.trace.length; q += 2) pts.push([w.trace[q] as number, num(w.trace[q + 1])]);
          if (wantTrace && asks.get(ch)!.trace) tr[ch] = pts;
          next[ch] = { value: w.value, min: w.min, max: w.max, runStart: w.runStart != null ? BigInt(w.runStart) : null, trace: tr[ch] ?? [] };
        });
        // how long the page takes to bring every widget up to this frame (derive the cards, patch the DOM)
        const t0 = performance.now();
        readings = next;
        traces = tr;
        await tick();
        const ms = performance.now() - t0;
        costed(ms);
        const w = ((window as unknown as { __tlmGauges?: { renderMs: number[] } }).__tlmGauges ??= { renderMs: [] });
        w.renderMs.push(ms);
        if (w.renderMs.length > 200) w.renderMs.shift();
      }
      // the change over the last second, for the number widget
      const nums = [...lay].filter(([, L]) => L.type === 'number').map(([ch]) => ch);
      if (nums.length) {
        const p = await invoke<{ widgets: { value: number | null }[] } | null>('widgets_frame', { file: f, tab: tabs.active, t: (readT - 1_000_000_000n).toString(), view: span, widgets: nums.map((channel) => ({ channel })) });
        if (p) before = Object.fromEntries(nums.map((ch, k) => [ch, p.widgets[k].value]));
      }
      // XY dots: the view's cloud when the view changed, and the trail up to the reading time
      const dots = [...lay].filter(([, L]) => L.type === 'xy' && L.ref);
      if (dots.length) {
        const t0 = BigInt(ui.view.t0);
        const t1 = BigInt(ui.view.t1);
        const next = { ...clouds };
        for (const [ch, L] of dots) {
          const geo = /lat(itude)?$/i.test(ui.channels[ch]?.name ?? '');
          const [X, Y] = geo ? [L.ref!.ch, ch] : [ch, L.ref!.ch];
          const ask = { x: X, ys: [Y], rect: null, grid: [120, 120], maxPoints: 160 };
          const pts = async (a: bigint, b: bigint, maxPoints: number) => {
            const r = decodeXy(await invoke<ArrayBuffer>('xy_points', { file: f, tab: tabs.active, span: { t0: a.toString(), t1: b.toString() }, ask: { ...ask, maxPoints } }));
            return Array.from(r.series[0]?.x ?? [], (x, q) => [x, r.series[0].y[q]] as [number, number]);
          };
          const trailFrom = geo ? readT - (t1 - t0) / 10n : readT - BigInt(Math.round((cfgOf(ch).trail ?? 2) * 1e9));
          const end = readT < t1 ? readT : t1;
          next[ch] = {
            view: wantTrace || !clouds[ch] ? await pts(t0, t1, 140) : clouds[ch].view,
            trail: await pts(trailFrom < t0 ? t0 : trailFrom, end + 1n, 60),
          };
        }
        clouds = next;
      }
      lastViewKey = key;
      // each channel's whole-file range, once for the file's values as they are, for the widgets' scales
      const need = rangesOf === of ? chs.filter((ch) => !(ch in ranges)) : chs;
      if (need.length) {
        const st = await invoke<{ channel: number; min: number | null; max: number | null }[] | null>('stats', { file: f, tab: tabs.active, channels: need, span: { t0: ui.view.first, t1: (BigInt(ui.view.end) + 1n).toString() } });
        if (st && src === of) {
          ranges = { ...(rangesOf === of ? ranges : {}), ...Object.fromEntries(st.map((s) => [s.channel, s.min != null && s.max != null ? ([s.min, s.max] as [number, number]) : null])) };
          rangesOf = of;
        } else if (!st) {
          // the file is still being read (again): its summaries come when it is
          clearTimeout(retry);
          retry = window.setTimeout(() => void frame(), 500);
        }
      }
      wrote = true;
    } finally {
      inflight = false;
      if (again) {
        again = false;
        void frame();
      }
    }
  }

  // ask again whenever the reading time, the view, the channels or the choices change (a moment later, so a drag
  // asks once per frame and not once per event)
  $effect(() => {
    void [readT, viewKey, lay];
    clearTimeout(timer);
    timer = window.setTimeout(() => void frame(), 0);
  });

  /** What changes with settings, limits and ranges but not with the reading: names, units, scales and limit zones.
   * Derived once per change, so a frame only adds the values. */
  const metas = $derived.by(() => {
    const m = new Map<number, { name: string; unit: string; lim: Limits; lo: number; hi: number; zones: [number, number, string][]; dec: number | undefined; css: string; labels: Record<string, string> | undefined; cfg: WidgetCfg }>();
    const add = (ch: number) => {
      if (m.has(ch)) return;
      const name = ui.channels[ch]?.name ?? '';
      const cfg = cfgOf(ch);
      const lim = chLimits(ch);
      const [lo, hi] = rangeOf(ranges[ch] ?? null, lim, cfg);
      m.set(ch, { name: chName(ch), unit: chUnit(ch), lim, lo, hi, zones: zonesFor(lim, lo, hi), dec: dispOf(name).dec, css: chCss(ch), labels: valueMap(name, ch), cfg });
    };
    for (const [ch, L] of lay) [ch, L.ref?.ch, ...(L.members ?? []).map((x) => x.ch)].forEach((c) => c != null && add(c));
    return m;
  });
  /** A card that shows a statistic (D-ui-90): its number and text instead of the reading. */
  const statOf = (ch: number) => (pane ? tileStatOf(pane, ch) : null);
  const ctxOf = (ch: number, short = ''): Ctx => {
    const mt = metas.get(ch)!;
    const st = statOf(ch);
    const v = st ? (st.n ?? NaN) : (readings[ch]?.value ?? NaN);
    const rd = readings[ch];
    const ok = Number.isFinite(v);
    const lvl = levelOf(mt.lim, ok ? v : null);
    const label = ok ? (mt.labels?.[String(v)] ?? null) : null;
    return {
      ch,
      name: mt.name,
      short: short || mt.name,
      unit: mt.unit,
      v,
      ok,
      lo: mt.lo,
      hi: mt.hi,
      p: fr(mt, v),
      lvl,
      col: lvl && lvl !== 'ok' ? LVL_COLOR[lvl] : mt.css,
      zones: mt.zones,
      // the channel's decimals, with at least three significant digits (0.0004 read 0.000; owner, Dec 3)
      txt: st ? st.text : ok ? (label ?? (Math.abs(v) >= 10000 ? Math.round(v).toLocaleString() : fmtMeasure(file, ch, v))) : '—',
      label,
      dec: mt.dec,
      hold: rd?.min != null && rd.max != null ? [rd.min, rd.max] : null,
      cfg: mt.cfg,
    };
  };

  const span = $derived(Number(BigInt(ui.view.t1) - BigInt(ui.view.t0)) || 1);
  const tFrac = $derived.by(() => {
    const [a, b] = [BigInt(ui.view.t0), BigInt(ui.view.t1)];
    return readT >= a && readT <= b && b > a ? Number(readT - a) / Number(b - a) : null;
  });

  const endsText = $derived([readoutTime(BigInt(ui.view.t0), span), readoutTime(BigInt(ui.view.t1), span)]);
  /** Channels with a failing check covering the reading time, by name: one pass over the check results. */
  const violated = $derived.by(() => {
    const out = new Map<string, { set: string; check: string }>();
    for (const n of new Set([...lay].flatMap(([ch, L]) => [ch, L.ref?.ch, ...(L.members ?? []).map((x) => x.ch)]).map((c) => ui.channels[c ?? -1]?.name ?? ''))) {
      const v = violationAt(ui.path, n, readT);
      if (v) out.set(n, v);
    }
    return out;
  });
  /** One card: the widget's contexts, and the extras it reads. */
  interface Card {
    x: Ctx;
    r: Ctx | null;
    members: Ctx[];
    e: Extra;
    worst: string;
    viol: { set: string; check: string } | null;
  }
  function build(ch: number, L: Layout): Card {
    const name = ui.channels[ch]?.name ?? '';
    const roles = L.ref ? partRoles(name, L.ref.name) : [''];
    const labels = L.members ? memberLabels(L.members.map((m) => m.name)) : [];
    const x = ctxOf(ch, L.ref ? roles[0] : (labels[0] ?? ''));
    const r = L.ref ? ctxOf(L.ref.ch, roles[1]) : null;
    const members = L.members ? L.members.map((m, k) => ctxOf(m.ch, labels[k])) : [];
    const own = cfgOf(ch);
    const fixed = own.min != null && own.max != null;
    if (L.members && !fixed) {
      // a group shares one scale
      x.lo = Math.min(...members.map((m) => m.lo));
      x.hi = Math.max(...members.map((m) => m.hi));
      x.p = fr(x, x.v);
      for (const m of members) [m.lo, m.hi] = [x.lo, x.hi];
    }
    if (r && L.type === 'bullet' && !fixed) {
      x.lo = Math.min(x.lo, r.lo);
      x.hi = Math.max(x.hi, r.hi);
      x.p = fr(x, x.v);
    }
    const worst = (L.members ? members : [x]).map((m) => m.lvl).reduce((a, l) => (l === 'alarm' || a === 'alarm' ? 'alarm' : l === 'warn' || a === 'warn' ? 'warn' : ''), '' as string);
    const prev = before[ch];
    const rd = readings[ch];
    const e: Extra = {
      pitch: L.type === 'horizon' ? (readings[byName('pitch')]?.value ?? null) : null,
      trend: x.ok && prev != null ? x.v - prev : NaN,
      trace: rd?.trace ?? [],
      tFrac,
      since: rd?.runStart != null ? Number(readT - rd.runStart) / 1e9 : null,
      xy: { view: clouds[ch]?.view ?? [], trail: clouds[ch]?.trail ?? [], now: r && x.ok && r.ok ? (/lat(itude)?$/i.test(name) ? [r.v, x.v] : [x.v, r.v]) : null, geo: /lat(itude)?$/i.test(name) },
      t0: endsText[0],
      t1: endsText[1],
      uid: `${i}-${ch}`,
    };
    const spec = customs.get(L.type);
    if (spec?.code) {
      // the roles bound to channels, and the parameters with their defaults (S5.4-10)
      e.params = Object.fromEntries((spec.params ?? []).map((q) => [q.name, own.params?.[q.name] ?? q.default ?? '']));
      e.roles = Object.fromEntries(
        (spec.inputs ?? []).map((inp) => {
          const to = ui.channels.findIndex((c) => c.name === (own.inputs?.[inp.role] ?? name));
          const k = to >= 0 ? to : ch;
          const rx = ctxOf(k);
          return [inp.role, { name: rx.name, unit: rx.unit, v: rx.ok ? rx.v : null, txt: rx.txt, series: seriesOf(k) }];
        }),
      );
    }
    return { x, r, members, e, worst, viol: violated.get(name) ?? null };
  }
  /** The last 64 samples a channel has up to the reading time (from the trace over the view). */
  function seriesOf(ch: number): number[] {
    const tr = (readings[ch]?.trace ?? []).map((p) => p[1]).filter((v): v is number => v != null);
    const upTo = tFrac == null ? tr.length : Math.max(1, Math.ceil(tr.length * tFrac));
    return tr.slice(Math.max(0, upTo - 64), upTo);
  }
  /** What each card reads, as stable reactive objects patched in place: a frame writes only the fields whose values
   * changed, so the page updates only what those fields feed (a needle's angle, a number's text), not whole widgets. */
  let cards = $state<Record<number, Card>>({});
  /** The plain objects each card was last patched from. */
  let last = new Map<number, Card>();
  const snap = (c: Card): Card => ({ x: { ...c.x }, r: c.r ? { ...c.r } : null, members: c.members.map((m) => ({ ...m })), e: { ...c.e, xy: { ...c.e.xy } }, worst: c.worst, viol: c.viol });
  const order = $derived([...lay].map(([ch, L]) => ({ ch, L })));

  // ---------- widgets in turns (D-gauge-04) ----------
  /** When bringing every widget on screen up to a frame would take over 4 ms, a frame updates half of them (every other
   * one, the halves taking turns) and the other half follows on the next animation frame; widgets off screen wait until
   * they scroll into view. Nothing on screen says so, and there is no setting. */
  const BUDGET_MS = 4;
  /** The cards on screen, by channel. */
  let seen = $state(new Set<number>());
  /** Bumped to bring the other half up to date on the next animation frame. */
  let turn = $state(0);
  /** What one card cost to update in the last measured frame (ms), and how many cards that frame updated. */
  let perCard = 0;
  let patched = 0;
  let turnRaf = 0;
  /** The cards not brought up to date since what they show last changed, and what that was (by identity). */
  let owed = new Set<number>();
  let inputs: unknown[] = [];
  onDestroy(() => cancelAnimationFrame(turnRaf));
  function costed(ms: number): void {
    if (patched > 0) perCard = ms / patched;
  }
  const budget = () => (window as unknown as { __tlmGauges?: { budgetMs?: number } }).__tlmGauges?.budgetMs ?? BUDGET_MS;
  const io = typeof IntersectionObserver === 'function'
    ? new IntersectionObserver((es) => {
        const next = new Set(seen);
        for (const e of es) {
          const ch = Number((e.target as HTMLElement).dataset.gch);
          if (e.isIntersecting) next.add(ch);
          else next.delete(ch);
        }
        seen = next;
      })
    : null;
  onDestroy(() => io?.disconnect());
  /** Watches a card for being on screen. */
  function watch(el: HTMLElement) {
    io?.observe(el);
    return { destroy: () => io?.unobserve(el) };
  }

  $effect(() => {
    const t0 = performance.now();
    const k = turn;
    const onScreen = io ? seen : null;
    const all = [...lay];
    // what the cards show, read here whichever half is built: a change to any of it owes every card an update
    const now = [readings, traces, before, clouds, ranges, metas, tFrac, violated, lay, onScreen];
    if (now.some((v, q) => v !== inputs[q])) owed = new Set(all.map(([ch]) => ch));
    inputs = now;
    const shown = onScreen ? all.filter(([ch]) => onScreen.has(ch)) : all;
    const turns = perCard * shown.length > budget();
    // the cards on screen (in turns, every other one by its place among them), and any card not drawn yet; a card off
    // screen stays owed and is drawn when it scrolls in, since what is on screen is one of the inputs (D-gauge-05)
    const due = turns ? new Set(shown.filter((_, q) => q % 2 === k % 2).map(([ch]) => ch)) : new Set(shown.map(([ch]) => ch));
    const todo = all.filter(([ch]) => due.has(ch) || !untrack(() => cards[ch]));
    const fresh = new Map(todo.map(([ch, L]) => [ch, build(ch, L)] as const));
    const tb = performance.now() - t0;
    patched = fresh.size;
    // for the tests: each pass, whether it took turns and the channels it brought up to date
    const ws = window as unknown as { __tlmGauges?: { turns?: { on: boolean; ch: number[] }[] } };
    const log = ((ws.__tlmGauges ??= { renderMs: [], deriveMs: [] } as never).turns ??= []);
    log.push({ on: turns, ch: [...fresh.keys()] });
    if (log.length > 50) log.shift();
    for (const ch of fresh.keys()) owed.delete(ch);
    // the other half on screen, next animation frame, while a card on screen is owed one (then the turns stop)
    cancelAnimationFrame(turnRaf);
    if (turns && shown.some(([ch]) => owed.has(ch)))
      turnRaf = requestAnimationFrame(async () => {
        const s0 = performance.now();
        turn = k + 1;
        await tick();
        costed(performance.now() - s0);
      });
    untrack(() => {
      const live = new Set(all.map(([ch]) => ch));
      for (const ch of [...last.keys()]) if (!live.has(ch)) (delete cards[ch], last.delete(ch));
      for (const [ch, c] of fresh) {
        const cur = cards[ch];
        const was = last.get(ch);
        last.set(ch, c);
        if (!cur || !was) {
          cards[ch] = snap(c);
          continue;
        }
        patch(cur.x, was.x, c.x);
        if (c.r && cur.r && was.r) patch(cur.r, was.r, c.r);
        else if (!!c.r !== !!cur.r) cur.r = c.r ? { ...c.r } : null;
        if (c.members.length === cur.members.length) c.members.forEach((m, k) => patch(cur.members[k], was.members[k], m));
        else cur.members = c.members.map((m) => ({ ...m }));
        patch(cur.e, was.e, c.e);
        if (cur.worst !== c.worst) cur.worst = c.worst;
        if (JSON.stringify(was.viol) !== JSON.stringify(c.viol)) cur.viol = c.viol;
      }
    });
    const w = ((window as unknown as { __tlmGauges?: { renderMs: number[]; deriveMs: number[] } }).__tlmGauges ??= { renderMs: [], deriveMs: [] });
    (w as unknown as { patch: typeof patch }).patch = patch;
    (w.deriveMs ??= []).push(performance.now() - t0);
    ((w as unknown as { buildMs: number[] }).buildMs ??= []).push(tb);
  });
  void wrote;

  // ---------- a code widget's inputs and parameters (S5.4-10) ----------
  let inputsFor = $state<null | { ch: number; name: string; spec: CustomWidget }>(null);
  const inputCfg = $derived(inputsFor ? cfgOf(inputsFor.ch) : null);
  const setInput = (role: string, ch: string) => inputsFor && setWidget(i, inputsFor.name, { inputs: { ...(inputCfg?.inputs ?? {}), [role]: ch } });
  const setParam = (name: string, v: string) => inputsFor && setWidget(i, inputsFor.name, { params: { ...(inputCfg?.params ?? {}), [name]: v } });

  // ---------- the widget's menu ----------
  /** A widget's menu: its ⋯, or a right-click on the widget (`at`). */
  let menu = $state<null | { ch: number; anchor: HTMLElement | null; at?: { x: number; y: number }; yours?: boolean }>(null);
  const SIZES: [WidgetCfg['size'] | undefined, string][] = [
    ['S', 'Small'],
    [undefined, 'Medium'],
    ['L', 'Large (2 wide)'],
    ['2x2', '2 × 2'],
  ];
  function items(ch: number): MenuItem[] {
    const c = gchan(ch);
    const L: Layout = lay.get(ch) ?? { type: autoWidget(c) };
    const cfg = cfgOf(ch);
    const set = (patch: Partial<WidgetCfg>, name = c.name) => setWidget(i, name, patch);
    const out: MenuItem[] = [];
    const paired = new Set([...lay].filter(([, v]) => v.ref).flatMap(([k, v]) => [k, v.ref!.ch]));
    if (MULTI[L.type]) {
      const parts = L.ref ? [c, L.ref] : (L.members ?? [c]);
      out.push({ heading: `${typeName(L.type)} · ${parts.length > 3 ? parts.length + ' channels' : parts.map((p) => p.name).join(' + ')}` });
      out.push({ label: L.type === 'group' ? 'Ungroup: a widget each' : 'Separate: a widget each', run: () => parts.forEach((p) => set({ type: autoWidget(p) }, p.name)) });
    } else {
      out.push({ heading: c.name });
      // names with a check, as the prototype's compact menu (its openCatMenu): no hint under each (sheet B5)
      out.push({ label: `Automatic (${typeName(autoWidget(c))})`, checked: !cfg.type, run: () => set({ type: undefined }) });
      for (const t of TYPES.filter((x) => !MULTI[x.type])) out.push({ label: t.name, checked: !!cfg.type && L.type === t.type, data: { wt: t.type }, run: () => set({ type: t.type }) });
      // your own and shared widgets keep saying where they came from (a shared one may run code)
      // your own and the folder's widgets fold into one ▸ list, so the menu stays short (X3, Nov 22); the one in use shows here
      const mine = customs.get(cfg.type ?? '');
      if (mine) out.push({ label: mine.name, note: mine.shared ? `Shared in ${mine.shared}` : 'Your widget', checked: true, data: { wt: mine.id }, icon: mine.icon ? sanitizeSvg(mine.icon) : undefined, run: () => {} });
      // the layout's choice is kept, so the widget is back with its folder; until then the card is the automatic one
      else if (cfg.type && !isBuiltIn(cfg.type)) out.push({ label: "A widget that isn't here", note: "Its folder isn't open, or it was deleted", checked: true, disabled: true, data: { wt: 'gone' }, run: () => {} });
      out.push({ label: customs.size ? 'Your widgets ▸' : 'Make a widget…', data: { wt: 'yourlist' }, keep: !!customs.size, run: () => (customs.size ? (menu = menu && { ...menu, yours: true }) : openWidgetEditor()) });
      const tg = targetOf(c, chans);
      const xy = xyPartner(c, chans);
      const sib = chans.filter((o) => o.ch !== ch && !paired.has(o.ch) && groupKey(o.name) === groupKey(c.name) && o.unit === c.unit);
      if (tg || xy || sib.length) out.push({ sep: true });
      if (tg) out.push({ label: `Commanded vs actual, with ${tg.name}`, run: () => (set({ type: undefined }, tg.name), set({ type: 'bullet' })) });
      if (xy) out.push({ label: `XY dot, with ${xy.name}`, run: () => (set({ type: undefined }, xy.name), set({ type: 'xy' })) });
      if (sib.length) out.push({ label: `Bar group, with ${sib.length} similar`, run: () => (sib.forEach((o) => set({ type: undefined }, o.name)), set({ type: 'group' })) });
    }
    out.push({ sep: true });
    if (L.type !== 'group' && L.type !== 'bullet' && L.type !== 'xy') out.push(...(tileStatItems(i, ch) as MenuItem[]), { sep: true });
    if (HOLD_TYPES[L.type]) out.push({ label: 'Min/max in view', checked: cfg.hold !== false, data: { wt: 'hold' }, run: () => set({ hold: cfg.hold === false ? undefined : false }) });
    out.push({ heading: 'Size' });
    for (const [k, t] of SIZES) out.push({ label: t, checked: (cfg.size ?? undefined) === k, data: { size: k ?? 'M' }, run: () => set({ size: k }) });
    out.push({ sep: true });
    out.push({
      // written as it is typed, "min, max", everywhere (rc.3 test plan 7.1: the automatic range read with a dash)
      label: `Range… ${cfg.min != null && cfg.max != null ? `(${cfg.min}, ${cfg.max})` : '(automatic)'}`,
      data: { wt: 'range' },
      run: async () => {
        const r = rangeOf(ranges[ch] ?? null, chLimits(ch), {});
        const s = await askText(`Range for ${c.name}`, cfg.min != null ? `${cfg.min}, ${cfg.max}` : '', `As "min, max". Leave empty for automatic (now ${+r[0].toFixed(3)}, ${+r[1].toFixed(3)}).`);
        if (s == null) return;
        const m = s.split(/[,;\s]+/).map(Number).filter(Number.isFinite);
        set(m.length === 2 && m[1] > m[0] ? { min: m[0], max: m[1] } : { min: undefined, max: undefined });
      },
    });
    const code = customs.get(cfg.type ?? '');
    if (code?.code && (code.inputs?.length || code.params?.length)) out.push({ label: 'Inputs and settings…', data: { wt: 'inputs' }, run: () => (inputsFor = { ch, name: c.name, spec: code }) });
    if (code) out.push({ label: 'Edit this widget…', data: { wt: 'editw' }, run: () => openWidgetEditor(code.id) });
    return out;
  }
  /** The ▸ list: every widget of your own and the folder's, then the editor. */
  function yours(ch: number): MenuItem[] {
    const c = gchan(ch);
    const cfg = cfgOf(ch);
    const out: MenuItem[] = [{ label: '‹ Back', data: { wt: 'back' }, keep: true, run: () => (menu = menu && { ...menu, yours: false }) }, { heading: `${c.name} · your widgets` }];
    for (const w of customs.values()) out.push({ label: w.name, note: w.shared ? `Shared in ${w.shared}` : undefined, checked: cfg.type === w.id, data: { wt: w.id }, icon: w.icon ? sanitizeSvg(w.icon) : undefined, run: () => setWidget(i, c.name, { type: w.id }) });
    out.push({ sep: true });
    out.push({ label: 'New or edit widgets…', data: { wt: 'yours' }, run: () => openWidgetEditor() });
    return out;
  }
</script>

<div class="fgauges" data-fgauges style:height={stack.panes[i]?.h ? `${stack.panes[i].h}px` : undefined} style:flex={stack.panes[i]?.h ? "none" : undefined}>
  <div class="ggrid">
    {#each order as { ch, L } (ch)}
      {@const c = cards[ch]}
      {#if c}
      <div
        class="gw{c.viol ? ' alarm chkviol' : c.worst ? ' ' + c.worst : ''}"
        data-gw={ui.channels[ch]?.name}
        data-gch={ch}
        use:watch
        data-gtype={L.type}
        data-gsize={pane?.widgets?.[ui.channels[ch]?.name ?? '']?.size ?? null}
        style:grid-column={!pane?.widgets?.[ui.channels[ch]?.name ?? '']?.size && L.type === 'group' && (L.members?.length ?? 0) >= 4 ? 'span 2' : null}
        data-tip={c.viol ? `Check failing here: ${c.viol.check}` : null}
        tabindex="0"
        role="button"
        aria-label="{chName(ch)}: click to set limits"
        onclick={(ev) => !(ev.target as HTMLElement).closest('[data-gwt]') && (statOf(ch)?.t ? actions.cursorAAt(statOf(ch)!.t!) : openChannelEditor(ch, 'limits'))}
        oncontextmenu={(ev) => (ev.preventDefault(), (menu = { ch, anchor: null, at: { x: ev.clientX, y: ev.clientY } }))}
        onkeydown={(ev) => (ev.key === 'Enter' || ev.key === ' ') && !(ev.target as HTMLElement).closest('[data-gwt]') && (ev.preventDefault(), statOf(ch)?.t ? actions.cursorAAt(statOf(ch)!.t!) : openChannelEditor(ch, 'limits'))}
      >
        <div class="gwh">
          <i style="background: {chCss(ch)}"></i>
          <span class="gwn" data-tip={L.type === 'group' ? groupKey(ui.channels[ch]?.name ?? '') : chName(ch)} data-tip-keep>{L.type === 'group' ? `${groupKey(ui.channels[ch]?.name ?? '')} ` : chName(ch)}{#if L.type === 'group'}<span class="muted">×{L.members?.length}</span>{:else if L.type === 'bullet' || L.type === 'xy'}<span class="muted">+ {c.r?.name}</span>{:else if statOf(ch)}<span class="muted" data-gstat> · {statOf(ch)!.word}{statOf(ch)!.at ? ` at ${statOf(ch)!.at}` : ''}</span>{/if}</span>
          <button class="gwt" data-gwt={ui.channels[ch]?.name} aria-haspopup="menu" aria-label="Widget for {chName(ch)}" data-tip="Choose the widget, or set its range" onclick={(ev) => (menu = menu?.ch === ch ? null : { ch, anchor: ev.currentTarget as HTMLElement })}>⋯</button>
        </div>
        <div class="gwb">
          {#if !readings[ch]}<div class="gpend">reading…</div>
          {:else if customs.get(L.type)?.code}<CodeWidget spec={customs.get(L.type)!} x={c.x} e={c.e} title={chName(ch)} />
          {:else if customs.get(L.type)}{@html fillTemplate(customs.get(L.type)!, c.x)}
          {:else}<Widget type={L.type} x={c.x} r={c.r} members={c.members} e={c.e} />{/if}
        </div>
      </div>
      {/if}
    {:else}
      {#if !pane?.checkTiles?.length}<span class="mnote">Tick channels on the left to show them here</span>{/if}
    {/each}
    <!-- check tiles (D-ui-91): one check's verdict, key number and violations; a click goes to the first violation.
         The app reads the live result; an HTML export, the snapshot taken when it was made -->
    {#each pane?.checkTiles ?? [] as t, k (`${t.set}/${t.check}`)}
      {@const o = outcomeOf(ui.path, t.set, t.check)}
      {@const v = o ? { verdict: o.verdict, key: keyText(o), count: o.count, secs: o.secs, first: o.runs[0] ? ([o.runs[0].start, o.runs[0].end] as [string, string]) : null } : (t.snap ?? null)}
      <div
        class="gw cktile v-{v?.verdict ?? 'none'}"
        data-cktile="{t.set}/{t.check}"
        data-verdict={v?.verdict ?? ''}
        tabindex="0"
        role="button"
        aria-label="{t.check}: {v ? WORD[v.verdict as keyof typeof WORD] : 'not run'}"
        data-tip={v?.first ? 'Go to the first violation' : `In ${t.set}`}
        onclick={(ev) => !(ev.target as HTMLElement).closest('[data-ckmore]') && v?.first && actions.checkShow(v.first[0], v.first[1])}
        onkeydown={(ev) => (ev.key === 'Enter' || ev.key === ' ') && !(ev.target as HTMLElement).closest('[data-ckmore]') && v?.first && (ev.preventDefault(), actions.checkShow(v.first[0], v.first[1]))}
      >
        <div class="gwh">
          <span class="ckicon" aria-hidden="true">{v ? ICONCH[v.verdict as keyof typeof ICONCH] : '○'}</span>
          <span class="gwn" data-tip={t.check} data-tip-keep>{t.check}</span>
          {#if !ui.viewer}<button class="gwt" data-ckmore={k} aria-label="Remove the {t.check} tile" data-tip="Remove this check tile" onclick={() => removeCheckTile(i, k)}>{@html ICON.close}</button>{/if}
        </div>
        <div class="ckbody">
          <span class="ckword" data-ckword>{v ? WORD[v.verdict as keyof typeof WORD] : 'Not run on this file'}</span>
          {#if v?.key}<span class="ckkey num" data-ckkey>{v.key}</span>{/if}
          {#if v && v.count > 0}<span class="ckcount" data-ckcount>{v.count} violation{v.count === 1 ? '' : 's'} · {duration(v.secs * 1e9)}{v.first ? ` · first at ${readoutTime(BigInt(v.first[0]), span)}` : ''}</span>{/if}
          {#if ui.viewer && t.snap && !o}<span class="ckwhen">As exported</span>{/if}
        </div>
      </div>
    {/each}
  </div>
</div>

{#if inputsFor && inputCfg}
  <div class="scrim" role="presentation" onclick={() => (inputsFor = null)}></div>
  <div class="dlg widdlg" id="widgetInputs" role="dialog" aria-modal="true" aria-label="Inputs and settings of {inputsFor.spec.name}">
    <header><b>{inputsFor.spec.name}</b><span class="dsub">{inputsFor.name}</span><span class="spacer"></span><button class="dclose" aria-label="Close" onclick={() => (inputsFor = null)}>{@html ICON.close}</button></header>
    <div class="widbody">
      {#if inputsFor.spec.inputs?.length}
        <h4>Inputs</h4>
        {#each inputsFor.spec.inputs as inp (inp.role)}
          <label class="lvf"><span>{inp.label ?? inp.role}</span>
            <select class="sel" data-inrole={inp.role} value={inputCfg.inputs?.[inp.role] ?? inputsFor.name} onchange={(e) => setInput(inp.role, e.currentTarget.value)}>
              {#each ui.channels as c (c.name)}<option value={c.name}>{c.name}</option>{/each}
            </select></label>
        {/each}
      {/if}
      {#if inputsFor.spec.params?.length}
        <h4>Settings</h4>
        {#each inputsFor.spec.params as q (q.name)}
          <label class="lvf"><span>{q.label ?? q.name}</span>
            {#if q.type === 'choice'}
              <select class="sel" data-inparam={q.name} value={inputCfg.params?.[q.name] ?? q.default ?? ''} onchange={(e) => setParam(q.name, e.currentTarget.value)}>{#each q.choices ?? [] as ch (ch)}<option value={ch}>{ch}</option>{/each}</select>
            {:else}
              <input class="sel" data-inparam={q.name} type={q.type === 'number' ? 'number' : 'text'} step="any" value={inputCfg.params?.[q.name] ?? q.default ?? ''} onchange={(e) => setParam(q.name, e.currentTarget.value)} />
            {/if}</label>
        {/each}
      {/if}
    </div>
    <footer><span class="hint muted">Kept with the layout.</span><span class="spacer"></span><button class="tbtn primary" onclick={() => (inputsFor = null)}>Done</button></footer>
  </div>
{/if}

{#if menu}
  <!-- read through ?. : the menu's props are read once more while it closes, after `menu` is null -->
  <Menu class="widgetmenu chmenu" label="Widget for {menu ? chName(menu.ch) : ''}" anchor={menu?.anchor} at={menu?.at ?? null} onclose={() => (menu = null)} items={menu ? (menu.yours ? yours(menu.ch) : items(menu.ch)) : []} />
{/if}

<style>
  .widdlg {
    width: min(420px, calc(100vw - 32px));
  }
  .widbody {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px 14px;
    max-height: 60vh;
    overflow-y: auto;
  }
  .widbody h4 {
    margin: 4px 0 0;
    font-size: 12px;
  }
  .fgauges {
    background: var(--plot-bg);
    padding: 4px 10px 10px;
    min-height: 120px;
    flex: 1;
    overflow: auto;
  }
  .ggrid {
    display: grid;
    /* fixed columns: a gauge's size is its Size setting (S, M one column, L two, 2 × 2); the pane's width only changes how
       many fit in a row (owner's 7.1, Dec 14: stretching columns made every gauge grow and shrink with the pane) */
    grid-template-columns: repeat(auto-fill, 160px);
    grid-auto-flow: dense;
    gap: 8px;
  }
  .gw {
    position: relative;
    border-radius: 8px;
    background: var(--surface);
    border: 1px solid var(--border);
    padding: 6px 8px 4px;
    cursor: pointer;
    text-align: left;
    color: var(--fg);
    /* a card's needle or number changing lays out and paints that card only, not the grid (S5.4-12: WebKit spent
       most of a frame of 100 cards on style, layout and paint) */
    contain: layout paint style;
  }
  /* inside the card, which clips what it paints */
  .gw:focus-visible {
    outline-offset: -2px;
  }
  .gw:hover {
    border-color: var(--fg-muted);
  }
  .gw.warn {
    box-shadow: inset 0 0 0 1px var(--warn);
  }
  .gw.alarm {
    box-shadow: inset 0 0 0 1px var(--danger);
  }
  .gw.chkviol::after {
    content: '✗ check';
    position: absolute;
    right: 8px;
    bottom: 4px;
    font: 600 11px var(--font-data);
    color: var(--danger);
  }
  .gwh {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    min-height: 20px;
  }
  .gwh > i {
    width: 8px;
    height: 3px;
    border-radius: 4px;
    flex: none;
  }
  .gwn {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--font-ui);
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .gwt {
    border: 0;
    background: transparent;
    color: var(--fg-muted);
    cursor: pointer;
    width: 22px;
    height: 20px;
    border-radius: 4px;
    opacity: 0;
  }
  .gw:hover .gwt,
  .gwt:focus-visible {
    opacity: 1;
  }
  @media (hover: none) {
    .gwt {
      opacity: 1;
    }
  }
  .gwt:hover {
    background: var(--raised);
    color: var(--fg);
  }
  .gwb {
    display: block;
  }
  .gw[data-gsize='S'] :global(.gsvg) {
    max-height: 58px;
  }
  .gw[data-gsize='L'] {
    grid-column: span 2;
  }
  .gw[data-gsize='L'] :global(.gsvg) {
    max-height: 120px;
  }
  .gw[data-gsize='2x2'] {
    grid-column: span 2;
    grid-row: span 2;
  }
  .gpend {
    height: 90px;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 12px;
    color: var(--fg-muted);
  }
  .gw :global(.gsvg) {
    width: 100%;
    height: auto;
    display: block;
    color: var(--fg);
    overflow: visible;
  }
  .gw :global(.gsvg .gval) {
    font: 600 15px var(--font-data);
    fill: var(--fg);
    font-variant-numeric: tabular-nums;
  }
  .gw :global(.gsvg .gval.big) {
    font-size: 20px;
  }
  .gw :global(.gsvg .gval.huge) {
    font-size: 26px;
  }
  .gw :global(.gsvg .gval.sm) {
    font-size: 12px;
  }
  .gw :global(.gsvg .gval.st) {
    font-family: var(--font-ui);
  }
  .gw :global(.gsvg .gunit) {
    font: 10px var(--font-ui);
    fill: var(--fg-muted);
  }
  .gw :global(.gsvg .gtk) {
    font: 8.5px var(--font-ui);
    font-variant-numeric: tabular-nums;
    fill: var(--fg-muted);
  }
  .gw :global(.gsvg .gtk.n) {
    fill: var(--danger);
    font-weight: 600;
  }
  .gw :global(.gsvg .gtk.on) {
    fill: var(--fg);
  }
  .gw :global(.gsvg .gtk.odd) {
    fill: var(--warn);
    font-weight: 600;
  }
  /* a check tile: its border in the verdict's colour */
  .cktile {
    cursor: pointer;
  }
  .cktile.v-fail {
    border-color: var(--danger);
  }
  .cktile.v-warn {
    border-color: var(--warn);
  }
  .cktile.v-pass {
    border-color: color-mix(in srgb, var(--good) 60%, var(--grid));
  }
  .cktile .gwn {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ckicon {
    flex: none;
    width: 14px;
    font-weight: 600;
  }
  .v-fail .ckicon,
  .v-fail .ckword {
    color: var(--danger);
  }
  .v-warn .ckicon,
  .v-warn .ckword {
    color: var(--warn);
  }
  .v-pass .ckicon,
  .v-pass .ckword {
    color: var(--good);
  }
  .ckbody {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 6px 2px 2px;
  }
  .ckword {
    font-size: 15px;
    font-weight: 600;
  }
  .ckkey {
    font: 12px var(--font-data);
  }
  .ckcount,
  .ckwhen {
    color: var(--fg-muted);
    font-size: 11.5px;
  }
</style>
