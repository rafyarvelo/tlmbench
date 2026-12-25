<!-- The Report tab (S5.3-15, owner Nov 17): check sets run on every recording in Explorer's folder, a tab of its own in
     the strip, kept with the sets and reopened as it was; Run runs them again. Several sets show at once (owner, Nov 28,
     as `tlmbench check --set a --set b`), picked in the Sets menu. The grid is files × each set's groups: a click on a
     cell opens that file at its first violation in that group. The report shows each check's pass rate across the
     files, sorts and filters by group, and draws a trend in date order: a summary check's value (else its worst), each
     point a file (click to open it). Results are CSV, or a report with charts (PDF or HTML), on request. The core opens each file on its own; nothing is shown
     of it. -->
<script lang="ts">
  import { checks, folderRun, ICONCH, WORD, worse, type CheckSet, type Verdict } from '../checks.svelte';
  import { actions, ui } from '../ui.svelte';
  import Menu, { type MenuItem } from './Menu.svelte';
  import ReportMenu from './ReportMenu.svelte';

  const sets = $derived(folderRun.sets.map((n) => checks.sets.find((s) => s.name === n)).filter((s): s is CheckSet => !!s));
  const many = $derived(sets.length > 1);
  const files = $derived(folderRun.files);
  const name = (p: string) => p.split(/[\\/]/).pop() ?? p;
  const groupsOf = (set: CheckSet) => [...new Set(set.check.map((k) => k.group))];
  const cell = (path: string, set: string, g: string): { v: Verdict; text: string } => {
    const r = folderRun.rows[path];
    if (!r) return { v: 'na', text: folderRun.busy ? '…' : folderRun.stopped ? 'not run' : '' };
    if (!r.res) return { v: 'err', text: 'error' };
    const res = r.res[set];
    if (!res) return { v: 'na', text: r.not?.includes(set) ? 'not for this file' : 'not run' };
    const roll = res.rollup.groups.find((x) => x.name === g);
    if (!roll) return { v: 'na', text: '' };
    return { v: roll.verdict, text: roll.verdict === 'cant' || roll.verdict === 'err' ? "can't run" : WORD[roll.verdict] };
  };
  /** A file's result: the worst of its sets'. */
  const total = (path: string) => {
    const r = folderRun.rows[path];
    if (!r) return { v: 'na' as Verdict, text: folderRun.stopped && !folderRun.busy ? 'not run' : '' };
    if (!r.res) return { v: 'err' as Verdict, text: 'error' };
    const vs = sets.map((s) => r.res![s.name]?.rollup.verdict).filter((v): v is Verdict => !!v);
    if (!vs.length) return { v: 'na' as Verdict, text: sets.every((s) => r.not?.includes(s.name)) ? 'not for this file' : 'not run' };
    const v = vs.reduce(worse);
    return { v, text: WORD[v] };
  };

  // the Sets menu: tick the sets to show; at least one stays
  let pick = $state<HTMLElement | null>(null);
  let saving = $state<HTMLElement | null>(null);
  const setItems = (): MenuItem[] => [
    { heading: 'Show the results of' },
    ...checks.sets.map((s) => ({
      label: s.name,
      checked: folderRun.sets.includes(s.name),
      keep: true,
      data: { fset: s.name },
      disabled: folderRun.sets.length === 1 && folderRun.sets[0] === s.name,
      tip: folderRun.sets.length === 1 && folderRun.sets[0] === s.name ? 'A report shows at least one set' : undefined,
      run: () => actions.reportSets(folderRun.sets.includes(s.name) ? folderRun.sets.filter((x) => x !== s.name) : checks.sets.map((x) => x.name).filter((n) => n === s.name || folderRun.sets.includes(n))),
    })),
  ];
  const label = $derived(folderRun.sets.join(', '));

  type Pt = { path: string; v: Verdict; y: number | null };
  let sort = $state<{ by: 'check' | 'group' | 'rate'; desc: boolean }>({ by: 'group', desc: false });
  /** Each check: how many files passed of those it ran on, and the files in date order with their result and value. */
  const report = $derived.by(() => {
    if (!sets.length) return [];
    const order = files.filter((p) => folderRun.rows[p]?.res).sort((a, b) => (BigInt(folderRun.rows[a].first ?? '0') < BigInt(folderRun.rows[b].first ?? '0') ? -1 : 1));
    const rows = sets
      .flatMap((set) =>
        set.check.map((k, n) => {
          const pts: Pt[] = order.map((p) => {
            const o = folderRun.rows[p].res![set.name]?.outcomes[n];
            const y = o?.value ?? o?.worst;
            return { path: p, v: o?.verdict ?? 'na', y: typeof y === 'number' && Number.isFinite(y) ? y : null };
          });
          const ran = pts.filter((x) => !['cant', 'err', 'na', 'off'].includes(x.v));
          return { set: set.name, k, n, pts, ran: ran.length, pass: ran.filter((x) => x.v === 'pass' || x.v === 'mark').length };
        }),
      )
      .filter((x) => !folderRun.group || `${x.set}\n${x.k.group}` === folderRun.group);
    type Row = (typeof rows)[number];
    const rate = (r: Row) => (r.ran ? r.pass / r.ran : -1);
    const setAt = (r: Row) => folderRun.sets.indexOf(r.set);
    const cmp = sort.by === 'check' ? (a: Row, b: Row) => a.k.name.localeCompare(b.k.name) : sort.by === 'rate' ? (a: Row, b: Row) => rate(a) - rate(b) : (a: Row, b: Row) => setAt(a) - setAt(b) || a.k.group.localeCompare(b.k.group) || a.n - b.n;
    return rows.sort((a, b) => (sort.desc ? -cmp(a, b) : cmp(a, b)));
  });
  const sortBy = (by: 'check' | 'group' | 'rate') => (sort = { by, desc: sort.by === by ? !sort.desc : false });
  const arrow = (by: string) => (sort.by === by ? (sort.desc ? ' ↓' : ' ↑') : '');
  const dates = $derived.by(() => {
    const t = files.map((p) => folderRun.rows[p]?.first).filter(Boolean).map((x) => new Date(Number(BigInt(x!) / 1000000n)));
    if (!t.length) return '';
    const f = (d: Date) => (d.getFullYear() > 2000 ? d.toISOString().slice(0, 10) : '');
    const [a, b] = [new Date(Math.min(...t.map(Number))), new Date(Math.max(...t.map(Number)))];
    return f(a) && f(b) ? `${f(a)} → ${f(b)}` : '';
  });
  // the trend: 120 × 24, a point per file in date order; up is the value when the check gives one
  const W = 120;
  const H = 24;
  const x = (i: number, n: number) => (n < 2 ? W / 2 : 5 + (i * (W - 10)) / (n - 1));
  function ys(pts: Pt[]): (number | null)[] {
    const v = pts.map((p) => p.y).filter((y): y is number => y != null);
    if (v.length < 2) return pts.map(() => null);
    const [lo, hi] = [Math.min(...v), Math.max(...v)];
    return pts.map((p) => (p.y == null ? null : hi === lo ? H / 2 : H - 4 - ((p.y - lo) / (hi - lo)) * (H - 8)));
  }
  const line = (pts: Pt[], y: (number | null)[]) => pts.map((_, i) => (y[i] == null ? '' : `${x(i, pts.length).toFixed(1)},${y[i]!.toFixed(1)}`)).filter(Boolean).join(' ');
  const dot = (v: Verdict) => (v === 'fail' ? 'var(--danger)' : v === 'warn' ? 'var(--warn)' : v === 'pass' || v === 'mark' ? 'var(--ok, #3fcf8e)' : 'var(--fg-muted)');
  const fmt = (v: number) => (Math.abs(v) >= 100 ? v.toFixed(0) : Math.abs(v) >= 1 ? v.toFixed(2) : v.toPrecision(2));
  // the run's local date and time, written as the trend's dates are (2026-10-12), not in the locale's own form beside them
  const stamp = (d: Date) => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')} ${String(d.getHours()).padStart(2, '0')}:${String(d.getMinutes()).padStart(2, '0')}`;
  const when = $derived(folderRun.at ? stamp(new Date(folderRun.at)) : '');
