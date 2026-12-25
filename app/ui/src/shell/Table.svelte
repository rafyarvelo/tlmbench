<!-- A table pane: the raw samples inside the time view, one row per sample, read from the core a window at a time
     (the `rows` command), so a view of millions of rows scrolls without loading them. Columns come from TanStack
     Table (resizable, widths saved with the layout); rows are virtualised here at a fixed height. Clicking a row
     places cursor A (Shift: B), double-click centres the charts on it. -->
<script module lang="ts">
  /** Query tokens, unique across tables; from a random start, since every window's queries are kept by the one core (two
   *  windows that both began at 1 read each other's rows). */
  let nextToken = Math.floor(Math.random() * 2 ** 29);
</script>

<script lang="ts">
  import { invoke } from '../busy.svelte';
  import { listen } from '@tauri-apps/api/event';
  import { onDestroy, tick } from 'svelte';
  import { type ColumnDef, type ColumnSizingState, createTable, getCoreRowModel, type TableState } from '@tanstack/table-core';

  import { duration, timeLabel } from '../axes';
  import { rateWords } from '../imports.svelte';
  import { live } from '../live.svelte';
  import { setSetting, settings } from '../settings.svelte';
  import { isCopy } from '../dnd';
  import { ICON } from '../icons';
  import { chCss, chName, chUnit } from '../display.svelte';
  import { catColor, catName, events, marked, type TlmEvent } from '../events.svelte';
  import { fmtMeasure, learnDecimals, moveChannel, newPaneBelowSelected, newPaneEach, note, paneEvents, setTable, sortLocked, stack } from '../stack.svelte';
  import { actions, ui } from '../ui.svelte';
  import { tabs } from '../tabs.svelte';
  import { isNearest } from '../nearest';
  import { decodeRows, type Rows } from '../wire';
  import { linesThatFit, rowToMiddle, shownStats, SUM_STATS, sumHeight, type TableSum, toggleStat } from '../tablesum';
  import Menu, { type MenuItem } from './Menu.svelte';
  import TableSummary from './TableSummary.svelte';

  let { i, height = null, alone = false }: { i: number; height?: number | null; alone?: boolean } = $props();

  const ROW_H = 26;
  /** The header's height: names, then the filter row. */
  const HEAD_H = 60;
  /** Rows read beyond each edge of the window, so short scrolls need no new read. */
  const MARGIN = 100;
  /** How long scrolling pauses before the charts' band of the rows in view follows. */
  const BAND_MS = 120;

  const pane = $derived(stack.panes[i]);
  const hidden = $derived(new Set(pane?.hideCols ?? []));
  /** The pane's channels, and those whose columns show. */
  const all = $derived(pane?.channels ?? []);
  const channels = $derived(all.filter((c) => !hidden.has(c)));

  // ---------- columns ----------

  type Col = { id: string; label: string; unit: string | null; ch: number | null };
  /** The events marked on this pane, which the Event column and the row tints read. */
  const shownEvents = $derived(marked(paneEvents(i)));
  const cols = $derived<Col[]>([
    { id: 'n', label: 'Sample', unit: null, ch: null },
    { id: 't', label: 'Time', unit: null, ch: null },
    ...channels.map((ch) => ({ id: `c${ch}`, label: chName(ch), unit: chUnit(ch) || null, ch })),
    // the events at each row, by name: display only (no sort, filter or menu), there while events are marked
    ...(shownEvents.length ? [{ id: 'e', label: 'Event', unit: null, ch: null } as Col] : []),
  ]);
  const defaultSize = (c: Col) => (c.id === 'e' ? 180 : c.ch == null ? (c.id === 'n' ? 96 : 132) : Math.min(240, Math.max(118, (c.label + (c.unit ?? '')).length * 7 + 44)));

  /** Widths while a resize runs; otherwise the pane's saved ones. */
  let local = $state<ColumnSizingState | null>(null);
  const sizing = $derived(local ?? pane?.widths ?? {});
  const table = createTable<number>({
    data: [],
    columns: [],
    getCoreRowModel: getCoreRowModel(),
    columnResizeMode: 'onChange',
    state: {},
    onStateChange: () => {},
    renderFallbackValue: null,
  });
  let tstate: TableState = table.initialState;
  const headers = $derived.by(() => {
    const defs: ColumnDef<number>[] = cols.map((c) => ({ id: c.id, size: defaultSize(c), minSize: 60, enableSorting: false }));
    const columnSizing = sizing;
    table.setOptions((o) => ({
      ...o,
      columns: defs,
      state: { ...tstate, columnSizing },
      onStateChange: (u) => {
        tstate = typeof u === 'function' ? u({ ...tstate, columnSizing: sizing }) : u;
        local = { ...tstate.columnSizing };
      },
    }));
    return table.getHeaderGroups()[0].headers.map((h) => ({ h, col: cols.find((c) => c.id === h.column.id)! }));
  });
  const total = $derived(headers.reduce((a, x) => a + x.h.getSize(), 0));

  /** Each column's left edge, for scrolling to it and for what is in the horizontal view. */
  const edges = $derived.by(() => {
    let x = 0;
    return headers.map(({ h, col }) => ({ id: col.id, x: ((x += h.getSize()), x - h.getSize()), w: h.getSize() }));
  });
  const pinnedW = $derived(edges.slice(0, 2).reduce((a, e) => a + e.w, 0));
  const leftOf = (id: string) => (id === 't' ? (headers[0]?.h.getSize() ?? 0) : 0);

  /** Columns drawn: Sample and Time (pinned), then only the columns in the horizontal view and COL_PAD px either side,
   *  with spacers for the rest; and only their channels are read. A wide table (128 channels) drew and read every column
   *  on every zoom: ~300 ms a frame on Windows (owner, Nov 30), against ~5 ms without it. */
  const COL_PAD = 600;
  let scrollLeft = $state(0);
  let viewW = $state(0);
  const span = $derived.by(() => {
    const [L, R] = [scrollLeft + pinnedW - COL_PAD, scrollLeft + Math.max(viewW, 800) + COL_PAD];
    let a = 2;
    while (a < edges.length && edges[a].x + edges[a].w <= L) a++;
    let b = a;
    while (b < edges.length && edges[b].x < R) b++;
    const padL = a < edges.length ? edges[a].x - pinnedW : 0;
    const end = b > a ? edges[b - 1].x + edges[b - 1].w : pinnedW + padL;
    return { a, b, padL: Math.max(0, padL), padR: Math.max(0, total - end) };
  });
  const drawn = $derived([...headers.slice(0, 2), ...headers.slice(span.a, span.b)]);
  const fetched = $derived(drawn.flatMap(({ col }) => (col.ch == null ? [] : [col.ch])));
  const resizing = $derived(sizing && headers.some((x) => x.h.column.getIsResizing()));
  let wasResizing = false;
  $effect(() => {
    // widths are saved with the layout when a resize ends
    if (resizing) wasResizing = true;
    else if (wasResizing) {
      wasResizing = false;
      setTable(i, { widths: { ...sizing } });
      local = null;
    }
  });

  // ---------- sort and filter ----------

  const sort = $derived(pane?.sort ?? []);
  const filters = $derived(pane?.filters ?? {});
  /** Filter texts the core can't read, by column id. */
  let errors = $state<Record<string, string>>({});
  /** The sorted and filtered list the core holds for this table: its token, the rows it left and the `rev` it read. */
  let q = $state<null | { token: number; matched: number; total: number; hits: number; key: string; rev: number }>(null);
  /** The running query's token and progress (0..1). */
  let running = $state<null | { token: number; done: number }>(null);

  const sortOf = (id: string) => sort.findIndex((k) => k.col === id);
  function sortBy(id: string, add: boolean) {
    if (id === 'n') return;
    const at = sortOf(id);
    const cur = at >= 0 ? sort[at] : null;
    // ascending, then descending, then off; Shift adds the column to the keys
    const next = !cur ? { col: id, desc: false } : !cur.desc ? { col: id, desc: true } : null;
    const rest = add ? sort.filter((k) => k.col !== id) : [];
    const keys = next ? (add && at >= 0 ? sort.map((k) => (k.col === id ? next : k)) : [...rest, next]) : add ? rest : [];
    setTable(i, { sort: keys });
  }
  function setFilter(id: string, text: string) {
    const { [id]: _, ...rest } = filters;
    setTable(i, { filters: text.trim() ? { ...rest, [id]: text } : rest });
  }
  const tfilt = $derived(pane?.tfilt ?? {});
  /** The Time column shows sample numbers (a file with no time), so its filter takes them; otherwise seconds from
   *  the start, whatever the time format (the prototype's "> 1560 (s)"). */
  const tSamples = $derived(ui.time === 'samples');
  /** The filters the core can read, as the query takes them (the time's with its unit when it is sample numbers). */
  let good = $state<{ col: string; expr: string; unit?: 'samples' }[]>([]);
  /** The filter looks at every row (Whole file, or Apply to charts), not just the rows in view. */
  const whole = $derived(good.length > 0 && (tfilt.scope === 'file' || !!tfilt.apply));
  /** The table's name to the core's masks: its pane's place in the tab, so the same table masks the same way when its tab
   *  comes back to the front (each tab keeps its own masks; owner, Dec 1). */
  const owner = $derived(i);
  /** Whether a sort or a valid filter is set, so the rows come from a query. */
  const querying = $derived(sort.length > 0 || Object.entries(filters).some(([id, t]) => t.trim() && !errors[id]));

  /** The view's file and times as values: `ui.view` is a new object whenever a cursor moves, and a query, mask or marks
   *  run again for it lost the match ▼ had stepped to (rc.4: ▼ a moment later landed on the first match again). */
  const vFile = $derived(ui.view.file);
  const vT0 = $derived(ui.view.t0);
  const vT1 = $derived(ui.view.t1);
  const vFirst = $derived(ui.view.first);
  const vEnd = $derived(ui.view.end);
  /** Goes up when the file's values change under the same view (a scale, a derived channel): everything is read again. */
  const rev = $derived(vFile == null ? 0 : (ui.revs[vFile] ?? 0));
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const now = rev;
    const f = vFile;
    const spec = whole ? { t0: vFirst, t1: vEnd } : { t0: vT0, t1: vT1 };
    const texts = { ...filters };
    const samples = tSamples;
    const keys = sort.map((k) => ({ col: k.col, desc: k.desc }));
    clearTimeout(timer);
    timer = setTimeout(async () => {
      if (f == null) return;
      const bad: Record<string, string> = {};
      for (const [id, t] of Object.entries(texts)) {
        const e = await invoke<string | null>('filter_check', { expr: t });
        if (e) bad[id] = e;
      }
      errors = bad;
      const ok = Object.entries(texts)
        .filter(([id, t]) => t.trim() && !bad[id])
        .map(([col, expr]) => (col === 't' && samples ? { col, expr, unit: 'samples' as const } : { col, expr }));
      if (JSON.stringify(ok) !== JSON.stringify(good)) good = ok;
      if (running) void invoke('table_cancel', { token: running.token });
      if (!ok.length && !keys.length) {
        if (q) void invoke('table_query', { file: f, span: spec, filters: [], sort: [], token: ++nextToken, dropToken: q.token }).catch(() => {});
        q = null;
        running = null;
        return;
      }
      const token = ++nextToken;
      running = { token, done: 0 };
      const was = q?.token ?? null;
      try {
        const r = await invoke<{ matched: number; total: number; done: boolean; hits: number }>('table_query', { file: f, span: spec, filters: ok, sort: keys, token, dropToken: was });
        if (running?.token !== token) return;
        running = null;
        if (r.done) stepK = -1;
        if (r.done) q = { token, matched: r.matched, total: r.total, hits: r.hits, key: `${f}|${spec.t0}|${spec.t1}`, rev: now };
      } catch {
        if (running?.token === token) running = null;
      }
    }, 200);
  });
  let unlisten: undefined | (() => void);
  void listen<{ token: number; done: number }>('table-progress', (e) => {
    if (running && e.payload.token === running.token) running = { token: running.token, done: e.payload.done };
  }).then((u) => (unlisten = u));

  // Apply to charts: the core leaves the rows the filter doesn't pass out of this tab's charts, statistics and values
  // (every request of the tab names it); another tab on the file keeps its own
  /** Where this table last masked: the tab, file and owner, while the core holds it. */
  let maskedAt: { tab: number; file: number; owner: number } | null = null;
  /** The file and `rev` of this table's last mask, also once it was lifted. */
  let maskOf: { file: number; rev: number } | null = null;
  let maskTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const now = rev;
    const f = vFile;
    const tab = tabs.active;
    const own = owner;
    const on = !!tfilt.apply && good.length > 0;
    const filtersNow = good;
    clearTimeout(maskTimer);
    maskTimer = setTimeout(async () => {
      if (f == null) return;
      const was = maskedAt;
      // the table now shows another tab's pane: what it masked stays with its own tab
      if (was && (was.tab !== tab || was.file !== f)) {
        maskedAt = null;
        if (ui.filtered?.pane === i) ui.filtered = null;
      }
      if (was && was.tab === tab && was.file === f && was.owner !== own) {
        maskedAt = null;
        await invoke('table_unmask', { file: f, tab, owner: was.owner }).catch(() => {});
      }
      if (!on) {
        // with its last derived channel gone the core shows the file as it was before them, and what was left out of it then
        if (maskedAt || (maskOf?.file === f && maskOf.rev !== now)) {
          maskedAt = null;
          maskOf = { file: f, rev: now };
          await invoke('table_unmask', { file: f, tab, owner: own }).catch(() => {});
          if (ui.filtered?.pane === i) ui.filtered = null;
          actions.refreshViews();
        }
        return;
      }
      const token = ++nextToken;
      try {
        const r = await invoke<{ matched: number; total: number; done: boolean }>('table_mask', { file: f, tab, owner: own, filters: filtersNow, token });
        if (!r.done) return;
        maskedAt = { tab, file: f, owner: own };
        maskOf = { file: f, rev: now };
        if (tabs.active !== tab) return;
        ui.filtered = { rows: r.total - r.matched, pane: i };
        actions.refreshViews();
      } catch {
        /* the filter went bad meanwhile: the next run sorts it out */
      }
    }, 250);
  });
  onDestroy(() => {
    unlisten?.();
    clearTimeout(timer);
    clearTimeout(maskTimer);
    if (ui.filtered?.pane === i) ui.filtered = null;
    // a table taken out of its tab (its pane closed or turned into a chart) takes its mask back; one whose tab went to
    // the back (or is closing: the tab's masks go with it) leaves it with its tab. Which it was shows a tick later, once
    // the panes and the front tab have settled.
    const m = maskedAt;
    if (m)
      setTimeout(() => {
        if (tabs.active !== m.tab || !tabs.list.some((t) => t.key === m.tab)) return;
        const p = stack.panes[m.owner];
        if ((p?.mode === 'table' || p?.mode === 'both') && p.tfilt?.apply) return;
        void invoke('table_unmask', { file: m.file, tab: m.tab, owner: m.owner }).catch(() => {});
        actions.refreshViews();
      }, 0);
  });

  // what the charts mark: the matches (unless Apply to charts took the other rows away) and the rows left out
  let marksTimer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const f = vFile;
    const [t0, t1] = [vT0, vT1];
    const token = q?.token;
    const apply = !!tfilt.apply;
    const overviewToo = whole && !apply;
    const held = !!ui.filtered; // read always: the marks are asked again when the mask is set or lifted
    const active = good.length > 0 && (apply ? held : !!q?.hits);
    clearTimeout(marksTimer);
    if (f == null || !active) {
      if (ui.marks?.pane === i) {
        ui.marks = null;
        actions.redraw();
      }
      return;
    }
    marksTimer = setTimeout(async () => {
      try {
        const m = await invoke<{ hits: [string, string][]; excluded: [string, string][] }>('table_marks', { file: f, tab: tabs.active, token: apply ? null : (token ?? null), t0, t1, widthPx: Math.max(200, window.innerWidth) });
        const run = ([a, b]: [string, string]): [bigint, bigint] => [BigInt(a), BigInt(b)];
        // Whole file: the overview marks the matches over every row
        const ov = overviewToo ? await invoke<{ hits: [string, string][] }>('table_marks', { file: f, tab: tabs.active, token: token ?? null, t0: ui.view.first, t1: ui.view.end, widthPx: 800 }) : null;
        ui.marks = { pane: i, hits: m.hits.map(run), excluded: m.excluded.map(run), overview: ov ? ov.hits.map(run) : [] };
        actions.redraw();
      } catch {
        /* the file closed meanwhile */
      }
    }, 120);
  });
  onDestroy(() => {
    clearTimeout(marksTimer);
    if (ui.marks?.pane === i) ui.marks = null;
  });

  // ---------- the filter strip ----------

  /** The match the last step landed on (-1: none yet). */
  let stepK = $state(-1);
  async function stepMatch(dir: 1 | -1) {
    const f = ui.view.file;
    if (!q || !q.hits || f == null) return;
    stepK = stepK < 0 ? (dir > 0 ? 0 : q.hits - 1) : (stepK + dir + q.hits) % q.hits;
    const hit = await invoke<null | { t0: string; t1: string; pos: number }>('table_hit', { file: f, token: q.token, k: stepK });
    if (!hit) return;
    const a = BigInt(hit.t0);
    actions.placeCursor('A', a);
    // with Whole file the charts follow to the match; with In view they stay put
    if (whole && (a < BigInt(ui.view.t0) || BigInt(hit.t1) > BigInt(ui.view.t1))) actions.centreOn(a);
    scrollToRow(hit.pos);
  }
  const fpos = $derived(!q || !q.hits ? 'No matches' : stepK >= 0 ? `${(stepK + 1).toLocaleString()} of ${q.hits.toLocaleString()}` : `${q.hits.toLocaleString()} ${q.hits === 1 ? 'match' : 'matches'}`);

  // ---------- rows ----------

  let scroller = $state<HTMLDivElement>();
  let scrollTop = $state(0);
  let viewH = $state(200);

  /** The rows read, in blocks of BLOCK rows, for one view (file, times and query). Scrolling draws from what is here; a
   *  row not read yet is blank at its height while the core reads it, so scrolling never waits on the core (owner, rc.4:
   *  a table of 773 channels froze the window while it scrolled). The blocks of the last view stay drawn until the new
   *  view's first reply, so the table doesn't flash blank while the charts pan. */
  type Block = { first: number; times: BigInt64Array; index: BigUint64Array | null; values: Float64Array[]; at: Map<number, number> };
  type Cache = { key: string; total: number; first0: number; step: number; blocks: Map<number, Block> };
  let cache = $state.raw<Cache | null>(null);
  /** Bumped when blocks are added to the cache (the map itself isn't reactive). */
  let ver = $state(0);
  let inflight = false;

  /** The query the rows come from (null: the view's rows in time order). */
  const qtoken = $derived(querying ? (q?.token ?? null) : null);
  /** What the rows are: the file and its values, the view's times and the query. Blocks of another key are drawn, never added to. */
  const key = $derived(`${ui.view.file}|${rev}|${ui.view.t0}|${ui.view.t1}|${qtoken ?? ''}`);
  /** Rows in view: the last reply's count (kept while the next view is read, so the scrollbar doesn't jump). */
  const count = $derived(q && querying ? q.matched : (cache?.total ?? 0));
  const lo = $derived(Math.max(0, Math.floor(scrollTop / ROW_H)));
  /** The summary's height at the table's bottom (0 without one): the rows behind it aren't in view. */
  let sumH = $state(0);
  const sumLines = $derived(shownStats(pane?.sum).length);
  /** How many of its lines there is room for: in a table made short the rows come first. */
  const sumFit = $derived(linesThatFit(sumLines, viewH - HEAD_H, ROW_H));
  const hi = $derived(Math.min(count, Math.ceil((scrollTop + viewH - sumH) / ROW_H) + 1));
  /** Times show to the sample interval of the rows read. */
  const step = $derived(cache?.step ?? 1e6);

  /** The event (if any) a row at time `t` is inside, and its tag: ▸ on a range's first row, ◂ on its last, ● on an instant's. */
  function eventAtRow(t: bigint): { e: TlmEvent; tag: string } | null {
    const half = BigInt(Math.max(1, Math.round(step / 2)));
    const st = BigInt(Math.max(1, Math.round(step)));
    for (const e of shownEvents) {
      const [a, d] = [BigInt(e.start), BigInt(e.duration)];
      if (d === 0n) {
        if (t >= a - half && t < a + half) return { e, tag: '●' };
      } else if (t >= a && t <= a + d) {
        return { e, tag: t - st < a ? '▸' : t + st > a + d ? '◂' : '' };
      }
    }
    return null;
  }

  /** Whether event `e` names channel `ch` (by its name in the file; an event with no channels concerns none in particular). */
  /** A click on an event tag shows the event in the Events panel; in a browser tab, which has none, what made it. */
  function revealEvent(id: string): void {
    events.q = '';
    events.hidden = [];
    events.reveal = id;
    setSetting('leftPanel', ui.browserOnly ? 'checks' : 'events');
  }

  const concerns = (e: TlmEvent, ch: number): boolean => !!e.channels?.length && e.channels.includes(ui.channels[ch]?.name ?? '');

  /** A channel of another file than the one the rows are counted by: it holds its last sample between its own, and a cell
   *  that repeats the one above is dimmed (S4.2-09). */
  const rowsFile = $derived(channels.length ? ui.slots.find((s) => channels[0] >= s.first && channels[0] < s.first + s.count)?.slot : undefined);
  const heldCol = (ch: number | null): boolean => {
    if (ch == null || ui.slots.length < 2 || rowsFile == null) return false;
    const s = ui.slots.find((x) => ch >= x.first && ch < x.first + x.count);
    return !!s && s.slot !== rowsFile;
  };
  const anyHeld = $derived(channels.some((ch) => heldCol(ch)));

  /** Rows a block holds. */
  const BLOCK = 64;
  /** Blocks kept: those farthest from the rows in view go first. */
  const KEEP = 256;

  /** Reads the rows in view that aren't read yet (then those within MARGIN of them), one read at a time: a read asks
   *  for where the table is when it starts, so a fast scroll skips the rows it passed, and a reply for a view that has
   *  since changed is drawn only until the new view's own reply. Only the drawn columns' channels are read. */
  async function pump(): Promise<void> {
    const f = ui.view.file;
    if (inflight || f == null) return;
    const k = key;
    const chs = [...fetched];
    const c = cache?.key === k ? cache : null;
    // the rows in view, from the scroll position (the count isn't known before the first reply)
    const top = Math.max(0, Math.floor(scrollTop / ROW_H));
    const end = Math.ceil((scrollTop + viewH) / ROW_H) + 1;
    const limitRows = c ? c.total : (q && querying ? q.matched : Infinity);
    const nb = Number.isFinite(limitRows) ? Math.ceil(limitRows / BLOCK) : Infinity;
    const want = (b: number): boolean => {
      const bl = c?.blocks.get(b);
      return !bl || chs.some((ch) => !bl.at.has(ch));
    };
    /** The first run of blocks in [b0, b1) that needs reading. */
    const run = (b0: number, b1: number): null | [number, number] => {
      b0 = Math.max(0, b0);
      b1 = Math.min(nb, b1);
      let a = b0;
      while (a < b1 && !want(a)) a++;
      if (a >= b1) return null;
      let z = a;
      while (z < b1 && want(z)) z++;
      return [a, z];
    };
    const [v0, v1] = [Math.floor(top / BLOCK), Math.ceil(Math.max(top + 1, end) / BLOCK)];
    const [m0, m1] = [Math.floor((top - MARGIN) / BLOCK), Math.ceil((end + MARGIN) / BLOCK)];
    const span = run(v0, v1) ?? run(v0, m1) ?? run(m0, v0);
    if (!span) return;
    inflight = true;
    const offset = span[0] * BLOCK;
    const limit = (span[1] - span[0]) * BLOCK;
    let rows: Rows | null = null;
    const t0 = performance.now();
    let t1 = t0;
    try {
      const buf = await invoke<ArrayBuffer>('rows', { file: f, channels: chs, span: { t0: ui.view.t0, t1: ui.view.t1 }, offset, limit, query: qtoken });
      t1 = performance.now();
      rows = decodeRows(buf);
    } catch (e) {
      rows = null;
      // for the perf gate's report: why a read failed
      const m = ((window as unknown as { __tlmTable?: Record<string, unknown[]> }).__tlmTable ??= { roundTripMs: [], decodeMs: [], learnMs: [], renderMs: [] });
      (m.failures ??= []).push(String(e));
      if (m.failures.length > 20) m.failures.shift();
    } finally {
      inflight = false;
    }
    const t2 = performance.now();
    if (rows) {
      // a reply for an older view than the one drawn is dropped; one for the view now, or newer than the one drawn, is kept
      const keep = cache?.key === k ? cache : k === key || cache?.key !== key ? null : undefined;
      if (keep !== undefined) {
        const at = new Map(chs.map((ch, i) => [ch, i]));
        const n = rows.times.length;
        const t = rows.times;
        const into: Cache = keep ?? { key: k, total: rows.total, first0: rows.first - offset, step: 1e6, blocks: new Map() };
        into.total = rows.total;
        // the span's first sample, from a reply that has rows (one past the end, after the view shrank, has none)
        if (n > 0) into.first0 = rows.first - offset;
        if (n > 1) into.step = Math.max(1, Number(t[n - 1] - t[0]) / (n - 1));
        for (let s0 = 0; s0 < n; s0 += BLOCK) {
          const s1 = Math.min(n, s0 + BLOCK);
          into.blocks.set(span[0] + s0 / BLOCK, { first: rows.first + s0, times: t.subarray(s0, s1), index: rows.index?.subarray(s0, s1) ?? null, values: rows.values.map((v) => v.subarray(s0, s1)), at });
        }
        // the blocks farthest from the rows in view go when there are too many
        if (into.blocks.size > KEEP) {
          const mid = Math.floor(top / BLOCK);
          const far = [...into.blocks.keys()].sort((x, y) => Math.abs(y - mid) - Math.abs(x - mid));
          for (const b of far.slice(0, into.blocks.size - KEEP)) into.blocks.delete(b);
        }
        if (into !== cache) cache = into;
        ver++;
        // a channel no chart has drawn learns its decimals from the rows read
        rows.values.forEach((col, i) => {
          let [lo2, hi2] = [Infinity, -Infinity];
          for (const v of col) if (Number.isFinite(v)) [lo2, hi2] = [Math.min(lo2, v), Math.max(hi2, v)];
          if (chs[i] != null) learnDecimals(f, chs[i], lo2, hi2);
        });
      }
      // for the perf gate (ci/perf_app.py): what a read cost: the round trip, decoding, taking it in, and the page's
      // rendering of the rows that followed
      const t3 = performance.now();
      const m = ((window as unknown as { __tlmTable?: Record<string, number[]> }).__tlmTable ??= { roundTripMs: [], decodeMs: [], learnMs: [], renderMs: [] });
      void tick().then(() => {
        const now = performance.now();
        [t1 - t0, t2 - t1, t3 - t2, now - t3].forEach((v, i) => {
          const a = m[['roundTripMs', 'decodeMs', 'learnMs', 'renderMs'][i]];
          a.push(v);
          if (a.length > 500) a.shift();
        });
      });
      // while following a live source, the newest rows stay in sight
      if (live.on && live.following && scroller) scroller.scrollTop = scroller.scrollHeight;
      void pump();
    }
  }
  $effect(() => {
    void [key, fetched, lo, hi, viewH];
    void pump();
  });

  type Row = { n: number; t: bigint; v: (ch: number | null) => number | undefined };
  /** Row `r` of the view, when it has been read; `v(ch)` is channel `ch`'s value (undefined: not read). */
  function row(r: number): null | Row {
    void ver;
    const c = cache;
    if (!c || r < 0) return null;
    const b = c.blocks.get(Math.floor(r / BLOCK));
    const k = r % BLOCK;
    if (!b || k >= b.times.length) return null;
    return {
      n: b.index ? Number(b.index[k]) : b.first + k,
      t: b.times[k],
      v: (ch) => {
        const i = ch == null ? undefined : b.at.get(ch);
        return i == null ? undefined : b.values[i]?.[k];
      },
    };
  }

  // the rows on screen: a shaded band on the charts. It moves once scrolling pauses: every move redraws the charts and the
  // overview, which a scroll of a frame at a time can't afford (S4.2-17); it stays put while the rows in view are read.
  let bandTimer: ReturnType<typeof setTimeout> | undefined;
  /** The first row in view, last seen: when it changes the table was scrolled, and it owns the band from then (when no
   * table pane is selected), whenever its rows come in: rows read late after a scroll before another table's took the
   * band from the table scrolled after it (CI, Dec 13). */
  let seenLo = -1;
  $effect(() => {
    const at = lo;
    if (seenLo >= 0 && at !== seenLo) ui.bandLast = i;
    seenLo = at;
  });
  /** The pane the band was kept under: a pane that moves (one above it closed) takes its band along, and leaves none at
   *  its old number (owner, Dec 3: a band showed with no table open). */
  let bandAt: number | null = null;
  /** Whether the table is in the stack's view: one scrolled out of sight shows no band. */
  let inView = $state(true);
  $effect(() => {
    if (!box) return;
    const io = new IntersectionObserver((es) => (inView = es.some((e) => e.isIntersecting)), { root: box.closest('.stack') });
    io.observe(box);
    return () => io.disconnect();
  });
  /** The band this table last kept: another table that moved into its old number keeps its own. */
  let mine: [bigint, bigint] | null = null;
  const dropBand = (k: number | null) => {
    const b = k == null ? undefined : ui.bands[k];
    if (k == null || !b || !mine || b[0] !== mine[0] || b[1] !== mine[1]) return;
    delete ui.bands[k];
    if (ui.bandLast === k) ui.bandLast = null;
    actions.redraw();
  };
  $effect(() => {
    const now = i; // read first: the effect follows the pane's number
    if (bandAt != null && bandAt !== now) {
      const was = mine && ui.bands[bandAt];
      dropBand(bandAt);
      bandAt = null;
      // the rows in view are the same: the band moves with its table at once
      if (was && inView && mine) {
        ui.bands[now] = [mine[0], mine[1]];
        bandAt = now;
        actions.redraw();
      }
    }
  });
  $effect(() => {
    if (!inView) {
      clearTimeout(bandTimer);
      dropBand(i);
      return;
    }
    let [a, b]: [bigint | null, bigint | null] = [null, null];
    for (let r = lo; r < Math.min(hi, count); r++) {
      const t = row(r)?.t;
      if (t == null) continue;
      if (a == null || t < a) a = t;
      if (b == null || t > b) b = t;
    }
    const none = count === 0;
    clearTimeout(bandTimer);
    if (a == null && !none) return;
    bandTimer = setTimeout(() => {
      const old = ui.bands[i];
      if (a == null || b == null) {
        dropBand(i);
        mine = null;
      } else if (!old || old[0] !== a || old[1] !== b) {
        ui.bands[i] = [a, b];
        mine = [a, b];
        bandAt = i;
        // the first band shown is the first table's; after that the table last scrolled owns it (see seenLo)
        if (ui.bandLast == null) ui.bandLast = i;
        actions.redraw();
      }
    }, BAND_MS);
  });
  onDestroy(() => {
    clearTimeout(bandTimer);
    dropBand(i);
    if (bandAt !== i) dropBand(bandAt);
  });

  /** Whether row `r` is the sample a cursor reads: the nearest, as the Cursors panel's (1.0.0's pass: it was the last at
   * or before the cursor, so the two could name neighbouring samples). */
  function at(r: number, c: string | null): boolean {
    const x = row(r);
    if (!x || c == null) return false;
    const t = BigInt(c);
    // a sorted list has no 'next sample': the row at the cursor's time
    if (querying) return x.t === t;
    return isNearest(t, x.t, row(r - 1)?.t ?? null, row(r + 1)?.t ?? null);
  }

  /** Whether row `r` lies between the cursors. */
  function between(r: number): boolean {
    const [a, b] = [ui.view.A, ui.view.B];
    const x = row(r);
    if (!x || a == null || b == null) return false;
    const [lo, hi] = BigInt(a) < BigInt(b) ? [BigInt(a), BigInt(b)] : [BigInt(b), BigInt(a)];
    return x.t > lo && x.t < hi;
  }

  /** The row menu: set a cursor here, clear them, centre the charts. */
  let rowMenu = $state<null | { at: { x: number; y: number }; t: bigint }>(null);
  const rowItems = (t: bigint): MenuItem[] => [
    { heading: timeLabel(t, step) },
    { label: 'Set cursor A here', run: () => actions.placeCursor('A', t), data: { rm: 'A' } },
    { label: 'Set cursor B here', run: () => actions.placeCursor('B', t), data: { rm: 'B' } },
    { label: 'Clear cursors', run: () => actions.clearCursors(), disabled: ui.view.A == null && ui.view.B == null, data: { rm: 'clear' } },
    { label: 'Copy the rows as CSV', kbd: '⌘C', run: () => void copyCsv(), data: { rm: 'copy' } },
    { sep: true },
    { label: 'Centre the charts on this row', run: () => actions.centreOn(t), data: { rm: 'centre' } },
  ];

  /** The most rows a copy takes. */
  const COPY_MAX = 100_000;
  const csvCell = (s: string) => (/[",\n]/.test(s) ? `"${s.replace(/"/g, '""')}"` : s);

  /** Copies the table's rows, in its sorted and filtered order, as CSV: Sample, time (ns) and the selected columns (every
   *  shown one when none is selected). */
  async function copyCsv() {
    const f = ui.view.file;
    if (f == null) return;
    const chs = chosen.length ? channels.filter((c) => chosen.includes(c)) : channels;
    const total = Math.min(count, COPY_MAX);
    const lines = [['sample', 'time_ns', ...chs.map((c) => `${ui.channels[c]?.name ?? c}${ui.channels[c]?.unit ? ` (${ui.channels[c]!.unit})` : ''}`)].map(csvCell).join(',')];
    for (let at = 0; at < total; ) {
      const buf = await invoke<ArrayBuffer>('rows', { file: f, channels: chs, span: { t0: ui.view.t0, t1: ui.view.t1 }, offset: at, limit: Math.min(10_000, total - at), query: querying ? (q?.token ?? null) : null });
      const r = decodeRows(buf);
      if (!r.times.length) break;
      for (let k = 0; k < r.times.length; k++) {
        const n = r.index ? Number(r.index[k]) : r.first + k;
        lines.push([String(n), String(r.times[k]), ...r.values.map((v) => (Number.isNaN(v[k]) ? '' : String(v[k])))].join(','));
      }
      at += r.times.length;
    }
    try {
      await navigator.clipboard.writeText(lines.join('\n') + '\n');
      note(`Copied ${(lines.length - 1).toLocaleString()} rows as CSV${count > COPY_MAX ? ` (the first ${COPY_MAX.toLocaleString()} of ${count.toLocaleString()})` : ''}.`);
    } catch {
      note('The clipboard was not available.');
    }
  }

  /** The keys move the window a row or a page at a time. */
  function keys(e: KeyboardEvent) {
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'c' && !(e.target as HTMLElement).closest('input') && !window.getSelection()?.toString()) {
      e.preventDefault();
      void copyCsv();
      return;
    }
    if (!scroller || (e.target as HTMLElement).closest('input, button, [role="button"]')) return;
    const page = Math.max(1, Math.floor((viewH - HEAD_H - sumH) / ROW_H) - 1);
    const by = ({ ArrowDown: 1, ArrowUp: -1, PageDown: page, PageUp: -page } as Record<string, number>)[e.key];
    if (by) scroller.scrollTop += by * ROW_H;
    else if (e.key === 'Home') scroller.scrollTop = 0;
    else if (e.key === 'End') scroller.scrollTop = count * ROW_H;
    else return;
    e.preventDefault();
    e.stopPropagation();
  }

  /** Scrolls row `r` to the middle of the rows in sight, between the header and the summary. */
  function scrollToRow(r: number) {
    if (scroller) scroller.scrollTop = rowToMiddle(r, ROW_H, viewH - HEAD_H - sumH);
  }
  async function goTo(which: 'A' | 'B') {
    const c = ui.view[which];
    const f = ui.view.file;
    if (c == null || f == null || !cache || !all.length) return;
    if (querying) return;
    const start = cache.first0;
    const near = await invoke<{ index: number }[]>('values_at', { file: f, channels: [all[0]], t: c });
    if (near[0]) scrollToRow(Math.max(0, Math.min(count - 1, near[0].index - start)));
  }

  function dblclick(r: number) {
    const x = row(r);
    if (x) actions.centreOn(x.t);
  }

  // ---------- columns: list, autofit, header menu, selection ----------

  /** The cell's text. */
  function cellText(x: Row, col: Col): string {
    if (col.id === 'e') return eventAtRow(x.t)?.e.name ?? '';
    if (col.id === 'n') return x.n.toLocaleString();
    if (col.id === 't') return (settings.timeFormat + settings.timeDecimals, timeLabel(x.t, step));
    const v = x.v(col.ch);
    // a column not read yet (it just scrolled into view)
    return v === undefined ? '…' : fmtMeasure(ui.view.file, col.ch ?? 0, v);
  }

  /** Fits column widths to their headers and what the rows read hold. 'view': only the columns in the horizontal view. */
  async function autofit(mode: 'view' | 'contents' | 'headers' | 'reset', only?: string[]) {
    // columns not drawn have no values read: read the same rows for them first
    // the rows it measures: the run read in view and a margin either side
    const r1 = Math.min(count, hi + MARGIN);
    let first = Math.max(0, lo - MARGIN);
    while (first < r1 && !row(first)) first++;
    const held: Row[] = [];
    for (let r = first, x = row(r); r < r1 && x; x = row(++r)) held.push(x);
    let extra: Map<number, number[]> | null = null;
    if (mode === 'contents' && held.length && ui.view.file != null) {
      const has = (ch: number) => held.every((x) => x.v(ch) !== undefined);
      const want = headers.map(({ col }) => col).filter((col) => col.ch != null && (!only || only.includes(col.id)) && !has(col.ch)).map((col) => col.ch!);
      if (want.length) {
        try {
          const rows = decodeRows(await invoke<ArrayBuffer>('rows', { file: ui.view.file, channels: want, span: { t0: ui.view.t0, t1: ui.view.t1 }, offset: first, limit: held.length, query: qtoken }));
          extra = new Map(want.map((ch, c) => [ch, Array.from(rows.values[c] ?? [])]));
        } catch {
          extra = null;
        }
      }
    }
    if (mode === 'reset') {
      const rest = Object.fromEntries(Object.entries(sizing).filter(([k]) => only && !only.includes(k)));
      setTable(i, { widths: rest });
      return;
    }
    const cx = document.createElement('canvas').getContext('2d')!;
    const widths = { ...sizing };
    const cell = scroller?.querySelector('.trw > span');
    const cs = cell ? getComputedStyle(cell) : null;
    const dataFont = cs ? `${cs.fontWeight} ${cs.fontSize} ${cs.fontFamily}` : "12px 'IBM Plex Mono', monospace";
    const pad = cs ? parseFloat(cs.paddingLeft) + parseFloat(cs.paddingRight) + parseFloat(cs.borderRightWidth || '0') : 17;
    const headFont = `500 12px ${getComputedStyle(document.body).fontFamily}`;
    const [L, R] = scroller ? [scroller.scrollLeft + pinnedW, scroller.scrollLeft + scroller.clientWidth] : [0, Infinity];
    headers.forEach(({ col }, c) => {
      if (only && !only.includes(col.id)) return;
      const e = edges[c];
      if (mode === 'view' && c >= 2 && !(e.x + e.w > L + 1 && e.x < R - 1)) return;
      cx.font = headFont;
      // the name and unit, the colour mark, the sort mark and the column menu
      let w = cx.measureText(col.label + (col.unit ? ` ${col.unit}` : '')).width + 16 + 34 + (col.ch != null ? 15 : 0);
      if (mode !== 'headers' && held.length) {
        cx.font = dataFont;
        const more = col.ch != null ? extra?.get(col.ch) : undefined;
        for (let k = 0; k < held.length; k++) {
          const x = held[k];
          const text = more ? fmtMeasure(ui.view.file, col.ch ?? 0, more[k]) : cellText(x, col);
          w = Math.max(w, cx.measureText(text).width + pad + 4);
        }
      }
      widths[col.id] = Math.round(Math.min(480, Math.max(60, Math.ceil(w))));
    });
    setTable(i, { widths });
  }

  /** The Summary menu: on or off, what it is over, and which statistics. A choice turns it on. */
  const setSum = (sum: TableSum | undefined) => setTable(i, { sum });
  const sumItems = $derived<MenuItem[]>([
    { label: 'Summary under the table', note: sumLines && !sumFit ? 'no room: make the table taller' : undefined, checked: !!pane?.sum, keep: true, run: () => setSum(pane?.sum ? undefined : {}), data: { ts: 'on' } },
    { sep: true },
    ...(good.length
      ? [{ heading: 'Over the rows the filter keeps' }]
      : [
          { heading: 'Over' },
          { label: 'In view', radio: true, checked: !!pane?.sum && pane.sum.over !== 'file', keep: true, run: () => setSum({ ...pane?.sum, over: undefined }), data: { ts: 'view' } },
          { label: 'Whole file', radio: true, checked: pane?.sum?.over === 'file', keep: true, run: () => setSum({ ...pane?.sum, over: 'file' as const }), data: { ts: 'file' } },
        ]),
    { sep: true },
    { heading: 'Show' },
    ...SUM_STATS.map((s) => ({ label: s.label, note: s.id === 'median' ? 'the median and p95, p99 read every sample' : undefined, checked: shownStats(pane?.sum).some((x) => x.id === s.id), keep: true, run: () => setSum(pane?.sum ? toggleStat(pane.sum, s.id) : { show: [s.id] }), data: { ts: s.id } })),
  ]);

  type Pop = null | { kind: 'autofit' | 'cols' | 'head' | 'sum'; anchor: HTMLElement | null; at?: { x: number; y: number }; col?: Col };
  let pop = $state<Pop>(null);
  const popAt = (kind: 'autofit' | 'cols' | 'head' | 'sum', e: Event, col?: Col) => {
    e.stopPropagation();
    pop = pop?.kind === kind && pop.col?.id === col?.id ? null : { kind, anchor: e.currentTarget as HTMLElement, col };
  };

  const hide = (chs: number[]) => setTable(i, { hideCols: [...new Set([...(pane?.hideCols ?? []), ...chs])] });
  const show = (chs: number[]) => setTable(i, { hideCols: (pane?.hideCols ?? []).filter((c) => !chs.includes(c)) });

  /** The columns of channels picked in the header (menu or Ctrl/⌘-click). */
  let picked = $state<number[]>([]);
  const chosen = $derived(picked.filter((c) => channels.includes(c)));
  const toggle = (ch: number) => (picked = picked.includes(ch) ? picked.filter((c) => c !== ch) : [...picked, ch]);
  /** A chart pane for each picked column, in the table's column order (as Explorer's One pane each). */
  const eachPane = (how: 'stacked' | 'row' | 'grid' = 'stacked') => (newPaneEach(channels.filter((c) => chosen.includes(c)), how), (picked = []));

  /** The last column picked, where a Shift-click range starts. */
  let anchor = $state<number | null>(null);
  /** A click on a header: sorts, or selects (Ctrl/⌘ toggles, Shift picks a range from the last pick). */
  function headClick(e: MouseEvent, col: Col) {
    if (col.id === 'e') return;
    const ch = col.ch;
    const select = ch != null && (!settings.tableClickSort || e.ctrlKey || e.metaKey || (e.shiftKey && anchor != null && chosen.length > 0));
    if (!select) {
      if (settings.tableClickSort) sortBy(col.id, e.shiftKey);
      return;
    }
    if (ch == null) return;
    if (e.shiftKey && anchor != null && channels.includes(anchor)) {
      const [a, b] = [channels.indexOf(anchor), channels.indexOf(ch)];
      const range = channels.slice(Math.min(a, b), Math.max(a, b) + 1);
      picked = e.ctrlKey || e.metaKey ? [...new Set([...picked, ...range])] : range;
    } else if (e.ctrlKey || e.metaKey) toggle(ch);
    else picked = picked.length === 1 && picked[0] === ch ? [] : [ch];
    anchor = ch;
  }

  /** Brings a column into the horizontal view, just right of the pinned Sample and Time. */
  async function goCol(id: string) {
    const ch = id.startsWith('c') ? Number(id.slice(1)) : null;
    if (ch != null && hidden.has(ch)) show([ch]);
    await tick();
    const e = edges.find((x) => x.id === id);
    if (!e || !scroller) return;
    const [L, R] = [scroller.scrollLeft + pinnedW, scroller.scrollLeft + scroller.clientWidth];
    if (e.x < L || e.x + e.w > R) scroller.scrollLeft = Math.max(0, e.x - pinnedW - 24);
    flash = id;
    setTimeout(() => (flash = flash === id ? null : flash), 900);
  }
  let flash = $state<string | null>(null);
  let colQ = $state('');

  const headItems = (col: Col): MenuItem[] => {
    const k = sortOf(col.id);
    const out: MenuItem[] = [];
    if (col.id !== 'n' && col.id !== 'e') {
      out.push({ label: 'Sort ascending', checked: k >= 0 && !sort[k].desc, run: () => setTable(i, { sort: [{ col: col.id, desc: false }] }), data: { hm: 'asc' } });
      out.push({ label: 'Sort descending', checked: k >= 0 && sort[k].desc, run: () => setTable(i, { sort: [{ col: col.id, desc: true }] }), data: { hm: 'desc' } });
      if (k >= 0) out.push({ label: 'Clear sort', run: () => setTable(i, { sort: sort.filter((x) => x.col !== col.id) }), data: { hm: 'clear' } });
    }
    out.push({ label: 'Autofit this column', run: () => autofit('contents', [col.id]), data: { hm: 'fit' } });
    if (col.ch != null) {
      const ch = col.ch;
      out.push({ label: 'Select this column', run: () => !picked.includes(ch) && toggle(ch), data: { hm: 'select' } });
      out.push({ label: 'Hide this column', run: () => hide([ch]), data: { hm: 'hide' } });
      if (chosen.length > 1 && chosen.includes(ch))
        out.push(
          { label: `One pane each (${chosen.length}), stacked`, note: 'a chart for each selected column', run: () => eachPane(), data: { hm: 'each' } },
          { label: 'One pane each, in a row', note: 'side by side, four at most a row', run: () => eachPane('row'), data: { hm: 'eachrow' } },
          { label: 'One pane each, in a grid', note: 'left to right, then down', run: () => eachPane('grid'), data: { hm: 'eachgrid' } },
        );
    }
    return out;
  };
  const autofitItems: MenuItem[] = [
    { label: 'Fit the columns in view', run: () => autofit('view'), data: { af: 'view' } },
    { label: 'Fit all to contents', run: () => autofit('contents'), data: { af: 'contents' } },
    { label: 'Fit all to headers', run: () => autofit('headers'), data: { af: 'headers' } },
    { label: 'Reset widths', run: () => autofit('reset'), data: { af: 'reset' } },
  ];

  // ---------- height (a chart with its table) ----------

  let box = $state<HTMLElement | null>(null);
  /** A column header drags like the channel's chip (the prototype's .tth[draggable]): onto another pane to move it
   * there (the copy key copies), onto another header to reorder the pane's channels (sheet, "Other" #1). */
  const isChip = (e: DragEvent) => !!e.dataTransfer?.types.includes('application/x-tlm-chip');
  function headDrag(e: DragEvent, ch: number) {
    e.dataTransfer?.setData('application/x-tlm-chip', JSON.stringify({ ch, from: i }));
    e.dataTransfer?.setData('text/plain', ui.channels[ch]?.name ?? String(ch));
  }
  function headDrop(e: DragEvent, before: number) {
    if (!isChip(e)) return;
    e.preventDefault();
    e.stopPropagation();
    let c: null | { ch: number; from: number } = null;
    try {
      c = JSON.parse(e.dataTransfer?.getData('application/x-tlm-chip') ?? 'null');
    } catch {
      /* not a chip */
    }
    if (c && c.ch !== before) moveChannel(c.ch, c.from, i, before, isCopy(e));
  }
  let grip: null | { y: number; h: number; sign: number } = null;
  let dragH = $state<number | null>(null);
  /** A height not dragged makes room for the summary, so it takes no rows away. */
  const h = $derived(dragH ?? (height != null && pane?.tableH == null ? height + sumHeight(sumLines) : height));
  /** A table pane's own height (PaneStack's `.ptable`) with the summary's lines. */
  const grown = $derived(sumLines ? `height: calc(max(240px, var(--ph) + 96px) + ${sumHeight(sumLines)}px)` : '');
</script>

<div class="ptable" data-table={i} bind:this={box} style={alone ? (h != null ? `flex: none; height: ${h}px` : grown) : h != null ? `flex: 0 1 ${h}px; min-height: 90px` : ''}>
  <div class="tbar">
    <span class="tstat" role="status" data-tstat data-tip={anyHeld ? "Other files' values are held between their samples, dimmed when unchanged" : undefined}
      >{#if running}Sorting and filtering… {Math.round(running.done * 100)}%{:else if q && querying}{count.toLocaleString()} of {q.total.toLocaleString()} rows in view{:else}{count.toLocaleString()} {count === 1 ? 'row' : 'rows'} in view{/if}{#if channels.length && !running}{` · one per ${ui.channels[channels[0]]?.name} sample (${rateWords(1e9 / step)})`}{/if}{#if anyHeld && !running}{' · '}other files' values are held between their samples, dimmed when unchanged{/if}</span
    >
    {#if ui.view.A != null || ui.view.B != null}
      <span class="tcur" data-tcur data-tip="Cursors: in Cursors mode click a row to set A, then B. In any mode, right-click a row, or press A or B with the pointer over it."
        >{#if ui.view.A != null}<b class="ca">A</b> {timeLabel(BigInt(ui.view.A), step)}{/if}{#if ui.view.A != null && ui.view.B != null}{' · '}{/if}{#if ui.view.B != null}<b class="cb">B</b> {timeLabel(BigInt(ui.view.B), step)}{/if}{#if ui.view.A != null && ui.view.B != null}{` · Δt ${duration(Math.abs(Number(BigInt(ui.view.B) - BigInt(ui.view.A))))}`}{/if}</span
      >
    {/if}
    {#if sort.length || Object.keys(filters).length}
      <button class="tbtn" data-clear data-tip="Remove the sort and every filter" onclick={() => setTable(i, { sort: [], filters: {} })}>Clear sort and filters</button>
    {/if}
    {#if chosen.length}
      <span class="tselbar" role="group" aria-label="Selected columns" data-selbar>
        <b>{chosen.length} selected</b>
        <button class="tbtn" data-sc="chart" data-tip="Plot the selected columns in a new chart pane below this one" onclick={() => (newPaneBelowSelected(chosen), (picked = []))}>{@html ICON.vchart}Chart</button>
        <button class="tbtn" data-sc="table" data-tip="Open just the selected columns in a new table pane" onclick={() => (newPaneBelowSelected(chosen, 'table'), (picked = []))}>{@html ICON.vtable}Table</button>
        {#if chosen.length > 1}<button class="tbtn" data-sc="each" data-tip="A chart pane for each selected column, in column order" onclick={() => eachPane()}>{@html ICON.vchart}One each</button>{/if}
        <button class="tbtn" data-sc="hide" data-tip="Hide the selected columns from this table (bring them back from Columns)" onclick={() => (hide(chosen), (picked = []))}>Hide</button>
        <button class="tbtn" data-sc="clear" aria-label="Clear the selection" data-tip="Clear the selection" onclick={() => (picked = [])}>{@html ICON.close}</button>
      </span>
    {/if}
    <span class="spacer"></span>
    <button class="tbtn" data-summary aria-haspopup="menu" data-tip={sumLines && !sumFit ? 'Make the table taller to see its summary' : 'Min, max, mean and percentiles of each column, under the table'} onclick={(e) => popAt('sum', e)}>Summary</button>
    <button class="tbtn" data-autofit aria-haspopup="menu" data-tip="Fit column widths to their contents or headers" onclick={(e) => popAt('autofit', e)}>Autofit</button>
    <button class="tbtn" data-cols aria-haspopup="dialog" data-tip="Choose which columns this table shows. Hidden columns stay in the pane (and its chart); they just leave the table." onclick={(e) => popAt('cols', e)}>Columns{hidden.size ? ` · ${all.filter((c) => hidden.has(c)).length} hidden` : ''}</button>
    <button class="tbtn" data-go="A" disabled={ui.view.A == null} data-tip="Scroll the table to cursor A" onclick={() => goTo('A')}>Go to A</button>
    <button class="tbtn" data-go="B" disabled={ui.view.B == null} data-tip="Scroll the table to cursor B" onclick={() => goTo('B')}>Go to B</button>
  </div>
  {#if good.length}
    <div class="tfilt" data-tfilt>
      <span class="fseg" role="group" aria-label="Rows the filter looks at">
        <button
          class="fb"
          aria-pressed={!whole}
          data-fscope="view"
          disabled={!!tfilt.apply}
          data-tip={tfilt.apply ? 'Apply to charts filters the whole file' : 'Filter the rows in the time view'}
          onclick={() => setTable(i, { tfilt: { ...tfilt, scope: undefined } })}>In view</button
        ><button class="fb" aria-pressed={whole} data-fscope="file" data-tip="Filter every row of the file" onclick={() => setTable(i, { tfilt: { ...tfilt, scope: 'file' } })}>Whole file</button>
      </span>
      <button class="fb" data-fstep="-1" aria-label="Previous match" data-tip="Previous match" disabled={!q?.hits} onclick={() => stepMatch(-1)}>▲</button>
      <span class="fpos num" data-fpos>{fpos}</span>
      <button class="fb" data-fstep="1" aria-label="Next match" data-tip="Next match" disabled={!q?.hits} onclick={() => stepMatch(1)}>▼</button>
      <span class="spacer"></span>
      <button class="fb" data-fsave data-tip="Save this filter as a rule in Event rules: its matches become events in every file with these channels" onclick={() => actions.filterRule(i)}>Save as rule</button>
      <label class="fapply" data-tip="Leave the rows this filter doesn't pass out of this tab's charts, autoscale, stats and value tiles">
        <input type="checkbox" data-fapply checked={!!tfilt.apply} onchange={(e) => setTable(i, { tfilt: { ...tfilt, apply: e.currentTarget.checked || undefined } })} />
        <span>Apply to charts</span>
      </label>
    </div>
  {/if}
  <div class="twrap">
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions (a scrolling region takes focus so the keys scroll it) -->
    <div
      class="tscroll"
      role="region"
      tabindex="0"
      aria-label="Samples in view for pane {i + 1}. Click a row to place cursor A, Shift-click for B."
      bind:this={scroller}
      bind:clientHeight={viewH}
      bind:clientWidth={viewW}
      onscroll={(e) => ((scrollTop = (e.currentTarget as HTMLElement).scrollTop), (scrollLeft = (e.currentTarget as HTMLElement).scrollLeft))}
      onkeydown={keys}
      onpointerleave={() => actions.hoverAt(null)}
    >
      <div class="tinner" role="grid" aria-rowcount={count} style="width: {total}px; height: {HEAD_H + count * ROW_H + sumH}px">
        <div class="thead" role="row">
          {#each drawn as { h, col }, c (col.id)}
            {@const k = sortOf(col.id)}
            {#if c === 2 && span.padL > 0}<span class="tpad" style="width: {span.padL}px" aria-hidden="true"></span>{/if}
            <!-- svelte-ignore a11y_interactive_supports_focus (the header's own buttons take focus; dragging is by mouse, as a chip's) -->
            <span
              class="tth"
              class:num={col.ch != null}
              class:sortable={col.id !== 'n' && col.id !== 'e'}
              class:pin={col.id === 'n' || col.id === 't'}
              class:sel={col.ch != null && chosen.includes(col.ch)}
              class:flash={flash === col.id}
              role="columnheader"
              aria-sort={k < 0 ? 'none' : sort[k].desc ? 'descending' : 'ascending'}
              style="width: {h.getSize()}px{col.id === 'n' || col.id === 't' ? `; left: ${leftOf(col.id)}px` : ''}"
              data-col={col.id}
              draggable={col.ch != null ? 'true' : undefined}
              ondragstart={(e) => col.ch != null && headDrag(e, col.ch)}
              ondragover={(e) => col.ch != null && isChip(e) && (e.preventDefault(), e.stopPropagation())}
              ondrop={(e) => col.ch != null && headDrop(e, col.ch)}
            >
              <span
                class="thtop"
                role="button"
                tabindex="-1"
                data-tip={col.id === 'n' ? undefined : settings.tableClickSort ? 'Sort. Click again to reverse, once more to clear. Shift-click adds a column. Ctrl/⌘-click selects.' : 'Select this column. Shift-click selects a range, Ctrl/⌘-click adds. Sort from the ▾ menu.'}
                onclick={(e) => headClick(e, col)}
                oncontextmenu={(e) => col.id !== 'e' && (e.preventDefault(), (pop = { kind: 'head', anchor: null, at: { x: e.clientX, y: e.clientY }, col }))}
                onkeydown={(e) => (e.key === 'Enter' || e.key === ' ') && (e.preventDefault(), headClick(e as unknown as MouseEvent, col))}
              >
                {#if col.ch != null}<i style="background: {chCss(col.ch)}"></i>{/if}
                <span class="tlab">{col.label}{#if col.unit}&nbsp;<span class="tunit">{col.unit}</span>{/if}</span>
                {#if k >= 0}<span class="tsort" data-sort={sort[k].desc ? 'desc' : 'asc'}>{sort[k].desc ? '▼' : '▲'}{#if sort.length > 1}<sub>{k + 1}</sub>{/if}</span>{/if}
              </span>
              {#if col.id !== 'e'}<button class="tmore" class:on={pop?.kind === 'head' && pop.col?.id === col.id} aria-label="Column menu for {col.label}" aria-haspopup="menu" data-colmenu={col.id} data-tip="Sort, autofit, select or hide this column" onclick={(e) => popAt('head', e, col)}>▾</button>{/if}
              {#if col.id !== 'n' && col.id !== 'e'}
                <input
                  class="tfin"
                  class:bad={errors[col.id]}
                  data-filter={col.id}
                  placeholder={col.id === 't' ? (tSamples ? 'e.g. > 500 (samples)' : 'e.g. > 60 (s)') : 'e.g. > 1.5'}
                  spellcheck="false"
                  aria-label="Filter {col.label}"
                  disabled={sortLocked()}
                  data-tip={sortLocked() ? 'Filters are locked. Unlock, or allow table sort and filter while locked in Settings.' : (errors[col.id] ?? (col.id === 't' ? (tSamples ? 'Sample numbers: > 500, 100..200; join with and / or' : 'Seconds from the start: > 60, 10..20; join with and / or') : '> 1.5, 1..2, blank, changed; join with and / or'))}
                  value={filters[col.id] ?? ''}
                  oninput={(e) => setFilter(col.id, e.currentTarget.value)}
                />
              {/if}
              <span
                class="trsz"
                data-nodrag
                class:on={h.column.getIsResizing()}
                role="separator"
                aria-orientation="vertical"
                aria-label="Resize {col.label}"
                onpointerdown={(e) => {
                  e.stopPropagation();
                  (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
                  h.getResizeHandler()(e);
                }}
                ondblclick={() => {
                  const { [col.id]: _, ...rest } = sizing;
                  setTable(i, { widths: rest });
                }}
              ></span>
            </span>
          {/each}
          {#if span.padR > 0}<span class="tpad" style="width: {span.padR}px" aria-hidden="true"></span>{/if}
        </div>
        <div class="tbody" style="top: {HEAD_H + lo * ROW_H}px">
          {#each { length: Math.max(0, hi - lo) } as _, k (lo + k)}
            {@const r = lo + k}
            {@const x = row(r)}
            {@const ev = x ? eventAtRow(x.t) : null}
            <div
              class="trw"
              class:inev={!!ev}
              style={ev ? `--ev: ${catColor(ev.e.category)}` : undefined}
              class:ca={at(r, ui.view.A)}
              class:cb={at(r, ui.view.B)}
              class:cab={between(r)}
              role="row"
              tabindex="-1"
              data-row={r}
              data-t={x ? String(x.t) : undefined}
              data-wait={x ? undefined : ''}
              ondblclick={() => dblclick(r)}
              onpointerenter={() => x && actions.hoverAt(x.t)}
              oncontextmenu={(e) => {
                if (!x) return;
                e.preventDefault();
                rowMenu = { at: { x: e.clientX, y: e.clientY }, t: x.t };
              }}
            >
              {#each drawn as { h, col }, c (col.id)}
                {@const v = col.ch != null ? x?.v(col.ch) : undefined}
                {#if c === 2 && span.padL > 0}<span class="tpad" style="width: {span.padL}px" aria-hidden="true"></span>{/if}
                <span
                  class:l={col.ch == null}
                  class:pin={c < 2}
                  class:sel={col.ch != null && chosen.includes(col.ch)}
                  class:flash={flash === col.id}
                  class:gapcell={v != null && Number.isNaN(v)}
                  class:evch={!!ev && col.ch != null && concerns(ev.e, col.ch)}
                  class:held={c >= 2 && heldCol(col.ch) && x != null && r > 0 && v != null && row(r - 1)?.v(col.ch) === v}
                  style="width: {h.getSize()}px{c < 2 ? `; left: ${leftOf(col.id)}px` : ''}"
                  role="gridcell">{x == null ? '' : cellText(x, col)}{#if ev?.tag && col.id === 't'}<button type="button" class="evtag" data-evtag tabindex="-1" onclick={(e) => (e.stopPropagation(), revealEvent(ev.e.id))} data-tip="{ev.e.name} · {catName(ev.e.category)}{ev.tag === '◂' ? ' (end)' : ''}">{ev.tag}</button>{/if}</span
                >
              {/each}
              {#if span.padR > 0}<span class="tpad" style="width: {span.padR}px" aria-hidden="true"></span>{/if}
            </div>
          {/each}
        </div>
        {#if sumFit}
          <TableSummary {i} drawn={drawn.map(({ h, col }) => ({ col, w: h.getSize() }))} padL={span.padL} padR={span.padR} {leftOf} fit={sumFit} filters={good} {rev} query={running || q?.rev !== rev ? null : q.token} {viewW} bind:height={sumH} />
        {/if}
      </div>
    </div>
  </div>
  <!-- the table's height grip at its bottom, alone or under a chart (the prototype's; sheet B5) -->
  {#if alone || height != null}
    {@render gripBar(1)}
  {/if}
</div>

{#snippet gripBar(sign: number)}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
  <div
    class="tgrip"
    class:bottom={sign > 0}
    role="separator"
    aria-orientation="horizontal"
    aria-label="Table height"
    tabindex="0"
    data-tip="Drag to make the table taller or shorter. Double-click to reset."
    onpointerdown={(e) => {
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
      grip = { y: e.clientY, h: h ?? box?.getBoundingClientRect().height ?? 210, sign };
    }}
    onpointermove={(e) => {
      if (grip) dragH = Math.max(90, Math.min(800, grip.h + grip.sign * (e.clientY - grip.y)));
    }}
    onpointerup={() => {
      if (grip && dragH != null) setTable(i, { tableH: Math.round(dragH) });
      grip = null;
      dragH = null;
    }}
    ondblclick={() => setTable(i, { tableH: undefined })}
    onkeydown={(e) => {
      if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return;
      e.preventDefault();
      const cur = h ?? box?.getBoundingClientRect().height ?? 210;
      setTable(i, { tableH: Math.round(Math.max(90, Math.min(800, cur + sign * (e.key === 'ArrowDown' ? 26 : -26)))) });
    }}
  ></div>
{/snippet}

{#if rowMenu}
  <Menu class="rowmenu" at={rowMenu.at} label="Row" onclose={() => (rowMenu = null)} items={rowItems(rowMenu.t)} />
{/if}

{#if pop?.kind === 'autofit'}
  <Menu class="colmenu" anchor={pop?.anchor ?? null} onclose={() => (pop = null)} items={autofitItems} label="Autofit" />
{:else if pop?.kind === 'sum'}
  <Menu class="colmenu" anchor={pop?.anchor ?? null} onclose={() => (pop = null)} items={sumItems} label="Summary" />
{:else if pop?.kind === 'head' && pop.col}
  <Menu class="colmenu" anchor={pop?.anchor ?? null} at={pop?.at ?? null} onclose={() => (pop = null)} items={pop?.col ? headItems(pop.col) : []} label="Column {pop?.col?.label ?? ''}" />
{:else if pop?.kind === 'cols'}
  <Menu class="colpop" anchor={pop.anchor} onclose={() => (pop = null)} label="Columns">
    <div class="cphead"><b>Columns · pane {i + 1}</b><button class="cpx" aria-label="Close" onclick={() => (pop = null)}>{@html ICON.close}</button></div>
    <input class="cpq" type="search" data-q placeholder="Filter columns" aria-label="Filter columns" bind:value={colQ} />
    <div class="cplist">
      <label class="colrow muted"><input type="checkbox" disabled checked /><span>Sample, Time</span><small>always shown</small></label>
      {#each all.filter((ch) => (ui.channels[ch]?.name ?? '').toLowerCase().includes(colQ.trim().toLowerCase())) as ch (ch)}
        <div class="colrow" data-colrow={ch}>
          <input type="checkbox" data-col={ch} checked={!hidden.has(ch)} aria-label="Show {ui.channels[ch]?.name}" onchange={(e) => (e.currentTarget.checked ? show([ch]) : hide([ch]))} />
          <i style="background: {chCss(ch)}"></i>
          <button class="colgo" data-colgo={ch} data-tip="Go to this column in the table (shows it if it's hidden)" onclick={() => goCol(`c${ch}`)}
            >{chName(ch)}{#if chUnit(ch)}&nbsp;<small>{chUnit(ch)}</small>{/if}</button
          >
        </div>
      {/each}
    </div>
    <footer class="cpfoot">
      <button class="tbtn" data-all onclick={() => show(all)}>Show all</button>
      <button class="tbtn" data-none onclick={() => hide(all)}>Hide all</button>
      <span class="spacer"></span>
      <button class="tbtn" data-done onclick={() => (pop = null)}>Done</button>
    </footer>
  </Menu>
{/if}

<style>
  .ptable {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
    border-top: 1px solid var(--grid);
  }
  /* a narrow pane wraps the bar, its status cut short: squeezed to a word a line, it hid the rows (1.0.0's release test) */
  .tbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 8px;
    padding: 4px 8px;
    font: 11.5px var(--font-data);
    color: var(--fg-muted);
    background: var(--surface);
    border-bottom: 1px solid var(--grid);
  }
  .tbar .tbtn {
    min-height: 24px;
    padding: 0 8px;
    font: 500 11.5px var(--font-ui);
    border-radius: 4px;
  }
  .tbar .tbtn:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .tfilt {
    display: flex;
    align-items: center;
    gap: 4px 8px;
    padding: 4px 8px;
    font-size: 11.5px;
    color: var(--fg-muted);
    background: var(--surface);
    border-bottom: 1px solid var(--grid);
  }
  .fseg {
    display: flex;
    gap: 2px;
  }
  .fb {
    padding: 2px 8px;
    font: inherit;
    color: var(--fg-muted);
    cursor: pointer;
    background: transparent;
    border: 1px solid transparent;
    border-radius: 4px;
  }
  .fb:hover:not(:disabled) {
    color: var(--fg);
    background: var(--raised);
  }
  .fb[aria-pressed='true'] {
    color: var(--fg);
    background: var(--raised);
    border-color: var(--border);
  }
  .fb:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .fpos {
    min-width: 72px;
    text-align: center;
    font-family: var(--font-data);
  }
  .fapply {
    display: flex;
    gap: 6px;
    align-items: center;
    cursor: pointer;
  }
  .twrap {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: hidden;
    background: var(--plot-bg);
  }
  .tscroll {
    position: absolute;
    inset: 0;
    overflow: auto;
  }
  .tscroll:focus-visible {
    outline-offset: -2px;
  }
  .tinner {
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 100%;
  }
  .thead {
    position: sticky;
    top: 0;
    z-index: 3;
    display: flex;
    flex: none;
    background: var(--surface);
  }
  .tth[draggable='true'] {
    cursor: grab;
  }
  .tth {
    position: relative;
    display: flex;
    flex: none;
    flex-direction: column;
    height: 60px;
    font-family: var(--font-ui);
    overflow: hidden;
    font-size: 12px;
    font-weight: 500;
    color: var(--fg-muted);
    white-space: nowrap;
    background: var(--surface);
    border-right: 1px solid var(--grid);
    border-bottom: 1px solid var(--border);
  }
  .thtop {
    display: flex;
    flex: none;
    gap: 5px;
    align-items: center;
    height: 28px;
    padding: 0 8px;
  }
  .tth.sortable .thtop {
    cursor: pointer;
  }
  .tth.sortable .thtop:hover {
    color: var(--fg);
  }
  .tth.num .thtop {
    justify-content: flex-end;
  }
  .tsort {
    flex: none;
    font-size: 11px;
    color: var(--accent);
  }
  .tsort sub {
    font: 11px var(--font-data);
  }
  .tfin {
    flex: none;
    height: 25px;
    margin: 3px 4px 4px;
    padding: 0 6px;
    font: 12px var(--font-data);
    color: var(--fg);
    background: var(--raised);
    border: 1px solid var(--border);
    border-radius: 4px;
  }
  .tfin:focus {
    outline: none;
    border-color: var(--accent);
  }
  .tfin.bad {
    border-color: var(--danger);
  }
  .tth i {
    flex: none;
    width: 10px;
    height: 3px;
    border-radius: 4px;
  }
  .tlab {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tunit {
    font: 11px var(--font-data);
  }
  .trsz {
    position: absolute;
    top: 0;
    right: 0;
    width: 7px;
    height: 100%;
    cursor: col-resize;
    touch-action: none;
  }
  .trsz:hover,
  .trsz.on {
    background: var(--accent);
  }
  .tmore {
    position: absolute;
    top: 3px;
    right: 8px;
    width: 20px;
    height: 22px;
    font-size: 11px;
    color: var(--fg-muted);
    cursor: pointer;
    background: var(--surface);
    border: 0;
    border-radius: 4px;
    opacity: 0;
  }
  .tth:hover .tmore,
  .tth:focus-within .tmore,
  .tmore.on {
    opacity: 1;
  }
  .tmore:hover {
    color: var(--fg);
  }
  .tth.pin,
  .trw > span.pin {
    position: sticky;
    z-index: 2;
  }
  .tth.sel,
  .trw > span.sel {
    background: color-mix(in srgb, var(--accent) 10%, var(--plot-bg));
  }
  .tth.sel {
    background: color-mix(in srgb, var(--accent) 12%, var(--surface));
  }
  .tth.flash,
  .trw > span.flash {
    animation: tflash 0.9s ease-out;
  }
  @keyframes tflash {
    from {
      background: color-mix(in srgb, var(--accent) 35%, var(--plot-bg));
    }
  }
  /* reduced motion: the column it went to is still marked, without the fade (apple-design audit, Dec 12) */
  @media (prefers-reduced-motion: reduce) {
    .tth.flash,
    .trw > span.flash {
      background: color-mix(in srgb, var(--accent) 22%, var(--plot-bg));
    }
  }
  .tstat {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tcur {
    margin-left: 4px;
    white-space: nowrap;
  }
  .tcur b {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 15px;
    height: 15px;
    margin-right: 2px;
    font-size: 11px;
    font-weight: 500;
    color: var(--bg);
    background: var(--cursor);
    border-radius: 4px;
  }
  .tcur b.cb {
    background: var(--accent);
  }
  .tselbar {
    display: flex;
    margin-left: 8px;
    gap: 4px;
    align-items: center;
    color: var(--fg);
  }
  .tselbar :global(svg) {
    width: 14px;
    height: 14px;
    margin-right: 4px;
  }
  :global(.menu.colpop) {
    width: min(300px, calc(100vw - 32px));
    padding: 0;
  }
  .cphead {
    display: flex;
    gap: 8px;
    align-items: center;
    min-height: 43px;
    padding: 8px 10px;
    font-size: 13px;
    border-bottom: 1px solid var(--grid);
  }
  .cpx {
    width: 30px;
    height: 30px;
    margin-left: auto;
    color: var(--fg-muted);
    cursor: pointer;
    background: none;
    border: 0;
    border-radius: 8px;
  }
  .cpx :global(svg) {
    width: 14px;
    height: 14px;
  }
  .cphead b {
    font-weight: 600;
  }
  .cpq {
    width: calc(100% - 16px);
    min-height: 30px;
    margin: 8px 8px 4px;
    padding: 0 6px;
    font-size: 12px;
    color: var(--fg);
    background: var(--plot-bg);
    border: 1px solid var(--border);
    border-radius: 4px;
  }
  .cplist {
    max-height: 260px;
    min-width: 240px;
    overflow: auto;
  }
  .colrow {
    display: flex;
    gap: 8px;
    align-items: center;
    min-height: 30px;
    padding: 0 4px;
    font-size: 13px;
    border-radius: 4px;
  }
  .colrow:hover {
    background: var(--raised);
  }
  .colrow.muted {
    color: var(--fg-muted);
  }
  .colrow i {
    flex: none;
    width: 10px;
    height: 3px;
    border-radius: 4px;
  }
  .colrow small {
    font: 11px var(--font-data);
    color: var(--fg-muted);
  }
  .colgo {
    padding: 0;
    font: inherit;
    color: var(--fg);
    text-align: left;
    cursor: pointer;
    background: none;
    border: 0;
  }
  .colgo:hover {
    color: var(--accent);
  }
  .cpfoot {
    display: flex;
    gap: 4px;
    align-items: center;
    padding: 8px 10px;
    border-top: 1px solid var(--grid);
  }
  .tpad {
    flex: none;
    border: 0 !important;
    padding: 0 !important;
  }
  .tbody {
    position: absolute;
    left: 0;
  }
  .trw {
    display: flex;
    height: 26px;
    /* a row's layout stays its own: refilling one doesn't lay out the others (S4.2-17) */
    contain: layout style;
    font: 12px var(--font-data);
    font-variant-numeric: tabular-nums;
    cursor: pointer;
  }
  .trw > span {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: flex-end;
    padding: 0 8px;
    overflow: hidden;
    white-space: nowrap;
    background: var(--plot-bg);
    border-right: 1px solid var(--grid);
    border-bottom: 1px solid var(--grid);
  }
  /* the spacers for the columns not drawn paint nothing: a row's right spacer is as wide as every column left (90,000 px
     for 773 channels), and painting it on every row cost WebKit a frame (S4.2-17) */
  .trw > span.tpad {
    padding: 0;
    background: none;
    border: 0;
  }
  .trw > span.l {
    justify-content: flex-start;
  }
  .trw > span.gapcell {
    color: var(--warn);
  }
  .trw:hover > span {
    background: var(--raised);
  }
  .trw.cab > span {
    background: color-mix(in srgb, var(--accent) 7%, var(--plot-bg));
  }
  .trw.inev > span {
    background: color-mix(in srgb, var(--ev) 10%, var(--plot-bg));
  }
  .trw.inev > span.evch {
    background: color-mix(in srgb, var(--ev) 24%, var(--plot-bg));
  }
  .trw > span.held {
    opacity: 0.45;
  }
  .trw.inev > span:first-child {
    box-shadow: inset 3px 0 0 var(--ev);
  }
  .evtag {
    margin-left: 6px;
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--ev);
    font: inherit;
    cursor: pointer;
  }
  .trw.ca > span:first-child {
    box-shadow: inset 3px 0 0 var(--cursor);
  }
  .trw.ca > span,
  .trw.cb > span {
    font-weight: 500;
    background: color-mix(in srgb, var(--cursor) 12%, var(--plot-bg));
  }
  .tgrip {
    display: flex;
    align-items: center;
    justify-content: center;
    height: 10px;
    cursor: row-resize;
    touch-action: none;
  }
  .tgrip::before {
    width: 36px;
    height: 3px;
    border-radius: 4px;
    background: var(--border);
    content: '';
  }
  .tgrip:hover::before,
  .tgrip:focus-visible::before {
    background: var(--accent);
  }
</style>
