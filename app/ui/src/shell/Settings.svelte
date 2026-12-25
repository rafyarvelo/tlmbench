<!-- Settings in the left sidebar: the everyday ones (Basic) or all of them, a search over every setting by name,
     explanation and choices, and each explanation behind an ⓘ. Changes apply and save at once. -->
<script lang="ts">
  import { TIME_FORMATS } from '../axes';
  import { keyName } from '../commands';
  import { resetTips } from '../tips';
  import { type EventCategory, movePanel, resetUiLayout, type Settings, setPanelOpen, setSetting, settings, sideOf } from '../settings.svelte';
  import { endPanelDrag, startPanelDrag } from '../panels.svelte';
  import { ICON, iconList, userIcon } from '../icons';
  import { openWidgetEditor } from '../customwidgets.svelte';
  import { sanitizeSvg } from '../widgets';
  import { invoke } from '../busy.svelte';
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import { actions, ui } from '../ui.svelte';
  import { cfg } from '../share.svelte';
  import { canShare, choosePlugin, folderHas, fromFolder, mineInFolder, type PluginField, type PluginRow, pluginsState, readPlugins, scanPlugins, setMineInFolder } from '../plugins.svelte';
  import { limitText } from '../display.svelte';
  import { fileStatsStale } from '../filestats.svelte';

  interface Row {
    key: keyof Settings;
    label: string;
    hint?: string;
    section: string;
    basic?: boolean;
    /** A select's choices; none: a switch. */
    options?: [string, string][];
  }
  const STARTERS: [string, string][] = [['starter', 'Starter charts'], ['starterboth', 'Starter charts + tables'], ['table', 'One table, every channel'], ['values', 'One values pane'], ['none', 'Nothing plotted']];
  const ROWS: Row[] = [
    { key: 'mode', section: 'Mouse', basic: true, label: 'Mouse mode', hint: 'What dragging across a chart does. Shift-drag or middle-drag always pans.', options: [['box', 'Box zoom'], ['pan', 'Pan'], ['cursor', 'Cursors']] },
    { key: 'zoomSpeed', section: 'Mouse', label: 'Zoom speed', hint: 'How far one wheel notch or trackpad swipe zooms.', options: [['slow', 'Slow'], ['normal', 'Normal'], ['fast', 'Fast']] },
    { key: 'locked', section: 'Mouse', label: 'Lock the view', hint: "Zoom, pan and fit gestures can't change the time view. Also on the top bar (L)." },
    { key: 'lockLayout', section: 'Mouse', label: 'Also lock the layout', hint: 'Panes and their channels stay put: no moving, adding, closing or resizing.' },
    { key: 'lockSortFilter', section: 'Mouse', label: 'Table sort and filter still work while locked', hint: 'Off: each table keeps its current sort and filters.' },
    { key: 'wheelZoom', section: 'Mouse', label: 'Scroll wheel zooms the charts', hint: 'Off: the wheel pans, and Ctrl + wheel zooms.' },
    { key: 'lockCursors', section: 'Mouse', label: 'Cursors still work while locked' },
    { key: 'dblFit', section: 'Mouse', label: 'Double-click fits the whole recording' },
    { key: 'theme', section: 'Display', basic: true, label: 'Theme', hint: 'Match system follows your light or dark setting.', options: [['system', 'Match system'], ['light', 'Light'], ['dark', 'Dark']] },
    { key: 'exCategories', section: 'Display', basic: true, label: 'Group channels into categories', hint: "Explorer groups a recording's channels by the start of their names (before the first _ or .)." },
    { key: 'tooltips', section: 'Display', basic: true, label: 'Tooltips', hint: 'Short shows the first sentence and the shortcut, and each tip retires after three showings. Full always shows everything.', options: [['short', 'Short, then learned'], ['full', 'Full'], ['off', 'Off']] },
    { key: 'fileOpen', section: 'Files', basic: true, label: 'When a file opens', hint: 'Remember: the panes you had for that file last time (a file opened for the first time uses the choice below). The others always start from that choice.', options: [['remember', 'Remember its last layout'], ...STARTERS] },
    { key: 'fileOpenNew', section: 'Files', basic: true, label: 'Files opened for the first time', hint: 'Starter charts: a chart for each of the first three groups of channels, up to two channels of one unit each (channels with no shared prefix: a chart each for the first three); six channels at most. One table: every channel in a single table, twice the usual height. Starter charts + tables: the same, each with its table below. One values pane: the value of every channel at the pointer.', options: STARTERS },
    { key: 'clickMode', section: 'Files', basic: true, label: 'Clicking a row', hint: 'Select first: one click selects a file or channel, double-click (or Enter) opens a file, the checkbox plots a channel. Act at once: one click opens or plots.', options: [['select', 'Select first'], ['act', 'Act at once']] },
    { key: 'tableClickSort', section: 'Files', label: 'Click a column header to sort', hint: "Off: a click selects the column (Shift-click a range, Ctrl/Cmd-click to add) and sorting is in each header's ▾ menu." },
    { key: 'eachArrange', section: 'Files', label: 'One pane each', hint: "How Explorer's selection bar lays out a pane for each selected channel. The right-click menu offers every way.", options: [['grid', 'In a grid'], ['row', 'In a row'], ['stacked', 'Stacked']] },
    { key: 'dropNewView', section: 'Files', label: 'New pane from a dragged channel', hint: "Dropping a channel where a new pane goes makes a chart. Same view keeps the view of the pane it came from, so a channel dragged out of a table makes another table.", options: [['chart', 'Chart'], ['same', 'Same view as where it came from']] },
    { key: 'leftPanel', section: 'Display', basic: true, label: 'Left sidebar', hint: 'What it shows, picked from the rail. ⌘B.', options: [['explorer', 'Explorer'], ['events', 'Events'], ['layouts', 'Layouts'], ['measure', 'Measure'], ['settings', 'Settings'], ['', 'Hidden']] },
    { key: 'measureOpen', section: 'Display', basic: true, label: 'Right sidebar', hint: 'Cursor values and stats, unless you moved other panels there. ⌥⌘B. With Measure on it, it also opens by itself when both cursors are placed (see below).' },
    { key: 'showHints', section: 'Display', label: 'Show tips and extra controls', hint: 'How-to notes in the panels.' },
    { key: 'quietUI', section: 'Display', basic: true, label: 'Quiet interface', hint: 'Hides badges and readouts until they matter: the panes a channel is in, counts, chip values while you point at a plot, file numbers in the folder until you point at a file, resize grips until you hover them. A pane’s header keeps its view and ⋯; close, split, duplicate, events and axis are in ⋯.' },
    { key: 'codeWidgets', section: 'Display', label: 'Run code widgets', hint: 'Off: a widget made of code stays a plain value card and never asks to run. For a machine that must not run any shared code.' },
    { key: 'showStart', section: 'Display', label: 'Show the start page at launch', hint: 'Recent recordings and ways to open things, over your tabs when the app starts.' },
    { key: 'timeFormat', section: 'Display', basic: true, label: 'Time format', hint: 'Used for axes, readouts, tables and cursors. A file with no time reads in sample numbers. Click the time range in the top bar to switch quickly.', options: TIME_FORMATS.map(([k, n, ex]) => [k, k === 'wall' ? 'Wall clock or dates (files with absolute time)' : `${n} · ${ex}`] as [string, string]) },
    { key: 'timeDecimals', section: 'Display', label: 'Time decimals', options: [['auto', 'Automatic'], ...[0, 1, 2, 3, 4, 5, 6].map((n) => [String(n), String(n)] as [string, string])] },
    { key: 'timeAxis', section: 'Display', label: 'Time labels', hint: 'Which charts show the time axis labels. Charts share one time axis.', options: [['auto', 'Automatic (every chart on a narrow window)'], ['bottom', 'Bottom chart only'], ['every', 'Every chart']] },
    { key: 'drawRaw', section: 'Display', label: 'Draw every sample', hint: 'Automatic draws each sample only when there are at most 4 per pixel column, and reduces the rest to min/max per column (M4), which looks the same. Raise it to see every point drawn; slower with millions.', options: [['0', 'Automatic'], ['100000', 'Up to 100k per channel'], ['1000000', 'Up to 1M per channel'], ['10000000', 'Always (slow)']] },
    { key: 'lineWidth', section: 'Display', label: 'Default line width', hint: 'Every line without a width of its own. A channel\'s own width (Display… on its chip) wins.', options: [['1', 'Thin'], ['0', 'Normal'], ['2', 'Thick'], ['3', 'Heavy']] },
    { key: 'lineStyle', section: 'Display', label: 'Default line style', hint: 'Every line without a style of its own. A channel\'s own style wins.', options: [['solid', 'Solid'], ['dashed', 'Dashed']] },
    { key: 'gapLines', section: 'Display', label: 'Gaps in lines', hint: 'Break the line where data is missing (a time jump, a missing value, rows that Apply to charts leaves out), or connect across it with a dashed segment so a gap is never mistaken for data.', options: [['break', 'Break the line'], ['connect', 'Connect with a dashed line']] },
    { key: 'envelope', section: 'Display', label: 'Min/max band under reduced lines', hint: 'When a view has more samples than pixels, a line shows the lowest and highest value of each pixel column. This shades between them, so a spike or a noisy stretch reads as an area.' },
    { key: 'axisUnits', section: 'Display', label: 'Show units on axes', hint: "Each chart's y axis names its channels' unit, unless you set a label for it in the pane's settings. Off: axes show only labels you set." },
    { key: 'overviewTop', section: 'Display', label: 'Overview above the panes' },
    { key: 'measureAuto', section: 'Display', label: 'Open Measure when both cursors are placed', hint: 'It closes again when you clear the cursors, unless you opened it yourself.' },
    { key: 'showPerf', section: 'Display', label: 'Show performance details', hint: 'A status bar with the last view: points drawn, how they were reduced, and the round trip.' },
  ];

  async function chooseRecDir() {
    const p = await openDialog({ directory: true, title: 'Record live sessions to' });
    if (typeof p === 'string' && p) setSetting('recordTo', p);
  }

  let q = $state('');
  let open = $state<Record<string, boolean>>({});
  const text = (r: Row) => [r.label, r.hint ?? '', ...(r.options ?? []).map((o) => o[1])].join(' ').toLowerCase();
  const rows = $derived(q.trim() ? ROWS.filter((r) => text(r).includes(q.trim().toLowerCase())) : ROWS.filter((r) => settings.settingsAll || r.basic));
  const sections = $derived([...new Set(rows.map((r) => r.section))]);
  /** The panel, whose other sections (Cache, Layout, Import profiles…) a search shows by their text, so "cache" finds Clear cache. */
  let panel = $state<HTMLElement>();
  /** How many of those sections match the search. */
  let otherHits = $state(0);
  $effect(() => {
    const term = q.trim().toLowerCase();
    if (!panel) return;
    let hits = 0;
    for (const sec of panel.querySelectorAll<HTMLElement>('section:not([data-rows])')) {
      const show = !term || (sec.textContent ?? '').toLowerCase().includes(term);
      sec.style.display = show ? '' : 'none';
      if (show) hits++;
    }
    otherHits = term ? hits : 0;
  });
  const closed = $derived(settings.panelsClosed.includes('settings'));
  /** The cache: where it is, what it holds and its cap (from the core, read when Settings shows). */
  let cache = $state<null | { path: string; bytes: number; cap: number }>(null);
  /** How often the size is read again while Settings shows (the core sums its cache folders). */
  const CACHE_EVERY = 5000;
  let cleared = $state('');
  const size = (b: number) => (b >= 2 ** 30 ? `${(b / 2 ** 30).toFixed(1)} GB` : b >= 2 ** 20 ? `${Math.round(b / 2 ** 20)} MB` : `${Math.round(b / 1024)} KB`);
  const readCache = async () => (cache = await invoke<{ path: string; bytes: number; cap: number }>('cache_info').catch(() => null));
  $effect(() => {
    void ui.cacheTick; // the core trimmed to new limits
    if (!closed) void readCache();
  });
  // while Settings shows, the size follows what builds add (owner, Dec 13: it was read only when Settings opened)
  $effect(() => {
    if (closed) return;
    const t = setInterval(() => document.visibilityState === 'visible' && void readCache(), CACHE_EVERY);
    return () => clearInterval(t);
  });
  /** Clear cache ignores keep-newest: only the open files keep their cache (they are in use). */
  async function clearCache() {
    const r = await invoke<{ entries: number; bytes: number; keptFiles: number }>('cache_clear').catch(() => null);
    const kept = r?.keptFiles ? ` Kept ${r.keptFiles} open ${r.keptFiles === 1 ? "file's cache" : "files' caches"}.` : '';
    cleared = r?.entries ? `Cleared ${size(r.bytes)}.${kept}` : `Nothing to clear.${kept}`;
    await readCache();
  }
  /** Size limit: whole GB, at least 1; anything else puts the saved value back. */
  function setCap(input: HTMLInputElement): void {
    const v = Math.round(Number(input.value));
    if (!input.value.trim() || !Number.isFinite(v) || v < 1) return void (input.value = String(settings.cacheCapGb));
    input.value = String(v);
    if (v !== settings.cacheCapGb) setSetting('cacheCapGb', v);
  }
  /** Browser access: the page's address while it is on. */
  let browserUrl = $state<string | null>(null);
  $effect(() => {
    if (!closed) void invoke<string | null>('browser_access', { on: null }).then((u) => (browserUrl = u), () => {});
  });
  const browserSet = async (on: boolean) => (browserUrl = await invoke<string | null>('browser_access', { on }).catch(() => null));
  /** Plugins: what the plugins folders hold, as the core last read them. */
  $effect(() => {
    if (!closed) void readPlugins();
  });
  const rescan = () => scanPlugins(settings.nativePlugins, settings.trustedPluginFolders);
  /** Browser-only mode: Add plugin… keeps a .wasm in this browser; Remove takes it away (the app's are files in its folder). */
  let pluginNote = $state('');
  async function addPlugin(): Promise<void> {
    pluginNote = '';
    try {
      const name = await invoke<string | null>('plugin_add');
      if (name) pluginNote = `Added ${name}.`;
    } catch (e) {
      pluginNote = String(e).replace(/^Error: /, '');
    }
    await rescan();
  }
  async function removePlugin(file: string): Promise<void> {
    await invoke('plugin_remove', { file }).catch(() => {});
    await rescan();
  }
  /** The files and settings a plugin asks for: each change is kept at once and used by files opened from then on. */
  let askNote = $state({ path: '', text: '', bad: false });
  const fileName = (path: string) => path.split(/[/\\]/).at(-1) ?? path;
  async function chooseFor(p: PluginRow, patch: { settings?: Record<string, string>; files?: Record<string, string | null> }): Promise<boolean> {
    try {
      await choosePlugin(p.path, (was) => {
        const files = Object.fromEntries(Object.entries({ ...was.files, ...patch.files }).filter((e): e is [string, string] => e[1] != null));
        const settings = { ...was.settings, ...patch.settings };
        // a value set back to the plugin's own default isn't kept: a new version's default then counts
        for (const f of p.needs?.settings ?? []) if (settings[f.key] === f.default) delete settings[f.key];
        return { ...was, settings, files };
      });
      askNote = { path: p.path, text: 'Used by files you open from now on.', bad: false };
      return true;
    } catch (e) {
      askNote = { path: p.path, text: String(e).replace(/^Error: /, ''), bad: true };
      await readPlugins();
      return false;
    }
  }
  /** A setting's control changed. One that couldn't be kept goes back to the kept value: it is the value the page drew
   *  last, so nothing would redraw the control. */
  async function setFor(p: PluginRow, s: PluginField, el: HTMLInputElement | HTMLSelectElement): Promise<void> {
    const box = el instanceof HTMLInputElement && el.type === 'checkbox' ? el : null;
    if (await chooseFor(p, { settings: { [s.key]: box ? String(box.checked) : el.value } })) return;
    const kept = pluginsState.list.find((x) => x.path === p.path)?.choice?.settings?.[s.key] ?? s.default;
    if (box) box.checked = kept === 'true';
    else el.value = kept;
  }
  /** "Use mine instead" and "Use the folder's", for the settings the open folder shares. */
  async function setAside(p: PluginRow, mine: boolean): Promise<void> {
    await setMineInFolder(p, mine).then(
      () => (askNote = { path: p.path, text: 'Used by files you open from now on.', bad: false }),
      (e) => (askNote = { path: p.path, text: String(e).replace(/^Error: /, ''), bad: true }),
    );
  }
  async function pickFor(p: PluginRow, id: string, label: string): Promise<void> {
    const path = await openDialog({ title: label, multiple: false }).catch(() => null);
    if (typeof path === 'string') await chooseFor(p, { files: { [id]: path } });
  }
  async function typedFor(p: PluginRow, s: PluginField, el: HTMLInputElement): Promise<void> {
    const v = s.kind === 'number' ? el.value.trim() || s.default : el.value;
    if (s.kind === 'number' && !Number.isFinite(Number(v))) {
      askNote = { path: p.path, text: `${s.label} takes a number.`, bad: true };
      el.value = p.choice?.settings?.[s.key] ?? s.default;
      return;
    }
    el.value = v;
    await setFor(p, s, el);
  }
  /** The open folder's shared plugins and whether you trust them. */
  const sharedFolders = $derived([...new Set(pluginsState.list.filter((p) => p.shared && p.folder).map((p) => p.folder!))].map((f) => ({ folder: f, trusted: settings.trustedPluginFolders.includes(f), count: pluginsState.list.filter((p) => p.folder === f && p.path.endsWith('.wasm')).length })));
  function trustFolder(folder: string, on: boolean): void {
    setSetting('trustedPluginFolders', on ? [...new Set([...settings.trustedPluginFolders, folder])] : settings.trustedPluginFolders.filter((f) => f !== folder));
    void rescan();
  }
  function nativeOn(file: string, on: boolean): void {
    setSetting('nativePlugins', on ? [...new Set([...settings.nativePlugins, file])] : settings.nativePlugins.filter((f) => f !== file));
    void rescan();
  }
  const kindText = (k: PluginRow['kind']) => (k === 'decoder' ? 'Decoder' : k === 'estimator' ? 'Alignment' : k === 'payload' ? 'Payload' : '');
  const other = $derived(sideOf('settings') === 'left' ? 'right' : 'left');

  function editCat(i: number, patch: Partial<EventCategory>): void {
    setSetting('eventCats', settings.eventCats.map((c, k) => (k === i ? { ...c, ...patch } : c)));
  }
  // ---- icons and pins (D-gauge-06)
  let iconName = $state('');
  let iconSvg = $state('');
  let iconErr = $state('');
  function addIcon(): void {
    const name = iconName.trim();
    if (!name) return void (iconErr = 'Give the icon a name.');
    if (settings.userIcons.some((i) => i.name === name)) return void (iconErr = `There is already an icon called ${name}.`);
    if (!/^\s*<svg[\s>]/i.test(iconSvg) || /Not a valid SVG/.test(sanitizeSvg(iconSvg))) return void (iconErr = 'That is not an SVG.');
    setSetting('userIcons', [...settings.userIcons, { name, svg: iconSvg.trim() }]);
    iconName = iconSvg = iconErr = '';
  }
  function delIcon(name: string): void {
    setSetting('userIcons', settings.userIcons.filter((i) => i.name !== name));
    setSetting('eventCats', settings.eventCats.map((c) => (c.icon === name ? { ...c, icon: undefined } : c)));
    setSetting('pins', settings.pins.map((p) => (p.icon === name ? { ...p, icon: undefined } : p)));
  }
  function delCat(i: number): void {
    setSetting('eventCats', settings.eventCats.filter((_, k) => k !== i));
  }
  function addCat(): void {
    const id = 'c' + Date.now().toString(36);
    setSetting('eventCats', [...settings.eventCats, { id, name: 'New category', color: '#4cc2ff', chart: true }]);
  }
  // Channels with a display, limits or value labels of their own
  const customised = $derived([...new Set([...Object.keys(settings.chdisp), ...Object.keys(settings.limits), ...Object.keys(settings.valueMaps)])].sort());
  function summary(n: string): string {
    const d = settings.chdisp[n];
    const parts: string[] = [];
    if (d?.alias) parts.push(`shown as ${d.alias}`);
    if (d?.color != null) parts.push('colour');
    if (d?.dec != null) parts.push(`${d.dec} decimals`);
    if (d?.unit) parts.push(`unit ${d.unit}`);
    if (d?.width != null || d?.dash != null || d?.step) parts.push('line style');
    if (settings.limits[n]) parts.push(limitText(settings.limits[n]) || 'no limits');
    if (settings.valueMaps[n]) parts.push(`${Object.keys(settings.valueMaps[n]).length} value labels`);
    return parts.join(' · ');
  }
  function resetChannel(n: string): void {
    for (const key of ['chdisp', 'limits', 'valueMaps'] as const) {
      const all = { ...settings[key] } as Record<string, unknown>;
      if (n in all) {
        delete all[n];
        setSetting(key, all as never);
      }
    }
  }
  /** The import profiles the cache holds, by header (owner decision 1: forget one without resetting everything). */
  let profiles = $state<{ header: string[] }[]>([]);
  const loadProfiles = () => invoke<{ header: string[] }[]>('profile_list').then((l) => (profiles = l)).catch(() => (profiles = []));
  // read again whenever Settings is shown (a profile is saved when a CSV first opens, while Settings is hidden)
  let root = $state<HTMLElement>();
  $effect(() => {
    if (!root) return;
    const io = new IntersectionObserver((es) => es.some((e) => e.isIntersecting) && void loadProfiles());
    io.observe(root);
    return () => io.disconnect();
  });
  async function forgetProfile(header: string[]) {
    await invoke('profile_delete', { header }).catch(() => {});
    fileStatsStale();
    await loadProfiles();
  }
  /** Reset app… (owner decision 1): each thing that can go, all ticked to start but what the app remembers (sheet R3). */
  const RESET_ALL: [string, string, string][] = [
    ['settings', 'Settings', 'Everything on this page, back to the defaults'],
    ['remembered', 'Things the app remembers', 'Recent files, each file’s panes and channel display, the sidebars, export choices, saved connections'],
    ['profiles', 'Import profiles', 'The import dialog comes back for every file'],
    ['recipes', 'Recipes', 'Your derived channels'],
    ['checks', 'Rules and checks', 'Your sets and their results'],
    ['layouts', 'Layouts', 'Saved layouts and each file’s panes'],
    ['events', 'Your events', 'Events you added to files'],
    ['widgets', 'Widgets', 'Widgets of your own'],
    ['alignments', 'Alignments', 'How files in one tab line up'],
    ['cache', 'Cache', 'File summaries; rebuilt when a file opens'],
  ];
  /** A browser tab has no layouts, events or alignments to reset (they come later). */
  const RESET = ui.browserOnly ? RESET_ALL.filter(([k]) => !['layouts', 'events', 'alignments'].includes(k)) : RESET_ALL;
  let resetAsk = $state<Set<string> | null>(null);