</script>

<section class="report" id="reportTab" aria-label="Report of {label}">
  <header class="rhead">
    <b>Report</b>
    <span class="muted">{ui.folder ? name(ui.folder.path) : ''}</span>
    <span class="spacer"></span>
  </header>
  {#if !ui.folder}
    <p class="hint">Open a folder in Explorer: the report runs check sets on every recording in it.</p>
  {:else}
    <div class="frow">
      <span class="lvf"><span>{many ? 'Sets' : 'Set'}</span>
        <button class="sel setpick" data-ffold-set aria-haspopup="menu" disabled={folderRun.busy} data-tip="The sets this report shows; tick several to see them side by side" onclick={(e) => (pick = pick ? null : (e.currentTarget as HTMLElement))}><span class="nm">{label}</span> ▾</button></span>
      <button class="tbtn primary" data-frun disabled={folderRun.busy || !sets.length} onclick={() => actions.checkFolderRun(folderRun.sets)}>{folderRun.busy ? `Running ${folderRun.done} of ${files.length}…` : Object.keys(folderRun.rows).length ? 'Run again' : 'Run'}</button>
      {#if folderRun.busy}<button class="tbtn" data-fstop data-tip="Start no more files; keep the results so far" onclick={actions.checkFolderStop}>Stop</button>{/if}
      {#if when && !folderRun.busy}<span class="muted" data-fwhen>Run {when}{#if folderRun.stopped}<span data-fstopped>, stopped after {Object.keys(folderRun.rows).length} of {files.length} files</span>{/if}</span>{/if}
      <span class="spacer"></span>
      <button class="tbtn" data-fcsv disabled={!Object.keys(folderRun.rows).length || folderRun.busy} onclick={actions.checkFolderCsv}>Results as CSV…</button>
      {#if !ui.browserOnly}<button class="tbtn" data-freport aria-haspopup="menu" disabled={!Object.keys(folderRun.rows).length || folderRun.busy || !!ui.task} data-tip="Results and charts as a PDF to print and sign, or as HTML" onclick={(e) => (saving = saving ? null : (e.currentTarget as HTMLElement))}>Save report…</button>{/if}
    </div>
    {#if Object.keys(folderRun.rows).length || folderRun.busy}
      <div class="ftabs" role="tablist">
        <button role="tab" data-ftab="grid" aria-selected={folderRun.tab === 'grid'} onclick={() => (folderRun.tab = 'grid')}>Grid</button>
        <button role="tab" data-ftab="report" aria-selected={folderRun.tab === 'report'} onclick={() => (folderRun.tab = 'report')}>Pass rates and trends</button>
      </div>
      {#if folderRun.tab === 'grid'}
        <div class="fscroll">
          <table class="cgrid">
            <thead>
              {#if many}<tr class="sethead"><th></th><th></th>{#each sets as set (set.name)}<th colspan={groupsOf(set).length} data-gset={set.name}>{set.name}</th>{/each}</tr>{/if}
              <tr><th>File</th><th>Result</th>{#each sets as set (set.name)}{#each groupsOf(set) as g, gi (g)}<th class:setfirst={many && gi === 0}>{g}</th>{/each}{/each}</tr>
            </thead>
            <tbody>
              {#each files as p (p)}
                {@const t = total(p)}
                <!-- a double-click on a file's row opens it (owner's 1.0.0 pass); a cell's button opens it at a violation -->
                <tr data-file={p} ondblclick={(e) => !(e.target as HTMLElement).closest('button') && actions.openPath(p)}>
                  <td class="fnm" data-tip="Double-click to open {name(p)}">{name(p)}</td>
                  <td class="cv {t.v}">{ICONCH[t.v]} {t.text}</td>
                  {#each sets as set (set.name)}
                    {#each groupsOf(set) as g, gi (g)}
                      {@const c = cell(p, set.name, g)}
                      <td class="cv {c.v}" class:setfirst={many && gi === 0} data-cset={set.name}>{#if c.text && c.text !== 'not run' && c.text !== 'not for this file'}<button class="cgo" data-go data-tip="Open {name(p)} at its first violation in {many ? `${set.name} › ` : ''}{g}" onclick={() => actions.checkOpenCell(p, set.name, g)}>{ICONCH[c.v]} {c.text}</button>{:else if c.text && !(gi > 0 && (c.text === 'not for this file' || c.text === 'not run'))}<span class="muted" data-cnot={c.text === 'not for this file' ? set.name : undefined}>{c.text}</span>{/if}</td>
                    {/each}
                  {/each}
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {:else}
        <div class="rbar"><label class="lvf row"><span>Group</span>
          <select class="sel" data-rgroup bind:value={folderRun.group}><option value="">All groups</option>{#each sets as set (set.name)}{#each groupsOf(set) as g (g)}<option value={`${set.name}\n${g}`}>{many ? `${set.name} › ${g}` : g}</option>{/each}{/each}</select></label>
          <span class="muted">{dates}</span></div>
        <div class="fscroll">
          <table class="creport">
            <thead><tr>
              <th><button class="sorth" data-rsort="check" onclick={() => sortBy('check')}>Check{arrow('check')}</button></th>
              <th><button class="sorth" data-rsort="group" onclick={() => sortBy('group')}>{many ? 'Set › group' : 'Group'}{arrow('group')}</button></th>
              <th><button class="sorth" data-rsort="rate" onclick={() => sortBy('rate')}>Pass rate{arrow('rate')}</button></th>
              <th>Trend (oldest first)</th>
            </tr></thead>
            <tbody>
              {#each report as r (`${r.set}\n${r.k.name}`)}
                {@const y = ys(r.pts)}
                {@const vals = r.pts.map((p) => p.y).filter((v) => v != null)}
                <tr data-rrow={r.k.name} data-rset={r.set}>
                  <td>{r.k.name}</td><td>{many ? `${r.set} › ${r.k.group}` : r.k.group}</td>
                  <td>{r.ran ? `${r.pass} of ${r.ran} files` : 'not run'}</td>
                  <td class="trend">
                    <svg class="tspark" viewBox="0 0 {W} {H}" width={W} height={H} role="group" aria-label="{r.k.name} across the files, oldest first">
                      {#if y.some((v) => v != null)}<polyline points={line(r.pts, y)} fill="none" stroke="var(--fg-muted)" stroke-width="1" data-tline />
                      {:else}<path d="M{x(0, r.pts.length)} {H / 2}H{x(Math.max(0, r.pts.length - 1), r.pts.length)}" stroke="var(--border)" fill="none" />{/if}
                      {#each r.pts as pt, i (pt.path)}
                        <!-- svelte-ignore a11y_click_events_have_key_events -->
                        <circle class="tpt" cx={x(i, r.pts.length)} cy={y[i] ?? H / 2} r="3" fill={dot(pt.v)} role="button" tabindex="-1" data-tpt={pt.path} data-tip="{name(pt.path)}: {WORD[pt.v]}{pt.y != null ? ` · ${fmt(pt.y)}` : ''}. Click to open it." onclick={() => actions.openPath(pt.path)}></circle>
                      {/each}
                    </svg>
                    {#if vals.length > 1}<span class="tr num muted">{fmt(Math.min(...(vals as number[])))} – {fmt(Math.max(...(vals as number[])))}</span>{/if}
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    {:else}
      <p class="hint">Runs {label || 'a set'} on every recording in this folder, three at a time. The core opens each one by itself; nothing changes in your other tabs. The report is kept with {many ? 'each set' : 'the set'}.</p>
    {/if}
  {/if}
</section>
{#if pick}
  <Menu class="setpickmenu" label="Sets to report" anchor={pick} onclose={() => (pick = null)} items={setItems()} />
{/if}
{#if saving}<ReportMenu of="folder" anchor={saving} onclose={() => (saving = null)} />{/if}

<style>
  .setpick {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 360px;
    cursor: pointer;
  }
  .setpick .nm {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sethead th {
    font-weight: 600;
  }
  .setfirst {
    border-left: 1px solid var(--border);
  }
  .report {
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
  .lvf.row {
    flex-direction: row;
    align-items: center;
    gap: 6px;
  }
  .hint {
    color: var(--fg-muted);
    font-size: 12px;
  }
  .ftabs {
    display: flex;
    gap: 4px;
    border-bottom: 1px solid var(--border);
  }
  .ftabs button {
    padding: 4px 10px;
    border: 0;
    border-bottom: 2px solid transparent;
    background: transparent;
    color: var(--fg-muted);
    font: 12px var(--font-ui);
    cursor: pointer;
  }
  .ftabs button[aria-selected='true'] {
    border-bottom-color: var(--accent);
    color: var(--fg);
  }
  .fscroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 12px;
  }
  th,
  td {
    padding: 4px 8px;
    border-bottom: 1px solid var(--border);
    text-align: left;
    white-space: nowrap;
  }
  th {
    background: var(--bg);
    color: var(--fg-muted);
    font-weight: 500;
  }
  /* the header stays as one block (with several sets it is two rows: each set over its groups), and in the grid the
     file names stay while it scrolls sideways: many sets make it wider than the tab, and it scrolls rather than squeezes */
  thead {
    position: sticky;
    top: 0;
    z-index: 2;
  }
  .cgrid tr > :first-child {
    position: sticky;
    left: 0;
    z-index: 1;
    background: var(--bg);
  }
  .cgrid thead tr > :first-child {
    z-index: 3;
  }
  .sorth {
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
  .num {
    font-family: var(--font-data);
  }
  .trend {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .tpt {
    cursor: pointer;
  }
  .tpt:hover {
    stroke: var(--fg);
    stroke-width: 1.5;
  }
  .tr {
    font-size: 11px;
  }
  .rbar {
    display: flex;
    align-items: center;
    gap: 12px;
  }
  .cgo {
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    text-decoration: underline dotted;
    cursor: pointer;
  }
  .cv.fail {
    color: var(--danger);
  }
  .cv.warn {
    color: var(--warn);
  }
  .cv.pass {
    color: var(--ok, #3fcf8e);
  }
  .cv.na,
  .cv.cant,
  .cv.err,
  .cv.off {
    color: var(--fg-muted);
  }
</style>
