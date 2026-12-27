<!-- Explorer: the folder's recordings and the open file's channels in one tree (folder → file → channel). Rows
     select first: a click selects a row and shows its actions beside the name; double-click or Enter opens a file,
     and a channel's checkbox plots it in the selected pane. The title row opens a folder or a recording and expands
     or collapses everything; the filter matches files and channels (a regex with .*); the open-files strip closes
     them. The folder is only read. -->
<script lang="ts">
  import { live, stateOf } from '../live.svelte';
  import { tick, untrack } from 'svelte';
  import { type Group, groupChannels, overrideKey } from '../groups';
  import { ICON } from '../icons';
  import { chBase, chCss, chName, chUnit } from '../display.svelte';
  import { movePanel, setPanelOpen, setSetting, settings, sideOf } from '../settings.svelte';
  import { endPanelDrag, startPanelDrag } from '../panels.svelte';
  import { addChannels, newPaneBelowSelected, newPaneEach, note, removeChannels, removeChannelsFrom, stack, toggleChannel, undoable } from '../stack.svelte';
  import { tabs } from '../tabs.svelte';
  import { actions, type FolderEntry, ui, viewLocked } from '../ui.svelte';
  import Alignment from './Alignment.svelte';
  import CheckBadge from './CheckBadge.svelte';
  import { failingChannels } from '../checks.svelte';
  import Menu, { type MenuItem } from './Menu.svelte';

  let q = $state('');
  let regex = $state(false);
  let sel = $state<string | null>(null);
  /** Channels picked together (Ctrl/Cmd-click, Shift-click a range, Ctrl+A); `sel` is the one last clicked. */
  let picked = $state<number[]>([]);
  /** Where a Shift-click's range starts: the channel last clicked or ticked (its box plots it without selecting it). */
  let anchorCh: number | null = null;
  let fmenu = $state<null | { at: { x: number; y: number }; path: string; layouts?: boolean; each?: boolean; paths?: string[]; tab?: boolean }>(null);
  /** The right-click menu of several channels picked together (one channel's is the app's channel menu). */
  let smenu = $state<null | { at: { x: number; y: number }; chs: number[] }>(null);
  /** A folder row's right-click menu. */
  let dmenu = $state<null | { at: { x: number; y: number }; path: string }>(null);
  /** The system's file manager, by name (the app has one to show a file or folder in; a browser tab and an export don't). */
  const SHOW_FOLDER = /Mac/.test(navigator.platform) ? 'Show in Finder' : /Win/.test(navigator.platform) ? 'Show in File Explorer' : 'Open in file manager';
  const canReveal = !ui.browserOnly && !ui.viewer;
  const dirItems = (path: string): MenuItem[] => [{ label: 'File stats', note: 'every file in it, side by side', data: { dm: 'stats' }, run: () => actions.openFileStats('folder', [path]) }, { label: SHOW_FOLDER, data: { dm: 'reveal' }, run: () => actions.revealPath(path) }];
  function dirMenu(e: MouseEvent, path: string) {
    if (!canReveal) return;
    e.preventDefault();
    e.stopPropagation();
    fmenu = null;
    dmenu = { at: { x: e.clientX, y: e.clientY }, path };
  }
  /** Categories picked together (Cmd/Ctrl-click adds one, Shift-click a range): their channels are the channels picked (D-ui-09). */
  let pickedCats = $state<string[]>([]);
  /** A category's click: plain opens or closes it and selects it (its channels are the ones the selection bar acts on,
   * as the prototype's); Cmd/Ctrl picks it with the others, Shift a range. Returns whether it was a pick. */
  function clickCat(e: MouseEvent, name: string, visible: Group[]): boolean {
    anchorCh = null;
    if (!(e.metaKey || e.ctrlKey || e.shiftKey)) {
      pickedCats = settings.clickMode === 'act' ? [] : [name];
      picked = pickedCats.length ? catChans(visible, pickedCats) : [];
      sel = null;
      pickedFiles = [];
      return false;
    }
    if (e.shiftKey && pickedCats.length) {
      const names = visible.map((g) => g.name);
      const a = names.indexOf(pickedCats[pickedCats.length - 1]);
      const b = names.indexOf(name);
      pickedCats = a >= 0 && b >= 0 ? names.slice(Math.min(a, b), Math.max(a, b) + 1) : [name];
    } else pickedCats = pickedCats.includes(name) ? pickedCats.filter((n) => n !== name) : [...pickedCats, name];
    picked = catChans(visible, pickedCats);
    sel = null;
    pickedFiles = [];
    return true;
  }
  /** The channels these categories show (the filter's). */
  const catChans = (visible: Group[], names: string[]) => visible.filter((g) => names.includes(g.name)).flatMap((g) => g.chs.filter((ch) => chanMatch(ui.channels[ch]) || matcher.test(ui.file)));
  /** A category's right-click: it is selected (unless it is one of the categories picked) and the menu acts on its channels. */
  function catMenu(e: MouseEvent, name: string, visible: Group[]) {
    e.preventDefault();
    e.stopPropagation();
    if (!pickedCats.includes(name)) {
      pickedCats = [name];
      picked = catChans(visible, pickedCats);
      sel = null;
    }
    if (picked.length) smenu = { at: { x: e.clientX, y: e.clientY }, chs: picked };
  }
  /** A drop of channels on a category row moves them into it (kept per file, by channel name; Undo puts them back). */
  let catOver = $state<string | null>(null);
  /** Sets these channels' categories (undefined: back to the file's own), leaving the others as they are now. */
  function setCats(m: Record<string, string | undefined>) {
    const out = { ...settings.catOverride };
    for (const [k, v] of Object.entries(m)) if (v == null) delete out[k];
    else out[k] = v;
    setSetting('catOverride', out);
  }
  function dropOnCat(e: DragEvent, cat: string) {
    catOver = null;
    const raw = e.dataTransfer?.getData('application/x-tlm-channels');
    if (!raw) return;
    e.preventDefault();
    const chs = (JSON.parse(raw) as number[]).filter((ch) => ui.channels[ch]);
    const keys = chs.map((ch) => overrideKey(ui.path, ui.channels[ch].name));
    const before = Object.fromEntries(keys.map((k) => [k, settings.catOverride[k] as string | undefined]));
    const after = Object.fromEntries(keys.map((k) => [k, cat]));
    setCats(after);
    // one step in the Undo history (⌘Z steps back through moves one by one, as with panes)
    const back = undoable(() => setCats(before), () => setCats(after));
    note(`Moved ${chs.length === 1 ? ui.channels[chs[0]].name : `${chs.length} channels`} to ${cat}.`, back);
  }
  /** Files picked together (Cmd/Ctrl-click, Shift-click a range) to open or close at once. */
  let pickedFiles = $state<string[]>([]);

  const matcher = $derived.by(() => {
    const t = q.trim();
    if (!t) return { ok: true, test: (_: string) => true };
    if (regex) {
      try {
        const r = new RegExp(t, 'i');
        return { ok: true, test: (s: string) => r.test(s) };
      } catch {
        return { ok: false, test: (_: string) => true };
      }
    }
    const low = t.toLowerCase();
    return { ok: true, test: (s: string) => s.toLowerCase().includes(low) };
  });

  const isOpen = (path: string) => path === ui.path;
  /** Channels used by a failing check on the open file. */
  const failing = $derived(ui.path ? failingChannels(ui.path) : new Map());
  const inTab = (path: string) => tabs.list.some((t) => t.path === path) || ui.slots.some((s) => s.path === path);
  /** A live source's state word (Streaming, Paused, Stopped, Ended), by its id in the core. */
  const WORD = { streaming: 'Streaming', paused: 'Paused', stopped: 'Stopped', ended: 'Ended', reconnecting: 'Reconnecting' } as const;
  const stateById = (id: number) => {
    const c = live.cards.find((x) => x.file === id);
    return c ? stateOf(c.health, c.stopped) : null;
  };
  const frontState = $derived.by(() => {
    const c = live.cards.find((x) => x.key === tabs.active && x.primary);
    return c ? stateOf(c.health, c.stopped) : null;
  });
  const slotOf = (path: string) => ui.slots.find((s) => s.path === path);
  /** An open file's channels that the filter shows (all of them when its name matches), for its row's actions. */
  const fileChans = (path: string, name: string, tab = false) => {
    // the tab's own row (a tab of several files) is every file's channels (owner's 6.2 note, Dec 14)
    const s = ui.slots.length > 1 && !tab ? slotOf(path) : undefined;
    const all = s ? Array.from({ length: s.count }, (_, k) => s.first + k) : ui.channels.map((_, k) => k);
    return all.filter((ch) => chanMatch(ui.channels[ch]) || matcher.test(name));
  };
  /** How a file of the tab is aligned to file 1, in words. */
  const alignWord = (sl: (typeof ui.slots)[number]) =>
    ({ starts: 'starts aligned', clock: 'same clock', timesrc: 'time channel', xcorr: 'correlated', events: 'events', sync: 'sync points', manual: 'offset', plugin: sl.align.plugin ?? 'plugin' })[sl.align.method];
  /** The file whose Alignment is showing (its slot number). */
  let alignOpen = $state<number | null>(null);
  /** Opens file `slot`'s Alignment under the tab's row, unfolding that row's list if it was folded, and brings it into
   * view with focus on its first control (owner, Dec 3: from file 2's own row it opened out of sight, or not at all). */
  async function showAlign(slot: number) {
    if (fileShut(ui.path)) toggleFile(ui.path);
    alignOpen = slot;
    await tick();
    const box = document.querySelector<HTMLElement>(`#explorer [data-align="${slot}"]`);
    box?.scrollIntoView({ block: 'nearest' });
    box?.querySelector<HTMLElement>('select, input, button')?.focus({ preventScroll: true });
  }
  /** The open files, each with the tab a click brings forward (its file tab, else a layout shown on it). */
  const openFiles = $derived.by(() => {
    const name = (path: string) => path.split(/[\\/]/).pop() ?? path;
    const out = [...new Set(tabs.list.filter((t) => !t.report && !t.stats).map((t) => t.path))].map((path) => {
      const on = tabs.list.filter((t) => t.path === path);
      const tab = on.find((t) => !t.ws) ?? on[0];
      return { path, name: tab.live ? tab.name : name(path), tab, front: on.some((t) => t.key === tabs.active) };
    });
    // the other files of the tab in front (Add to tab, Open together) are open too: listed after it, a click shows the tab
    const front = tabs.list.find((t) => t.key === tabs.active);
    if (front) for (const s of ui.slots) if (s.slot > 1 && !out.some((f) => f.path === s.path)) out.push({ path: s.path, name: front.live ? s.name : name(s.path), tab: front, front: true });
    return out;
  });
  /** A file shows when its name, or (the open one) one of its channels, matches. */
  /** A channel shows when its name, unit or category matches. */
  const chanMatch = (ch: { name: string; unit?: string | null }) => matcher.test(ch.name) || matcher.test(ch.unit ?? '') || matcher.test(catOf(ch.name));
  const listed = (f: FolderEntry) => f.openable !== false || settings.exShowAll;
  const fileShown = (f: FolderEntry) => listed(f) && ((!settings.exOnlyOpen || inTab(f.path)) && matcher.test(f.name) || (isOpen(f.path) && ui.channels.some(chanMatch)));
  /** Files the app can't open that are left out of the list. */
  const hidden = $derived.by(() => {
    let n = 0;
    const walk = (d: FolderEntry | null) => d?.children.forEach((c) => (c.dir ? walk(c) : c.openable === false && !settings.exShowAll && n++));
    walk(ui.folder);
    return n;
  });
  /** Files the filter or "only the open files" leaves out of the list, each counted (Explorer says so under the tree:
   *  a file hidden by a forgotten filter looked removed, owner Dec 3). */
  const leftOut = $derived.by(() => {
    const n = { filter: 0, open: 0 };
    const walk = (d: FolderEntry | null) =>
      d?.children.forEach((c) => {
        if (c.dir) return walk(c);
        if (!listed(c) || fileShown(c)) return;
        if (settings.exOnlyOpen && !inTab(c.path)) n.open++;
        else n.filter++;
      });
    walk(ui.folder);
    return n;
  });
  const dirShown = (d: FolderEntry): boolean => d.children.some((c) => (c.dir ? dirShown(c) : fileShown(c)));
  // a filter opens every folder with a match, and a click still folds one: the folds made while filtering last until the
  // filter changes, and leave the saved ones alone (owner, Dec 3: a folder wouldn't collapse with a filter on)
  let filterShut = $state<string[]>([]);
  let shutFor = '';
  $effect(() => {
    if (q.trim() !== shutFor) ((shutFor = q.trim()), (filterShut = []));
  });
  const expanded = (path: string) => (q.trim() ? !filterShut.includes(path) : settings.exExpanded.includes(path));
  function toggle(path: string) {
    if (q.trim()) {
      filterShut = filterShut.includes(path) ? filterShut.filter((x) => x !== path) : [...filterShut, path];
      return;
    }
    const set = new Set(settings.exExpanded);
    if (set.has(path)) set.delete(path);
    else set.add(path);
    setSetting('exExpanded', [...set]);
  }
  function allDirs(d: FolderEntry | null, out: string[] = []): string[] {
    if (!d) return out;
    for (const c of d.children) {
      if (c.dir) {
        out.push(c.path);
        allDirs(c, out);
      } else if (isOpen(c.path)) out.push(c.path);
    }
    return out;
  }
  /** The front file isn't in the folder Explorer shows (opened with Open…, or dropped): it is listed on its own. */
  const outsideFolder = $derived.by(() => {
    if (!ui.folder || !ui.file || !ui.path) return false;
    const has = (d: FolderEntry): boolean => d.children.some((c) => (c.dir ? has(c) : c.path === ui.path));
    return !has(ui.folder);
  });
  /** The open file shows in the tree: the folders on its way open when it opens. */
  $effect(() => {
    const path = ui.path;
    const way: string[] = [];
    const find = (d: FolderEntry | null): boolean => !!d?.children.some((c) => (c.dir ? find(c) && !!way.push(c.path) : c.path === path));
    if (!path || !find(ui.folder)) return;
    // only when the file or the folder changes: folding its folder by hand afterwards sticks
    untrack(() => {
      const shut = way.filter((d) => !settings.exExpanded.includes(d));
      if (shut.length) setSetting('exExpanded', [...settings.exExpanded, ...shut]);
    });
  });
  /** The folders holding an open file (Collapse all keeps them open, as the prototype's). */
  function openWays(): string[] {
    const out: string[] = [];
    const walk = (d: FolderEntry | null, up: string[]) =>
      d?.children.forEach((c) => (c.dir ? walk(c, [...up, c.path]) : inTab(c.path) && out.push(...up)));
    walk(ui.folder, []);
    return [...new Set(out)];
  }
  /** A file's own row in a tab of several files folds on its own (owner, Dec 3); its key in `exFilesShut`. */
  const slotKey = (sl: { slot: number; path: string }) => `slot:${sl.slot}:${sl.path}`;
  /** A file's categories in a tab of several files: its own channels grouped as its own tab would (by its names without
   *  the tab's `·n`), numbered in the tab's channels. */
  const slotGroups = (sl: { first: number; count: number; path: string }): Group[] =>
    groupChannels(sl.path, ui.channels.slice(sl.first, sl.first + sl.count).map((c) => ({ ...c, name: c.name.replace(/·\d+$/, '') }))).map((g) => ({ ...g, chs: g.chs.map((k) => k + sl.first) }));
  /** Every category's fold key of the tab in front: the file's, or each file's in a tab of several. */
  const allCatKeys = () => (ui.slots.length > 1 ? ui.slots.flatMap((sl) => slotGroups(sl).map((g) => `${sl.path}\u0000${g.name}`)) : groups.map((g) => g.name));
  const collapseAll = () => (setSetting('exExpanded', openWays()), setSetting('exFilesShut', [...openFiles.map((f) => f.path), ...ui.slots.map(slotKey)]), setSetting('exCatClosed', [...new Set([...settings.exCatClosed, ...allCatKeys()])]));
  /** A file's channels are folded away (a filter shows them anyway). */
  const fileShut = (path: string) => !q.trim() && settings.exFilesShut.includes(path);
  function toggleFile(path: string) {
    const rest = settings.exFilesShut.filter((p) => p !== path);
    setSetting('exFilesShut', settings.exFilesShut.includes(path) ? rest : [...rest, path]);
  }
  const closed = $derived(settings.panelsClosed.includes('explorer'));
  const otherSide = $derived(sideOf('explorer') === 'left' ? 'right' : 'left');
  const catOf = (name: string) => groups.find((g) => g.chs.some((ch) => ui.channels[ch]?.name === name))?.name ?? '';
  /** the folder menu and the ⋯ menu, by the button that opened each */
  let fold = $state<HTMLElement | null>(null);
  let more = $state<HTMLElement | null>(null);
  /** The channels the actions below act on: the picked ones, else the selected row. */
  const targets = $derived(picked.length > 1 || pickedCats.length ? picked : sel?.startsWith('ch:') ? [Number(sel.slice(3))] : []);
  const groups = $derived(groupChannels(ui.path, ui.channels));
  const categorised = $derived(settings.exCategories && groups.length > 1);
  /** The channel rows in the order they show. */
  const shownChans = $derived(
    categorised ? groups.filter((g) => !settings.exCatClosed.includes(g.name)).flatMap((g) => g.chs.filter((ch) => chanMatch(ui.channels[ch]))) : ui.channels.flatMap((c, ch) => (chanMatch(c) ? [ch] : [])),
  );
  /** The channel rows as drawn, in order: what a filter shows (a file whose name matches shows every channel) and what
   * folded categories hide, by the same markup that draws them. */
  const chanRows = () => [...document.querySelectorAll<HTMLElement>('#explorer .row.chan')].map((r) => Number(r.dataset.ch));
  function clickChan(e: MouseEvent, ch: number) {
    const id = `ch:${ch}`;
    pickedCats = [];
    const rows = e.shiftKey ? chanRows() : [];
    const [a, b] = [anchorCh === null ? -1 : rows.indexOf(anchorCh), rows.indexOf(ch)];
    if (e.metaKey || e.ctrlKey) {
      const cur = picked.length ? picked : sel?.startsWith('ch:') ? [Number(sel.slice(3))] : [];
      picked = cur.includes(ch) ? cur.filter((c) => c !== ch) : [...cur, ch];
    } else if (e.shiftKey && a >= 0 && b >= 0) {
      picked = rows.slice(Math.min(a, b), Math.max(a, b) + 1);
    } else if (e.shiftKey) {
      // nothing to start from (no channel clicked yet, or a category, a file or Esc since): this row, and the next range starts here
      picked = [];
    } else {
      picked = [];
      if (settings.clickMode === 'act') toggleChannel(ch);
    }
    if (!(e.shiftKey && a >= 0 && b >= 0)) {
      sel = id;
      anchorCh = ch;
    }
    pickedFiles = [];
  }
  /** A click on a file row: selects it; Cmd/Ctrl adds or takes it out of the files picked, Shift picks a range. */
  function clickFile(e: MouseEvent, path: string) {
    picked = [];
    anchorCh = null;
    pickedCats = [];
    if (e.metaKey || e.ctrlKey) {
      const cur = pickedFiles.length ? pickedFiles : sel && !sel.startsWith('ch:') ? [sel] : [];
      pickedFiles = cur.includes(path) ? cur.filter((p) => p !== path) : [...cur, path];
    } else if (e.shiftKey && sel && !sel.startsWith('ch:')) {
      const rows = [...document.querySelectorAll<HTMLElement>('#explorer .row.file:not(.cant)')].map((r) => r.dataset.path!);
      const [a, b] = [rows.indexOf(sel), rows.indexOf(path)];
      if (a >= 0 && b >= 0) pickedFiles = rows.slice(Math.min(a, b), Math.max(a, b) + 1);
    } else {
      pickedFiles = [];
      if (settings.clickMode === 'act') actions.openPath(path);
    }
    if (!e.shiftKey) sel = path;
  }
  const filesOpen = $derived(pickedFiles.filter(inTab));
  function treeKey(e: KeyboardEvent) {
    if (pickedFiles.length > 1 && (e.key === 'Escape' || e.key === 'Enter')) {
      e.preventDefault();
      e.stopPropagation();
      if (e.key === 'Enter') actions.openPaths(pickedFiles.filter(listedPath));
      pickedFiles = [];
      return;
    }
    if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'a' && ui.file) {
      e.preventDefault();
      picked = [...new Set(chanRows())];
    } else if (e.key === 'Escape' && picked.length) {
      e.stopPropagation();
      picked = [];
      pickedCats = [];
      anchorCh = null;
    }
  }
  function dragChan(e: DragEvent, ch: number) {
    const chs = picked.length > 1 && picked.includes(ch) ? picked : [ch];
    e.dataTransfer?.setData('application/x-tlm-channels', JSON.stringify(chs));
    e.dataTransfer?.setData('text/plain', chs.map((c) => ui.channels[c]?.name).join(', '));
  }
  /** Channel rows near Explorer's view (600 px either side); past 150 channels the rest are drawn as empty rows of the same
   *  height (the first 60 are drawn until the observer says which are near). Every
   *  row drawn in full made each change of the panes update hundreds of rows for a file of 773 channels ("pane 3" became
   *  "pane 2" on each): closing a pane took 0.8 s in the real window, 0.16 s with this (owner, Dec 2). */
  let near = $state(new Set<number>(Array.from({ length: 60 }, (_, k) => k)));
  let io: IntersectionObserver | null = null;
  function watchRow(node: HTMLElement) {
    if (typeof IntersectionObserver === 'undefined' || ui.channels.length <= 150) return;
    io ??= new IntersectionObserver(
      (es) => {
        const next = new Set(near);
        for (const e of es) {
          const ch = Number((e.target as HTMLElement).dataset.ch);
          if (e.isIntersecting) next.add(ch);
          else next.delete(ch);
        }
        if (next.size !== near.size || [...next].some((c) => !near.has(c))) near = next;
      },
      { root: node.closest('.tree'), rootMargin: '600px 0px' },
    );
    io.observe(node);
    return { destroy: () => io?.unobserve(node) };
  }
  /** Rows are drawn in full for a short list, or where no observer can say (a page without one). */
  const drawn = (ch: number) => ui.channels.length <= 150 || typeof IntersectionObserver === 'undefined' || near.has(ch);

  /** Each plotted channel's panes (numbered from 1), worked out once per change of the panes: a row asking the panes
   *  for itself made a file of 773 channels in a table of all of them read 773 × 773 channels a render (owner, Dec 1). */
  const paneMap = $derived.by(() => {
    const m = new Map<number, number[]>();
    stack.panes.forEach((p, i) => {
      for (const ch of p.channels) {
        const l = m.get(ch);
        if (!l) m.set(ch, [i + 1]);
        else if (l[l.length - 1] !== i + 1) l.push(i + 1);
      }
    });
    return m;
  });
  const selSet = $derived(new Set(stack.panes[stack.sel]?.channels ?? []));
  const pickedSet = $derived(new Set(picked));
  const plottedAnywhere = (ch: number) => paneMap.has(ch);
  /** Channels in the order Explorer lists them (what "One pane each" keeps). */
  const inOrder = (chs: number[]) => {
    const at = (ch: number) => (shownChans.includes(ch) ? shownChans.indexOf(ch) : shownChans.length + ch);
    return [...chs].sort((a, b) => at(a) - at(b));
  };
  /** The selection bar's One pane each button, by the arrangement Settings picks. */
  const EACH_TIP = { grid: 'One pane each, in a grid', row: 'One pane each, in a row', stacked: 'One pane each, stacked' } as const;
  /** The file a channel belongs to in a tab of several files (its slot), else the one file. */
  const fileOfCh = (ch: number) => ui.slots.find((s) => ch >= s.first && ch < s.first + s.count)?.slot ?? 1;
  /** Whether these are one or two channels of the same file (the bar offers Derive… for them, as the prototype's). */
  const deriveFits = (chs: number[]) => chs.length >= 1 && chs.length <= 2 && chs.every((c) => fileOfCh(c) === fileOfCh(chs[0]));
  /** What can be done with several channels: the selection bar's actions and more (One pane each, Remove from every
   * pane, Derive… across files), in a menu. */
  const selItems = (chs: number[], at = smenu?.at ?? { x: 0, y: 0 }): MenuItem[] => [
    { heading: `${chs.length} channels` },
    { label: `Add to pane ${stack.sel + 1}`, data: { sm: 'add' }, run: () => addChannels(chs) },
    { label: 'Open in a new chart', data: { sm: 'chart' }, run: () => newPaneBelowSelected(chs) },
    { label: 'Open in a new table', data: { sm: 'table' }, run: () => newPaneBelowSelected(chs, 'table') },
    { label: 'One pane each, stacked', note: 'a chart for each, in this order', data: { sm: 'each' }, run: () => newPaneEach(inOrder(chs)) },
    { label: 'One pane each, in a row', note: 'side by side, four at most a row', data: { sm: 'eachrow' }, run: () => newPaneEach(inOrder(chs), 'row') },
    { label: 'One pane each, in a grid', note: 'left to right, then down', data: { sm: 'eachgrid' }, run: () => newPaneEach(inOrder(chs), 'grid') },
    { sep: true },
    { label: 'Move to a category…', data: { sm: 'cat' }, disabled: !chs.every((c) => fileOfCh(c) === fileOfCh(chs[0])), tip: chs.every((c) => fileOfCh(c) === fileOfCh(chs[0])) ? undefined : 'Pick channels of one file', run: () => actions.categoryDialog(chs, at.x, at.y) },
    { label: 'Derive…', data: { sm: 'derive' }, disabled: chs.length > 2, tip: chs.length > 2 ? 'Pick one or two channels to derive from' : undefined, run: () => actions.deriveOpen(chs) },
    ...(chs.some(inSel) ? [{ label: `Remove from pane ${stack.sel + 1}`, data: { sm: 'remove-pane' }, run: () => removeChannelsFrom(stack.sel, chs) }] : []),
    { label: 'Remove from every pane', data: { sm: 'remove' }, disabled: !chs.some(plottedAnywhere), run: () => removeChannels(chs) },
  ];
  /** A right-click on one of several picked channels acts on them all; otherwise the channel's own menu opens. */
  function chanMenu(e: MouseEvent, ch: number) {
    if (!(picked.length > 1 && picked.includes(ch))) return;
    e.preventDefault();
    e.stopPropagation();
    smenu = { at: { x: e.clientX, y: e.clientY }, chs: picked };
  }
  const elsewhere = (ch: number) => (inSel(ch) ? [] : (paneMap.get(ch) ?? []));
  const listedPath = (path: string) => !unopenable.has(path);
  /** The folder's CSV, TSV, TXT, HDF5 and MAT files (what Import all sets up). */
  const csvFiles = $derived.by(() => {
    const out: string[] = [];
    const walk = (d: FolderEntry | null) => d?.children.forEach((c) => (c.dir ? walk(c) : /\.(csv|tsv|txt|h5|hdf5|hdf|he5|mat)$/i.test(c.name) && c.openable !== false && out.push(c.path)));
    walk(ui.folder);
    return out;
  });
  /** Binary files no descriptor names (the form opens for them). */
  const needsDesc = $derived.by(() => {
    const out = new Set<string>();
    const walk = (d: FolderEntry | null) => d?.children.forEach((c) => (c.dir ? walk(c) : c.needsDescriptor && out.add(c.path)));
    walk(ui.folder);
    return out;
  });
  // the listing opens no file: the binary files nothing names are looked into once their folder is open here, in the
  // background (Windows, Dec 3: a big folder listed far slower than the system's file manager)
  $effect(() => {
    const out: string[] = [];
    const walk = (d: FolderEntry) => d.children.forEach((c) => (c.dir ? expanded(c.path) && walk(c) : c.sniff && out.push(c.path)));
    if (ui.folder) walk(ui.folder);
    if (out.length) untrack(() => actions.sniffFiles(out));
  });
  const unopenable = $derived.by(() => {
    const out = new Set<string>();
    const walk = (d: FolderEntry | null) => d?.children.forEach((c) => (c.dir ? walk(c) : c.openable === false && out.add(c.path)));
    walk(ui.folder);
    return out;
  });
  /** `tab`: the tab's own row in a tab of several files, whose channel actions are for every file. */
  function fileMenu(e: MouseEvent, path: string, tab = false) {
    e.preventDefault();
    // right-click on one of several picked files: the menu is for all of them
    if (pickedFiles.length > 1 && pickedFiles.includes(path)) {
      fmenu = { at: { x: e.clientX, y: e.clientY }, path, paths: pickedFiles.filter(listedPath) };
      return;
    }
    sel = path;
    fmenu = { at: { x: e.clientX, y: e.clientY }, path, ...(tab ? { tab } : {}) };
  }
  /** The menu of several picked files (Open each with layout ▸ is the app's; the layouts are listed by name). */
  const manyItems = (paths: string[]): MenuItem[] => {
    const done = (run: () => void) => () => (run(), (pickedFiles = []));
    const any = settings.workspaces.length || ui.shared.some((v) => v.ws);
    return [
      { label: 'Open', data: { fm: 'many-open' }, run: done(() => actions.openPaths(paths)) },
      { label: 'Open together', data: { fm: 'many-together' }, run: done(() => actions.openTogether(paths)) },
      { label: 'Open each with layout ▸', data: { fm: 'many-withlayout' }, disabled: !any, keep: true, run: () => (fmenu = { ...fmenu!, layouts: true }) },
      ...(ui.browserOnly ? [] : [{ label: 'File stats', note: 'these files, side by side', data: { fm: 'many-stats' }, run: done(() => actions.openFileStats('files', paths)) } as MenuItem]),
    ];
  };
  const manyLayoutItems = (paths: string[]): MenuItem[] => {
    const one = (name: string, shared?: string): MenuItem => ({ label: name, data: { fmlayout: shared ?? name }, run: () => (actions.openEachWithLayout(paths, name, shared), (pickedFiles = [])) });
    const mine = settings.workspaces.map((w) => one(w.name));
    const theirs = ui.shared.flatMap((v) => (v.ws ? [one(v.ws.name, v.file)] : []));
    return [
      { label: 'Back', data: { fm: 'layouts-back' }, run: () => (fmenu = { ...fmenu!, layouts: false }) } as MenuItem,
      ...(mine.length ? [{ heading: 'Your layouts' } as MenuItem, ...mine] : []),
      ...(theirs.length ? [{ heading: 'Shared in this folder' } as MenuItem, ...theirs] : []),
    ];
  };
  /** The channels a layout names that this file lacks (known only for a file that is open; others say nothing). */
  const lacks = (path: string, panes: { channels?: string[] }[]): string[] => {
    const have = path === ui.path ? new Set(ui.channels.filter((_, k) => !ui.slots.length || k < (ui.slots[0]?.count ?? Infinity)).map((c) => c.name)) : null;
    if (!have) return [];
    return [...new Set(panes.flatMap((p) => p.channels ?? []).filter((n) => !/·\d+$/.test(n) && !have.has(n)))];
  };
  /** The layouts a file can open with: yours, then the folder's; one the file can't fill is greyed with what it needs. */
  const layoutItems = (path: string): MenuItem[] => {
    const one = (name: string, panes: { channels?: string[] }[], shared?: string): MenuItem => {
      const need = lacks(path, panes);
      return { label: name, meta: need.length ? `needs ${need.slice(0, 2).join(', ')}${need.length > 2 ? '…' : ''}` : undefined, data: { fmlayout: shared ?? name }, disabled: need.length > 0, run: () => actions.openWithLayout(path, name, shared) };
    };
    const mine = settings.workspaces.map((w) => one(w.name, w.panes));
    const theirs = ui.shared.flatMap((v) => (v.ws ? [one(v.ws.name, v.ws.panes, v.file)] : []));
    return [
      { label: 'Back', data: { fm: 'layouts-back' }, run: () => (fmenu = { ...fmenu!, layouts: false }) } as MenuItem,
      ...(mine.length ? [{ heading: 'Your layouts' } as MenuItem, ...mine] : []),
      ...(theirs.length ? [{ heading: 'Shared in this folder' } as MenuItem, ...theirs] : []),
      ...(mine.length || theirs.length ? [] : [{ label: 'No layouts yet', disabled: true, run: () => {} } as MenuItem]),
    ];
  };
  /** The channels of a file in the tab in front: its own in a tab of several files, else every channel; none if not there. */
  const chansOf = (path: string): number[] => {
    const s = ui.slots.length > 1 && !fmenu?.tab ? slotOf(path) : undefined;
    if (s) return Array.from({ length: s.count }, (_, k) => s.first + k);
    return path === ui.path ? ui.channels.map((_, k) => k) : [];
  };
  /** An open file's channels, as the ⋯ menu offers them for the list (owner, Dec 3: they belong on the file too). */
  const chanItems = (path: string): MenuItem[] => {
    const chs = chansOf(path);
    if (!chs.length) return [];
    const n = chs.length;
    return [
      { label: `Add all ${n} channel${n === 1 ? '' : 's'} to pane ${stack.sel + 1}`, data: { fm: 'addall' }, disabled: !stack.panes.length, run: () => addChannels(chs) },
      { label: 'Open them in a new chart', data: { fm: 'newchart' }, run: () => newPaneBelowSelected(chs) },
      { label: 'Open them in a new table', data: { fm: 'newtable' }, run: () => newPaneBelowSelected(chs, 'table') },
      // every channel of the file in a pane of its own, without picking them first (owner, rc.7 14.10)
      { label: 'One pane each ▸', data: { fm: 'each' }, disabled: n < 2, keep: true, run: () => (fmenu = { ...fmenu!, each: true }) },
      { sep: true },
    ];
  };
  /** One pane each ▸ for a file's channels: stacked, in a row or in a grid, in Explorer's order (over 16 asks first). */
  const eachItems = (path: string): MenuItem[] => {
    const chs = inOrder(chansOf(path));
    return [
      { label: 'Back', data: { fm: 'each-back' }, run: () => (fmenu = { ...fmenu!, each: false }) },
      { label: 'Stacked', note: 'a chart for each', data: { fm: 'each-stacked' }, run: () => newPaneEach(chs) },
      { label: 'In a row', note: 'side by side, four at most a row', data: { fm: 'each-row' }, run: () => newPaneEach(chs, 'row') },
      { label: 'In a grid', note: 'left to right, then down', data: { fm: 'each-grid' }, run: () => newPaneEach(chs, 'grid') },
    ];
  };
  const fileItemsAll = (path: string): MenuItem[] => [
    ...chanItems(path),
    { label: 'Open', data: { fm: 'open' }, disabled: isOpen(path), run: () => actions.openPath(path) },
    { label: 'Open with layout ▸', data: { fm: 'withlayout' }, disabled: !listedPath(path) || !(settings.workspaces.length || ui.shared.some((v) => v.ws)), keep: true, run: () => (fmenu = { ...fmenu!, layouts: true }) },
    { label: 'Open only this', data: { fm: 'only' }, disabled: !listedPath(path), run: () => actions.openOnly(path) },
    { label: 'Import settings…', data: { fm: 'import' }, disabled: !/\.(csv|tsv|txt|h5|hdf5|hdf|he5|mat)$/i.test(path), run: () => actions.importAgain(path) },
    { label: 'Format descriptor…', data: { fm: 'descriptor' }, disabled: /\.(csv|tsv|txt|tlm|parquet|h5|hdf5|hdf|he5|mat)$/i.test(path), run: () => actions.descriptorForm(path) },
    { label: ui.file && ui.path !== path ? `Compare with ${ui.file}` : 'Compare runs', data: { fm: 'compare' }, disabled: !ui.file || ui.path === path || !listedPath(path) || ui.slots.length > 1, run: () => actions.compare(ui.path, path) },
    // a file open in a tab of its own can join this one too; only one already in the tab in front can't (owner's 6.1, Dec 14)
    { label: 'Add to this tab', data: { fm: 'add' }, disabled: !ui.file || ui.path === path || ui.slots.some((s) => s.path === path) || !listedPath(path), run: () => actions.addToTab(path) },
    { label: 'Make primary', data: { fm: 'primary' }, disabled: !slotOf(path) || slotOf(path)!.slot === 1, run: () => actions.makePrimary(slotOf(path)!.slot) },
    { label: 'Alignment and channel prefix…', data: { fm: 'align' }, disabled: !slotOf(path) || slotOf(path)!.slot === 1, run: () => void showAlign(slotOf(path)!.slot) },
    // the OS opens the file with its default app (to look at the raw data; owner, v1): the app asks, it runs nothing itself
    { label: 'Open with its default app', data: { fm: 'system' }, run: () => actions.openWithSystem(path) },
    ...(canReveal ? [{ label: SHOW_FOLDER, data: { fm: 'reveal' }, run: () => actions.revealPath(path) }] : []),
    ...(ui.viewer ? [] : [{ label: 'Close this file', data: { fm: 'close' }, disabled: !inTab(path), run: () => (slotOf(path) && !ui.slots.every((x) => x.path === path) ? actions.closeSlot(slotOf(path)!.slot) : actions.closePath(path)) },
    { label: 'Close all files', data: { fm: 'closeall' }, disabled: !tabs.list.length, run: actions.closeFile }]),
  ];
  /** A browser tab can't show a file in the file manager. */
  const fileItems = (path: string): MenuItem[] => fileItemsAll(path).filter((it) => !(ui.browserOnly && 'data' in it && it.data?.fm === 'system'));
  const inSel = (ch: number) => selSet.has(ch);
  const addShownTip = $derived(shownChans.length ? `Add ${q.trim() ? `the ${shownChans.length} matching` : `all ${shownChans.length}`} channels to pane ${stack.sel + 1}` : 'No channels shown');

  /** Enter or Space on a row itself: on one of its buttons they press that button. */
  const rowPress = (e: KeyboardEvent) => e.target === e.currentTarget && (e.key === 'Enter' || e.key === ' ');
  function key(e: KeyboardEvent, row: { kind: 'file'; path: string } | { kind: 'chan'; ch: number }) {
    if (row.kind === 'file' && isOpen(row.path) && (e.key === 'ArrowLeft' || e.key === 'ArrowRight')) {
      e.preventDefault();
      if ((e.key === 'ArrowLeft') !== fileShut(row.path)) toggleFile(row.path);
      return;
    }
    if (!rowPress(e)) return;
    // several files picked: Enter opens them all (the tree's handler)
    if (row.kind === 'file' && pickedFiles.length > 1) return;
    e.preventDefault();
    if (row.kind === 'file') actions.openPath(row.path);
    else toggleChannel(row.ch);
  }
