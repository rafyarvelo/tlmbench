<!-- The summary under a table (owner, Dec 3): a line per statistic, a number per column, held at the table's bottom while
     its rows scroll. Off until turned on in the table's Summary menu, and kept with the pane. Min, max, mean and std of
     the file or the view come at once from the core's summaries (its `stats`). Percentiles, and everything over the rows
     a filter keeps, need every sample: `table_summary` reads a column at a time, the ones on screen, each blank until it
     is there. A click on a number offers Check this…. In a table too short for every line, the rows come first: the lines
     that fit show, and the wheel or ▲ ▼ steps through the rest. -->
<script module lang="ts">
  /** Tokens of the reads, apart from other windows' and from the table queries' (Table.svelte's start under 2^29). */
  let nextToken = 2 ** 30 + Math.floor(Math.random() * 2 ** 29);
</script>

<script lang="ts">
  import { listen } from '@tauri-apps/api/event';
  import { onDestroy, untrack } from 'svelte';

  import { readoutTime } from '../axes';
  import { invoke } from '../busy.svelte';
  import { chName } from '../display.svelte';
  import { live } from '../live.svelte';
  import { play } from '../play.svelte';
  import { fmtMeasure, note, stack, valueMap } from '../stack.svelte';
  import { type ColNumbers, lineAfter, shownStats, statOf, SUM_LINE, sumCheck, type SumStat } from '../tablesum';
  import { actions, ui } from '../ui.svelte';
  import Menu, { type MenuItem } from './Menu.svelte';

  type Col = { id: string; ch: number | null };
  let {
    i,
    drawn,
    padL,
    padR,
    leftOf,
    filters,
    query,
    rev,
    viewW,
    fit,
    height = $bindable(0),
  }: {
    i: number;
    /** The columns drawn, with their widths. */
    drawn: { col: Col; w: number }[];
    /** The widths of the columns not drawn, left and right of those. */
    padL: number;
    padR: number;
    leftOf: (id: string) => number;
    /** The filters that leave rows out, as `query` ran them: the summary is over its rows (null while it runs). */
    filters: { col: string; expr: string }[];
    query: number | null;
    /** Goes up when the file's values change under the same view. */
    rev: number;
    /** The width of the table in view, px (the progress line's). */
    viewW: number;
    /** How many lines there is room for. */
    fit: number;
    height?: number;
  } = $props();

  const pane = $derived(stack.panes[i]);
  const show = $derived(shownStats(pane?.sum));
  const filtered = $derived(filters.length > 0);
  /** The lines on screen: from `first`, as many as fit. */
  let from = $state(0);
  const first = $derived(lineAfter(from, 0, show.length, fit));
  const lines = $derived(show.slice(first, first + fit));
  const below = $derived(show.length - fit - first);
  const step = (by: number) => (from = lineAfter(first, by, show.length, fit));
  let turned = 0;
  /** The wheel over the summary steps through its lines; at the last one it scrolls the rows, as anywhere else. */
  function wheel(e: WheelEvent) {
    if (show.length <= fit || e.ctrlKey || e.metaKey || Math.abs(e.deltaX) > Math.abs(e.deltaY)) return;
    if (e.deltaY < 0 ? !first : !below) return void (turned = 0);
    e.preventDefault();
    turned += e.deltaMode ? e.deltaY * SUM_LINE : e.deltaY;
    const by = Math.trunc(turned / SUM_LINE);
    turned -= by * SUM_LINE;
    if (by) step(by);
  }
  const percents = $derived(show.flatMap((s) => (s.p != null ? [s.p] : [])));
  const over = $derived(filtered ? 'rows' : pane?.sum?.over === 'file' ? 'file' : 'view');
  const file = $derived(ui.view.file);
  const span = $derived(over === 'file' ? { t0: ui.view.first, t1: ui.view.end } : { t0: ui.view.t0, t1: ui.view.t1 });
  /** The file and its values: numbers of another file, or from before a scale or a derived channel changed, are never shown. */
  const src = $derived(`${file}|${rev}`);
  /** What the numbers are of (null: not known yet). */
  const key = $derived(file == null || (filtered && query == null) ? null : filtered ? `${src}|q${query}` : `${src}|${span.t0}|${span.t1}`);
  /** Whether a column holds names (a text column, or a channel with value names): its codes have no mean. */
  const named = (ch: number) => !!Object.keys(valueMap(ui.channels[ch]?.name ?? '', ch) ?? {}).length;
  const chs = $derived(drawn.flatMap(({ col }) => (col.ch != null && !named(col.ch) ? [col.ch] : [])));
  const chKey = $derived(chs.join());
  /** The view moves by itself: the last numbers stay until the next, and a full read never waits for it to rest. */
  const moving = $derived(!filtered && over === 'view' && ((live.on && live.following) || play.running));

  /** Calls `fn` once calls pause for `quiet` ms, and at least every `most` ms while they don't. */
  function settle(fn: () => void, quiet: number, most: number): { (): void; stop: () => void } {
    let timer: ReturnType<typeof setTimeout> | undefined;
    let since = 0;
    const go = () => {
      const now = performance.now();
      if (timer === undefined) since = now;
      clearTimeout(timer);
      timer = setTimeout(() => ((timer = undefined), fn()), Math.max(0, Math.min(quiet, most - (now - since))));
    };
    return Object.assign(go, { stop: () => clearTimeout(timer) });
  }

  // ---------- at once: the core's own summaries ----------

  /** The whole columns' numbers (no percentile), and what they are of. */
  let quick = $state.raw<{ src: string; rows: Record<number, ColNumbers> }>({ src: '', rows: {} });
  let seq = 0;
  let retry: ReturnType<typeof setTimeout> | undefined;
  async function readQuick(): Promise<void> {
    clearTimeout(retry);
    const [f, of] = [file, src];
    if (f == null || filtered || !chs.length) return;
    const n = ++seq;
    // no tab: a table lists every row, those Apply to charts leaves out of the charts too
    const got = await invoke<({ channel: number } & Omit<ColNumbers, 'p'>)[] | null>('stats', { file: f, channels: chs, span }).catch(() => []);
    if (n !== seq) return;
    if (got) quick = { src: of, rows: Object.fromEntries(got.map((s) => [s.channel, { ...s, p: {} }])) };
    // the file is still being read: its summaries come when it is
    else retry = setTimeout(() => void readQuick(), 500);
  }
  const quickSoon = settle(() => void readQuick(), 60, 250);
  $effect(() => {
    if (key == null || filtered || !chKey || !show.length) return;
    quickSoon();
  });

  // ---------- on demand: a full read of a column ----------

  /** Columns read, with what they were read for. `null`: this page doesn't hold every sample of it. */
  let full = $state.raw<Record<number, { key: string; src: string; n: ColNumbers | null }>>({});
  let running = $state<null | { token: number; key: string; done: number }>(null);
  const wants = $derived(filtered ? show.length > 0 : percents.length > 0);
  const ready = (ch: number): boolean => {
    const f = full[ch];
    return !!f && f.key === key && (!f.n || percents.every((p) => p in f.n!.p));
  };
  let gone = false;
  async function pump(): Promise<void> {
    if (gone) return;
    if (running) {
      // what it reads is no longer asked for: it goes on from there once it has stopped
      if (running.key !== key && !moving) void invoke('table_cancel', { token: running.token });
      return;
    }
    const [k, f, of] = [key, file, src];
    const ch = wants && k != null ? chs.find((c) => !ready(c)) : undefined;
    if (ch === undefined || k == null || f == null) return;
    const token = nextToken++;
    running = { token, key: k, done: 0 };
    // every percentile read at once: showing another one later costs a read, these together cost one
    const ps = percents;
    const got = await invoke<null | (Omit<ColNumbers, 'p'> & { percentiles: (number | null)[] })>('table_summary', { file: f, channel: ch, span, query: filtered ? query : null, percentiles: ps, token }).catch(() => null);
    running = null;
    if (gone) return;
    // stopped, or for a view that has gone (kept while the view moves by itself: the newest there is)
    if (key === k || (moving && got)) full = { ...full, [ch]: { key: k, src: of, n: got && { ...got, p: Object.fromEntries(ps.map((p, j) => [p, got.percentiles[j]])) } } };
    if (moving) fullSoon();
    else void pump();
  }
  const fullSoon = settle(() => void pump(), 250, 1000);
  $effect(() => {
    void [key, chKey, percents.join(), wants];
    untrack(() => {
      if (running && running.key !== key) void pump();
      fullSoon();
    });
  });
  let unlisten: undefined | (() => void);
  void listen<{ token: number; done: number }>('table-progress', (e) => {
    if (running && e.payload.token === running.token) running = { ...running, done: e.payload.done };
  }).then((u) => (gone ? u() : (unlisten = u)));
  onDestroy(() => {
    gone = true;
    unlisten?.();
    clearTimeout(retry);
    quickSoon.stop();
    fullSoon.stop();
    if (running) void invoke('table_cancel', { token: running.token });
    height = 0;
  });
  /** How far the reads for the columns on screen are, 0..1 (null: nothing to wait for). */
  const progress = $derived(!wants || moving || !chs.length || chs.every(ready) ? null : (chs.filter(ready).length + (running?.key === key ? running.done : 0)) / chs.length);

  // ---------- what it shows ----------

  /** A column's numbers for a statistic (undefined: not read yet; null: it can't be). */
  function numbers(ch: number, percent: boolean): ColNumbers | null | undefined {
    if (filtered || percent) {
      const f = full[ch];
      return f && (f.key === key || (moving && f.src === src)) ? f.n : undefined;
    }
    return quick.src === src ? quick.rows[ch] : undefined;
  }
  function text(ch: number, id: SumStat, percent: boolean): string {
    if (named(ch)) return '–';
    const n = numbers(ch, percent);
    if (n === undefined) return '';
    const v = n && statOf(n, id);
    return v === undefined ? '' : v == null ? '–' : fmtMeasure(file, ch, v);
  }
  const OVER = { file: 'Whole file', view: 'In view', rows: 'Rows kept' } as const;
  const COVERS = { file: 'the whole file', view: 'the rows in view', rows: 'the rows the filter keeps' } as const;
  const where = (n: ColNumbers | null | undefined, id: SumStat): string | null => (id === 'min' ? n?.minT : id === 'max' ? n?.maxT : null) ?? null;
  const at = (t: string) => readoutTime(BigInt(t), Math.max(1, Number(BigInt(ui.view.t1) - BigInt(ui.view.t0))));

  // ---------- a number's menu ----------

  /** The menu is of the number as it was when it opened: numbers read again meanwhile (a view that moves on, a live
   *  recording) left its items without what they were for, and the next one down took the click. */
  let menu = $state.raw<null | { anchor: HTMLElement; items: MenuItem[] }>(null);
  $effect(() => {
    void src;
    // another file's column can have this one's place, and another channel can once a derived one before it is removed
    menu = null;
  });
  function openMenu(anchor: HTMLElement, ch: number, id: SumStat, word: string, percent: boolean) {
    const n = numbers(ch, percent);
    const v = n && statOf(n, id);
    if (!n || v == null) return;
    const shown = text(ch, id, percent);
    const t = where(n, id);
    // the filters these numbers were read with, not the ones typed since
    const texts = filters.map(({ col, expr }) => ({ channel: col === 't' ? null : (ui.channels[Number(col.slice(1))]?.name ?? null), text: expr }));
    const k = sumCheck(id, ui.channels[ch]?.name ?? '', n, shown, texts);
    menu = {
      anchor,
      items: [
        { heading: `${chName(ch)} · ${word} ${shown}` },
        ...(k && !ui.viewer && !ui.browserOnly
          ? [{ label: 'Check this…', note: `${k.expect}${k.when ? ` when ${k.when}` : ', over the whole file'}`, run: () => checkThis(ch, k), data: { sm: 'check' } }]
          : []),
        ...(t ? [{ label: 'Put cursor A there', note: at(t), run: () => actions.cursorAAt(t), data: { sm: 'cursor' } }] : []),
        { label: 'Copy the number', run: () => void copy(v), data: { sm: 'copy' } },
      ],
    };
  }
  function checkThis(ch: number, k: NonNullable<ReturnType<typeof sumCheck>>) {
    actions.checkRow(ch, { name: k.name, expect: k.expect, when: k.when });
    if (k.lost) note('Part of the filter (its time, or blank) has no check form: the check covers those rows too.');
  }
  async function copy(v: number) {
    try {
      await navigator.clipboard.writeText(String(v));
      note(`Copied ${v}.`);
    } catch {
      note('The clipboard was not available.');
    }
  }
