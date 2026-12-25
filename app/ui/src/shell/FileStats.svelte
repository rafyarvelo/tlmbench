<!-- The File stats tab (owner, Dec 12): every file's statistics side by side, a row per file and the numbers of the
     channels picked across. Files are read as soon as the tab shows, three at a time; a header sorts, the numbers that
     stand out from the other files' are marked, a file's name opens it and a min or max opens it there. The reading
     and the table's numbers are in filestats.svelte.ts. -->
<script lang="ts">
  import { untrack } from 'svelte';
  import { channelsIn, colKey, colWords, columnsOf, fileStats, markOdd, otherUnit, pickStats, readFileStats, rowsOf, sorted, startText, statText, STAT_WORDS, statsCsv, statsFiles, statsKey, type Column, type Nums, type Row } from '../filestats.svelte';
  import { duration } from '../axes';
  import { adjustList } from '../display.svelte';
  import { ICON } from '../icons';
  import type { StatKey } from '../settings.svelte';
  import { tabs } from '../tabs.svelte';
  import { actions, ui } from '../ui.svelte';
  import Menu, { type MenuItem } from './Menu.svelte';

  const spec = $derived(tabs.list.find((t) => t.key === tabs.active)?.stats);
  const files = $derived(spec ? statsFiles(spec, actions.openFilePaths()) : []);
  const now = () => (spec ? statsFiles(spec, actions.openFilePaths()) : []);
  const rows = $derived.by(() => (void fileStats.version, rowsOf(files, spec?.from === 'folder' ? spec.path : ui.folder?.path)));
  const channels = $derived(spec?.channels ?? []);
  const stats = $derived(spec?.stats ?? []);
  const columns = $derived(columnsOf(rows, channels));
  const shown = $derived(spec ? sorted(rows, spec.sort) : rows);
  const waiting = $derived(rows.filter((r) => r.waiting).length);
  const broken = $derived(rows.filter((r) => r.error).length);
  const oddRows = $derived(Object.keys(fileStats.odd).length);
  const dated = $derived(rows.some((r) => startText(r.rec?.first)));
  /** The widest a row is, for the one that says why a file couldn't be read. */
  const span = $derived(2 + (dated ? 1 : 0) + columns.length * stats.length);

  /** Reads what the table lacks, once the core knows the labels and limits that derived channels' expressions name. */
  const readLacking = async (all = false) => {
    const s = spec;
    if (!s) return;
    const stops = fileStats.stops;
    await actions.syncExprEnv();
    // another tab was clicked meanwhile, or this one lists other files: that has its own read. Or Stop was pressed
    if (spec !== s || fileStats.stops !== stops) return;
    await readFileStats(now, s, all);
    actions.saveSession();
  };
  // the tab came to the front, lists other files or shows another channel, or what was read may no longer be so (import
  // settings, recipes, limits, a channel's scale): read what it lacks. Also when its folder is listed after it came up, as
  // at a start on a slow drive
  const adjusted = $derived(JSON.stringify(adjustList()));
  const listed = $derived(files.length > 0);
  $effect(() => {
    void [spec && statsKey(spec), spec?.channels?.join('\n'), fileStats.stale, adjusted, listed];
    untrack(() => void readLacking());
  });
  $effect(() => {
    if (!fileStats.busy) void markOdd(rows, columns, stats);
  });

  const read = () => void readLacking(waiting === 0);
  // the marks come from the core a moment after the rows: a save in between left them out
  const saveCsv = async () => {
    await markOdd(rows, columns, stats);
    actions.saveFileStats(statsCsv(shown, columns, stats));
  };
  const sortBy = (by: string) => {
    if (!spec) return;
    // the first click on a number puts the largest first, as the odd files first; a name or a date goes up
    const down = by !== 'file' && by !== 'start';
    spec.sort = { by, desc: spec.sort.by === by ? !spec.sort.desc : down };
    actions.saveSession();
  };
  const arrow = (by: string) => (spec?.sort.by === by ? (spec.sort.desc ? ' ↓' : ' ↑') : '');
  const ariaSort = (by: string) => (spec?.sort.by === by ? (spec.sort.desc ? 'descending' : 'ascending') : undefined);

  // ---- the menus: files, channels, numbers ----
  let menu = $state<null | { what: 'files' | 'channels' | 'stats'; at: HTMLElement }>(null);
  const toggle = (what: 'files' | 'channels' | 'stats') => (e: MouseEvent) => (menu = menu?.what === what ? null : { what, at: e.currentTarget as HTMLElement });
  const base = (p: string) => p.split(/[\\/]/).pop() ?? p;
  const filesLabel = $derived(spec?.from === 'folder' ? base(spec.path ?? '') : spec?.from === 'tabs' ? 'Open files' : `${files.length} picked`);
  const fileItems = (): MenuItem[] => [
    ...(ui.folder ? [{ label: `Every file in ${ui.folder.name}`, radio: true, checked: spec?.from === 'folder' && spec.path === ui.folder.path, data: { sfrom: 'folder' }, run: () => actions.openFileStats('folder', undefined, true) }] : []),
    ...(ui.folder && spec?.from === 'folder' && spec.path !== ui.folder.path ? [{ label: `Every file in ${base(spec.path ?? '')}`, radio: true, checked: true, data: { sfrom: 'here' }, run: () => {} }] : []),
    { label: 'The files open in tabs', radio: true, checked: spec?.from === 'tabs', disabled: !actions.openFilePaths().length && spec?.from !== 'tabs', data: { sfrom: 'tabs' }, run: () => actions.openFileStats('tabs', undefined, true) },
    ...(spec?.from === 'files' ? [{ label: `The ${files.length} files picked`, radio: true, checked: true, data: { sfrom: 'files' }, run: () => {} }] : []),
  ];
  const statItems = (): MenuItem[] => STAT_WORDS.map(([k, word]) => ({
    label: word,
    checked: stats.includes(k),
    keep: true,
    data: { sstat: k },
    disabled: stats.length === 1 && stats[0] === k,
    tip: stats.length === 1 && stats[0] === k ? 'The table shows at least one number' : undefined,
    run: () => {
      if (!spec) return;
      pickStats(spec, stats.includes(k) ? stats.filter((x) => x !== k) : [...stats, k]);
      actions.saveSession();
    },
  }));
  let q = $state('');
  const all = $derived(menu?.what === 'channels' ? channelsIn(rows) : []);
  const readFiles = $derived(rows.filter((r) => r.rec).length);
  const LIST = 200;
  /** The channels the picker lists: the ones shown first, then what the text finds. */
  const found = $derived.by(() => {
    const low = q.trim().toLowerCase();
    const hit = all.filter((c) => !low || c.name.toLowerCase().includes(low) || c.unit.toLowerCase().includes(low));
    return [...hit.filter((c) => pickedAtOpen.includes(c.name)), ...hit.filter((c) => !pickedAtOpen.includes(c.name))];
  });
  /** What was shown as the picker opened: ticking a channel doesn't move it. */
  let pickedAtOpen = $state<string[]>([]);
  function openChannels(e: MouseEvent) {
    q = '';
    pickedAtOpen = [...channels];
    toggle('channels')(e);
  }
  function setChannels(next: string[]) {
    if (!spec) return;
    spec.channels = next;
    actions.saveSession();
  }
  const tick = (name: string) => setChannels(channels.includes(name) ? channels.filter((c) => c !== name) : [...channels, name]);

  // ---- the rows: only the ones near the view are drawn, all of one height, so hundreds of files scroll as a few do ----
  const ROW = 27;
  let top = $state(0);
  let height = $state(0);
  const from = $derived(Math.max(0, Math.min(Math.floor(top / ROW) - 10, shown.length - 1)));
  const until = $derived(Math.min(shown.length, from + Math.ceil((height || 900) / ROW) + 20));

  const oddOf = (r: Row, key: string): number => fileStats.odd[r.key]?.[key] ?? 0;
  const oddTip = (s: number, c?: Column) => `Far ${s > 0 ? 'above' : 'below'} the other files${c?.unit ? ` in ${c.unit}` : ''}`;
  /** The row's marked numbers in words, the farthest off first. */
  const oddWords = (r: Row) => Object.entries(fileStats.odd[r.key] ?? {}).sort((a, b) => Math.abs(b[1]) - Math.abs(a[1])).map(([k]) => colWords(k));
  const cellTip = (r: Row, c: Column, n: Nums, k: StatKey) => {
    const other = otherUnit(n, c);
    const out = [];
    if (other) out.push(`In ${other} here, ${c.unit} in most files: not compared`);
    const s = oddOf(r, colKey(c.channel, k));
    if (s) out.push(oddTip(s, c));
    if (k === 'min' || k === 'max') out.push(`Click to open ${r.name} there`);
    return out.join('. ') || undefined;
  };