</script>

<div class="explorer" id="explorer">
  <div class="phd" role="presentation" draggable="true" ondragstart={(e) => startPanelDrag(e, 'explorer')} ondragend={endPanelDrag}>
    <button class="phtog" id="exToggle" aria-expanded={!closed} aria-label="Explorer panel" data-tip="Collapse or expand this panel" onclick={() => setPanelOpen('explorer', closed)}><span class="chv" class:shut={closed}>{@html ICON.chev}</span>Explorer</button><span class="spacer"></span>
    <button class="ibtn exall" id="exAddShown" aria-label={addShownTip} disabled={!ui.file || !shownChans.length || viewLocked()} data-tip={viewLocked() ? 'Unlock to change panes' : addShownTip} onclick={() => addChannels(shownChans)}>{@html ICON.add}</button>
    <button class="ibtn exall" id="exCats" aria-label="Show categories" aria-pressed={settings.exCategories} data-tip={settings.exCategories ? 'Showing categories. Click for a flat list' : 'Showing a flat list. Click to group channels into categories'} onclick={() => setSetting('exCategories', !settings.exCategories)}>{@html ICON.cats}</button>
    <button class="ibtn exall" id="exDerive" aria-label="New derived channel" disabled={!ui.file || ui.viewer} data-tip={ui.viewer ? 'Derived channels are made in the app' : "New derived channel: compute one from this file's channels"} onclick={() => actions.deriveOpen(picked.length ? picked : sel?.startsWith('ch:') ? [+sel.slice(3)] : [])}>ƒ</button>
    <span class="exsep" aria-hidden="true"></span>
    <button class="ibtn exall" id="onlyOpen" aria-label="Show only open files" aria-pressed={settings.exOnlyOpen} data-tip={settings.exOnlyOpen ? 'Showing only the open files. Click to list every file' : 'List only the open files'} onclick={() => setSetting('exOnlyOpen', !settings.exOnlyOpen)}>{@html ICON.onlyOpen}</button>
    <button class="ibtn exall" id="treeExpand" aria-label="Expand all" data-tip="Expand all folders and channel groups" onclick={() => (setSetting('exExpanded', allDirs(ui.folder)), setSetting('exFilesShut', []), setSetting('exCatClosed', settings.exCatClosed.filter((k) => !allCatKeys().includes(k))))}>{@html ICON.expand}</button>
    <button class="ibtn exall" id="treeCollapse" aria-label="Collapse all" data-tip="Collapse all channel groups, and the folders without an open file" onclick={collapseAll}>{@html ICON.collapse}</button>
    <button class="ibtn pmove" id="swapSides" data-pmove aria-label="Move Explorer to the {otherSide} sidebar" data-tip="Move to the {otherSide} sidebar" onclick={() => movePanel('explorer', otherSide)}>{@html ICON.swap}</button>
  </div>
  <div class="exbody" hidden={closed}>
  <div class="exrow">
    {#if ui.viewer}
      <span class="exfolder viewer" data-tip="This is an export: it holds what was chosen when it was made">{@html ICON.folder}<span>Export</span></span>
    {:else if ui.folder}
      <button class="exfolder" id="exFolder" aria-haspopup="menu" aria-expanded={!!fold} data-tip="Folders: open a folder of recordings, expand or collapse, close all files" onclick={(e) => ((more = null), (fold = fold ? null : (e.currentTarget as HTMLElement)))}>{@html ICON.folder}<span>{ui.folder.name}</span>{@html ICON.chev}</button>
    {:else if !ui.canFolder}
      <span class="exfolder viewer" data-tip="This browser can't open folders: choose files, or drop them on the page">{@html ICON.folder}<span>This browser</span></span>
    {:else}
      <button class="exfolder" id="exFolder" data-tip="Open a folder of recordings (only read)" onclick={actions.openFolder}>{@html ICON.folder}<span>Open folder</span></button>
    {/if}
    <label class="exfilter">
      <input type="search" placeholder="Filter" aria-label="Filter files and channels" aria-invalid={!matcher.ok} bind:value={q} />
      <button class="rx" aria-pressed={regex} aria-label="Regular expression" data-tip="Regular expression" onclick={() => (regex = !regex)}>.*</button>
    </label>
    <button class="ibtn" id="exMore" aria-haspopup="menu" aria-label="Explorer actions" data-tip="Add all, open in a new pane, categories" aria-expanded={!!more} onclick={(e) => ((fold = null), (more = more ? null : (e.currentTarget as HTMLElement)))}>{@html ICON.more}</button>
  </div>

  {#if tabs.list.length}
    <div class="exopen">
      <div class="exoh">
        <span>Open · {openFiles.length}</span><span class="spacer"></span>
        {#if !ui.viewer}<button class="linkbtn" id="closeAll" onclick={actions.closeFile}>Close all</button>{/if}
      </div>
      <div class="exol" id="openFiles">
        {#each openFiles as f (f.path)}
          <span class="ofile" class:on={f.front} data-tip={f.path}>
            <button class="ofnm" onclick={() => actions.showTab(f.tab.key)}>{f.name}</button>{#if !ui.viewer}<button
              class="ofx"
              aria-label="Close {f.name}"
              onclick={() => ((slotOf(f.path)?.slot ?? 1) > 1 ? actions.closeSlot(slotOf(f.path)!.slot) : actions.closePath(f.path))}>{@html ICON.close}</button
            >{/if}
          </span>
        {/each}
      </div>
    </div>
  {/if}

  {#if ui.listing}
    <p class="exlisting muted" role="status" data-listing>Reading {ui.listing.name}…{#if ui.listing.files}{' '}<span class="num">{ui.listing.files.toLocaleString()}</span> files so far{/if}</p>
  {/if}
  <div class="tree" class:multi={(pickedCats.length ? pickedCats.length > 1 : picked.length > 1) || pickedFiles.length > 1} role="tree" aria-label="Recordings" tabindex="-1" onkeydown={treeKey}>
    {#if ui.folder}
      {#snippet dir(d: FolderEntry, depth: number)}
        {#each d.children.filter((c) => (c.dir ? dirShown(c) : fileShown(c))) as c (c.path)}
          {#if c.dir}
            <div class="row dir" role="treeitem" aria-selected="false" aria-expanded={expanded(c.path)} style="--d: {depth}" tabindex="0" data-path={c.path}
              onclick={() => toggle(c.path)} oncontextmenu={(e) => dirMenu(e, c.path)} onkeydown={(e) => (e.key === 'Enter' || e.key === ' ') && (e.preventDefault(), toggle(c.path))}>
              <span class="chev" class:on={expanded(c.path)}>{@html ICON.chev}</span>{@html ICON.folder}<span class="nm">{c.name}</span>
            </div>
            {#if expanded(c.path)}{@render dir(c, depth + 1)}{/if}
          {:else}
            {@render file(c.path, c.name, depth)}
          {/if}
        {/each}
      {/snippet}
      {#if ui.shared.length}
        <div class="row dir" id="exShared" role="treeitem" aria-selected="false" aria-expanded={expanded('.tlmbench')} style="--d: 0" tabindex="0" data-tip="Views shared in this folder (.tlmbench/views). Also under Layouts."
          onclick={() => toggle('.tlmbench')} onkeydown={(e) => (e.key === 'Enter' || e.key === ' ') && (e.preventDefault(), toggle('.tlmbench'))}>
          <span class="chev" class:on={expanded('.tlmbench')}>{@html ICON.chev}</span>{@html ICON.folder}<span class="nm">.tlmbench</span><span class="cnt">{ui.shared.length} shared view{ui.shared.length === 1 ? '' : 's'}</span>
        </div>
        {#if expanded('.tlmbench')}
          {#each ui.shared as v (v.file)}
            <div class="row file shared" role="treeitem" aria-selected="false" style="--d: 1" tabindex="0" data-shared={v.file} data-tip={v.error ? `${v.file} can't be read: ${v.error}` : `${v.file}: opens its file with the layout and time range it was shared with`}
              onclick={() => v.ws && actions.openShared(v.file)} onkeydown={(e) => (e.key === 'Enter' || e.key === ' ') && v.ws && (e.preventDefault(), actions.openShared(v.file))}>
              {@html ICON.layout}<span class="nm">{v.ws?.name ?? v.file}</span>{#if v.error}<span class="cnt">can't be read</span>{:else if v.ws?.by}<span class="cnt">by {v.ws.by}</span>{/if}
            </div>
          {/each}
        {/if}
      {/if}
      {#if outsideFolder}{@render file(ui.path, ui.file!, 0)}{/if}
      {@render dir(ui.folder, 0)}
      {#if settings.exOnlyOpen && !openFiles.length}
        <p class="exnone" id="exOnlyNote">Showing only open files, and none is open. <button class="linkbtn" id="exShowAll" onclick={() => setSetting('exOnlyOpen', false)}>Show all</button></p>
      {:else if settings.exOnlyOpen && leftOut.open}
        <p class="exnone" id="exOnlyNote">Showing only open files: {leftOut.open} other{leftOut.open === 1 ? '' : 's'} hidden. <button class="linkbtn" id="exShowAll" onclick={() => setSetting('exOnlyOpen', false)}>Show all</button></p>
      {/if}
      {#if q.trim() && leftOut.filter}
        <p class="exnone" id="exFilterNote">{leftOut.filter} file{leftOut.filter === 1 ? '' : 's'} hidden by the filter. <button class="linkbtn" id="exFilterClear" onclick={() => (q = '')}>Clear filter</button></p>
      {/if}
    {:else if ui.file}
      {@render file(ui.path, ui.file, 0)}
    {:else}
      {#if ui.browserOnly}<p class="exnone">No recording open. <button class="linkbtn" onclick={actions.open}>Choose a file</button>, or drop one on the page.</p>
      {:else}<p class="exnone">No recording open. <button class="linkbtn" onclick={actions.openFolder}>Open a folder</button> or a <button class="linkbtn" onclick={actions.open}>recording</button>, or drop a CSV or .tlm file on the window.</p>{/if}
    {/if}
  </div>
  {#if pickedFiles.length > 1}
    <div class="selbar" id="fileSelBar" role="toolbar" aria-label="Selected files">
      <span class="cap">{pickedFiles.length} files</span><span class="spacer"></span>
      <button class="tbtn primary" data-fsel="open" data-tip="Open each in a tab of its own (Enter)" onclick={() => (actions.openPaths(pickedFiles.filter(listedPath)), (pickedFiles = []))}>Open</button>
      <button class="tbtn" data-fsel="together" data-tip="Show them in one tab on the same timeline: the first is the primary" onclick={() => (actions.openTogether(pickedFiles.filter(listedPath)), (pickedFiles = []))}>Open together</button>
      {#if pickedFiles.length === 2}<button class="tbtn" data-fsel="compare" data-tip="Compare runs: starts aligned, a pane for each channel both have" onclick={() => (actions.compare(pickedFiles[0], pickedFiles[1]), (pickedFiles = []))}>Compare</button>{/if}
      {#if filesOpen.length}<button class="tbtn" data-fsel="close" onclick={() => (actions.closePaths(filesOpen), (pickedFiles = []))}>Close</button>{/if}
      <button class="ibtn" data-fsel="clear" aria-label="Clear the selection" data-tip="Clear the selection (Esc)" onclick={() => (pickedFiles = [])}>{@html ICON.close}</button>
    </div>
  {:else if targets.length && (pickedCats.length || picked.length > 1 || sel?.startsWith('ch:'))}
    <div class="selbar" id="selBar" role="toolbar" aria-label="Selected channels">
      <span class="cap">{pickedCats.length === 1 ? `${pickedCats[0]} · ${targets.length} channel${targets.length === 1 ? '' : 's'}` : pickedCats.length ? `${pickedCats.length} categories · ${targets.length} channels` : targets.length === 1 ? ui.channels[targets[0]]?.name : `${targets.length} selected`}</span><span class="spacer"></span>
      <!-- the prototype's bar (selActions): Add to pane N, Chart, Table, One pane each (two or more), Remove (from pane N,
           when some are in it), Derive… (one or two channels of one file); the rest (every way of One pane each, Remove
           from every pane) in the right-click menu -->
      {#if stack.panes.length}
        <button class="tbtn primary" data-sel="add" disabled={targets.every(inSel)} data-tip={targets.every(inSel) ? `Already in pane ${stack.sel + 1}` : undefined} onclick={() => addChannels(targets)}>Add to pane {stack.sel + 1}</button>
      {/if}
      <!-- Chart and Table as the rows' icons, so five actions fit one row of the default sidebar (owner, Dec 1) -->
      <button class="tbtn ico" class:primary={!stack.panes.length} data-sel="chart" aria-label="New chart" data-tip="New chart" onclick={() => newPaneBelowSelected(targets)}>{@html ICON.vchart}</button>
      <button class="tbtn ico" data-sel="table" aria-label="New table" data-tip="New table" onclick={() => newPaneBelowSelected(targets, 'table')}>{@html ICON.vtable}</button>
      <!-- One pane each, as Settings › Files picks (owner, testing rc.8); the right-click menu has every arrangement -->
      {#if targets.length > 1}<button class="tbtn ico" data-sel="each" aria-label={EACH_TIP[settings.eachArrange]} data-tip={EACH_TIP[settings.eachArrange]} onclick={() => newPaneEach(inOrder(targets), settings.eachArrange)}>{@html ICON[`each${settings.eachArrange}`]}</button>{/if}
      <!-- Remove as an icon and Derive… as the ƒ of Explorer's header, so the bar keeps one row with One pane each (owner, Dec 13 and 14) -->
      {#if targets.some(inSel)}<button class="tbtn ico" data-sel="remove" aria-label="Remove from pane {stack.sel + 1}" data-tip="Remove from pane {stack.sel + 1}" onclick={() => removeChannelsFrom(stack.sel, targets)}>{@html ICON.unpane}</button>{/if}
      {#if !pickedCats.length && deriveFits(targets)}<button class="tbtn ico" data-sel="derive" aria-label="Derive…" data-tip={targets.length === 2 ? 'Derive: a new channel computed from these two' : 'Derive: a new channel computed from this one'} onclick={() => actions.deriveOpen(targets)}>ƒ</button>{/if}
      <button class="ibtn" data-selclear aria-label="Clear the selection" data-tip="Clear the selection (Esc)" onclick={() => ((picked = []), (pickedCats = []), (sel = null), (anchorCh = null))}>{@html ICON.close}</button>
    </div>
  {/if}
  </div>
</div>

{#if fold}
  <Menu
    class="exmenu"
    label="Folder"
    anchor={fold}
    onclose={() => (fold = null)}
    items={[
      { label: 'Open folder…', data: { ex: 'open-folder' }, run: actions.openFolder },
      { label: 'Refresh', note: 'New files show by themselves; a network share may need this', data: { ex: 'refresh' }, disabled: !ui.folder, run: actions.refreshFolder },
      ...(canReveal ? [{ label: SHOW_FOLDER, data: { ex: 'reveal' }, disabled: !ui.folder, run: () => ui.folder && actions.revealPath(ui.folder.path) }] : []),
      { label: 'Open recording…', kbd: '⌘O', data: { ex: 'open-file' }, run: actions.open },
      { sep: true },
      { label: `Import all ${csvFiles.length} file${csvFiles.length === 1 ? '' : 's'}…`, data: { ex: 'import-all' }, disabled: !csvFiles.length, run: () => actions.importAll(csvFiles) },
      ...(ui.browserOnly || ui.viewer ? [] : [{ label: 'File stats', note: 'every file, side by side', data: { ex: 'stats' }, disabled: !ui.folder, run: () => actions.openFileStats('folder') }]),
      { sep: true },
      // Share is not in a browser tab: a tab writes nothing beside the data
      { label: 'Recipes and profiles…', data: { ex: 'recipes-f' }, run: actions.recipesOpen },
      ...(ui.browserOnly ? [] : [{ label: 'Share…', data: { ex: 'share' }, disabled: !ui.folder, run: actions.shareOpen }]),
      { sep: true },
      { label: 'Expand all folders', data: { ex: 'expand' }, disabled: !ui.folder, run: () => (setSetting('exExpanded', allDirs(ui.folder)), setSetting('exFilesShut', [])) },
      { label: 'Collapse all folders', data: { ex: 'collapse' }, disabled: !ui.folder, run: collapseAll },
      { sep: true },
      { label: 'Remove the folder from Explorer', data: { ex: 'remove' }, disabled: !ui.folder, run: () => (setSetting('folder', ''), (ui.folder = null)) },
      ...(ui.viewer ? [] : [{ label: 'Close all files', data: { ex: 'closeall' }, disabled: !tabs.list.length, run: actions.closeFile }]),
    ]}
  />
{/if}
{#if more}
  <Menu
    class="exmenu"
    label="Explorer"
    anchor={more}
    onclose={() => (more = null)}
    items={[
      { heading: `${shownChans.length} channel${shownChans.length === 1 ? '' : 's'}${q.trim() ? ' match' : ''}` },
      { label: `Add all ${shownChans.length} channels to pane ${stack.sel + 1}`, data: { ex: 'add-all' }, disabled: !shownChans.length, run: () => addChannels(shownChans) },
      { label: 'Open them in a new chart', data: { ex: 'new-chart' }, disabled: !shownChans.length, run: () => newPaneBelowSelected(shownChans) },
      { label: 'Open them in a new table', data: { ex: 'new-table' }, disabled: !shownChans.length, run: () => newPaneBelowSelected(shownChans, 'table') },
      { sep: true },
      { label: `Show files that can't be opened${hidden ? ` (${hidden} hidden)` : ''}`, checked: settings.exShowAll, data: { ex: 'showall' }, run: () => setSetting('exShowAll', !settings.exShowAll) },
      { sep: true },
      { label: 'Recipes and profiles…', data: { ex: 'recipes' }, run: actions.recipesOpen },
    ]}
  />
{/if}

{#if smenu}
  <Menu class="filemenu selmenu" label="Selected channels" at={smenu?.at} onclose={() => (smenu = null)} items={smenu ? selItems(smenu.chs) : []} />
{/if}
{#if dmenu}
  <Menu class="filemenu" label={dmenu?.path} at={dmenu?.at} onclose={() => (dmenu = null)} items={dmenu ? dirItems(dmenu.path) : []} />
{/if}
{#if fmenu}
  <Menu class="filemenu" label={fmenu?.path} at={fmenu?.at} onclose={() => (fmenu = null)} items={fmenu ? (fmenu.paths ? (fmenu.layouts ? manyLayoutItems(fmenu.paths) : manyItems(fmenu.paths)) : fmenu.layouts ? layoutItems(fmenu.path) : fmenu.each ? eachItems(fmenu.path) : fileItems(fmenu.path)) : []} />
{/if}

{#snippet file(path: string, name: string, depth: number)}
  {@const open = isOpen(path)}
  {@const sl = ui.slots.length > 1 ? slotOf(path) : undefined}
  <!-- the primary's row holds every file of the tab: it reads as the tab does ("flight-1 + flight-2"; owner, Nov 16) -->
  {@const group = sl?.slot === 1 ? tabs.list.find((t) => t.path === path && t.tip && !t.ws)?.name : undefined}
  <div
    class="row file"
    class:open
    class:slotted={!!sl}
    class:cant={!listedPath(path)}
    class:sel={sel === path || pickedFiles.includes(path)}
    role="treeitem"
    aria-selected={sel === path || pickedFiles.includes(path)}
    aria-expanded={open ? !q.trim() || true : undefined}
    tabindex="0"
    style="--d: {depth}"
    data-path={path}
    data-tip={path}
    onclick={(e) => clickFile(e, path)}
    ondblclick={() => listedPath(path) && actions.openPath(path)}
    oncontextmenu={(e) => fileMenu(e, path, !!group)}
    onkeydown={(e) => key(e, { kind: 'file', path })}
  >
    {#if open}<button class="chev fchev" class:on={!fileShut(path)} data-file-chev aria-label={fileShut(path) ? 'Show the channels' : 'Hide the channels'} onclick={(e) => (e.stopPropagation(), toggleFile(path))}>{@html ICON.chev}</button>{/if}{@html ICON.file}{#if sl}<b class="slotn" data-fslot={sl.slot}>{sl.slot}</b>{/if}<span class="nm" data-tip={group ? name : undefined}>{group ?? name}</span>{#if sl}<span class="meta" data-fslotmeta>{sl.slot === 1 ? (group ? (ui.slots.every((x) => x.path === path) ? `${ui.slots.length} packet types` : `${ui.slots.length} files`) : 'primary') : `${sl.align.locked ? 'locked · ' : ''}${alignWord(sl)}`}</span>{/if}<CheckBadge {path} show={() => isOpen(path) || actions.openPath(path)} />{#if open && ui.slots.length < 2 && frontState}{@const fs = frontState}<span class="meta lvst" data-state={fs} data-lvstate>{WORD[fs]}</span>{/if}{#if needsDesc.has(path) && !inTab(path)}<span class="fbfit"><span class="fbadge" data-tip="Open it to describe its byte layout">no descriptor</span></span>{/if}{#if tabs.list.find((t) => t.path === path && t.rate)?.rate}<button class="ratechip" data-frate data-tip="Data rate. Click to see the import settings and change them." onclick={(e) => (e.stopPropagation(), actions.importAgain(path))}>{tabs.list.find((t) => t.path === path && t.rate)?.rate}</button>{/if}{#if inTab(path) && !open}<span class="dot" aria-label="open in a tab"></span>{/if}
    {#if open && !ui.viewer && ui.channels.length}{@render rowActs(fileChans(path, name, !!group), group ?? name, false, true)}{/if}
    {#if sel === path && !open && listedPath(path) && pickedFiles.length < 2}
      <button class="tbtn act" onclick={(e) => (e.stopPropagation(), actions.openPath(path))}>Open</button>
      <button class="tbtn only" data-tip="Open it and close the other tabs" onclick={(e) => (e.stopPropagation(), actions.openOnly(path))}>Only this</button>
    {/if}
  </div>
  {#if open && !fileShut(path)}
    <div id="chans" class="chans" role="group">
      {#if ui.slots.length > 1}
        {#each ui.slots as sl (sl.slot)}
          {@render slotHead(sl, depth + 1)}
          {#if alignOpen === sl.slot && sl.slot > 1}<Alignment slot={sl} />{/if}
          {#if !fileShut(slotKey(sl))}
            {@const sg = slotGroups(sl)}
            {#if settings.exCategories && sg.length > 1}
              <!-- each file groups its channels by category as a one-file tab does, each category folding on its own, kept per file (owner, Dec 3) -->
              {@render catBlock(sg, depth + 2, (n) => `${sl.path}\u0000${n}`, name)}
            {:else}
              {#each ui.channels.slice(sl.first, sl.first + sl.count) as c, k (sl.first + k)}
                {#if chanMatch(c) || matcher.test(name)}{@render chanRow(sl.first + k, depth + 2)}{/if}
              {/each}
            {/if}
          {/if}
        {/each}
      {:else if categorised}
        {@render catBlock(groups, depth + 1, (n) => n, name)}
      {:else}
        {#each ui.channels as c, ch (ch)}
          {#if chanMatch(c) || matcher.test(name)}{@render chanRow(ch, depth + 1)}{/if}
        {/each}
      {/if}
    </div>
  {/if}
{/snippet}

{#snippet catBlock(gs: Group[], d: number, catKey: (name: string) => string, fname: string)}
    {#each gs as g (g.name)}
      {@const ck = catKey(g.name)}
      {@const shut = settings.exCatClosed.includes(ck)}
      {@const vis = g.chs.filter((ch) => chanMatch(ui.channels[ch]) || matcher.test(fname))}
      {#if vis.length}
        <div class="row cat" class:catover={catOver === g.name} role="treeitem" aria-selected={pickedCats.includes(g.name)} aria-expanded={!shut} tabindex="0" style="--d: {d}" data-cat={g.name}
          ondragover={(e) => e.dataTransfer?.types.includes('application/x-tlm-channels') && (e.preventDefault(), (catOver = g.name))}
          ondragleave={() => catOver === g.name && (catOver = null)}
          ondrop={(e) => dropOnCat(e, g.name)}
          oncontextmenucapture={(e) => catMenu(e, g.name, gs)}
          onclick={(e) => !clickCat(e, g.name, gs) && setSetting('exCatClosed', shut ? settings.exCatClosed.filter((n) => n !== ck) : [...settings.exCatClosed, ck])}
          onkeydown={(e) => rowPress(e) && (e.preventDefault(), pickedCats.length > 1 && pickedCats.includes(g.name) ? addChannels(picked) : (e.currentTarget as HTMLElement).click())}>
          <span class="chev" class:on={!shut}>{@html ICON.chev}</span><span class="nm">{g.name}</span>
          <span class="hov" data-hov>
            <button class="ibtn" data-cat-act="add" disabled={viewLocked()} aria-label="Add the {vis.length} {g.name} channels shown to pane {stack.sel + 1}" data-tip="Add the group to pane {stack.sel + 1}" onclick={(e) => (e.stopPropagation(), addChannels(vis))}>{@html ICON.plus}</button>
            <button class="ibtn" data-cat-act="table" disabled={viewLocked()} aria-label="Open the {vis.length} {g.name} channels shown in a new table pane" data-tip="Open the group in a new table pane below pane {stack.sel + 1}" onclick={(e) => (e.stopPropagation(), newPaneBelowSelected(vis, 'table'))}>{@html ICON.vtable}</button>
            <button class="ibtn" data-cat-act="chart" disabled={viewLocked()} aria-label="Open the {vis.length} {g.name} channels shown in a new chart pane" data-tip="Open the group in a new chart pane below pane {stack.sel + 1}" onclick={(e) => (e.stopPropagation(), newPaneBelowSelected(vis))}>{@html ICON.vchart}</button>
          </span>
          <span class="meta num" data-count>{vis.filter(plottedAnywhere).length} / {vis.length}</span>
        </div>
        {#if !shut}{#each vis as ch (ch)}{@render chanRow(ch, d + 1)}{/each}{/if}
      {/if}
    {/each}
{/snippet}

{#snippet slotHead(sl: (typeof ui.slots)[number], depth: number)}
  <div class="row slot" role="treeitem" aria-selected="false" tabindex="0" style="--d: {depth}" data-slot={sl.slot} data-tip={sl.path}
    onclick={() => sl.slot > 1 && (alignOpen = alignOpen === sl.slot ? null : sl.slot)}
    oncontextmenu={(e) => fileMenu(e, sl.path)}
    onkeydown={(e) => rowPress(e) && (e.preventDefault(), sl.slot > 1 && (alignOpen = alignOpen === sl.slot ? null : sl.slot))}>
    <button class="chev fchev" class:on={!fileShut(slotKey(sl))} data-slot-chev={sl.slot} aria-label={fileShut(slotKey(sl)) ? 'Show its channels' : 'Hide its channels'} onclick={(e) => (e.stopPropagation(), toggleFile(slotKey(sl)))}>{@html ICON.chev}</button><b class="slotn">{sl.slot}</b><span class="nm">{sl.name}</span>{#if stateById(sl.file)}{@const ss = stateById(sl.file)!}<span class="meta lvst" data-state={ss} data-lvstate>{WORD[ss]}</span>{/if}
    {#if sl.slot === 1}<span class="meta" data-primary>primary</span>{:else}<span class="meta" data-asum>{sl.align.locked ? 'locked · ' : ''}{alignWord(sl)}</span>{/if}
    <span class="slotact">
      {#if sl.slot > 1}<button class="linkbtn" data-makeprimary data-tip="Make this file the primary: file 1 keeps plain channel names and defines time zero" onclick={(e) => (e.stopPropagation(), actions.makePrimary(sl.slot))}>Make primary</button>{/if}
      {#if !ui.viewer}<button class="ibtn" data-closeslot aria-label="Close {sl.name}" data-tip="Close this file" onclick={(e) => (e.stopPropagation(), actions.closeSlot(sl.slot))}>{@html ICON.close}</button>{/if}
    </span>
  </div>
{/snippet}

{#snippet chanRow(ch: number, depth: number)}
  {#if drawn(ch)}{@render chanRowFull(ch, depth)}{:else}<div class="row chan far" role="treeitem" aria-selected="false" data-ch={ch} use:watchRow></div>{/if}
{/snippet}

{#snippet chanRowFull(ch: number, depth: number)}
  {@const c = ui.channels[ch]}
  {@const where = elsewhere(ch)}
  <div
    class="row chan"
    class:on={inSel(ch)}
    class:any={plottedAnywhere(ch)}
    class:sel={sel === `ch:${ch}` || (!pickedCats.length && pickedSet.has(ch))}
    role="treeitem"
    aria-selected={sel === `ch:${ch}` || (!pickedCats.length && pickedSet.has(ch))}
    tabindex="0"
    draggable={viewLocked() ? undefined : 'true'}
    style="--d: {depth}; --c: {chCss(ch)}"
    data-ch={ch}
    use:watchRow
    data-derived={c.derived ? '' : undefined}
    onclick={(e) => clickChan(e, ch)}
    ondblclick={() => toggleChannel(ch)}
    ondragstart={(e) => dragChan(e, ch)}
    oncontextmenucapture={(e) => chanMenu(e, ch)}
    onkeydown={(e) => key(e, { kind: 'chan', ch })}
  >
    <button class="box" role="checkbox" aria-checked={inSel(ch)} disabled={viewLocked()} data-tip={viewLocked() ? 'Unlock to change panes' : undefined} aria-label="Plot {c.name} in pane {stack.sel + 1}" onclick={(e) => (e.stopPropagation(), (anchorCh = ch), toggleChannel(ch))}>{#if inSel(ch)}{@html ICON.check}{/if}</button>
    {#if c.derived}<span class="dglyph" data-tip="Derived: {c.derived.expr}" aria-label="Derived channel">ƒ</span>{/if}<span class="nm">{ui.slots.length > 1 ? chBase(ch) : chName(ch)}</span>{#if failing.has(c.name)}<span class="chkdot" class:warn={failing.get(c.name) === 'warn'} data-chkdot data-tip="Used by a failing check" aria-label="used by a failing check"></span>{/if}{#if where.length}<span class="where" data-where>pane {where.join(', ')}</span>{/if}{#if c.missing && !settings.quietUI}<span class="miss" data-miss={c.missing} data-tip="{c.missing.toLocaleString()} samples are missing in this file" aria-label="{c.missing} missing">⌀ {c.missing.toLocaleString()}</span>{/if}{#if chUnit(ch)}<span class="unit">{chUnit(ch)}</span>{/if}
    <!-- only the selected row shows its actions (see .hov): a row of every channel drawing four icon buttons it never shows
         was most of Explorer's page for a file of 773 channels (owner, Dec 1) -->
    {#if sel === `ch:${ch}` || (!pickedCats.length && pickedSet.has(ch))}{@render rowActs([ch], c.name, plottedAnywhere(ch))}{/if}
  </div>
{/snippet}

<!-- A row's actions, as the prototype's: add to the selected pane, open in a new chart or table below it (and, for a
     plotted channel, take it out of every pane). They overlay the row's right end, so a long name stays whole; on a
     channel or file row they show on the selected row while you point at it, on a group row on hover
     (owner, rc.1 test plan 3.5). -->
{#snippet rowActs(chs: number[], what: string, plotted = false, many = false)}
  {@const lk = viewLocked()}
  {@const them = many ? `the ${chs.length} ${what} channels shown` : what}
  <span class="hov" data-hov>
    {#if plotted}<button class="ibtn" data-rmall disabled={lk} aria-label="Remove {them} from every pane" data-tip={lk ? 'Unlock to change panes' : 'Remove from every pane'} onclick={(e) => (e.stopPropagation(), removeChannels(chs))}>{@html ICON.close}</button>{/if}
    <button class="ibtn" data-hadd disabled={lk || !chs.length} aria-label="Add {them} to pane {stack.sel + 1}" data-tip={lk ? 'Unlock to change panes' : `Add to pane ${stack.sel + 1}`} onclick={(e) => (e.stopPropagation(), addChannels(chs))}>{@html ICON.plus}</button>
    <button class="ibtn" data-hnew="chart" disabled={lk || !chs.length} aria-label="Open {them} in a new chart pane" data-tip={lk ? 'Unlock to change panes' : `Open in a new chart pane below pane ${stack.sel + 1}`} onclick={(e) => (e.stopPropagation(), newPaneBelowSelected(chs))}>{@html ICON.vchart}</button>
    <button class="ibtn" data-hnew="table" disabled={lk || !chs.length} aria-label="Open {them} in a new table pane" data-tip={lk ? 'Unlock to change panes' : `Open in a new table pane below pane ${stack.sel + 1}`} onclick={(e) => (e.stopPropagation(), newPaneBelowSelected(chs, 'table'))}>{@html ICON.vtable}</button>
  </span>
{/snippet}

<style>
  .slot {
    gap: 6px;
  }
  .slotn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
    min-width: 16px;
    height: 16px;
    padding: 0 4px;
    border-radius: 8px;
    background: var(--accent-soft);
    color: var(--accent);
    font: 600 11px var(--font-data);
  }
  .slotact {
    display: none;
    margin-left: auto;
    gap: 6px;
    align-items: center;
  }
  .slot:hover .slotact,
  .slot:focus-within .slotact {
    display: inline-flex;
  }
  .chkdot {
    flex: none;
    width: 6px;
    height: 6px;
    margin-left: 5px;
    border-radius: 50%;
    background: var(--danger);
  }
  .chkdot.warn {
    background: var(--warn);
  }
  .dglyph {
    margin-right: 4px;
    color: var(--accent);
    font-family: var(--font-data);
    font-style: italic;
    font-size: 12px;
  }
  #exMore :global(svg) {
    width: 12px;
    height: 12px;
  }
  .exbody {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }
  .explorer {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-height: 0;
  }
  .exfilter {
    display: flex;
    align-items: center;
    margin: 0 10px 6px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--raised);
  }
  .exfilter:focus-within {
    border-color: var(--accent-line);
  }
  .exfilter input {
    flex: 1;
    min-width: 0;
    min-height: 28px;
    padding: 0 8px;
    border: 0;
    background: transparent;
  }
  .exfilter input:focus-visible {
    outline: none;
  }
  .exfilter input[aria-invalid='true'] {
    color: var(--danger);
  }
  .rx {
    margin-right: 3px;
    padding: 0 6px;
    min-height: 22px;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--fg-muted);
    font: 12px var(--font-data);
  }
  .rx[aria-pressed='true'] {
    background: var(--accent-soft);
    color: var(--accent);
  }
  .cap {
    color: var(--fg-muted);
    font-size: 11px;
    font-weight: 600;
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  /* the open files, as the prototype's .exopen: a raised box, its heading row, then the files as chips */
  .exlisting {
    margin: 0;
    padding: 6px 12px;
    font-size: 12px;
  }
  .exopen {
    margin: 0 10px 6px;
    padding: 6px 8px 8px;
    border-radius: 8px;
    background: var(--raised);
  }
  .exoh {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 6px;
    color: var(--fg-muted);
    font: 600 11px var(--font-ui);
    letter-spacing: 0.06em;
    text-transform: uppercase;
  }
  .row .cnt {
    margin-left: auto;
    color: var(--fg-muted);
    font-size: 11.5px;
    white-space: nowrap;
  }
  .fbadge {
    flex: none;
    padding: 1px 6px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--raised);
    color: var(--fg-muted);
    font-size: 11px;
    white-space: nowrap;
  }
  .exoh .linkbtn {
    color: var(--accent);
    font: 500 12px var(--font-ui);
    letter-spacing: 0;
    text-transform: none;
  }
  .exol {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .ofile {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    max-width: 100%;
    height: 24px;
    padding: 0 2px 0 8px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--plot-bg);
    font: 13px var(--font-ui);
    cursor: pointer;
  }
  .ofile.on {
    border-color: var(--accent-line);
    background: var(--accent-soft);
  }
  .ofnm {
    min-width: 0;
    overflow: hidden;
    padding: 0;
    border: 0;
    background: transparent;
    font: inherit;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ofx {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: 20px;
    height: 20px;
    padding: 0;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--fg-muted);
  }
  .ofx:hover {
    background: var(--surface);
    color: var(--fg);
  }
  .ofx :global(svg) {
    width: 10px;
    height: 10px;
  }
  .dot {
    flex: none;
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent);
  }
  .tree {
    container-type: inline-size;
    flex: 1;
    overflow: auto;
    padding: 0 6px 12px;
  }
  .row.far {
    height: 30px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 30px;
    padding: 0 8px 0 calc(8px + var(--d) * 14px);
    border-radius: 8px;
    font-size: 13px;
    cursor: default;
  }
  .row:hover {
    background: var(--raised);
  }
  .row.sel,
  .row:focus-visible {
    background: var(--accent-soft);
  }
  .row :global(svg) {
    flex: none;
    width: 14px;
    height: 14px;
    color: var(--fg-muted);
  }
  .row .nm {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row.file.open .nm,
  .row.file.slotted .nm {
    color: var(--accent);
    font-weight: 600;
  }
  .chev {
    display: inline-grid;
    place-items: center;
    flex: none;
    width: 12px;
    color: var(--fg-muted);
    transform: rotate(-90deg);
    transition: transform 0.12s;
  }
  .chev.on {
    transform: none;
  }
  .chev :global(svg) {
    width: 12px;
    height: 12px;
  }
  /* a healthy source in the accent colour: red is for the LIVE badge (recording) and errors (audit, owner Nov 17) */
  .lvst[data-state='streaming'] {
    color: var(--accent);
  }
  .lvst[data-state='paused'] {
    color: var(--warn);
  }
  .meta,
  .miss {
    margin-left: 6px;
    font-family: var(--font-data);
    font-size: 11px;
    color: var(--fg-muted);
  }
  /* words ("primary", "same clock", "Streaming") in the UI font: monospace is for numbers, times and units (tokens) */
  .meta:not(.num) {
    font-family: var(--font-ui);
  }
  /* a file row's slot word gives way before the file's name does, on one line (audit Nov 22: a selected file's Open and
     Only this squeezed its name to nothing) */
  .row.file .meta[data-fslotmeta] {
    min-width: 0;
    flex-shrink: 100;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row.file .nm,
  .row.slot .nm {
    min-width: 3em;
  }
  /* the badge that says a file has no descriptor: whole, or (below) wrapped out of sight */
  .fbfit {
    display: flex;
    flex: none;
    flex-wrap: wrap;
    align-content: flex-start;
    align-items: center;
    height: 20px;
    overflow: hidden;
  }
  .fbfit::before {
    content: '';
    width: 0;
    height: 20px;
  }
  /* what a file's row gives up for its buttons, so that they end inside the panel: the slot's word, the badge and the rate
     first, then the end of the name, and Only this last */
  .row.file:has(> .tbtn) :is(.fbfit, .ratechip, .meta[data-fslotmeta]) {
    flex-shrink: 1000000000;
    min-width: 0;
  }
  .row.file:has(> .tbtn) .ratechip {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row.file:has(> .tbtn) .nm {
    flex-shrink: 10000;
  }
  .row.file > .tbtn {
    flex: none;
    min-height: 22px;
    padding: 0 6px;
  }
  .row.file > .only {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  /* a narrow panel has no room for both buttons (beside a badge sooner): the file's right-click menu has Open only this */
  @container (max-width: 215px) {
    .row.file > .only,
    .row.file:has(> .tbtn) > .dot {
      display: none;
    }
    .row.file:has(> .tbtn) .nm {
      min-width: 1.5em;
    }
  }
  @container (max-width: 259px) {
    .row.file:has(> :global(.cbadge)) > .only {
      display: none;
    }
  }
  /* a second file's row in a tab of several: the same rule, and its actions on one line (audit, Dec 11) */
  .row.slot .meta {
    min-width: 0;
    flex-shrink: 100;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .slotact {
    flex: none;
    white-space: nowrap;
  }
  .unit {
    margin-left: auto;
    color: var(--fg-muted);
    font: 11px var(--font-data);
  }
  .act {
    margin-left: auto;
    min-height: 22px;
  }
  .row.cat.catover {
    outline: 1px dashed var(--accent);
    outline-offset: -2px;
  }
  .row.cat[aria-selected='true'] {
    background: var(--accent-soft);
  }
  .row.cat {
    font-weight: 600;
  }
  /* a row's actions overlay its right end, fading in over the name, so a long name stays whole (the prototype's) */
  .row {
    position: relative;
  }
  .hov {
    position: absolute;
    right: 2px;
    top: 50%;
    transform: translateY(-50%);
    display: none;
    align-items: center;
    gap: 0;
    padding-left: 28px;
    background: linear-gradient(to right, transparent, var(--accent-soft) 26px);
    border-radius: 0 8px 8px 0;
  }
  .row:not(.sel):not(:focus-visible) .hov {
    background: linear-gradient(to right, transparent, var(--raised) 26px);
  }
  .hov .ibtn {
    width: 24px;
    height: 24px;
    border-radius: 4px;
  }
  .hov .ibtn :global(svg) {
    width: 14px;
    height: 14px;
  }
  /* while pointed at (or one of them has the keyboard's focus); the keyboard has the same in the selection bar */
  .row.chan.sel:is(:hover, :has(> .hov :focus-visible)) > .hov,
  .row.file.sel:is(:hover, :has(> .hov :focus-visible)) > .hov,
  .row.cat:is(:hover, :has(> .hov :focus-visible)) > .hov {
    display: inline-flex;
  }
  /* several rows picked: the selection bar acts on them all */
  .tree.multi .row > .hov {
    display: none !important;
  }
  @media (hover: none) {
    .row.chan.sel > .hov,
    .row.file.sel > .hov,
    .row.cat > .hov {
      display: inline-flex;
    }
  }
  .fchev {
    padding: 0;
    border: 0;
    background: transparent;
    font: inherit;
    cursor: pointer;
  }
  .row.cant {
    opacity: 0.5;
  }
  /* the folder row (the prototype's .exhead): folder ▾, the filter, ⋯ */
  .exrow {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0 10px 6px;
  }
  .exrow .exfilter {
    flex: 1;
    min-width: 0;
    margin: 0;
  }
  .ratechip {
    flex: none;
    margin-left: auto;
    padding: 1px 5px;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--fg-muted);
    font: 11px var(--font-data);
    cursor: pointer;
  }
  .ratechip:hover {
    background: var(--surface);
    color: var(--fg);
  }
  .exfolder {
    display: inline-flex;
    flex: none;
    align-items: center;
    gap: 6px;
    max-width: 45%;
    height: 30px;
    padding: 0 6px;
    border: 0;
    border-radius: 8px;
    background: transparent;
    color: var(--fg);
    font: 500 13px var(--font-ui);
    cursor: pointer;
  }
  .exfolder:hover {
    background: var(--raised);
  }
  .exfolder span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .exfolder :global(svg) {
    flex: none;
    width: 14px;
    height: 14px;
    color: var(--fg-muted);
  }
  .exfolder :global(svg:last-child) {
    width: 12px;
    height: 12px;
  }
  .where {
    flex: none;
    margin-left: auto;
    white-space: nowrap;
    color: var(--fg-muted);
    font-size: 11px;
  }
  .where + .unit {
    margin-left: 8px;
  }
  /* quiet by default (D-ui-10): the unit and the pane show on hover, focus or selection */
  .row.chan .where,
  .row.chan .unit {
    opacity: 0;
    transition: opacity 0.12s;
  }
  .row.chan:hover .where,
  .row.chan:hover .unit,
  .row.chan:focus-within .where,
  .row.chan:focus-within .unit,
  .row.chan.sel .where,
  .row.chan.sel .unit {
    opacity: 1;
  }
  @media (prefers-reduced-motion: reduce) {
    .row.chan .where,
    .row.chan .unit {
      transition: none;
    }
  }
  .selbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 4px;
    padding: 8px;
    border-top: 1px solid var(--border);
    background: var(--surface);
  }
  /* the caption and the clear button share the first row, the actions the second (the prototype's .exselbar) */
  .selbar .cap {
    flex: 1 0 calc(100% - 40px);
    order: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .selbar .tbtn {
    order: 2;
    min-height: 26px;
    padding: 0 6px;
  }
  .selbar .tbtn.ico {
    display: inline-grid;
    place-items: center;
    width: 28px;
    padding: 0;
  }
  .selbar .tbtn.ico > :global(svg) {
    width: 14px;
    height: 14px;
    vertical-align: 0;
  }
  .selbar .tbtn.primary {
    border-color: var(--accent);
    background: var(--accent);
    color: #fff;
  }
  .selbar .tbtn.primary:disabled {
    opacity: 0.45;
  }
  .selbar .ibtn {
    order: 1;
  }
  .selbar .spacer {
    display: none;
  }
  .box {
    flex: none;
    display: inline-grid;
    place-items: center;
    width: 14px;
    height: 14px;
    padding: 0;
    border: 1.5px solid var(--fg-muted);
    border-radius: 4px;
    background: transparent;
  }
  .chan.on .nm {
    font-weight: 500;
  }
  .chan.any .box,
  .chan.on .box {
    border-color: var(--c);
    background: var(--c);
  }
  .box :global(svg) {
    width: 11px;
    height: 11px;
    color: var(--on-accent);
  }
  .exnone {
    margin: 4px 8px;
    color: var(--fg-muted);
    font-size: 12px;
  }
  .exnone .linkbtn {
    padding: 0;
    color: var(--accent);
    font-size: 12px;
  }
</style>