</script>

<div class="setin" id="setPanel" bind:this={panel}>
  <div class="phd" role="presentation" draggable="true" ondragstart={(e) => startPanelDrag(e, 'settings')} ondragend={endPanelDrag}>
    <button class="phtog" aria-expanded={!closed} data-tip="Collapse or expand. Drag the title to move this panel." onclick={() => setPanelOpen('settings', closed)}><span class="chv" class:shut={closed}>{@html ICON.chev}</span>Settings</button><span class="spacer"></span>
    <button class="ibtn pmove" data-pmove aria-label="Move Settings to the {other} sidebar" data-tip="Move to the {other} sidebar" onclick={() => movePanel('settings', other)}>{@html ICON.swap}</button>
  </div>
  {#if !closed}
  <div class="setview" role="group" aria-label="Which settings">
    <button type="button" data-sv="basic" aria-pressed={!settings.settingsAll} onclick={() => setSetting('settingsAll', false)}>Basic</button>
    <button type="button" data-sv="all" aria-pressed={settings.settingsAll} onclick={() => setSetting('settingsAll', true)}>All settings</button>
  </div>
  <label class="setsearch"><input type="search" placeholder="Search settings" aria-label="Search settings" bind:value={q} /></label>
  {#each sections as s (s)}
    <section data-rows>
      <h3>{s}</h3>
      {#each rows.filter((r) => r.section === s) as r (r.key)}
        {#if r.options}
          <div class="row">
            <span>{r.label}{#if r.hint}<button class="info" aria-label="About {r.label}" aria-expanded={!!open[r.key]} onclick={() => (open[r.key] = !open[r.key])}>ⓘ</button>{/if}
              {#if r.hint && open[r.key]}<span class="hint">{keyName(r.hint)}</span>{/if}</span>
            <select class="sel" data-set={r.key} aria-label={r.label} value={settings[r.key]} onchange={(e) => setSetting(r.key, e.currentTarget.value as never)}>
              {#each r.options as [v, l] (v)}<option value={v}>{l}</option>{/each}
            </select>
          </div>
        {:else}
          <label class="switch">
            <input type="checkbox" role="switch" data-set={r.key} checked={!!settings[r.key]} onchange={(e) => setSetting(r.key, e.currentTarget.checked as never)} />
            <span>{r.label}{#if r.hint}<button class="info" aria-label="About {r.label}" aria-expanded={!!open[r.key]} onclick={(e) => { e.preventDefault(); open[r.key] = !open[r.key]; }}>ⓘ</button>{/if}
              {#if r.hint && open[r.key]}<span class="hint">{keyName(r.hint)}</span>{/if}</span>
          </label>
        {/if}
      {/each}
    </section>
  {:else}
    {#if !otherHits}<p class="setnone">No setting matches “{q.trim()}”.</p>{/if}
  {/each}
  <!-- an export or a browser tab has no folder, no app behind it and nothing to save to: what would do nothing is left out -->
  {#if !ui.viewer}
  <section id="evCatSet">
    <h3>Event categories</h3>
    {#each settings.eventCats as c, i (c.id)}
      <div class="urow evcatrow" data-evcatrow={c.id}>
        <input type="color" class="catcol" aria-label="Colour of {c.name}" value={c.color} onchange={(e) => editCat(i, { color: e.currentTarget.value })} />
        <input class="sel catname" aria-label="Name of the category" value={c.name} spellcheck="false" onchange={(e) => editCat(i, { name: e.currentTarget.value.trim() || c.name })} />
        {#if iconList().length}<select class="sel caticon" data-caticon aria-label="Icon of {c.name}" value={c.icon ?? ''} onchange={(e) => editCat(i, { icon: e.currentTarget.value || undefined })}><option value="">No icon</option>{#each iconList() as ic (ic.name)}<option value={ic.name}>{ic.name}</option>{/each}</select>{/if}
        <label class="catchart" data-tip="Mark this category's events on charts"><input type="checkbox" checked={c.chart} onchange={(e) => editCat(i, { chart: e.currentTarget.checked })} />Charts</label>
        <button class="tbtn" data-catdel={c.id} aria-label="Delete {c.name}" data-tip="Delete it; its events become Uncategorized" onclick={() => delCat(i)}>{@html ICON.trash}</button>
      </div>
    {/each}
    <div class="urow"><span class="muted">Charts mark an event when its category is on and the Events panel shows it.</span><button class="tbtn" id="catAdd" onclick={addCat}>{@html ICON.plus}Add</button></div>
  </section>
  <section id="iconSet">
    <h3>Icons</h3>
    {#each settings.userIcons as ic (ic.name)}
      <div class="urow" data-icon={ic.name}><span class="icprev">{@html userIcon(ic.name, 18)}</span><span class="icname">{ic.name}</span><button class="tbtn" data-icondel={ic.name} aria-label="Delete {ic.name}" onclick={() => delIcon(ic.name)}>{@html ICON.trash}</button></div>
    {/each}
    {#each cfg.icons.filter((i) => !settings.userIcons.some((u) => u.name === i.name)) as ic (ic.name)}
      <div class="urow" data-icon={ic.name}><span class="icprev">{@html userIcon(ic.name, 18)}</span><span class="icname">{ic.name}</span><span class="muted">shared in the folder</span></div>
    {/each}
    <div class="icform">
      <div class="urow"><input class="sel" id="iconName" placeholder="Name" aria-label="Icon name" spellcheck="false" bind:value={iconName} oninput={() => (iconErr = '')} /><span class="icprev" data-iconprev aria-hidden="true">{#if /^\s*<svg[\s>]/i.test(iconSvg)}{@html sanitizeSvg(iconSvg).replace('<svg', '<svg width="18" height="18"')}{/if}</span><button class="tbtn" id="iconAdd" onclick={addIcon}>{@html ICON.plus}Add</button></div>
      <textarea class="sel ictxt" id="iconSvg" rows="5" placeholder="Paste an SVG: &lt;svg viewBox=&quot;0 0 24 24&quot; stroke=&quot;currentColor&quot;…&gt;" aria-label="Icon SVG" spellcheck="false" bind:value={iconSvg} oninput={() => (iconErr = '')}></textarea>
    </div>
    {#if iconErr}<div class="urow"><span style="color: var(--danger)" id="iconErr">{iconErr}</span></div>{/if}
    <div class="urow"><span class="muted">An SVG that uses currentColor follows the theme. Icons go on event categories and on what you pin to the top bar; Share writes them to .tlmbench/icons/.</span></div>
    <h3>Widgets</h3>
    <div class="urow"><span>Your widgets<br /><small class="muted">Gauges drawn as an SVG or by code, for any channel. Share writes them to .tlmbench/widgets/.</small></span><button class="tbtn" id="setWidgets" onclick={() => openWidgetEditor()}>Edit…</button></div>
    {#if settings.pins.length}
      <h3>Pinned to the top bar</h3>
      {#each settings.pins as pn (pn.kind + pn.name)}
        <div class="urow" data-pin={pn.name}>
          <span>{pn.kind === 'layout' ? 'Layout' : pn.kind === 'shared' ? 'Shared layout' : 'Recipe'} · {pn.kind === 'shared' ? (ui.shared.find((v) => v.file === pn.name)?.ws?.name ?? pn.name) : pn.name}</span>
          <select class="sel" data-pinicon aria-label="Icon of {pn.name}" value={pn.icon ?? ''} onchange={(e) => setSetting('pins', settings.pins.map((x) => (x === pn ? { ...x, icon: e.currentTarget.value || undefined } : x)))}><option value="">Default icon</option>{#each iconList() as ic (ic.name)}<option value={ic.name}>{ic.name}</option>{/each}</select>
          <button class="tbtn" data-unpin={pn.name} aria-label="Unpin {pn.name}" onclick={() => actions.togglePin(pn.kind, pn.name)}>{@html ICON.close}</button>
        </div>
      {/each}
    {/if}
  </section>
  {#if !ui.browserOnly}
  <section id="sharedSet">
    <h3>Shared configuration</h3>
    <div class="urow"><span id="sharedWhere">{cfg.dir ? 'Reading the folder’s .tlmbench/' : ui.folder ? 'This folder has no .tlmbench/ yet' : 'Open a folder to share with it'}<br /><small class="muted">Recipes, rules, layouts, widgets, categories, profiles, decoders, events and alignments. Yours win a name; the folder’s fill in the rest.</small></span><button class="tbtn" id="setShare" disabled={!ui.folder} onclick={actions.shareOpen}>Share…</button></div>
    {#if cfg.categories.length}<div class="urow"><span class="muted" id="sharedCats">{cfg.categories.length} event {cfg.categories.length === 1 ? 'category comes' : 'categories come'} from the folder and win a shared id, so a shared view looks the same for everyone.</span></div>{/if}
    {#each cfg.problems as p (p.path)}<div class="urow"><span style="color: var(--danger)" data-problem>{p.path}: {p.why}</span></div>{/each}
  </section>
  {/if}
  {#if !ui.browserOnly}
  <section id="browserSet">
    <h3>Browser access</h3>
    <div class="urow"><span>Open this core in a browser<br /><small class="muted">A tab on this computer shows the same files, live sources and settings. The address has a token that lasts until you turn this off or quit.</small></span><label class="catchart"><input type="checkbox" id="browserOn" checked={!!browserUrl} onchange={(e) => void browserSet(e.currentTarget.checked)} />On</label></div>
    {#if browserUrl}<div class="urow"><span id="browserUrl" class="muted" style="overflow: hidden; text-overflow: ellipsis; white-space: nowrap">{browserUrl}</span><button class="tbtn" id="browserCopy" onclick={() => void navigator.clipboard?.writeText(browserUrl!)}>Copy</button></div>{/if}
  </section>
  {/if}
  <section id="pluginSet">
    <h3>Plugins</h3>
    {#each sharedFolders as s (s.folder)}
      <div class="urow" data-plugfolder={s.folder}><span>{#if s.trusted}This folder's plugins are trusted.{:else}This folder has {s.count} {s.count === 1 ? 'plugin' : 'plugins'} waiting for your OK.{/if}<br /><small class="muted">{#if s.trusted}They run in a sandbox with no access to your files or network.{:else}They run in a sandbox with no access to your files or network, but they decide how files decode and align. Trust them only if you trust who shared the folder.{/if}</small></span>{#if s.trusted}<button class="tbtn" data-plugdistrust onclick={() => trustFolder(s.folder, false)}>Stop trusting</button>{:else}<button class="tbtn primary" data-plugtrust onclick={() => trustFolder(s.folder, true)}>Trust this folder's plugins</button>{/if}</div>
    {/each}
    {#each pluginsState.list as p (p.path)}
      <div class="urow plugrow" data-plugin={p.file}>
        <span><b>{p.name}</b><br />
          <small class="muted">{[p.version, kindText(p.kind), p.tier === 'wasm' ? 'WASM, sandboxed' : ui.browserOnly ? 'Native' : 'Native, runs with your rights', p.shared ? 'from this folder' : ''].filter(Boolean).join(' · ')}</small><br />
          {#if p.status.state === 'failed' && ui.browserOnly && p.tier === 'native'}<small class="muted" data-plugwhy>Needs the app: a browser tab runs WASM plugins only.</small>{:else if p.status.state === 'failed'}<small data-plugwhy style="color: var(--danger)">{p.status.why}</small>{:else if p.description}<small class="muted">{p.description}</small>{:else if p.status.state === 'untrusted'}<small class="muted" data-plugwhy>Not loaded until you trust this folder's plugins.</small>{:else if p.status.state === 'off'}<small class="muted" data-plugwhy>Off: it isn't loaded until you turn it on.</small>{/if}</span>
        {#if p.tier === 'native' && !p.shared}<label class="catchart"><input type="checkbox" data-pluginon={p.file} checked={settings.nativePlugins.includes(p.file)} onchange={(e) => nativeOn(p.file, e.currentTarget.checked)} />On</label>{/if}
        {#if ui.browserOnly && !p.shared}<button class="tbtn" data-plugremove={p.file} onclick={() => void removePlugin(p.file)}>Remove</button>{/if}
      </div>
      {#if p.needs && (p.needs.files.length || p.needs.settings.length)}
        <!-- the files and settings the plugin asks for: its own words, a control for each kind -->
        <div class="plugask" data-plugask={p.file}>
          {#each p.needs.files as f (f.id)}
            <div class="urow" data-plugfile={f.id}>
              <span>{f.label}<br /><small class="muted">{#if p.choice?.files?.[f.id]}<span class="plugpath" data-tip={p.choice.files[f.id]}>{fileName(p.choice.files[f.id])}</span>{f.name ? `, when a folder has no ${f.name}` : ''}{:else if f.name}{`From the recording's folder (${f.name})`}{:else}{f.required ? 'Needed: choose a file' : 'None chosen'}{/if}</small></span>
              <span class="uctl">{#if p.choice?.files?.[f.id]}<button class="tbtn" data-plugclear={f.id} onclick={() => void chooseFor(p, { files: { [f.id]: null } })}>Clear</button>{/if}<button class="tbtn" data-plugpick={f.id} onclick={() => void pickFor(p, f.id, f.label)}>Choose…</button></span>
            </div>
          {/each}
          {#each p.needs.settings as s (s.key)}
            {@const theirs = fromFolder(p)[s.key]}
            {@const v = theirs ?? p.choice?.settings?.[s.key] ?? s.default}
            <div class="urow" data-plugset={s.key}>
              <span data-tip={s.personal ? 'Yours alone: never shared with a folder' : undefined}>{s.label}{#if s.help}<br /><small class="muted">{s.help}</small>{/if}{#if theirs != null}<br /><small class="muted" data-plugfrom>From the folder's .tlmbench/</small>{/if}</span>
              {#if s.kind === 'toggle'}
                <label class="catchart"><input type="checkbox" aria-label={s.label} disabled={theirs != null} checked={v === 'true'} onchange={(e) => void setFor(p, s, e.currentTarget)} />On</label>
              {:else if s.kind === 'choice'}
                <select class="sel" aria-label={s.label} disabled={theirs != null} value={v} onchange={(e) => void setFor(p, s, e.currentTarget)}>{#each s.choices ?? [] as c (c)}<option value={c}>{c}</option>{/each}</select>
              {:else}
                <input class="sel plugval" aria-label={s.label} disabled={theirs != null} inputmode={s.kind === 'number' ? 'decimal' : undefined} value={v} placeholder={s.default} spellcheck="false" autocomplete="off" onchange={(e) => void typedFor(p, s, e.currentTarget)} />
              {/if}
            </div>
          {/each}
          {#if Object.keys(folderHas(p)).length || (canShare(p) && settings.folder && !ui.browserOnly)}
            <div class="plugfolder" data-plugfoldersets>
              {#if Object.keys(folderHas(p)).length}
                {#if mineInFolder(p)}<small class="muted">Yours are used in this folder.</small><button class="linkbtn" data-plugtheirs onclick={() => void setAside(p, false)}>Use the folder's</button>
                {:else}<button class="linkbtn" data-plugmine onclick={() => void setAside(p, true)}>Use mine instead</button>{/if}
              {/if}
              {#if (mineInFolder(p) || canShare(p)) && !Object.keys(fromFolder(p)).length && settings.folder && !ui.browserOnly}<button class="linkbtn" data-plugshare onclick={() => void actions.shareOpen()}>Share with this folder…</button>{/if}
            </div>
          {/if}
          {#if askNote.path === p.path && askNote.text}<small class="plugnote" class:bad={askNote.bad} data-plugasknote role="status">{askNote.text}</small>{/if}
        </div>
      {/if}
    {:else}
      <div class="urow"><span class="muted" id="pluginNone">{ui.browserOnly ? 'No plugins yet. Add a WASM decoder plugin to read a format this page doesn’t.' : 'No plugins yet. Decoders for other formats and alignment methods go in your plugins folder.'}</span></div>
    {/each}
    {#if ui.browserOnly}
      <!-- a tab keeps plugins itself and runs WASM ones only: native plugins need the app -->
      <div class="urow"><span class="muted">WASM plugins run in this tab's sandbox, with no access to your files or network. Native plugins need the app.{#if pluginNote}<br /><small id="pluginNote">{pluginNote}</small>{/if}</span><span class="uctl"><button class="tbtn" id="pluginsAdd" onclick={() => void addPlugin()}>Add plugin…</button></span></div>
    {:else}
      <div class="urow"><span class="muted">WASM plugins can't reach your files or network. Native ones can, so they stay off until you turn them on.</span><span class="uctl"><button class="tbtn" id="pluginsOpen" onclick={() => invoke('plugins_reveal').catch(() => {})}>Open folder</button><button class="tbtn" id="pluginsRescan" data-tip="Read the plugins folders again" onclick={() => void rescan()}>Rescan</button></span></div>
    {/if}
  </section>
  {#if customised.length}
    <section id="chSet"><h3>Channels</h3>
      {#each customised as n (n)}
        <div class="urow" data-chset={n}><span><b>{n}</b> <small class="muted">{summary(n)}</small></span><button class="tbtn" data-chreset={n} onclick={() => resetChannel(n)}>Reset</button></div>
      {/each}
      <div class="urow"><span>Everything customised on channels</span><button class="tbtn" id="chResetAll" onclick={() => customised.forEach(resetChannel)}>Reset all</button></div>
    </section>
  {/if}
  {#if !ui.browserOnly}
  <section id="liveSet"><h3>Live</h3>
    <div class="urow"><span>Record live sessions to<br /><small class="muted" id="recDir">{settings.recordTo || 'The Recordings folder in the app’s data folder'}</small></span><span class="uctl"><button class="tbtn" id="recChoose" onclick={chooseRecDir}>Choose…</button>{#if settings.recordTo}<button class="tbtn" id="recDefault" onclick={() => setSetting('recordTo', '')}>Default</button>{/if}</span></div>
  </section>
  {/if}
  <section><h3>Layout</h3><div class="urow"><span>Sidebar sizes, sides and panels</span><button class="tbtn" id="setResetUi" onclick={resetUiLayout}>Reset UI layout</button></div><div class="urow"><span id="sessTxt">{settings.sessions[settings.folder]?.files.length ? 'Session saved · only you (' + (ui.browserOnly ? 'this browser' : 'app cache') + ')' : 'Session saves automatically'}</span><button class="tbtn" id="setResetSession" data-tip="Close this folder's tabs and forget its saved session" onclick={actions.resetSession}>Reset session</button></div><div class="urow"><span>Panes remembered for each file</span><button class="tbtn" id="setForget" onclick={() => (setSetting('layouts', {}), setSetting('layoutNames', {}))}>Forget layouts</button></div><div class="urow"><span>Tips you have learned</span><button class="tbtn" id="setResetTips" onclick={resetTips}>Reset tooltips</button></div></section>
  <section id="profileSet" bind:this={root}><h3>Import profiles</h3>
    {#each profiles as pr (pr.header.join('\u0000'))}
      <div class="urow" data-profile={pr.header.join(',')}><span class="prof">{pr.header.join(', ')}</span><button class="tbtn" data-profdel aria-label="Forget the profile for {pr.header.join(', ')}" data-tip="Forget it: the import dialog comes back for files with these columns" onclick={() => forgetProfile(pr.header)}>{@html ICON.trash}</button></div>
    {:else}
      <div class="urow"><span class="muted">None yet. A CSV's import settings are kept by its columns (an HDF5 or MAT file's by its arrays) the first time it opens.</span></div>
    {/each}
  </section>
  <section class="cache"><h3>Cache</h3>
    <p class="cpath" id="cachePath" data-tip={cache?.path}>{cache?.path ?? '…'}</p>
    <div class="urow"><span id="cacheSize" class="num">{cache ? `${size(cache.bytes)} of ${size(cache.cap)}` : ''}</span><span class="uctl">{#if !ui.browserOnly}<button class="tbtn" id="cacheOpen" data-tip="Show the cache folder in the file manager" onclick={() => invoke('cache_reveal').catch(() => {})}>Open folder</button>{/if}<button class="tbtn" id="cacheClear" disabled={!cache?.bytes} data-tip="Remove the summaries of files that aren't open; they are rebuilt when a file opens again. Keeps your settings, import profiles, recipes and sets (Reset app… removes those)" onclick={clearCache}>Clear cache</button></span></div>
    {#if !ui.browserOnly}
    <div class="urow"><span>Size limit</span><span class="uctl"><input type="number" class="sel num capin" id="cacheCap" aria-label="Cache size limit in GB" min="1" step="1" value={settings.cacheCapGb} onchange={(e) => setCap(e.currentTarget)} onkeydown={(e) => e.key === 'Enter' && e.currentTarget.blur()} /><span class="num">GB</span></span></div>
    <div class="urow"><span>Keep the newest file's cache over the limit<br /><small class="muted">The file you opened last keeps its cache even when it alone is bigger, so it opens fast next time. Clear cache still removes it.</small></span><label class="catchart"><input type="checkbox" id="cacheKeepNewest" checked={settings.cacheKeepNewest} onchange={(e) => setSetting('cacheKeepNewest', e.currentTarget.checked)} />On</label></div>
    {/if}
    {#if cleared}<p class="muted" id="cacheNote">{cleared}</p>{/if}
  </section>
  {/if}
  {#if !ui.viewer}
  <footer><span>Saved as you change them</span><button class="tbtn" id="setResetApp" data-tip="Start over: choose what goes (settings, what the app remembers, import profiles, recipes, sets, layouts, events, widgets, the cache)" onclick={() => (resetAsk = new Set(RESET.map(([k]) => k).filter((k) => k !== 'remembered')))}>Reset app…</button></footer>
  <p class="ver" data-version>TelemetryBench <span class="num">{__APP_VERSION__}</span></p>
  {/if}
  {/if}
</div>

{#if resetAsk}
  <div class="scrim" role="presentation" onclick={() => (resetAsk = null)}></div>
  <div class="dlg resetdlg" id="resetDlg" role="dialog" aria-modal="true" aria-label="Reset app">
    <header><b>Reset app</b><span class="spacer"></span><button class="dclose" aria-label="Close" onclick={() => (resetAsk = null)}>{@html ICON.close}</button></header>
    <div class="dbody">
      <p>What you tick goes for good. Your recordings and their folders are never touched.</p>
      {#each RESET as [k, label, hint] (k)}
        <label class="rrow"><input type="checkbox" data-reset={k} checked={resetAsk.has(k)} onchange={(e) => { const n = new Set(resetAsk); if (e.currentTarget.checked) n.add(k); else n.delete(k); resetAsk = n; }} /><span>{label}<small class="muted">{hint}</small></span></label>
      {/each}
    </div>
    <footer><span class="spacer"></span><button class="tbtn" onclick={() => (resetAsk = null)}>Cancel</button><button class="tbtn primary danger" id="resetGo" disabled={!resetAsk.size} onclick={async () => { const w = [...resetAsk!]; resetAsk = null; await actions.resetApp(w); void loadProfiles(); }}>Reset</button></footer>
  </div>
{/if}

<style>
  .setin {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 0 12px 16px;
    font-size: 13px;
  }
  .setview {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 2px;
    padding: 2px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--raised);
  }
  .setview button {
    min-height: 26px;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--fg-muted);
    font-size: 12px;
  }
  .setview button[aria-pressed='true'] {
    background: var(--accent-soft);
    color: var(--fg);
  }
  .setsearch input {
    width: 100%;
    min-height: 30px;
    padding: 0 8px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--raised);
  }
  section {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 6px 0 8px;
    border-bottom: 1px solid var(--grid);
  }
  h3 {
    margin: 2px 0;
    color: var(--fg-muted);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .capin {
    width: 64px;
    text-align: right;
  }
  .cpath {
    margin: 0;
    overflow: hidden;
    color: var(--fg-muted);
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .uctl {
    display: flex;
    gap: 6px;
  }
  .icform {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .icform #iconName {
    flex: 1;
  }
  .ictxt {
    width: 100%;
    box-sizing: border-box;
    min-height: 72px;
    padding: 6px 8px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--raised);
    color: var(--fg);
    font-family: var(--font-data);
    font-size: 11.5px;
    resize: vertical;
  }
  .urow {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 6px 12px;
    min-height: 30px;
  }
  /* its text keeps at least 120 px: buttons that would squeeze it into a column go under it, on the right (audit
     Nov 22: Plugins' sentence ran down a column a word wide) */
  .urow > span:first-child:not(.icprev) {
    flex: 1 1 120px;
    min-width: 0;
  }
  /* what a plugin asks for sits under its row, set in a step */
  .plugask {
    padding: 0 0 6px 12px;
  }
  .plugval {
    width: 110px;
  }
  .plugfolder {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 2px 12px;
    padding: 2px 0;
  }
  .plugpath {
    color: var(--fg);
  }
  .plugnote {
    display: block;
    color: var(--fg-muted);
  }
  .plugnote.bad {
    color: var(--danger);
  }
  .urow:has(> .uctl, > button) {
    justify-content: flex-end;
  }
  /* a label and its choice; a choice that won't fit beside a long label goes under it rather than shrink to "…" */
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 12px;
  }
  .row > span:first-child {
    flex: 1 1 40%;
    min-width: 0;
  }
  .row > select {
    flex: 0 1 auto;
    min-width: 128px;
    max-width: 100%;
    min-height: 30px;
    padding: 0 6px;
    font: 13px var(--font-ui);
  }
  .switch {
    display: flex;
    flex-direction: row-reverse;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    padding: 3px 0;
  }
  .switch input {
    margin-top: 2px;
    accent-color: var(--accent);
  }
  .info {
    margin-left: 4px;
    padding: 0 2px;
    border: 0;
    background: transparent;
    color: var(--fg-muted);
    font-size: 11px;
  }
  .info:hover,
  .info[aria-expanded='true'] {
    color: var(--accent);
  }
  .hint {
    display: block;
    margin-top: 2px;
    color: var(--fg-muted);
    font-size: 11.5px;
    line-height: 1.35;
  }
  .setnone {
    margin: 8px 0;
    color: var(--fg-muted);
    font-size: 12px;
  }
  .ver {
    margin: 6px 0 0;
    color: var(--fg-muted);
    font-size: 11px;
  }
  footer {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    color: var(--fg-muted);
    font-size: 11.5px;
  }
  .evcatrow {
    gap: 8px;
  }
  .catcol {
    flex: none;
    width: 24px;
    height: 24px;
    padding: 0;
    border: 0;
    background: transparent;
  }
  .catname {
    flex: 1;
    min-width: 0;
  }
  .catchart {
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: 11.5px;
  }
  .resetdlg {
    width: min(460px, calc(100vw - 32px));
  }
  .rrow {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 4px 0;
    font-size: 12px;
  }
  .rrow small {
    display: block;
  }
  .danger {
    border-color: var(--danger);
    background: var(--danger);
  }
  .prof {
    overflow: hidden;
    font-size: 12px;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
