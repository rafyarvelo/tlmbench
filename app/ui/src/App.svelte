<!-- The window: the icon rail, the top bar, the left sidebar (Explorer or Settings), the pane stack with its
     overview, Measure on the right, and the status bar (a setting). app.ts drives the stack, the channel list and
     Measure's contents; it finds them by id, so they stay in the page (hidden, not removed). -->
<script lang="ts">
  import Explorer from './shell/Explorer.svelte';
  import PaneStack from './shell/PaneStack.svelte';
  import Rail from './shell/Rail.svelte';
  import Settings from './shell/Settings.svelte';
  import NoFile from './shell/NoFile.svelte';
  import StartPage from './shell/StartPage.svelte';
  import TopBar from './shell/TopBar.svelte';
  import Transport from './shell/Transport.svelte';
  import LiveStrip from './shell/LiveStrip.svelte';
  import Connect from './shell/Connect.svelte';
  import DescriptorForm from './shell/DescriptorForm.svelte';
  import ChannelEditor from './shell/ChannelEditor.svelte';
  import DeriveDialog from './shell/DeriveDialog.svelte';
  import RecipesDialog from './shell/RecipesDialog.svelte';
  import ShareDialog from './shell/ShareDialog.svelte';
  import WidgetEditor from './shell/WidgetEditor.svelte';
  import SlotPicker from './shell/SlotPicker.svelte';
  import WidgetTrust from './shell/WidgetTrust.svelte';
  import Ask from './shell/Ask.svelte';
  import ExportDialog from './shell/ExportDialog.svelte';
  import HtmlExportDialog from './shell/HtmlExportDialog.svelte';
  import CheckEditor from './shell/CheckEditor.svelte';
  import FileStats from './shell/FileStats.svelte';
  import Report from './shell/Report.svelte';
  import Checks from './shell/Checks.svelte';
  import Events from './shell/Events.svelte';
  import Layouts from './shell/Layouts.svelte';
  import ImportDialog from './shell/ImportDialog.svelte';
  import { live } from './live.svelte';
  import { play } from './play.svelte';
  import { ICON } from './icons';
  import { GROUP_OF, leftView, type PanelId, setSetting, settings } from './settings.svelte';
  import { panelDrag, panelDrop, panelLeave, panelOver } from './panels.svelte';
  import MeasurePanel from './shell/MeasurePanel.svelte';
  import { actions, measureShown, ui } from './ui.svelte';
  import { tabs } from './tabs.svelte';
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import { holdFocus, keepFocus } from './focustrap';
  import { busy, invoke } from './busy.svelte';

  const L = $derived(settings.panelLayout);
  /** The left sidebar shows one rail group at a time; the right one all its panels. */
  const view = $derived(leftView());
  /** With Measure's panels on it, the right sidebar also opens by itself when both cursors are placed. */
  const shown = $derived(L.right.length > 0 && measureShown(settings.measureOpen, settings.measureAuto && L.right.some((id) => GROUP_OF[id] === 'measure')));
  const leftShown = $derived(!!view && L.left.length > 0);

  /** The window's title follows the tab in front, with a dot while its layout has unsaved changes. */
  const title = $derived.by(() => {
    const t = tabs.list.find((x) => x.key === tabs.active);
    return t ? `${t.dirty ? '• ' : ''}${t.name} — TelemetryBench` : 'TelemetryBench';
  });
  $effect(() => {
    document.title = title;
    getCurrentWindow().setTitle(title).catch(() => {});
  });

  /** The status bar's core figures, about once a second while it shows: memory (the chunk cache's share) and load. */
  const usage = $state({ mem: '', load: '' });
  const mb = (b: number) => (b >= 10 * 2 ** 30 ? `${(b / 2 ** 30).toFixed(0)} GB` : b >= 2 ** 30 ? `${(b / 2 ** 30).toFixed(1)} GB` : `${Math.round(b / 2 ** 20)} MB`);
  $effect(() => {
    if (!settings.showPerf) return;
    let last: { cpu: number; at: number } | null = null;
    const poll = async () => {
      const u = await invoke<{ memory: number | null; chunks: number; chunkBudget: number; cpuSeconds: number | null }>('usage').catch(() => null);
      if (!u) return;
      usage.mem = u.memory != null ? `Memory ${mb(u.memory)} · chunks ${mb(u.chunks)}` : `Chunks ${mb(u.chunks)}`;
      const at = performance.now();
      if (u.cpuSeconds != null && last) usage.load = `Load ${Math.max(0, Math.round(((u.cpuSeconds - last.cpu) / ((at - last.at) / 1000)) * 100))}%`;
      if (u.cpuSeconds != null) last = { cpu: u.cpuSeconds, at };
    };
    void poll();
    const id = setInterval(poll, 1000);
    return () => clearInterval(id);
  });

  /** Under 980 px the sidebars wrap onto rows of their own above and below the panes. */
  let winW = $state(1440);
  const MIN_PLOTS = 420;
  let workEl: HTMLElement | undefined = $state();

  /** Drags a sidebar's inner edge: 200 px up to half the window, keeping room for the plots. */
  function grip(e: PointerEvent, which: 'left' | 'measure') {
    const other = (which === 'left' ? document.getElementById('measure') : document.getElementById('side'))!;
    const otherW = other.hidden ? 0 : other.offsetWidth;
    const docksLeft = which === 'left';
    const box = workEl!.getBoundingClientRect();
    const max = Math.max(200, Math.min(box.width / 2, box.width - MIN_PLOTS - otherW));
    const move = (m: PointerEvent) => {
      const w = docksLeft ? m.clientX - box.left : box.right - m.clientX;
      setSetting(which === 'left' ? 'leftWidth' : 'measureWidth', Math.round(Math.max(200, Math.min(max, w))));
    };
    const up = () => {
      removeEventListener('pointermove', move);
      removeEventListener('pointerup', up);
    };
    e.preventDefault();
    addEventListener('pointermove', move);
    addEventListener('pointerup', up);
  }

  // a browser tab has no Layouts or Rules & checks: a sidebar left on one (saved by an earlier page) shows Explorer
  $effect(() => {
    if (ui.browserOnly && (settings.leftPanel === 'checks' || settings.leftPanel === 'layouts' || settings.leftPanel === 'events')) setSetting('leftPanel', 'explorer');
  });

  // Ctrl+B: the left sidebar; Ctrl+Alt+B: Measure
  function key(e: KeyboardEvent) {
    if (!(e.ctrlKey || e.metaKey) || e.key.toLowerCase() !== 'b' || e.shiftKey) return;
    e.preventDefault();
    if (e.altKey) (document.querySelector('[data-rail="measure"]') as HTMLButtonElement | null)?.click();
    else setSetting('leftPanel', leftShown ? '' : settings.leftPanel || 'explorer');
  }
