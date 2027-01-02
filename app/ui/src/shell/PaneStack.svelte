<!-- The pane stack: rows of columns of panes. A pane's title shows its number (drag it to move the pane) and its
     channel chips with their values at the pointer; on hover or selection it adds ⋯ (also on right-click), whose
     menu closes, duplicates and splits panes. app.ts draws each pane's plot and handles the pointer over it. -->
<script lang="ts">
  import { PAD } from '../axes';
  import { COPY_KEY, dragLabel, isCopy } from '../dnd';
  import { ICON } from '../icons';
  import { chCss, chLimits, chName, chUnit, limitText, openChannelEditor, twinIn } from '../display.svelte';
  import {
    addCheckTile,
    tileStatItems,
    tileStatOf,
    addChannels,
    clearPane,
  newPaneBeside,
  newPaneBefore,
  MAX_PER_ROW,
    addPaneBelow,
    canSplitRight,
    closeBelow,
    setFolds,
    closeOthers,
    closePane,
    columns,
    duplicate,
    hasBelow,
    hasChart,
    isSpec,
    setSpec,
    specChannelOf,
    labelled,
    moveChannel,
    dropPane,
    type Zone,
    newPaneWith,
    removeChannel,
    rightPad,
    rows,
    setMode,
    setPlotH,
    setTable,
    setXy,
    splitDown,
    splitRight,
    stack,
    units,
    axisKey,
    xyAxisOf,
    xyEqualOf,
    paneEvents,
    renamePane,
    duplicateFor,
    setGrow,
  } from '../stack.svelte';
  import { checks, failingChannels } from '../checks.svelte';
  import { settings } from '../settings.svelte';
  import { actions, ui, viewLocked } from '../ui.svelte';
  import AxisDialog from './AxisDialog.svelte';
  import AddPane from './AddPane.svelte';
  import Menu, { type MenuItem } from './Menu.svelte';
  import ChecksPane from './ChecksPane.svelte';
  import Gauges from './Gauges.svelte';
  import XY from './XY.svelte';
  import StatsPane from './StatsPane.svelte';
  import SpectrogramInfo from './SpectrogramInfo.svelte';
  import Spectrum from './Spectrum.svelte';
  import Table from './Table.svelte';

  /** the pane menu: under its ⋯ button, or at the pointer on a right-click */
  const lk = $derived(viewLocked());
  const LOCKED = 'Unlock to change panes';
  /** The pane ⋯ menu's Duplicate for file N items: shown for a file that has at least one of the pane's channels. */
  const duplicateForItems = (i: number): MenuItem[] =>
    ui.slots.length < 2
      ? []
      : ui.slots.flatMap((sl): MenuItem[] => {
          const chs = stack.panes[i]?.channels ?? [];
          const mapped = chs.map((c) => twinIn(c, sl));
          const have = [...new Set(mapped.filter((c): c is number => c != null))];
          if (!have.length || (have.length === chs.length && have.every((c, k) => c === chs[k]))) return [];
          const left = mapped.length - mapped.filter((c) => c != null).length;
          return [{ label: `Duplicate for file ${sl.slot} · ${sl.name}`, meta: left ? `${left} left out` : undefined, data: { pm: `dupfor${sl.slot}` }, disabled: lk, tip: lk ? LOCKED : undefined, run: () => duplicateFor(i, have) }];
        });
  /** The pane whose name is being typed (owner, Nov 15: a pane can have a name of its own), and the text so far. */
  let renaming = $state<number | null>(null);
  let renameText = $state('');
  function startRename(i: number) {
    if (lk) return;
    renameText = stack.panes[i]?.name ?? '';
    renaming = i;
  }
  function finishRename(i: number) {
    if (renaming !== i) return;
    renaming = null;
    renamePane(i, renameText);
  }
  const focusSelect = (n: HTMLInputElement) => {
    n.focus();
    n.select();
  };
  /** The pane's menu (its ⋯, a right-click on its title or body); `pre`: what a right-click on a chart's plot adds at the
   *  pointer's time, above the pane's own items. */
  let menu = $state<null | { i: number; anchor?: HTMLElement; at?: { x: number; y: number }; pre?: MenuItem[]; checks?: boolean }>(null);
  /** A value tile's menu: what it shows (D-ui-90). */
  let tileMenu = $state<null | { i: number; ch: number; anchor?: HTMLElement; at?: { x: number; y: number } }>(null);
  let views = $state<null | { i: number; anchor: HTMLElement }>(null);
  let axes = $state<null | { i: number; x: number; y: number }>(null);
  const VIEWS = [
    { mode: 'chart', label: 'Chart', hint: 'Channels over time' },
    { mode: 'table', label: 'Table', hint: 'The samples in view, one row each' },
    { mode: 'both', label: 'Chart and table', hint: 'The chart with its table below' },
    { mode: 'cv', label: 'Chart and values', hint: 'The chart with value tiles below it' },
    { mode: 'values', label: 'Values', hint: 'Value tiles at the pointer, cursor A or the end of the view' },
    { mode: 'gauges', label: 'Gauges', hint: 'One widget per channel: gauges, bars, rings, a compass, a horizon and more' },
    { mode: 'xy', label: 'XY plot', hint: 'One channel against another: a GPS track, current against throttle' },
    { mode: 'stats', label: 'Stats', hint: 'Count, min, max, mean, std and missing for each channel, exact' },
    { mode: 'spectrum', label: 'Spectrum', hint: 'The frequency content of each channel over the time view' },
    { mode: 'spectrogram', label: 'Spectrogram', hint: 'How the frequencies of one channel change over time' },
    { mode: 'checks', label: 'Checks', hint: 'What the rules and checks found: the sets, their groups and verdicts' },
  ] as const;
  const VIEW_ICON = { chart: ICON.vchart, table: ICON.vtable, both: ICON.vboth, cv: ICON.vboth, values: ICON.vvalues, spectrum: ICON.vspectrum, spectrogram: ICON.vspectrogram, checks: ICON.vchecks, gauges: ICON.vgauges, xy: ICON.vxy, stats: ICON.vstats } as const;
  const viewName = (i: number) => VIEWS.find((v) => v.mode === (stack.panes[i]?.mode ?? 'chart'))!.label;
  /** A channel dragged from Explorer: the pane it would land in (-1: a new pane). */
  let chanOver = $state<number | null>(null);
  const isChans = (e: DragEvent) => !!e.dataTransfer?.types.includes('application/x-tlm-channels');
  const chansOf = (e: DragEvent): number[] => {
    try {
      return JSON.parse(e.dataTransfer?.getData('application/x-tlm-channels') ?? '[]');
    } catch {
      return [];
    }
  };
  /** A channel (or chip) is being dragged: "Drop here for a new pane" shows before every row. */
  let carrying = $state(false);
  let gapOver = $state<number | null>(null);
  /** Safari ends a drag whose source moves during `dragstart` (D-ui-63: the drop gaps pushed the chip down, so chips didn't
   * drag there while Explorer rows did): what a drag shows in the stack comes in the next task, and not after it ended. */
  let dragLive = false;
  const afterDragStart = (f: () => void) => {
    dragLive = true;
    setTimeout(() => dragLive && f());
  };
  /** A drag ended. A drag whose source leaves the page on the drop (a table's column header dropped on another pane takes
   * its column with it) never sends `dragend` to the page, so a drop anywhere ends it too, and so does the mouse moving
   * with no button down, which can't happen during a drag (rc.3 test plan 11.3: the gaps stayed in the browser builds). */
  const dragOver = () => {
    dragLive = false;
    carrying = false;
    if (dragging != null) dragFrom = dragging = dropAt = zoneAt = gapOver = null;
  };
  const dragStart = (e: DragEvent) => {
    const on = isChans(e) || isChip(e);
    afterDragStart(() => (carrying = on));
  };
  function overGap(e: DragEvent, r: number) {
    if (dragFrom != null) {
      e.preventDefault();
      e.stopPropagation();
      paneCopy = isCopy(e);
      gapOver = r;
      return;
    }
    if (!isChans(e) && !isChip(e)) return;
    e.preventDefault();
    e.stopPropagation();
    gapOver = r;
  }
  /** A drop on the gap before row `r` (`r` = the number of rows: after the last). A pane moves (or copies) to a row of its
   *  own there; channels get a new pane there. */
  function dropGap(e: DragEvent, r: number) {
    const all = rows();
    const first = r < all.length ? all[r][0] : stack.panes.length;
    if (dragFrom != null) {
      e.preventDefault();
      e.stopPropagation();
      const from = dragFrom;
      dragFrom = dragging = dropAt = zoneAt = gapOver = null;
      if (r < all.length) dropPane(from, first, 'top', isCopy(e));
      else dropPane(from, all[all.length - 1][0], 'bottom', isCopy(e));
      return;
    }
    if (!isChans(e) && !isChip(e)) return;
    e.preventDefault();
    e.stopPropagation();
    gapOver = chanOver = chanSide = null;
    carrying = false;
    if (isChip(e)) {
      const c = chipOf(e);
      if (c) newPaneBefore([c.ch], first, settings.dropNewView === 'same' ? stack.panes[c.from]?.mode : undefined, isCopy(e) ? undefined : c);
    } else {
      const chs = chansOf(e);
      if (chs.length) newPaneBefore(chs, first);
    }
  }
  const gapText = () => (dragging == null ? 'Drop here for a new pane' : paneCopy ? 'Copy the pane here' : 'Move the pane here');
  /** Over a pane's left or right edge a dragged channel would get a pane of its own there (when the row has room). */
  let chanSide = $state<null | 'left' | 'right'>(null);
  function sideOf(e: DragEvent, to: number): null | 'left' | 'right' {
    if (to < 0 || !stack.panes[to]) return null;
    const row = rows().find((r) => r.includes(to)) ?? [to];
    const chip = chipOf(e);
    // a chip that is alone in its own column frees that column when it moves
    const freed = chip && !isCopy(e) && columns(row).some((c) => c.length === 1 && c[0] === chip.from && stack.panes[chip.from].channels.length === 1) ? 1 : 0;
    if (columns(row).length - freed >= MAX_PER_ROW) return null;
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const f = (e.clientX - r.left) / r.width;
    return f < 0.22 ? 'left' : f > 0.78 ? 'right' : null;
  }
  /** A check dragged from Rules & checks: a Gauges pane takes it as a check tile (D-ui-91). */
  const isCheck = (e: DragEvent, to: number) => !!e.dataTransfer?.types.includes('application/x-tlm-check') && stack.panes[to]?.mode === 'gauges';
  function overChans(e: DragEvent, to: number) {
    if (isCheck(e, to)) return void (e.preventDefault(), e.stopPropagation(), (chanOver = to), (chanSide = null));
    if (!isChans(e) && !isChip(e)) return;
    e.preventDefault();
    e.stopPropagation();
    chanOver = to;
    chanSide = sideOf(e, to);
    if (to >= 0) seen(e, to);
  }
  function dropChans(e: DragEvent, to: number) {
    if (isCheck(e, to)) {
      e.preventDefault();
      e.stopPropagation();
      chanOver = null;
      try {
        const c = JSON.parse(e.dataTransfer?.getData('application/x-tlm-check') ?? 'null');
        if (c?.set && c?.check) addCheckTile(to, c.set, c.check);
      } catch {
        /* not ours */
      }
      return;
    }
    if (isChip(e)) return dropChip(e, to);
    if (!isChans(e)) return;
    e.preventDefault();
    e.stopPropagation();
    const side = sideOf(e, to);
    chanOver = chanSide = null;
    const chs = chansOf(e);
    if (!chs.length) return;
    if (to < 0) newPaneWith(chs);
    else if (side) newPaneBeside(chs, to, side);
    else addChannels(chs, to);
  }
  /** Dragging the grip under a chart: its pane, where it started and the height then. */
  let grip: null | { i: number; y: number; h: number } = null;
  function gripDown(e: PointerEvent, i: number) {
    if (lk) return;
    const plot = (e.currentTarget as HTMLElement).parentElement?.querySelector('.plot, [data-xy] canvas, [data-fchecks], [data-fgauges], [data-tiles]');
    grip = { i, y: e.clientY, h: plot?.getBoundingClientRect().height ?? 150 };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    e.preventDefault();
  }
  /** A width grip being dragged: the row's columns (first panes), their widths when it started, and which grip. */
  let wgrip: null | { firsts: number[]; widths: number[]; k: number; x: number } = null;
  /** The row's columns (first panes), their widths now and which edge grip `g` is (null when it can't move). */
  function wgripOf(g: HTMLElement, row: number[]) {
    const cols = [...(g.parentElement?.querySelectorAll<HTMLElement>(':scope > .pcol') ?? [])];
    const firsts = columns(row).map((c) => c[0]);
    const k = firsts.indexOf(Number(g.dataset.wgrip));
    if (k < 1 || cols.length !== firsts.length) return null;
    return { firsts, widths: cols.map((c) => c.getBoundingClientRect().width), k };
  }
  /** Moves the edge between columns `k - 1` and `k` by `dx` px from `widths`: the two trade width, ~200 px each at
   *  least; the others keep theirs. */
  function wgripTo(firsts: number[], widths: number[], k: number, dx: number) {
    const pair = widths[k - 1] + widths[k];
    const left = Math.max(200, Math.min(pair - 200, widths[k - 1] + dx));
    const next = widths.slice();
    next[k - 1] = left;
    next[k] = pair - left;
    const total = next.reduce((a, b) => a + b, 0);
    setGrow(firsts, next.map((w) => (w / total) * next.length));
  }
  function wgripDown(e: PointerEvent, row: number[]) {
    if (lk) return;
    const g = e.currentTarget as HTMLElement;
    const at = wgripOf(g, row);
    if (!at) return;
    wgrip = { ...at, x: e.clientX };
    g.setPointerCapture(e.pointerId);
    e.preventDefault();
  }
  function wgripMove(e: PointerEvent) {
    if (wgrip) wgripTo(wgrip.firsts, wgrip.widths, wgrip.k, e.clientX - wgrip.x);
  }
  /** ← → move the edge a step, as ↑ ↓ do on a height grip (audit, Dec 11). */
  function wgripKey(e: KeyboardEvent, row: number[]) {
    if (lk || (e.key !== 'ArrowLeft' && e.key !== 'ArrowRight')) return;
    e.preventDefault();
    const at = wgripOf(e.currentTarget as HTMLElement, row);
    if (at) wgripTo(at.firsts, at.widths, at.k, e.key === 'ArrowRight' ? 10 : -10);
  }
  /** The share of the two panes' width left of grip `first` (0–100), for a screen reader. */
  function wgripNow(row: number[], first: number): number {
    const firsts = columns(row).map((c) => c[0]);
    const k = firsts.indexOf(first);
    const g = (j: number) => stack.panes[firsts[j]]?.grow ?? 1;
    return k < 1 ? 50 : Math.round((100 * g(k - 1)) / (g(k - 1) + g(k)));
  }
  function gripMove(e: PointerEvent) {
    if (grip) setPlotH(grip.i, grip.h + e.clientY - grip.y);
  }
  function gripKey(e: KeyboardEvent, i: number) {
    if (e.key !== 'ArrowUp' && e.key !== 'ArrowDown') return;
    e.preventDefault();
    const h = (e.currentTarget as HTMLElement).parentElement?.querySelector('.plot, [data-xy] canvas, [data-fchecks], [data-fgauges], [data-tiles]')?.getBoundingClientRect().height ?? 150;
    setPlotH(i, h + (e.key === 'ArrowDown' ? 10 : -10));
  }
  /** A chip dragged by its name: its channel and pane (drop on a chip to reorder, on a pane to move; the copy key copies: isCopy). */
  const failing = $derived(ui.path ? failingChannels(ui.path) : new Map());
  const isChip = (e: DragEvent) => !!e.dataTransfer?.types.includes('application/x-tlm-chip');
  const chipOf = (e: DragEvent): null | { ch: number; from: number } => {
    try {
      return JSON.parse(e.dataTransfer?.getData('application/x-tlm-chip') ?? 'null');
    } catch {
      return null;
    }
  };
  function dropChip(e: DragEvent, to: number, before: number | null = null) {
    if (!isChip(e)) return;
    e.preventDefault();
    e.stopPropagation();
    const side = before == null ? sideOf(e, to) : null;
    chanOver = chanSide = null;
    const c = chipOf(e);
    if (!c) return;
    if (side) {
      const mode = settings.dropNewView === 'same' ? stack.panes[c.from]?.mode : undefined;
      newPaneBeside([c.ch], to, side, mode, isCopy(e) ? undefined : c);
    } else if (to < 0) {
      // onto empty space: a new pane, a chart or the view it came from; the channel leaves the old one unless the copy key is down
      const mode = settings.dropNewView === 'same' ? stack.panes[c.from]?.mode : undefined;
      newPaneWith([c.ch], mode, isCopy(e) ? undefined : c);
    } else moveChannel(c.ch, c.from, to, before, isCopy(e));
  }
  /** A header draws at most this many chips (more never fit a header's width); the rest are in its "+N" list. */
  const CHIPS_DRAWN = 48;
  /** Panes whose header can't show every chip: how many are folded into "+N", and the open list. */
  let folded = $state<Record<number, number>>({});
  let chanList = $state<null | { i: number; anchor: HTMLElement }>(null);
  /** A right-click on a channel in the +N list: its display settings, or out of the pane. */
  let listMenu = $state<null | { ch: number; i: number; at: { x: number; y: number } }>(null);
  const listItems = (ch: number, i: number): MenuItem[] => [
    { label: 'Display settings…', run: () => ((chanList = null), openChannelEditor(ch)), data: { lm: 'edit' } },
    { label: 'Take out of this pane', run: () => removeChannel(ch, i), disabled: viewLocked(), tip: viewLocked() ? LOCKED : undefined, data: { lm: 'remove' } },
  ];
  /** A channel dragged out of the +N list: the list fades and lets the drag through to the panes under it. */
  let listDrag = $state(false);
  /** The charts are drawn on canvases over the stack, at the places their panes have: a row that changes height moves the
   * plots under it, so they are drawn again. A stack that scrolls keeps its own size meanwhile, and a Spectrum's line of
   * peaks arriving left the chart under it drawn over its title (1.0.0's pass). */
  function movesPlots(node: HTMLElement) {
    const ro = new ResizeObserver(() => actions.redraw());
    ro.observe(node);
    return { destroy: () => ro.disconnect() };
  }
  /** Hides the chips that don't fit the header, from the last, and counts them. */
  function fitChips(node: HTMLElement, arg: [number, number]) {
    // the pane, and its channel count (a change past the chips drawn changes no chip, but changes "+N")
    let i = arg[0];
    // not while a chip is pressed or dragged: the fit un-hides and re-hides every chip, and a layout that changes under the
    // press makes Safari drop the drag it was about to start (owner, Nov 16: chips didn't drag in Safari, Explorer rows did)
    let pressing = false;
    let owed = false;
    const press = (e: PointerEvent) => (pressing = !!(e.target as HTMLElement).closest('.chip, .pnum, .pgrip') || e.target === node || !!(e.target as HTMLElement).closest('.spacer'));
    const release = () => {
      if (!pressing) return;
      pressing = false;
      if (owed) ((owed = false), fit());
    };
    node.addEventListener('pointerdown', press);
    window.addEventListener('pointerup', release);
    window.addEventListener('pointercancel', release);
    window.addEventListener('dragend', release);
    const fit = () => {
      if (pressing) return void (owed = true);
      const chips = [...node.querySelectorAll<HTMLElement>('.chip')];
      // the actions that can fit show (owner decision 9): the rarer ones give way first, each stays in ⋯; then chips fold
      const acts = ['.pact-split', '.pact-dup', '.pact-close', '.pact-axis', '.pact-ev'].map((q) => node.querySelector<HTMLElement>(q)).filter((a) => !!a);
      chips.forEach((c) => (c.hidden = false));
      acts.forEach((a) => (a.hidden = false));
      const over = () => node.scrollWidth > node.clientWidth + 1;
      for (let k = 0; over() && k < acts.length; k++) acts[k].hidden = true;
      // chips fold from the last: their widths are read once and as many as cover the overflow fold together, then one at a
      // time if that wasn't enough (a layout per chip folded made a pane of 773 channels take seconds; owner, Dec 1)
      let n = 0;
      if (over() && chips.length > 1) {
        const need = node.scrollWidth - node.clientWidth;
        const widths = chips.map((c) => c.getBoundingClientRect().width + 4);
        let got = 0;
        while (got < need && n < chips.length - 1) got += widths[chips.length - 1 - n++];
        for (let k = 0; k < n; k++) chips[chips.length - 1 - k].hidden = true;
      }
      while (over() && n < chips.length - 1) chips[chips.length - 1 - n++].hidden = true;
      // and the channels past the chips drawn
      n += (stack.panes[i]?.channels.length ?? 0) - chips.length;
      if ((folded[i] ?? 0) !== n) folded[i] = n;
    };
    const ro = new ResizeObserver(fit);
    ro.observe(node);
    const mo = new MutationObserver(fit);
    mo.observe(node, { childList: true });
    fit();
    return {
      update(a: [number, number]) {
        i = a[0];
        fit();
      },
      destroy() {
        ro.disconnect();
        mo.disconnect();
        node.removeEventListener('pointerdown', press);
        window.removeEventListener('pointerup', release);
        window.removeEventListener('pointercancel', release);
        window.removeEventListener('dragend', release);
      },
    };
  }
  /** The pane being dragged, as soon as the drag starts (what drops act on); `dragging` is how the stack shows it, which
   * waits for the next task (see `afterDragStart`). */
  let dragFrom: number | null = null;
  function paneDragStart(e: DragEvent, i: number) {
    dragFrom = i;
    afterDragStart(() => (dragging = i));
    e.dataTransfer?.setData('text/plain', `pane ${i + 1}`);
    dragLabel(e, stack.panes[i]?.name || `Pane ${i + 1}`);
  }
  function paneDragEnd() {
    dragFrom = dragging = dropAt = zoneAt = gapOver = headGrab = null;
  }
  /** The header that a press on its empty part made draggable: a drag from there moves the pane, as the grip does; not
   * from chips, buttons, the name field or menus (owner, Dec 1). */
  let headGrab = $state<number | null>(null);
  const emptyHead = (e: PointerEvent) => !(e.target as HTMLElement).closest('button, input, select, textarea, .chip, .pgrip, .pnum, [role=menu], [role=listbox]');
  let dragging = $state<number | null>(null);
  let dropAt = $state<number | null>(null);
  /** Where on a pane a dragged pane would land: which pane and which part of it. */
  let zoneAt = $state<null | { i: number; zone: Zone }>(null);
  /** The copy key is down during a pane drag: the drop boxes say Copy. */
  let paneCopy = $state(false);
  /** The part of a pane in view, from its top (a tall pane scrolled part way out shows its drop boxes there, and its
   *  zones are of that part: owner, Dec 3, the drops landed off the boxes in a stack with a scroll bar). */
  let vis = $state<null | { i: number; vt: number; vh: number }>(null);
  function seen(e: DragEvent, i: number): { top: number; h: number } {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const s = (e.currentTarget as HTMLElement).closest('.stack')?.getBoundingClientRect();
    const top = Math.max(r.top, s?.top ?? r.top);
    const h = Math.max(1, Math.min(r.bottom, s?.bottom ?? r.bottom) - top);
    const vt = Math.round(top - r.top);
    if (vis?.i !== i || vis.vt !== vt || vis.vh !== Math.round(h)) vis = { i, vt, vh: Math.round(h) };
    return { top, h };
  }
  /** The prototype's zones: the outer 22% of the width places beside, the top and bottom 30% start a row, the rest merges
   *  (of the part of the pane in view). */
  function zoneOf(e: DragEvent, i: number): Zone {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const v = seen(e, i);
    const [fx, fy] = [(e.clientX - r.left) / r.width, (e.clientY - v.top) / v.h];
    return fx < 0.22 ? 'left' : fx > 0.78 ? 'right' : fy < 0.3 ? 'top' : fy > 0.7 ? 'bottom' : 'middle';
  }
  function paneOver(e: DragEvent, i: number) {
    if (dragFrom == null) return overChans(e, i);
    paneCopy = isCopy(e);
    const zone = zoneOf(e, i);
    // over itself a pane only moves out of a shared row (or copies), as the prototype: nothing to show otherwise
    const alone = (rows().find((r) => r.includes(i)) ?? []).length === 1;
    if (dragFrom === i && !paneCopy && (zone === 'middle' || alone)) return void (zoneAt = null);
    e.preventDefault();
    zoneAt = { i, zone };
  }
  function paneDrop(e: DragEvent, i: number) {
    if (dragFrom == null) return dropChans(e, i);
    e.preventDefault();
    if (zoneAt) dropPane(dragFrom, i, zoneAt.zone, isCopy(e));
    dragFrom = dragging = dropAt = zoneAt = null;
  }

  const items = (i: number): MenuItem[] => [
    ...(hasChart(i)
      ? [
          { label: 'Event markers in this pane', checked: paneEvents(i), data: { pm: 'events' }, run: () => toggleEvents(i) },
          { label: isSpec(i) ? 'Window, colours and frequencies…' : 'Axis and scale…', data: { pm: 'axes' }, run: () => (axes = { ...menuAt!, i }) },
          { sep: true } as const,
        ]
      : []),
    ...(stack.panes[i]?.mode === 'gauges'
      ? [{ label: 'Add check tile ▸', data: { pm: 'checktile' }, keep: true, disabled: !tabChecks().length, tip: tabChecks().length ? undefined : 'No checks have run on this file', run: () => (menu = menu && { ...menu, checks: true }) } as MenuItem, { sep: true } as const]
      : []),
    { label: 'Rename pane…', data: { pm: 'rename' }, run: () => startRename(i), disabled: lk, tip: lk ? LOCKED : undefined },
    { label: 'Clear all channels', data: { pm: 'clear' }, run: () => clearPane(i), disabled: !stack.panes[i]?.channels.length },
    { label: 'Close others', run: () => closeOthers(i), disabled: stack.panes.length < 2 },
    { label: 'Close panes below', run: () => closeBelow(i), disabled: !hasBelow(i) },
    { label: 'Close pane', run: () => closePane(i) },
    { sep: true },
    { label: 'Duplicate', run: () => duplicate(i), disabled: !stack.panes[i]?.channels.length },
    { label: 'Duplicate beside', run: () => duplicate(i, true), disabled: !stack.panes[i]?.channels.length || !canSplitRight(i) },
    ...duplicateForItems(i),
    { label: 'Split right', run: () => splitRight(i), disabled: !canSplitRight(i) },
    { label: 'Split down', run: () => splitDown(i) },
    { label: 'Add a pane below', run: () => addPaneBelow(i) },
  ];

  /** The checks that ran on the file in front, by set (rules, which mark events, left out): what a check tile can show. */
  const tabChecks = () => Object.values(checks.runs[ui.path] ?? {}).flatMap((r) => r.outcomes.filter((o) => o.verdict !== 'mark').map((o) => ({ set: r.set, check: o.name })));
  const checkTileItems = (i: number): MenuItem[] => {
    const have = stack.panes[i]?.checkTiles ?? [];
    const out: MenuItem[] = [{ label: '‹ Back', data: { pm: 'checks-back' }, keep: true, run: () => (menu = menu && { ...menu, checks: false }) }];
    let set = '';
    for (const c of tabChecks()) {
      if (c.set !== set) out.push({ heading: (set = c.set) });
      out.push({ label: c.check, checked: have.some((t) => t.set === c.set && t.check === c.check), data: { ckadd: `${c.set}/${c.check}` }, run: () => addCheckTile(i, c.set, c.check) });
    }
    return out;
  };

  /** This pane's own choice, the opposite of what it shows now; it then stays whatever the top bar's E does. */
  function toggleEvents(i: number) {
    stack.panes[i].events = !paneEvents(i);
    actions.eventsRedraw();
  }

  const viewItems = (i: number): MenuItem[] =>
    VIEWS.map((v) => ({ label: v.label, note: v.hint, icon: VIEW_ICON[v.mode], checked: (stack.panes[i]?.mode ?? 'chart') === v.mode, radio: true, data: { vm: v.mode }, run: () => setMode(i, v.mode) }));

  let menuAt: { x: number; y: number } | null = null;
  function open(i: number, how: { anchor?: HTMLElement; at?: { x: number; y: number }; pre?: MenuItem[] }) {
    stack.sel = i;
    views = null;
    menu = { i, ...how };
    // the axes dialog opens where the menu was
    const r = how.anchor?.getBoundingClientRect();
    const [x, y] = r ? [r.left, r.bottom + 4] : [how.at!.x, how.at!.y];
    menuAt = { x: Math.max(8, Math.min(x, window.innerWidth - 400)), y: Math.max(8, Math.min(y, window.innerHeight - 460)) };
  }
  function outside(e: PointerEvent) {
    if (axes && !(e.target as HTMLElement).closest('.axdlg, .panemenu')) axes = null;
  }
  function key(e: KeyboardEvent) {
    if (axes && e.key === 'Escape') {
      axes = null;
      e.stopPropagation();
    }
  }
  /** A right-click on a pane's body (owner, Nov 28: the webview's own menu, Reload, showed there): on a chart's plot the
   *  time under the pointer (cursors, a marker, Fit, Back), then the pane's own menu; on another view, the pane's menu.
   *  What has a menu of its own (a chip, a table's row or header, a widget) opened it first. */
  function bodyContext(e: MouseEvent, i: number) {
    const el = e.target as HTMLElement;
    if (e.defaultPrevented || el.closest('.phead, [data-ch], input, textarea, select')) return;
    e.preventDefault();
    const at = { x: e.clientX, y: e.clientY };
    const mode = stack.panes[i]?.mode ?? 'chart';
    const hit = mode === 'chart' || mode === 'both' || mode === 'spectrogram' ? actions.timeAt(e.clientX, e.clientY) : null;
    const pre: MenuItem[] = [];
    if (hit && hit.pane === i) {
      const t = hit.t;
      pre.push(
        { heading: actions.timeText(t) },
        { label: 'Set cursor A here', data: { pc: 'a' }, run: () => actions.placeCursor('A', t) },
        { label: 'Set cursor B here', data: { pc: 'b' }, run: () => actions.placeCursor('B', t) },
        ...(ui.viewer ? [] : [{ label: 'Marker here', data: { pc: 'marker' }, tip: 'Adds a marker at this time (cursor A moves here)', run: () => (actions.placeCursor('A', t), actions.eventAdd(false)) } as MenuItem]),
        { label: 'Clear cursors', kbd: 'Esc', data: { pc: 'clear' }, disabled: !ui.anyCursor, run: actions.clearCursors },
        { sep: true },
        { label: 'Fit', kbd: 'F', data: { pc: 'fit' }, disabled: lk, tip: lk ? 'Unlock to change the view' : undefined, run: actions.fit },
        { label: 'Back', kbd: '⌥←', data: { pc: 'back' }, disabled: lk || !ui.canBack, tip: lk ? 'Unlock to change the view' : undefined, run: actions.back },
      );
    }
    // a Checks pane folds or opens every set and group at once (owner's 5.10, Dec 14)
    if (mode === 'checks') {
      const keys = [...(el.closest('section.pane')?.querySelectorAll<HTMLElement>('[data-cpfold]') ?? [])].map((b) => b.dataset.cpfold!);
      const folded = stack.panes[i]?.fold ?? [];
      pre.push(
        { label: 'Collapse all', data: { pc: 'collapse' }, disabled: !keys.some((k) => !folded.includes(k)), run: () => setFolds(i, keys) },
        { label: 'Expand all', data: { pc: 'expand' }, disabled: !folded.length, run: () => setFolds(i, []) },
      );
    }
    if (!pre.length && lk) return;
    open(i, { at, pre });
  }
  function context(e: MouseEvent, i: number) {
    // a chip's right-click is the channel's menu (app.ts); elsewhere on the title, the pane's
    if ((e.target as HTMLElement).closest('[data-ch]')) return;
    e.preventDefault();
    if (lk) return;
    open(i, { at: { x: e.clientX, y: e.clientY } });
  }