</script>

<section class="fstats" id="statsTab" aria-label="File stats of {filesLabel}">
  <header class="rhead"><b>File stats</b><span class="muted">{filesLabel}</span></header>
  {#if spec}
    <div class="frow">
      <span class="lvf"><span>Files</span><button class="sel pick" data-spick="files" aria-haspopup="menu" aria-expanded={menu?.what === 'files'} data-tip="Which files the table has a row for" onclick={toggle('files')}><span class="nm">{filesLabel}</span> ▾</button></span>
      <span class="lvf"><span>Channels</span><button class="sel pick" data-spick="channels" aria-haspopup="menu" aria-expanded={menu?.what === 'channels'} disabled={!readFiles} data-tip="The channels across" onclick={openChannels}><span class="nm">{channels.length > 3 ? `${channels.length} channels` : channels.join(', ') || 'None'}</span> ▾</button></span>
      <span class="lvf"><span>Numbers</span><button class="sel pick" data-spick="stats" aria-haspopup="menu" aria-expanded={menu?.what === 'stats'} data-tip="The numbers of each channel, over the whole file" onclick={toggle('stats')}><span class="nm">{STAT_WORDS.filter(([k]) => stats.includes(k)).map(([, w]) => w).join(', ')}</span> ▾</button></span>
      <button class="tbtn" class:primary={waiting > 0} data-sread disabled={fileStats.busy || !files.length} data-tip={waiting ? undefined : 'Read every file again'} onclick={read}>{fileStats.busy ? `Reading ${fileStats.done} of ${fileStats.total || files.length}…` : waiting && waiting < rows.length ? `Read the other ${waiting}` : waiting ? 'Read' : 'Read again'}</button>
      {#if fileStats.busy}<button class="tbtn" data-sstop data-tip="Read no more files; keep the ones read" onclick={actions.stopFileStats}>Stop</button>{/if}
      <span class="muted said" role="status" data-ssaid>{rows.length} {rows.length === 1 ? 'row' : 'rows'}{#if broken}, {broken} couldn't be read{/if}{#if !fileStats.busy && oddRows}, <button class="linkbtn" data-soddfirst data-tip="Put them first" onclick={() => (spec.sort = { by: 'odd', desc: true })}>{oddRows} {oddRows === 1 ? 'stands' : 'stand'} out</button>{/if}</span>
      <span class="spacer"></span>
      <button class="tbtn" data-scsv disabled={!readFiles || fileStats.busy} onclick={saveCsv}>Save as CSV…</button>
    </div>
    {#if !files.length}
      <p class="hint">{spec.from === 'tabs' ? 'No file is open in a tab. Open some, or list the folder’s files instead.' : spec.from === 'folder' && !ui.folder ? 'Open the folder in Explorer to list its files.' : 'No recordings here.'}</p>
    {:else}
      <div class="fscroll" bind:clientHeight={height} onscroll={(e) => (top = (e.currentTarget as HTMLElement).scrollTop)}>
        <table>
          <thead>
            <tr class="over"><th></th>{#if dated}<th></th>{/if}<th></th>{#each columns as c (c.channel)}<th class="chan first" colspan={stats.length} data-sch={c.channel}><span class="cn">{c.channel}</span>{#if c.shown}<span class="unit">{c.shown}</span>{/if}<button class="ibtn chx" aria-label="Leave out {c.channel}" data-tip="Leave out {c.channel}" onclick={() => tick(c.channel)}>{@html ICON.close}</button></th>{/each}<th class="first"></th></tr>
            <tr>
              <th aria-sort={ariaSort('file')}><button class="sorth" data-ssort="file" onclick={() => sortBy('file')}>File{arrow('file')}</button></th>
              {#if dated}<th aria-sort={ariaSort('start')}><button class="sorth" data-ssort="start" data-tip="The first sample's date and time (UTC)" onclick={() => sortBy('start')}>Start{arrow('start')}</button></th>{/if}
              <th class="r" aria-sort={ariaSort('length')}><button class="sorth" data-ssort="length" onclick={() => sortBy('length')}>Length{arrow('length')}</button></th>
              {#each columns as c (c.channel)}{#each STAT_WORDS.filter(([k]) => stats.includes(k)) as [k, word], i (k)}<th class="r" class:first={i === 0} aria-sort={ariaSort(colKey(c.channel, k))}><button class="sorth" data-ssort={colKey(c.channel, k)} aria-label="{c.channel} {word}" onclick={() => sortBy(colKey(c.channel, k))}>{word}{arrow(colKey(c.channel, k))}</button></th>{/each}{/each}
              <th class="first" aria-sort={ariaSort('odd')}><button class="sorth" data-ssort="odd" data-tip="Numbers over six times the usual distance from the middle file's; it takes five files to tell" onclick={() => sortBy('odd')}>Stands out{arrow('odd')}</button></th>
            </tr>
          </thead>
          <tbody>
            {#if from > 0}<tr class="gap" aria-hidden="true" style="height: {from * ROW}px"></tr>{/if}
            {#each shown.slice(from, until) as r (r.key)}
              <!-- a double-click on a row opens the file, as in the Report -->
              <tr data-srow={r.key} ondblclick={(e) => !(e.target as HTMLElement).closest('button') && actions.openFileOf(r.path, r.rec?.part)}>
                <td class="fnm"><button class="cgo name" data-sopen data-tip="Open {r.path}" onclick={() => actions.openFileOf(r.path, r.rec?.part)}>{r.name}</button>{#if r.dir}<span class="muted dir">{r.dir}</span>{/if}</td>
                {#if r.rec}
                  {#if dated}<td class="num">{startText(r.rec.first) || '–'}</td>{/if}
                  <td class="num r" class:odd={oddOf(r, 'length')} data-scol="length" data-tip={oddOf(r, 'length') ? oddTip(oddOf(r, 'length')) : r.rec.duration == null ? 'This file has no time' : undefined}>{r.rec.duration == null ? '–' : duration(r.rec.duration)}{#if oddOf(r, 'length')}<span class="mark" aria-hidden="true">{oddOf(r, 'length') > 0 ? '▲' : '▼'}</span>{/if}</td>
                  {#each columns as c (c.channel)}
                    {@const n = r.rec.nums[c.channel]}
                    {#each STAT_WORDS.filter(([k]) => stats.includes(k)) as [k], i (k)}
                      {@const key = colKey(c.channel, k)}
                      {@const s = oddOf(r, key)}
                      <td class="num r" class:first={i === 0} class:odd={s} data-scol={key} data-tip={n ? cellTip(r, c, n, k) : r.rec.channels.some((x) => x.name === c.channel) ? undefined : `No ${c.channel} in this file`}>{#if !n}<span class="muted">{r.rec.channels.some((x) => x.name === c.channel) ? '…' : '–'}</span>{:else}{@const at = k === 'min' ? n.minT : k === 'max' ? n.maxT : null}{#if at}<button class="cgo" data-sat={k} onclick={() => actions.openFileAt(r.path, r.rec?.part, c.channel, at)}>{statText(n, k, c)}</button>{:else}{statText(n, k, c)}{/if}{#if otherUnit(n, c)}<span class="unit">{otherUnit(n, c)}</span>{/if}{#if s}<span class="mark" aria-hidden="true">{s > 0 ? '▲' : '▼'}</span>{/if}{/if}</td>
                    {/each}
                  {/each}
                  {@const w = oddWords(r)}
                  <td class="first oddw" data-sodd={w.length || undefined} data-tip={w.length > 1 ? w.join(', ') : undefined}>{#if w.length}{w[0]}{#if w.length > 1}<span class="muted more">+{w.length - 1}</span>{/if}{/if}</td>
                {:else}
                  <td class="muted" colspan={span} data-swhy={r.error ? 'error' : 'waiting'} data-tip={r.error}>{r.error ? `Couldn't be read: ${r.error}` : fileStats.busy ? '…' : 'not read'}</td>
                {/if}
              </tr>
            {/each}
            {#if until < shown.length}<tr class="gap" aria-hidden="true" style="height: {(shown.length - until) * ROW}px"></tr>{/if}
          </tbody>
        </table>
      </div>
    {/if}
  {/if}
</section>
{#if menu?.what === 'files'}
  <Menu class="statsmenu" label="Files" anchor={menu?.at} onclose={() => (menu = null)} items={fileItems()} />
{:else if menu?.what === 'stats'}
  <Menu class="statsmenu" label="Numbers" anchor={menu?.at} onclose={() => (menu = null)} items={statItems()} />
{:else if menu}
  <Menu class="statsmenu" label="Channels" anchor={menu?.at} onclose={() => (menu = null)}>
    <div class="find">
      <!-- svelte-ignore a11y_autofocus -->
      <input class="sel" type="search" placeholder="Find a channel" aria-label="Find a channel" autocomplete="off" spellcheck="false" autofocus data-sfind bind:value={q} />
      <button class="tbtn" data-snone disabled={!channels.length} onclick={() => setChannels([])}>Clear</button>
    </div>
    <div class="list">
      {#each found.slice(0, LIST) as c (c.name)}
        <button class="mi" role="menuitemcheckbox" aria-checked={channels.includes(c.name)} data-spickch={c.name} onclick={() => tick(c.name)}><span class="nm">{c.derived ? 'ƒ ' : ''}{c.name}</span><span class="meta">{c.unit}{c.files < readFiles ? `${c.unit ? ' · ' : ''}in ${c.files} of ${readFiles}` : ''}</span>{#if channels.includes(c.name)}<span class="ck">{@html ICON.check}</span>{/if}</button>
      {:else}
        <p class="mnote">{q.trim() ? 'No channel has that in its name.' : 'No channels to show.'}</p>
      {/each}
      {#if found.length > LIST}<p class="mnote">{found.length - LIST} more: type part of a name to find one.</p>{/if}
    </div>
  </Menu>
{/if}

<style>
  .fstats {
    position: absolute;
    inset: 0;
    z-index: 5;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px 16px;
    background: var(--bg);
    overflow: hidden;
  }
  .rhead {
    display: flex;
    align-items: baseline;
    gap: 8px;
    font-size: 15px;
  }
  .rhead .muted {
    font-size: 12px;
  }
  .frow {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-end;
    gap: 10px;
  }
  .lvf {
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 12px;
  }
  /* a button, looking as the app's selects do (their own rule is for a select and an input) */
  .pick {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-height: 30px;
    max-width: 260px;
    padding: 0 8px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--raised);
    color: var(--fg);
    cursor: pointer;
  }
  .pick:disabled {
    opacity: 0.6;
    cursor: default;
  }
  .pick .nm {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .said {
    padding-bottom: 7px;
    font-size: 12px;
  }
  .said .linkbtn {
    padding: 0;
    color: var(--accent);
    font-size: 12px;
  }
  .hint {
    color: var(--fg-muted);
    font-size: 12px;
  }
  .fscroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  table {
    border-collapse: separate;
    border-spacing: 0;
    font-size: 12px;
  }
  th,
  td {
    padding: 0 10px;
    border-bottom: 1px solid var(--border);
    text-align: left;
    white-space: nowrap;
  }
  tbody tr:not(.gap) {
    height: 27px;
  }
  tbody tr:not(.gap):hover td {
    background: var(--hover, color-mix(in srgb, var(--fg) 5%, var(--bg)));
  }
  th {
    height: 26px;
    background: var(--bg);
    color: var(--fg-muted);
    font-weight: 500;
  }
  .over th {
    border-bottom: 0;
  }
  .r {
    text-align: right;
  }
  .first {
    border-left: 1px solid var(--border);
  }
  /* the header stays while the rows scroll, and the file names while the numbers scroll sideways */
  thead {
    position: sticky;
    top: 0;
    z-index: 2;
  }
  tr > :first-child {
    position: sticky;
    left: 0;
    z-index: 1;
    background: var(--bg);
  }
  thead tr > :first-child {
    z-index: 3;
  }
  .chan .cn {
    color: var(--fg);
    font-weight: 600;
  }
  .unit {
    margin-left: 6px;
    color: var(--fg-muted);
    font: 11px var(--font-data);
  }
  .chx {
    margin-left: 4px;
    opacity: 0;
  }
  .chan:hover .chx,
  .chx:focus-visible {
    opacity: 1;
  }
  .sorth,
  .cgo {
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .sorth:hover {
    color: var(--fg);
  }
  .cgo:hover {
    color: var(--accent);
    text-decoration: underline dotted;
  }
  .fnm .dir {
    margin-left: 8px;
    font-size: 11px;
  }
  .num {
    font-family: var(--font-data);
  }
  td.odd {
    color: var(--warn);
    font-weight: 600;
  }
  .mark {
    margin-left: 4px;
    font-size: 11px;
  }
  .oddw {
    color: var(--warn);
  }
  .oddw .more {
    margin-left: 6px;
  }
  .find {
    display: flex;
    gap: 6px;
    padding: 4px 6px 6px;
  }
  .find input {
    flex: 1;
    min-width: 180px;
  }
  .list {
    max-height: 320px;
    overflow: auto;
  }
  .ck {
    display: inline-flex;
    flex: none;
    width: 13px;
    margin-left: 8px;
    color: var(--accent);
  }
  .mnote {
    margin: 4px 10px;
    color: var(--fg-muted);
    font-size: 11.5px;
  }
</style>