</script>

<svelte:window onkeydown={key} onkeydowncapture={holdFocus} onfocusincapture={keepFocus} bind:innerWidth={winW} />

{#snippet panel(id: PanelId, off: boolean)}
  {#if id === 'explorer'}
    <div class="exwrap" data-panel="explorer" class:drop-before={panelDrag.before === id && !!panelDrag.side} hidden={off}><Explorer /></div>
  {:else if id === 'events'}
    <div class="evwrap" data-panel="events" class:drop-before={panelDrag.before === id && !!panelDrag.side} hidden={off}><Events /></div>
  {:else if ui.browserOnly && (id === 'checks' || id === 'layouts')}
    <!-- after v1 in a browser tab: not drawn -->
  {:else if id === 'checks'}
    <div class="ckwrap" data-panel="checks" class:drop-before={panelDrag.before === id && !!panelDrag.side} hidden={off}><Checks /></div>
  {:else if id === 'layouts'}
    <div class="lywrap" data-panel="layouts" class:drop-before={panelDrag.before === id && !!panelDrag.side} hidden={off}><Layouts /></div>
  {:else if id === 'settings'}
    <div class="setwrap" data-panel="settings" class:drop-before={panelDrag.before === id && !!panelDrag.side} hidden={off}><Settings /></div>
  {:else if !off}
    <div class="mwrap" data-panel={id} class:drop-before={panelDrag.before === id && !!panelDrag.side}><MeasurePanel {id} /></div>
  {/if}
{/snippet}

<!-- Editing, importing and exporting dialogs are not part of a viewer: the build leaves them out (`__VIEWER__`), they are not hidden. -->
<ExportDialog />
{#if !__VIEWER__}
{#if live.connect}<Connect />{/if}
<ImportDialog />
<DescriptorForm />
<HtmlExportDialog />
<DeriveDialog />
<ChannelEditor />
<RecipesDialog />
<ShareDialog />
<WidgetEditor />
<WidgetTrust />
<Ask />
<SlotPicker />
<CheckEditor />
{/if}

<div class="app" id="app" class:focus={ui.focus} class:quiet={settings.quietUI} class:nohints={!settings.showHints}>
  <Rail />
  <div class="col">
    <TopBar />
    {#if ui.focus}<button class="tbtn exitfocus" id="focusExit" data-tip="Show the sidebars and toolbar again (Esc)" onclick={() => actions.toggleFocus(false)}>Exit focus</button>{/if}
    {#if ui.task}
      {@const pct = Math.round((100 * ui.task.done) / Math.max(1, ui.task.total))}
      <div class="wsnote wstask" id="wsTask" role="status">
        <span class="dot"></span><span class="txt">{ui.task.label}…</span>
        <span class="tbar" role="progressbar" aria-label={ui.task.label} aria-valuemin={0} aria-valuemax={100} aria-valuenow={pct}><i style:width="{pct}%"></i></span>
        <span class="tpct">{pct}%</span>
      </div>
    {/if}
    {#if busy.label && !ui.task}
      <div class="wsnote wstask" id="wsBusy" role="status">
        <span class="dot"></span><span class="txt">{busy.label}…</span>
        <span class="tbar ind" aria-hidden="true"><i></i></span>
      </div>
    {/if}
    {#if ui.note}
      <div class="wsnote" id="wsNote" role="status">
        <span class="dot" class:ok={ui.noteOk}></span><span class="txt">{ui.note}</span>
        {#if ui.undo}
          <button
            class="tbtn"
            onclick={() => {
              const undo = ui.undo;
              ui.note = '';
              ui.undo = null;
              undo?.();
            }}>{ui.noteAction}</button
          >
        {/if}
        <button class="ibtn" aria-label="Dismiss" onclick={() => ((ui.note = ''), (ui.undo = null))}>{@html ICON.close}</button>
      </div>
    {/if}
    <div class="work" class:wrapped={winW < 980} bind:this={workEl}>
      <aside id="side" class="side" class:drop-end={panelDrag.side === 'left' && !panelDrag.before} hidden={!leftShown} style:width="{settings.leftWidth}px"
        ondragover={(e) => panelOver(e, 'left')} ondragleave={panelLeave} ondrop={(e) => panelDrop(e, 'left')}>
        {#each L.left as id (id)}{@render panel(id, GROUP_OF[id] !== view)}{/each}
      </aside>
      <div class="grip" role="separator" aria-orientation="vertical" aria-label="Resize the sidebar" data-grip="left" hidden={!leftShown} onpointerdown={(e) => grip(e, 'left')} ondblclick={() => setSetting('leftWidth', 300)}></div>
      <main id="center" class="center" data-mode={settings.mode}>
        {#if play.open || live.on}
          <div class="strips">{#if play.open}<Transport />{/if}{#if live.on}<LiveStrip />{/if}</div>
        {/if}
        <div id="ovTop" class="ovslot"></div>
        <PaneStack />
        <div id="ovBottom" class="ovslot"></div>
        <canvas id="gl" class="layer"></canvas>
        <canvas id="overlay" class="layer"></canvas>
        {#if ui.report && !__VIEWER__}<Report />{/if}
        {#if ui.fileStats && !__VIEWER__}<FileStats />{/if}
        {#if ui.assembling}<div class="assembling" id="assembling" role="status"><span class="dot"></span>{ui.assembling}</div>{/if}
        <div id="empty" class="empty">{#if ui.folder && !ui.start}<NoFile />{:else}<StartPage />{/if}</div>
        {#if ui.start && ui.file}<StartPage overlay />{/if}
      </main>
      <div class="grip" role="separator" aria-orientation="vertical" aria-label="Resize the right sidebar" data-grip="measure" hidden={!shown} onpointerdown={(e) => grip(e, 'measure')} ondblclick={() => setSetting('measureWidth', 260)}></div>
      <aside id="measure" class="measure" class:drop-end={panelDrag.side === 'right' && !panelDrag.before} hidden={!shown} style:width="{settings.measureWidth}px"
        ondragover={(e) => panelOver(e, 'right')} ondragleave={panelLeave} ondrop={(e) => panelDrop(e, 'right')}>
        {#each L.right as id (id)}{@render panel(id, false)}{/each}
      </aside>
    </div>
    {#if settings.showPerf}
      <footer class="statusbar" id="statusBar"><span class="sdot" class:busy={ui.perf.startsWith('Reading')} aria-hidden="true"></span><span id="state">{ui.perf.startsWith('Reading') ? 'Reading the file' : ui.file ? 'Ready' : 'No file open'}</span>{#if usage.mem}<span id="stMem" class="num" data-tip="The core's memory, and the chunk cache's share of it">{usage.mem}</span>{/if}{#if usage.load}<span id="stLoad" class="num" data-tip="The core's CPU load (100%: one core busy)">{usage.load}</span>{/if}<span id="status" class="num">{ui.perf}</span></footer>
    {/if}
  </div>
</div>

<style>
  .app.focus {
    grid-template-columns: minmax(0, 1fr);
  }
  .app.focus :global(.arail),
  .app.focus :global(.wstabs),
  .app.focus :global(.toolbar > .seg),
  .app.focus :global(.toolbar > .tb),
  .app.focus :global(.toolbar > .vsep),
  .app.focus .side,
  .app.focus .statusbar,
  .app.focus :global(#measure),
  .app.focus :global(.addpane) {
    display: none !important;
  }
  .exitfocus {
    position: absolute;
    top: 7px;
    right: 12px;
    z-index: 5;
  }
  .app {
    display: grid;
    grid-template-columns: 52px minmax(0, 1fr);
    height: 100vh;
  }
  .col {
    position: relative;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .work {
    display: flex;
    flex: 1;
    min-height: 0;
  }
  .grip {
    flex: none;
    width: 7px;
    margin: 0 -4px;
    z-index: 3;
    cursor: col-resize;
  }
  .grip:hover,
  .grip:active {
    background: var(--accent-line);
    opacity: 0.6;
  }
  .side {
    display: flex;
    flex-direction: column;
    width: 300px;
    flex: none;
    overflow: auto;
    border-right: 1px solid var(--border);
    background: var(--surface);
  }
  .work.wrapped {
    flex-direction: column;
    overflow: auto;
  }
  .work.wrapped .side,
  .work.wrapped :global(.measure) {
    width: 100% !important;
    max-height: 300px;
    border: 0;
    border-bottom: 1px solid var(--border);
  }
  .work.wrapped .grip {
    display: none;
  }
  .work.wrapped .center {
    flex: none;
    min-height: 520px;
  }
  .sdot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--good);
  }
  .sdot.busy {
    background: var(--warn);
  }
  .strips {
    margin: -8px -12px 8px;
  }
  /* Explorer fills its sidebar; sharing one with other panels (Measure's, on the right) it keeps a usable height and draws
     inside it, its tree scrolling, and the sidebar scrolls when they don't all fit (sheet C2: squeezed to nothing, it drew
     over the next panel) */
  .exwrap {
    display: flex;
    flex: 1 1 auto;
    flex-direction: column;
    min-height: 240px;
    overflow: hidden;
  }
  .side[hidden] {
    display: none;
  }
  .setwrap,
  .lywrap,
  .evwrap,
  .ckwrap,
  .mwrap {
    flex: none;
  }
  .lywrap[hidden],
  .evwrap[hidden],
  .ckwrap[hidden],
  .setwrap[hidden],
  .exwrap[hidden] {
    display: none;
  }
  .wsnote {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 32px;
    padding: 0 6px 0 14px;
    border-bottom: 1px solid var(--border);
    background: var(--surface);
    font-size: 12px;
  }
  .wsnote .dot {
    flex: none;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--warn);
  }
  .wsnote .txt {
    flex: 1;
    min-width: 0;
  }
  /* work running on after its dialog closed (an HTML export): the label, then its bar and the percentage beside it */
  .wstask .txt {
    flex: 0 1 auto;
  }
  .wstask .tpct {
    margin-right: auto;
  }
  .wsnote .dot.ok {
    background: var(--accent);
  }
  .wstask .dot {
    background: var(--accent);
    animation: tpulse 1.2s ease-in-out infinite;
  }
  .wstask .tbar {
    position: relative;
    flex: none;
    width: 160px;
    height: 4px;
    overflow: hidden;
    border-radius: 4px;
    background: var(--grid);
  }
  .wstask .tbar i {
    position: absolute;
    inset: 0 auto 0 0;
    border-radius: 4px;
    background: var(--accent);
    transition: width 160ms ease-out;
  }
  .wstask .tpct {
    flex: none;
    min-width: 36px;
    padding-right: 8px;
    color: var(--fg-muted);
    font: 11.5px var(--font-data);
    text-align: right;
  }
  /* no percentage to show: a band sweeps the bar */
  .wstask .tbar.ind {
    margin-right: 8px;
  }
  .wstask .tbar.ind i {
    width: 30%;
    animation: tsweep 1.1s ease-in-out infinite;
  }
  @keyframes tsweep {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(340%);
    }
  }
  @keyframes tpulse {
    50% {
      opacity: 0.35;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .wstask .dot {
      animation: none;
    }
    .wstask .tbar i {
      transition: none;
    }
    .wstask .tbar.ind i {
      animation: none;
      width: 100%;
      opacity: 0.5;
    }
  }
  .assembling {
    position: absolute;
    inset: 0;
    z-index: 5;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    background: var(--bg);
    color: var(--fg-muted);
    font-size: 13px;
  }
  .assembling .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--accent);
    animation: tpulse 1.2s ease-in-out infinite;
  }
  .statusbar {
    display: flex;
    align-items: center;
    gap: 18px;
    min-height: 28px;
    padding: 6px 16px;
    border-top: 1px solid var(--border);
    background: var(--surface);
    color: var(--fg-muted);
    font-size: 11.5px;
  }
</style>