</script>

{#snippet heightGrip(i: number, now: number, label: string, tip: string)}
  <div
    class="hgrip"
    role="slider"
    aria-orientation="vertical"
    aria-valuemin={60}
    aria-valuemax={800}
    aria-valuenow={now}
    aria-label={label}
    tabindex="0"
    aria-disabled={lk}
    data-tip={lk ? 'Unlock to resize panes' : tip}
    onpointerdown={(e) => gripDown(e, i)}
    onpointermove={gripMove}
    onpointerup={() => (grip = null)}
    ondblclick={() => !lk && setPlotH(i, undefined)}
    onkeydown={(e) => !lk && gripKey(e, i)}
  ></div>
{/snippet}

{#snippet tileGrid(p: (typeof stack.panes)[number])}
                <div class="tiles" data-tiles style:height={p.mode === 'values' && p.h ? `${p.h}px` : undefined} style:flex={p.mode === 'values' && p.h ? 'none' : undefined}>
                  {#each p.channels as ch (ch)}
                    {@const st = tileStatOf(p, ch)}
                    {@const lvl = st ? undefined : stack.values[ch] != null ? stack.levels[ch] : stack.restingLevels[ch]}
                    {@const pi = stack.panes.indexOf(p)}
                    <!-- a tile shows the value, or one statistic (D-ui-90): a min or max says where, and a click puts A there -->
                    <div class="tile {lvl ?? ''}" class:stat={!!st} style="--c: {chCss(ch)}" data-tile={ch} data-level={lvl ?? ''} data-tstat={st ? (p.tileStat?.[ch]?.show ?? '') : undefined} role="button" tabindex="0"
                      data-tip={st?.t ? `At ${st.at} · click to put cursor A there` : 'Warn and alarm limits'}
                      onclick={(e) => !(e.target as HTMLElement).closest('[data-tmore]') && (st?.t ? actions.cursorAAt(st.t) : openChannelEditor(ch, 'limits'))}
                      oncontextmenu={(e) => (e.preventDefault(), e.stopPropagation(), (tileMenu = { i: pi, ch, at: { x: e.clientX, y: e.clientY } }))}
                      onkeydown={(e) => (e.key === 'Enter' || e.key === ' ') && !(e.target as HTMLElement).closest('[data-tmore]') && (e.preventDefault(), st?.t ? actions.cursorAAt(st.t) : openChannelEditor(ch, 'limits'))}>
                      <span class="tname">{chName(ch)}{#if st}<span class="tstat" data-tstatword> · {st.word}</span>{/if}</span>
                      <button class="tmore" data-tmore={ch} aria-haspopup="menu" aria-label="What the {chName(ch)} tile shows" data-tip="Show the value or a statistic" onclick={(e) => (tileMenu = { i: pi, ch, anchor: e.currentTarget as HTMLElement })}>{@html ICON.more}</button>
                      <span class="tval">{st ? st.text : (stack.values[ch] ?? stack.resting[ch] ?? '–')}</span>
                      {#if st?.at}<span class="tat" data-tat>at {st.at}</span>{/if}
                      {#if chUnit(ch)}<span class="tunit">{chUnit(ch)}</span>{/if}
                      <!-- the hint shows on the tile under the pointer in the selected pane only (many tiles: owner, Windows
                           test plan note 4); a limit's text stays; the quiet interface leaves the hint out -->
                      {#if limitText(chLimits(ch))}<span class="tlim">{limitText(chLimits(ch))}</span>{:else if !settings.quietUI}<span class="tlim hint" data-limhint>Click to set limits</span>{/if}
                    </div>
                  {:else}
                    <span class="mnote">Tick channels on the left to show them here</span>
                  {/each}
                </div>
{/snippet}

<svelte:document onpointerdown={outside} ondragstart={dragStart} ondragend={dragOver} />
<svelte:window onpointerup={() => (headGrab = null)} onkeydowncapture={key} ondropcapture={() => setTimeout(dragOver)} onpointermove={(e) => e.buttons === 0 && (carrying || dragging != null) && dragOver()} />

{#if ui.bandTag}
  {@const bt = ui.bandTag}
  <button
    class="bandtag"
    data-bandtag={bt.pane}
    style="left: {bt.x}px; top: {bt.y}px"
    data-tip="Select and show that table"
    onpointerleave={() => (ui.bandTag = null)}
    onclick={() => {
      stack.sel = bt.pane;
      document.querySelector(`#stack [data-pane="${bt.pane}"]`)?.scrollIntoView({ block: 'nearest' });
      ui.bandTag = null;
    }}>Pane {bt.pane + 1} · rows</button
  >
{/if}
<div id="stack" class="stack" class:nopanes={!stack.panes.length} class:chanover={chanOver === -1} ondragover={(e) => overChans(e, -1)} ondragleave={() => (chanOver = chanSide = null)} ondrop={(e) => dropChans(e, -1)} role="presentation" style="--ph: {rows().length <= 3 ? 150 : rows().length <= 5 ? 125 : 105}px">
  <!-- rows, columns and panes are keyed by the pane itself: keyed by index, closing a pane re-rendered every pane after it
       with the next one's channels (four tables of 193 channels: 2.9 s in the real window, 0.8 s keyed; owner, Dec 2) -->
  {#each rows() as row, r (stack.panes[row[0]])}
    {#if carrying || dragging != null}
      <div class="dropgap" class:over={gapOver === r} data-dropgap={r} role="presentation" ondragover={(e) => overGap(e, r)} ondragleave={() => (gapOver = null)} ondrop={(e) => dropGap(e, r)}>{gapText()}</div>
    {/if}
    <div class="prow" use:movesPlots>
      {#each columns(row) as col, ci (stack.panes[col[0]])}
        {#if ci > 0}
          <!-- the grip between two panes of a row: drag to share the width, double-click for equal widths (owner, Dec 3) -->
          <div class="wgrip" role="slider" aria-orientation="horizontal" aria-label="Width of the panes either side" aria-valuemin={0} aria-valuemax={100} aria-valuenow={wgripNow(row, col[0])} aria-disabled={lk} tabindex="0" data-wgrip={col[0]} data-tip={lk ? 'Unlock to resize panes' : 'Drag or use ← → to resize the panes either side (double-click: equal widths)'} onpointerdown={(e) => wgripDown(e, row)} onpointermove={wgripMove} onpointerup={() => (wgrip = null)} onkeydown={(e) => wgripKey(e, row)} ondblclick={() => !lk && setGrow(columns(row).map((c) => c[0]), null)}></div>
        {/if}
        <div class="pcol" style:flex-grow={stack.panes[col[0]].grow ?? 1}>
          {#each col as i (stack.panes[i])}
            {@const p = stack.panes[i]}
            <section class="pane" class:tablemode={p.mode === 'table'} class:sel={i === stack.sel} class:dragging={dragging === i} class:drop={dropAt === i} class:chanover={chanOver === i} data-side={chanOver === i ? (chanSide ?? undefined) : undefined} class:zone={zoneAt?.i === i} class:bandhover={ui.bandTag?.pane === i} data-zone={zoneAt?.i === i ? zoneAt.zone : undefined} data-copy={zoneAt?.i === i && paneCopy ? '' : undefined} data-pane={i} style={[p.h ? `--ph: ${p.h}px` : p.mode === 'spectrogram' ? '--ph: 220px' : '', vis?.i === i && (zoneAt?.i === i || chanOver === i) ? `--vt: ${vis.vt}px; --vh: ${vis.vh}px` : ''].filter(Boolean).join('; ') || undefined} ondragover={(e) => paneOver(e, i)} ondragleave={() => (zoneAt?.i === i && (zoneAt = null), chanOver === i && (chanSide = null))} ondrop={(e) => paneDrop(e, i)} oncontextmenu={(e) => bodyContext(e, i)} role="presentation">
              <div
                class="phead"
                use:fitChips={[i, p.channels.length]}
                role="group"
                aria-label="Pane {i + 1}"
                draggable={headGrab === i ? 'true' : undefined}
                onpointerdown={(e) => (headGrab = !lk && renaming !== i && e.button === 0 && emptyHead(e) ? i : null)}
                ondragstart={(e) => e.target === e.currentTarget && paneDragStart(e, i)}
                ondragend={(e) => e.target === e.currentTarget && paneDragEnd()}
                oncontextmenu={(e) => context(e, i)}
              >
                {#if !lk}
                  <!-- the prototype's grip: shows on hover, so a pane drag is easy to find (owner, Dec 1) -->
                  <span class="pgrip" data-pgrip role="button" tabindex="-1" aria-label="Drag pane {i + 1}" draggable="true" data-tip={`Drag to move this pane; hold ${COPY_KEY} to copy it`} ondragstart={(e) => paneDragStart(e, i)} ondragend={paneDragEnd}>{@html ICON.grip}</span>
                {/if}
                <span
                  class="pnum"
                  role="button"
                  tabindex="-1"
                  draggable={lk ? undefined : 'true'}
                  data-tip={lk ? 'Unlock to move panes' : `Drag to move this pane; hold ${COPY_KEY} to copy it`}
                  ondragstart={(e) => paneDragStart(e, i)}
                  ondragend={paneDragEnd}
                  ondblclick={() => startRename(i)}>{i + 1}</span
                >
                {#if renaming === i}
                  <input
                    class="pnameinp"
                    data-pname-input
                    aria-label="Name of pane {i + 1}"
                    maxlength="60"
                    placeholder="Name"
                    spellcheck="false"
                    bind:value={renameText}
                    use:focusSelect
                    onkeydown={(e) => {
                      if (e.key === 'Enter') finishRename(i);
                      else if (e.key === 'Escape') {
                        e.stopPropagation();
                        renaming = null;
                      }
                    }}
                    onblur={() => finishRename(i)}
                  />
                {:else if p.name}
                  <span class="pname" role="button" tabindex="-1" data-pname data-tip={lk ? p.name : 'Double-click to rename'} ondblclick={() => startRename(i)}>{p.name}</span>
                {/if}
                {#each p.channels.slice(0, CHIPS_DRAWN) as ch (ch)}
                  {@const info = ui.channels[ch]}
                  <span
                    class="chip"
                    data-ch={ch}
                    data-tip={(__VIEWER__ ? '' : 'Click for its display settings. ') + (lk ? 'Unlock to move it' : `Drag to another pane to move it; hold ${COPY_KEY} to copy`)}
                    style="--c: {chCss(ch)}"
                    draggable={lk ? undefined : 'true'}
                    role="presentation"
                    onclick={(e) => !(e.target as HTMLElement).closest('.cx') && openChannelEditor(ch)}
                    ondragstart={(e) => {
                      e.dataTransfer?.setData('application/x-tlm-chip', JSON.stringify({ ch, from: i }));
                      e.dataTransfer?.setData('text/plain', info?.name ?? String(ch));
                      dragLabel(e, chName(ch));
                    }}
                    ondragover={(e) => isChip(e) && (e.preventDefault(), e.stopPropagation())}
                    ondrop={(e) => dropChip(e, i, ch)}
                    >{chName(ch)}{#if failing.has(info?.name ?? '')}<span class="chkdot" class:warn={failing.get(info?.name ?? '') === 'warn'} data-chkdot data-tip="Used by a failing check"></span>{/if}{#if chUnit(ch)}<span class="unit">{chUnit(ch)}</span>{/if}{#if units(i).length > 1}<span class="side" data-side>· {axisKey(i, ch) === 'u1' ? 'R' : 'L'}</span>{/if}<span class="val" data-val={ch}
                      >{stack.values[ch] ?? ''}</span
                    ><button class="cx" data-chip-x={ch} disabled={lk} aria-label="Take {info?.name ?? ch} out of pane {i + 1}" data-tip={lk ? LOCKED : 'Take out of this pane'} onclick={(e) => (e.stopPropagation(), removeChannel(ch, i))}>{@html ICON.close}</button></span
                  >
                {:else}
                  <!-- a Checks pane with no channels isn't empty: it shows every check (owner, rc.4 plan 7.1's note) -->
                  {#if p.mode === 'checks'}<span class="mnote" data-every-check>Every check. Drag a channel here to show only the checks that read it.</span>
                  <!-- a Gauges pane of check tiles only isn't empty either (owner's 15.12, Dec 14) -->
                  {:else if p.mode === 'gauges' && p.checkTiles?.length}<span class="mnote" data-tiles-only>Drag a channel here to add its gauge.</span>
                  {:else}<span class="mnote" data-empty-pane>Empty pane. Drag a channel here, or select this pane and click a channel.</span>{/if}
                {/each}
                {#if folded[i]}
                  <button class="more" data-more-chips={i} aria-haspopup="menu" data-tip="Every channel in this pane, with its value" onclick={(e) => (chanList = chanList?.i === i ? null : { i, anchor: e.currentTarget as HTMLElement })}>+{folded[i]}</button>
                {/if}
                <span class="spacer"></span>
                {#if stack.coarse[i]}
                  <span class="pill" data-coarse data-tip="Drawn from summaries; the exact view follows">coarse</span>
                {/if}
                {#if p.mode === 'xy' && p.channels.length > 1}
                  <!-- the prototype's XY controls, in the header beside the view button (sheet B5) -->
                  <select class="xysel" data-xsel aria-label="X axis channel" data-tip="Channel on the horizontal axis" onchange={(e) => setXy(i, { x: Number(e.currentTarget.value), xyView: undefined })}>
                    {#each p.channels as c (c)}<option value={c} selected={c === xyAxisOf(i)}>X: {chName(c)}</option>{/each}
                  </select>
                  <button class="tbtn xyb" data-xyeq aria-pressed={xyEqualOf(i)} data-tip="Equal scale: one unit is the same length on both axes (longitude is corrected for latitude), so shapes aren't stretched" onclick={() => setXy(i, { xyEqual: !xyEqualOf(i), xyView: undefined })}>1:1</button>
                  <button class="tbtn xyb" data-xyfit disabled={!p.xyView} data-tip="Fit: back to automatic ranges (or double-click the plot). Scroll zooms at the pointer; drag with Box zoom or Pan as the toolbar's mouse mode says." onclick={() => setXy(i, { xyView: undefined })}>Fit</button>
                {/if}
                {#if p.mode === 'spectrogram' && p.channels.length > 1}
                  <select class="xysel" data-specch aria-label="Channel of the spectrogram" data-tip="The channel shown: a spectrogram is of one" value={specChannelOf(i)} onchange={(e) => setSpec(i, { channel: Number(e.currentTarget.value) })}>
                    {#each p.channels as c (c)}<option value={c}>{chName(c)}</option>{/each}
                  </select>
                {/if}
                <button
                  class="pmore vmenu"
                  data-vmenu
                  aria-haspopup="menu"
                  aria-label="View of pane {i + 1}: {viewName(i)}"
                  disabled={lk}
                  data-tip={lk ? `View: ${viewName(i).toLowerCase()}. Unlock to change it` : `View: ${viewName(i).toLowerCase()}. Click to change`}
                  aria-expanded={views?.i === i}
                  onclick={(e) => {
                    menu = null;
                    views = views?.i === i ? null : { i, anchor: e.currentTarget as HTMLElement };
                  }}>{@html VIEW_ICON[p.mode ?? 'chart']}<span class="vchev">{@html ICON.chev}</span></button
                >
                <!-- the prototype's pane actions, in its order, on hover or focus; those that don't fit give way, rarer first
                     (each is also in ⋯; see fitChips) (owner decision 9) -->
                {#if hasChart(i)}
                  <button class="pmore pact-axis" data-paxis aria-label="{isSpec(i) ? 'Settings of the spectrogram in' : 'Axis and scale of'} pane {i + 1}" data-tip={isSpec(i) ? 'Pane settings: window, colours, frequencies' : 'Pane settings: axis range, label, decimals, log scale'} onclick={(e) => { const r = (e.currentTarget as HTMLElement).getBoundingClientRect(); axes = { i, x: Math.max(8, Math.min(r.left, window.innerWidth - 400)), y: Math.min(r.bottom + 4, window.innerHeight - 460) }; }}>{@html ICON.settings}</button>
                {/if}
                {#if p.channels.length && (!p.mode || p.mode === 'chart' || p.mode === 'both' || p.mode === 'cv' || p.mode === 'table' || p.mode === 'spectrogram')}
                  <button class="pmore pact-ev" data-pevents aria-pressed={paneEvents(i)} aria-label="Event markers in pane {i + 1}" data-tip={paneEvents(i) ? 'Hide event markers in this pane' : 'Show event markers in this pane'} onclick={() => toggleEvents(i)}>{@html ICON.events}</button>
                {/if}
                {#if p.channels.length}
                  <button class="pmore pact-dup" data-pdup disabled={lk} aria-label="Duplicate pane {i + 1}" data-tip={lk ? LOCKED : "Duplicate this pane below, with the same channels, view, sort and filters. Shift-click puts the copy beside it."} onclick={(e) => duplicate(i, e.shiftKey && canSplitRight(i))}>{@html ICON.dup}</button>
                {/if}
                <button class="pmore pact-split" data-psplit disabled={lk || !canSplitRight(i)} aria-label="Split pane {i + 1}" data-tip={lk ? LOCKED : canSplitRight(i) ? 'Split: add an empty pane on the right. To pick a side, drag a channel onto the left or right edge of a pane.' : 'A row holds up to 4 panes'} onclick={() => splitRight(i)}>{@html ICON.split}</button>
                <button
                  class="pmore"
                  data-pmenu
                  aria-haspopup="menu"
                  aria-label="More for pane {i + 1}"
                  disabled={lk}
                  data-tip={lk ? LOCKED : 'Close, duplicate or split (also on right-click)'}
                  aria-expanded={menu?.i === i}
                  onclick={(e) => (menu?.i === i ? (menu = null) : open(i, { anchor: e.currentTarget as HTMLElement }))}>{@html ICON.more}</button
                >
                <button class="pmore pact-close" data-pclose disabled={lk} aria-label="Close pane {i + 1}" data-tip={lk ? LOCKED : 'Close this pane'} onclick={() => closePane(i)}>{@html ICON.close}</button>
              </div>
              {#if p.mode === 'values'}
                {@render tileGrid(p)}
                {@render heightGrip(i, p.h ?? 150, 'Values height', 'Drag to resize the values (double-click resets, ↑ ↓ step)')}
              {:else if p.mode === 'table'}
                <Table {i} alone height={p.tableH ?? null} />
              {:else if p.mode === 'stats'}
                <StatsPane {i} locked={lk} />
                {@render heightGrip(i, p.h ?? 180, 'Stats height', 'Drag to resize the statistics (double-click resets, ↑ ↓ step)')}
              {:else if p.mode === 'spectrum'}
                <Spectrum {i} />
              {:else if p.mode === 'checks'}
                <ChecksPane {i} />
                {@render heightGrip(i, p.h ?? 240, 'Checks height', 'Drag to resize the list (double-click resets, ↑ ↓ step)')}
              {:else if p.mode === 'gauges'}
                <Gauges {i} />
                {@render heightGrip(i, p.h ?? 240, 'Gauges height', 'Drag to resize the gauges (double-click resets, ↑ ↓ step)')}
              {:else if p.mode === 'xy'}
                <XY {i} />
                {@render heightGrip(i, p.h ?? 340, 'Plot height', 'Drag to resize the plot (double-click resets, ↑ ↓ step)')}
              {:else}
                {#if ui.filtered && ui.filtered.pane !== i}
                  <div class="fchip" data-fchip>
                    Filtered · {ui.filtered.rows.toLocaleString()} rows hidden
                    <button aria-label="Show all rows again" data-tip="Show every row again" onclick={() => setTable(ui.filtered!.pane, { tfilt: { ...stack.panes[ui.filtered!.pane]?.tfilt, apply: undefined } })}>{@html ICON.close}</button>
                  </div>
                {/if}
                <div class="plot" style="--pb: {labelled(i) ? PAD.timeLabels : 4}px; --pr: {rightPad()}px"></div>
                {#if p.mode === 'spectrogram'}<SpectrogramInfo {i} />{/if}
                <!-- the chart's height grip: under the plot, except Chart and values, where it sits under the tiles at the pane's
                     bottom (sheet B5); Chart and table also has the table's grip at its bottom, as the prototype -->
                {#if p.mode !== 'cv'}{@render heightGrip(i, p.h ?? (p.mode === 'spectrogram' ? 220 : 150), 'Chart height', 'Drag to resize the chart (double-click resets, ↑ ↓ step)')}{/if}
                {#if p.mode === 'both'}<Table {i} height={p.tableH ?? 210} />{/if}
                {#if p.mode === 'cv'}{@render tileGrid(p)}{@render heightGrip(i, p.h ?? 150, 'Chart height', 'Drag to resize the chart above the values (double-click resets, ↑ ↓ step)')}{/if}
              {/if}
            </section>
          {/each}
        </div>
      {/each}
    </div>
    {#if r < rows().length - 1}
      <div class="rgap"><button data-gap={r} disabled={lk} aria-label="Add a pane here" data-tip={lk ? LOCKED : 'Add a pane between these rows'} onclick={() => addPaneBelow(row[row.length - 1])}>{@html ICON.plus}</button></div>
    {/if}
  {/each}
  {#if (carrying || dragging != null) && stack.panes.length}
    <div class="dropgap" class:over={gapOver === rows().length} data-dropgap={rows().length} role="presentation" ondragover={(e) => overGap(e, rows().length)} ondragleave={() => (gapOver = null)} ondrop={(e) => dropGap(e, rows().length)}>{gapText()}</div>
  {/if}
  {#if !stack.panes.length && ui.file}
    <div class="nopanes" data-nopanes>
      <p class="np-title">No channels plotted</p>
      <p class="muted">Drag a channel here, click a channel in Explorer, or use its Chart and Table buttons.</p>
      <button class="addpane big" id="addFirst" onclick={() => addPaneBelow(0)}>{@html ICON.plus}Add pane</button>
    </div>
  {/if}
  <!-- in the stack, as the prototype's: it scrolls with the panes, and a channel dropped on it makes a new pane -->
  <AddPane />
</div>

{#if tileMenu}
  <Menu class="tilemenu" label="Tile of {ui.channels[tileMenu.ch]?.name ?? 'channel'}" anchor={tileMenu.anchor} at={tileMenu.at} onclose={() => (tileMenu = null)} items={tileStatItems(tileMenu.i, tileMenu.ch)} />
{/if}

{#if views}
  <Menu
    class="viewmenu"
    label="View of pane {(views?.i ?? 0) + 1}"
    anchor={views?.anchor}
    onclose={() => (views = null)}
    items={views ? viewItems(views.i) : []}
  />
{/if}

{#if axes && stack.panes[axes.i]}
  <AxisDialog i={axes.i} x={axes.x} y={axes.y} onclose={() => (axes = null)} />
{/if}

{#if chanList && stack.panes[chanList.i]}
  <Menu class="chanlist{listDrag ? ' listdrag' : ''}" label="Channels in pane {(chanList?.i ?? 0) + 1}" anchor={chanList?.anchor} onclose={() => (chanList = null)}>
    {#each chanList ? (stack.panes[chanList.i]?.channels ?? []) : [] as ch (ch)}
      <!-- each drags as its chip does (the prototype's +N list): to another pane, an edge or a gap; the copy key copies -->
      <div
        class="mi"
        role="menuitem"
        tabindex="-1"
        style="--c: {chCss(ch)}"
        data-listch={ch}
        draggable={viewLocked() ? undefined : 'true'}
        data-tip={viewLocked() ? undefined : `Drag to another pane to move it; hold ${COPY_KEY} to copy`}
        ondragstart={(e) => {
          e.dataTransfer?.setData('application/x-tlm-chip', JSON.stringify({ ch, from: chanList?.i ?? 0 }));
          e.dataTransfer?.setData('text/plain', ui.channels[ch]?.name ?? String(ch));
          listDrag = true;
        }}
        ondragend={() => ((listDrag = false), (chanList = null))}
        oncontextmenu={(e) => (e.preventDefault(), (listMenu = { ch, i: chanList?.i ?? 0, at: { x: e.clientX, y: e.clientY } }))}><span class="sw8" style="background: var(--c)"></span><span class="nm">{chName(ch)}</span>{#if chUnit(ch)}<span class="hint">{chUnit(ch)}</span>{/if}<span class="hint num">{stack.values[ch] ?? stack.resting[ch] ?? ''}</span
        ><!-- as a chip's ×: a channel folded into +N can be taken out too (rc.3 test plan 6.2) --><button class="cx" data-list-x={ch} disabled={viewLocked()} aria-label="Take {ui.channels[ch]?.name ?? ch} out of pane {(chanList?.i ?? 0) + 1}" data-tip={viewLocked() ? LOCKED : 'Take out of this pane'} onclick={(e) => (e.stopPropagation(), removeChannel(ch, chanList?.i ?? 0))}>{@html ICON.close}</button></div>
    {/each}
  </Menu>
{/if}
{#if listMenu}
  <Menu class="listchmenu" label={ui.channels[listMenu.ch]?.name ?? 'Channel'} at={listMenu.at} onclose={() => (listMenu = null)} items={listMenu ? listItems(listMenu.ch, listMenu.i) : []} />
{/if}

{#if menu}
  <Menu class="panemenu" label="Pane {(menu?.i ?? 0) + 1}" anchor={menu?.anchor} at={menu?.at} onclose={() => (menu = null)} items={menu ? (menu.checks ? checkTileItems(menu.i) : [...(menu.pre ?? []), ...(menu.pre?.length && !lk ? [{ heading: `Pane ${menu.i + 1}` }] : []), ...(menu.pre?.length && lk ? [] : items(menu.i))]) : []} />
{/if}

<style>
  /* while one of its channels is dragged the +N list fades and lets the drag reach the panes under it */
  :global(.chanlist.listdrag) {
    opacity: 0.2;
    pointer-events: none;
  }
  :global(.chanlist .mi[draggable='true']) {
    cursor: grab;
  }
  :global(.chanlist .mi .cx) {
    flex: none;
    margin-right: -4px;
    visibility: hidden;
    display: inline-grid;
  }
  :global(.chanlist .mi:hover .cx),
  :global(.chanlist .mi .cx:focus-visible) {
    visibility: visible;
  }
  .chkdot {
    display: inline-block;
    width: 6px;
    height: 6px;
    margin-left: 5px;
    border-radius: 50%;
    background: var(--danger);
  }
  .chkdot.warn {
    background: var(--warn);
  }
  .stack.nopanes {
    flex: 1;
  }
  .prow {
    display: flex;
    flex: none;
    gap: 8px;
  }
  .wgrip {
    flex: none;
    width: 6px;
    margin: 0 -7px;
    z-index: 3;
    cursor: col-resize;
    border-radius: 4px;
  }
  .wgrip:hover,
  .wgrip:active,
  .wgrip:focus-visible {
    background: var(--accent-line);
  }
  .pcol {
    display: flex;
    flex: 1 1 0;
    flex-direction: column;
    min-width: 0;
  }
  /* a table pane: the prototype's height, the chart's and 96 px, 240 px at least */
  .pane.tablemode :global(.ptable) {
    flex: none;
    height: max(240px, calc(var(--ph) + 96px));
  }
  .rgap {
    position: relative;
    z-index: 2;
    flex: none;
    width: 56px;
    height: 6px;
    margin: -3px 0;
  }
  .rgap button {
    position: absolute;
    left: 18px;
    top: -8px;
    display: none;
    place-items: center;
    width: 22px;
    height: 22px;
    padding: 0;
    border: 1px solid var(--accent-line);
    border-radius: 50%;
    background: var(--surface);
    color: var(--accent);
  }
  .rgap button :global(svg) {
    width: 12px;
    height: 12px;
  }
  .rgap:hover button,
  .rgap button:focus-visible {
    display: inline-grid;
  }
  .nopanes {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    margin: 40px 0;
  }
  .dropgap {
    display: flex;
    flex: none;
    align-items: center;
    justify-content: center;
    height: 34px;
    margin: 0 0 6px;
    border: 1.5px dashed var(--border);
    border-radius: 8px;
    color: var(--fg-muted);
    font-size: 12px;
  }
  .dropgap.over {
    border-color: var(--accent);
    background: color-mix(in srgb, var(--accent) 10%, transparent);
    color: var(--fg);
  }
  .addpane.big {
    margin: 10px 0 0;
    border-style: solid;
  }
  .np-title {
    margin: 0;
    font-size: 15px;
  }
  .more {
    flex: none;
    height: 22px;
    padding: 0 6px;
    border: 0;
    border-radius: 4px;
    background: var(--accent-soft);
    color: var(--accent);
    font: 11.5px var(--font-data);
  }
  .cx {
    display: none;
    place-items: center;
    width: 18px;
    height: 18px;
    padding: 0;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--fg-muted);
  }
  .cx :global(svg) {
    width: 9px;
    height: 9px;
  }
  .cx:hover {
    background: var(--raised);
    color: var(--fg);
  }
  .pane {
    position: relative;
  }
  .fchip {
    position: absolute;
    top: 6px;
    right: 8px;
    z-index: 4;
    display: flex;
    gap: 6px;
    align-items: center;
    padding: 2px 4px 2px 8px;
    font-size: 11.5px;
    color: var(--fg);
    background: var(--raised);
    border: 1px solid var(--border);
    border-radius: 12px;
  }
  .fchip button {
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    padding: 0;
    color: var(--fg-muted);
    cursor: pointer;
    background: transparent;
    border: 0;
    border-radius: 50%;
  }
  .fchip button:hover {
    color: var(--fg);
    background: var(--grid);
  }
  .chip:hover .cx,
  .cx:focus-visible {
    display: inline-grid;
  }
  .chip[draggable='true'] {
    cursor: grab;
  }
  .side {
    color: var(--fg-muted);
    font: 11.5px var(--font-data);
  }
  .hgrip {
    flex: none;
    height: 6px;
    margin-top: -2px;
    cursor: row-resize;
    border-radius: 3px;
  }
  .hgrip:hover,
  .hgrip:active {
    background: var(--accent-line);
  }
  /* the drop outlines, as the prototype's: the pane under a drag gets an accent ring, and a labelled box shows where the drop
     lands (a channel at an edge; a pane at an edge, the top or bottom, or the middle) */
  .pane.chanover,
  .pane.zone {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px var(--accent) inset;
  }
  .stack.chanover {
    box-shadow: inset 0 -2px 0 var(--accent);
  }
  .pane.dragging {
    opacity: 0.45;
  }
  /* the table pane whose rows the band under the pointer shows */
  .pane.bandhover {
    box-shadow: 0 0 0 2px var(--accent) inset;
  }
  .bandtag {
    position: fixed;
    z-index: 30;
    padding: 2px 8px;
    border: 1px solid var(--accent);
    border-radius: 4px;
    background: var(--bg);
    color: var(--fg);
    font-size: 11px;
    cursor: pointer;
  }
  .pane[data-side]::after,
  .pane[data-zone]::after {
    position: absolute;
    z-index: 5;
    display: flex;
    align-items: center;
    justify-content: center;
    border: 1.5px dashed var(--accent);
    border-radius: 8px;
    background: color-mix(in srgb, var(--accent) 16%, var(--plot-bg));
    color: var(--fg);
    font-size: 12px;
    font-weight: 500;
    text-align: center;
    pointer-events: none;
  }
  /* the boxes cover the part of the pane in view (--vt from its top, --vh tall) */
  .pane[data-side]::after,
  .pane[data-zone='left']::after,
  .pane[data-zone='right']::after {
    content: 'Place on the left';
    top: calc(var(--vt, 0px) + 4px);
    height: calc(var(--vh, 100%) - 8px);
    left: 4px;
    width: 22%;
  }
  .pane[data-side='right']::after,
  .pane[data-zone='right']::after {
    content: 'Place on the right';
    right: 4px;
    left: auto;
  }
  .pane[data-zone='top']::after,
  .pane[data-zone='bottom']::after {
    content: 'Move to a new row above';
    top: calc(var(--vt, 0px) + 4px);
    left: 4px;
    right: 4px;
    height: calc(var(--vh, 100%) * 0.3);
  }
  .pane[data-zone='bottom']::after {
    content: 'Move to a new row below';
    top: calc(var(--vt, 0px) + var(--vh, 100%) * 0.7 - 4px);
  }
  .pane[data-zone='middle']::after {
    content: 'Merge into this pane';
    top: calc(var(--vt, 0px) + var(--vh, 100%) * 0.3);
    height: calc(var(--vh, 100%) * 0.4);
    left: 22%;
    right: 22%;
  }
  .pane[data-zone='left'][data-copy]::after {
    content: 'Copy to the left';
  }
  .pane[data-zone='right'][data-copy]::after {
    content: 'Copy to the right';
  }
  .pane[data-zone='top'][data-copy]::after {
    content: 'Copy to a new row above';
  }
  .pane[data-zone='bottom'][data-copy]::after {
    content: 'Copy to a new row below';
  }
  .pane[data-zone='middle'][data-copy]::after {
    content: 'Add its channels here';
  }
  .pnum {
    cursor: grab;
  }
  .pane.sel .pnum,
  .pnum:hover {
    color: var(--accent);
    font-weight: 600;
  }
  .pgrip {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: 14px;
    height: 22px;
    margin: 0 -4px 0 -6px;
    color: var(--fg-muted);
    cursor: grab;
    visibility: hidden;
  }
  .pgrip :global(svg) {
    width: 12px;
    height: 12px;
  }
  .phead:hover .pgrip,
  .pgrip:focus-visible {
    visibility: visible;
  }
  .pgrip:hover {
    color: var(--accent);
  }
  .phead[draggable='true'] {
    cursor: grab;
  }
  .pmore {
    display: inline-grid;
    place-items: center;
    min-width: 26px;
    height: 26px;
    gap: 2px;
    padding: 0;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--fg-muted);
    visibility: hidden;
  }
  .pmore :global(svg) {
    width: 12px;
    height: 12px;
  }
  .pmore:hover {
    background: var(--raised);
    color: var(--fg);
  }
  /* the view button, as the prototype's .vmenu: the view's icon and a ▾ in a raised box */
  .vmenu {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    padding: 0 4px 0 6px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--raised);
    color: var(--fg);
  }
  .vmenu :global(svg) {
    width: 15px;
    height: 15px;
  }
  .vmenu:hover {
    border-color: var(--accent-line);
    background: var(--raised);
  }
  .pname {
    flex: none;
    max-width: 18ch;
    overflow: hidden;
    color: var(--fg);
    font-size: 12px;
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pnameinp {
    flex: none;
    width: 16ch;
    height: 22px;
    padding: 0 6px;
    border: 1px solid var(--accent);
    border-radius: 4px;
    background: var(--surface);
    color: var(--fg);
    font: inherit;
    font-size: 12px;
  }
  .phead:hover .pmore,
  .pane.sel .pmore,
  .pmore:focus-visible {
    visibility: visible;
  }
  /* XY's controls in the header, as the prototype's .xysel and .xyb: shown with the other header tools */
  .xysel {
    min-height: 24px;
    max-width: 140px;
    padding: 0 4px;
    border: 1px solid var(--border);
    border-radius: 4px;
    background: var(--raised);
    color: var(--fg);
    font: 11.5px var(--font-ui);
  }
  .xyb {
    min-height: 24px;
    padding: 0 7px;
  }
  .xyb[aria-pressed='true'] {
    border-color: var(--accent-line);
    background: var(--accent-soft);
  }
  .xyb:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .xysel,
  .xyb {
    visibility: hidden;
  }
  .phead :global(.pmore[hidden]) {
    display: none;
  }
  .pmore[data-pevents][aria-pressed='true'] {
    color: var(--accent);
  }
  .phead:hover :is(.xysel, .xyb),
  .pane.sel :is(.xysel, .xyb),
  .phead :is(.xysel, .xyb):focus-visible {
    visibility: visible;
  }
  .vchev {
    display: inline-flex;
    color: var(--fg-muted);
  }
  .vmenu .vchev :global(svg) {
    width: 10px;
    height: 10px;
  }
  /* a name over what the view shows, which can take two lines: room above and below, so that rows stay apart */
  :global(.viewmenu .mi) {
    min-height: 44px;
    padding-top: 6px;
    padding-bottom: 6px;
  }
  :global(.viewmenu .mi .nm) {
    display: flex;
    flex-direction: column;
    gap: 2px;
    line-height: 1.25;
    white-space: normal;
  }
  :global(.viewmenu .mi[aria-checked='true']) {
    background: var(--accent-soft);
  }
  .tiles {
    display: flex;
    flex: 1;
    flex-wrap: wrap;
    align-content: flex-start;
    gap: 8px;
    min-height: 0;
    padding: 8px;
    overflow: auto;
  }
  .tile {
    display: flex;
    flex-direction: column;
    min-width: 120px;
    padding: 8px 12px;
    border: 1px solid var(--grid);
    border-left: 3px solid var(--c);
    border-radius: 8px;
  }
  .tile {
    cursor: pointer;
  }
  .tile.ok {
    border-color: color-mix(in srgb, var(--good) 45%, var(--grid));
    background: color-mix(in srgb, var(--good) 8%, transparent);
  }
  .tile.warn {
    border-color: color-mix(in srgb, var(--warn) 60%, var(--grid));
    background: color-mix(in srgb, var(--warn) 12%, transparent);
  }
  .tile.alarm {
    border-color: color-mix(in srgb, var(--danger) 60%, var(--grid));
    background: color-mix(in srgb, var(--danger) 14%, transparent);
  }
  .tile.ok,
  .tile.warn,
  .tile.alarm {
    border-left-color: var(--c);
  }
  .tlim {
    font-size: 11px;
    color: var(--fg-muted);
  }
  .tlim.hint {
    visibility: hidden;
  }
  .pane.sel .tile:hover .tlim.hint,
  .tile:focus-visible .tlim.hint {
    visibility: visible;
  }
  .tname {
    font-size: 11.5px;
    color: var(--fg-muted);
  }
  .tile {
    position: relative;
  }
  /* what the tile shows: the ⋯ appears on hover or focus, as other row actions */
  .tmore {
    position: absolute;
    top: 4px;
    right: 4px;
    display: none;
    width: 22px;
    height: 22px;
    padding: 0;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--fg-muted);
  }
  .tmore :global(svg) {
    width: 14px;
    height: 14px;
  }
  .tile:hover .tmore,
  .tile:focus-within .tmore {
    display: inline-grid;
    place-items: center;
  }
  .tmore:hover {
    background: var(--raised);
    color: var(--fg);
  }
  .tstat {
    color: var(--fg-muted);
  }
  .tat {
    color: var(--fg-muted);
    font: 11px var(--font-data);
  }
  .tval {
    font-family: var(--font-data);
    font-size: 26px;
  }
  .tunit {
    font-family: var(--font-data);
    font-size: 11px;
    color: var(--fg-muted);
  }
  :global(.viewmenu small) {
    font-size: 11px;
    color: var(--fg-muted);
  }
</style>