</script>

{#if lines.length}
  <div class="tsum" onwheel={wheel} data-sum={over} role="rowgroup" aria-label="Summary of {COVERS[over]}" bind:offsetHeight={height}>
    {#if progress != null}<i class="tsprog" data-sumprog={Math.round(progress * 100)} style="width: {Math.round(progress * viewW)}px"></i>{/if}
    {#each lines as s, r (r)}
      <div class="tsr" role="row" data-sumrow={s.id}>
        {#each drawn as { col, w }, c (col.id)}
          {#if c === 2 && padL > 0}<span class="tpad" style="width: {padL}px" aria-hidden="true"></span>{/if}
          {#if col.id === 'n'}
            <span class="tsl pin" role="rowheader" style="width: {w}px; left: {leftOf(col.id)}px" data-tip="The {s.word} of each column over {COVERS[over]}">{s.label}</span>
          {:else if col.id === 't'}
            <span class="tsl pin" role="gridcell" style="width: {w}px; left: {leftOf(col.id)}px"
              >{#if r === 0}<span class="tsover" data-sumover role="status">{progress != null ? `Reading… ${Math.round(progress * 100)}%` : OVER[over]}</span>{#if show.length > fit}<span class="tsstep"
                    ><button data-sumstep="-1" disabled={!first} aria-label="Statistics above" data-tip={first ? `${first} more above` : 'The first statistic'} onclick={() => step(-1)}>▲</button><button data-sumstep="1" disabled={!below} aria-label="Statistics below" data-tip={below ? `${below} more below. A taller table shows them all.` : 'The last statistic'} onclick={() => step(1)}>▼</button></span
                  >{/if}{/if}</span
            >
          {:else if col.ch == null}
            <span role="gridcell" style="width: {w}px"></span>
          {:else}
            {@const ch = col.ch}
            {@const percent = s.p != null}
            {@const v = text(ch, s.id, percent)}
            {@const t = where(numbers(ch, percent), s.id)}
            <span role="gridcell" style="width: {w}px" data-sumcell="{s.id}:{ch}" data-tip={named(ch) ? 'This column holds names, not numbers' : v === '–' ? (numbers(ch, percent) ? 'No values here' : "Not every sample of this channel is here") : undefined}
              >{#if v && v !== '–'}<button class="tsv" aria-haspopup="menu" data-tip="{s.label}{t ? ` at ${at(t)}` : ''} · click to check it or copy it" onclick={(e) => openMenu(e.currentTarget as HTMLElement, ch, s.id, s.word, percent)}>{v}</button>{:else}{v}{/if}</span
            >
          {/if}
        {/each}
        {#if padR > 0}<span class="tpad" style="width: {padR}px" aria-hidden="true"></span>{/if}
      </div>
    {/each}
  </div>
{/if}

{#if menu}
  <!-- closing clears `menu` while the Menu still reads its anchor -->
  <Menu class="summenu" anchor={menu?.anchor ?? null} onclose={() => (menu = null)} items={menu?.items ?? []} label="Summary number" />
{/if}

<style>
  /* held at the bottom of the scrolling table: after the rows, and over them while there are more below */
  .tsum {
    position: sticky;
    bottom: 0;
    z-index: 3;
    flex: none;
    margin-top: auto;
    background: var(--surface);
    border-top: 1px solid var(--border);
  }
  .tsprog {
    position: sticky;
    left: 0;
    z-index: 4;
    display: block;
    height: 2px;
    margin-bottom: -2px;
    background: var(--accent);
  }
  .tsr {
    display: flex;
    height: 22px;
    font: 12px var(--font-data);
    font-variant-numeric: tabular-nums;
  }
  .tsr > span {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: flex-end;
    padding: 0 8px;
    overflow: hidden;
    white-space: nowrap;
    background: var(--surface);
    border-right: 1px solid var(--grid);
  }
  .tsr > .tsl {
    justify-content: flex-start;
    font: 500 11.5px var(--font-ui);
    color: var(--fg-muted);
  }
  .tsr > .pin {
    position: sticky;
    z-index: 2;
  }
  .tsr > .tpad {
    padding: 0;
    background: none;
    border: 0;
  }
  .tsstep {
    display: flex;
    flex: none;
    margin-left: auto;
  }
  .tsstep button {
    padding: 0 4px;
    font: 11px var(--font-ui);
    color: var(--fg-muted);
    cursor: pointer;
    background: none;
    border: 0;
    border-radius: 4px;
  }
  .tsstep button:hover:not(:disabled) {
    color: var(--fg);
    background: var(--raised);
  }
  .tsstep button:disabled {
    opacity: 0.45;
    cursor: default;
  }
  .tsover {
    overflow: hidden;
    font-weight: 400;
    text-overflow: ellipsis;
  }
  .tsv {
    padding: 0;
    overflow: hidden;
    font: inherit;
    color: inherit;
    text-overflow: ellipsis;
    cursor: pointer;
    background: none;
    border: 0;
  }
  .tsv:hover,
  .tsv:focus-visible {
    color: var(--accent);
    text-decoration: underline dotted;
  }
</style>
