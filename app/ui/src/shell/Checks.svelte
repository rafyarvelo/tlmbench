<!-- The Rules & checks panel: the sets that run on the open file, their groups and rows. A check says what should hold
     and gets a verdict; a rule marks events. Click a row to select it and go to its first violation; ▲ ▼ step through the
     others; double-click (or the pencil) edits it; the channels button opens what it reads. Results come from the core,
     cached by the file's contents and the set's version. -->
<script lang="ts">
  import { duration, readoutTime } from '../axes';
  import { type Check, type CheckSet, checks, ICONCH, isFor, KIND_HELP, notForFile, type Outcome, outcomeText, places, type SetResult, setsFor, summary, type Verdict, WORD } from '../checks.svelte';
  import { ICON } from '../icons';
  import { endPanelDrag, startPanelDrag } from '../panels.svelte';
  import { movePanel, setPanelOpen, setSetting, settings, sideOf } from '../settings.svelte';
  import { newPaneBelowSelected, addChannels, note, stack } from '../stack.svelte';
  import { tabs } from '../tabs.svelte';
  import { actions, ui } from '../ui.svelte';
  import Menu, { type MenuItem } from './Menu.svelte';
  import ReportMenu from './ReportMenu.svelte';

  const closed = $derived(settings.panelsClosed.includes('checks'));
  const other = $derived(sideOf('checks') === 'left' ? 'right' : 'left');
  const layout = $derived(tabs.list.find((t) => t.key === tabs.active)?.ws ?? null);
  // in a tab of several files every file's results show at once, a row per file folding to its sets, the primary open
  // (W2, owner Nov 22); `checks.file` is the file last opened there (the Checks pane view follows it)
  const multi = $derived(ui.slots.length > 1);
  const fileOpen = (k: string, n: number) => (n === 0) !== checks.closed.includes(`f:${k}`);
  const fileSum = (k: string) => summary(k);
  const sum = $derived.by(() => {
    if (!multi) return ui.path ? summary(ui.path) : null;
    const all = ui.slots.map((sl) => summary(sl.key)).filter((x) => !!x);
    return all.length ? all.reduce((a, b) => ({ ...a, failed: a.failed + b.failed, warned: a.warned + b.warned, passed: a.passed + b.passed })) : null;
  });
  const span = $derived(Math.max(1, Number(BigInt(ui.view.t1) - BigInt(ui.view.t0))));
  const at = (ns: string) => readoutTime(BigInt(ns), span);
  const secs = (s: number) => duration(s * 1e9);
  /** Save report…'s menu, under the panel's ⋯. A live tab's results still change: its recording has the report. */
  let saving = $state<HTMLElement | null>(null);
  const live = $derived(!!tabs.list.find((t) => t.key === tabs.active)?.live);

  const key = (set: string, i: number) => `${set}/${i}`;
  const toggle = (k: string) => (checks.closed = checks.closed.includes(k) ? checks.closed.filter((x) => x !== k) : [...checks.closed, k]);
  /** Which violation each row stepped to. */
  let at_ = $state<Record<string, number>>({});

  function groupText(g: { verdict: Verdict; events: number; total: number; failed: number; warned: number; passed: number }, n: number): string {
    const ev = g.events ? `${g.events} event${g.events === 1 ? '' : 's'}` : '';
    if (g.verdict === 'mark') return ev || 'no events';
    const main =
      g.verdict === 'off' ? 'off'
      : g.verdict === 'na' ? 'not applicable'
      : g.verdict === 'cant' || g.verdict === 'err' ? (g.passed ? `${g.passed} of ${n} ran and passed` : g.verdict === 'err' ? 'error' : "can't run")
      : g.failed || g.warned ? [g.failed ? `${g.failed} of ${g.total} failed` : '', g.warned ? `${g.warned} warning${g.warned > 1 ? 's' : ''}` : ''].filter(Boolean).join(', ')
      : `${g.passed}/${g.total}`;
    return ev ? `${ev} · ${main}` : main;
  }
  /** A set's line: what failed and warned in the groups that count (not the info-only ones). */
  function setText(r: { verdict: Verdict; events: number; groups: { info: boolean; failed: number; warned: number }[] }): string {
    if (r.verdict === 'mark') return `${r.events} event${r.events === 1 ? '' : 's'}`;
    const failed = r.groups.reduce((n, g) => n + (g.info ? 0 : g.failed), 0);
    const warned = r.groups.reduce((n, g) => n + (g.info ? 0 : g.warned), 0);
    return failed || warned ? [failed ? `${failed} failed` : '', warned ? `${warned} warning${warned > 1 ? 's' : ''}` : ''].filter(Boolean).join(', ') : WORD[r.verdict].toLowerCase();
  }
  /** A group where no check can run on this file (D-check-03): folded into one line instead of listed. */
  const unrunnable = (g: { verdict: Verdict; passed: number; failed: number; warned: number; events: number; info: boolean }) => g.verdict === 'cant' && !g.passed && !g.failed && !g.warned && !g.events && !g.info;
  const cantCount = (s: CheckSet, r: SetResult) => r.rollup.groups.filter(unrunnable).reduce((n, g) => n + s.check.filter((k, i) => k.group === g.name && k.kind === 'check' && r.outcomes[i]?.verdict === 'cant').length, 0);
  const tip = (k: Check, o: Outcome | undefined) => {
    const t = [`Expect ${k.expect}`];
    if (k.when) t.push(`when ${k.when}`);
    if (k.grace) t.push(`grace ${k.grace} s`);
    if (k.settle) t.push(`settle ${k.settle} s`);
    if (o?.channels.length) t.push(`channels: ${o.channels.join(', ')}`);
    return t.join(' · ');
  };

  function go(k: string, o: Outcome | undefined, n: number) {
    const ps = places(o);
    if (!ps.length) return;
    const m = (n + ps.length) % ps.length;
    at_[k] = m;
    actions.checkShow(ps[m].start, ps[m].end);
  }
  function pick(k: string, o: Outcome | undefined) {
    // a click on the selected row goes there again (owner's 1.0.0 pass: it deselected); Esc, a click outside or
    // the menu's Deselect let go
    checks.sel = k;
    go(k, o, 0);
  }
  /** The channel numbers of the open file a row reads. */
  const chans = (o: Outcome | undefined) => (o?.channels ?? []).map((n) => ui.channels.findIndex((c) => c.name === n)).filter((i) => i >= 0);

  let menu = $state<null | { anchor?: HTMLElement; at?: { x: number; y: number }; items: MenuItem[]; label: string }>(null);
  function chanMenu(e: MouseEvent, o: Outcome | undefined) {
    const chs = chans(o);
    const n = chs.length;
    menu = {
      anchor: e.currentTarget as HTMLElement,
      label: 'Open channels',
      items: [
        { label: `Open its ${n} channel${n === 1 ? '' : 's'} in a new chart`, run: () => newPaneBelowSelected(chs) },
        { label: `Add its ${n} channel${n === 1 ? '' : 's'} to the selected pane`, disabled: !stack.panes.length, run: () => addChannels(chs) },
        { label: `Open its ${n} channel${n === 1 ? '' : 's'} in a new table`, run: () => newPaneBelowSelected(chs, 'table') },
      ],
    };
  }
  function rowMenu(e: MouseEvent, set: string, i: number, kk: string, o: Outcome | undefined) {
    e.preventDefault();
    const chs = chans(o);
    const n = chs.length;
    menu = {
      at: { x: e.clientX, y: e.clientY },
      label: 'Check',
      items: [
        { label: 'Edit this check', run: () => actions.checkEditor(set, i) },
        { label: checks.sel === kk ? 'Deselect' : 'Select', run: () => (checks.sel = checks.sel === kk ? null : kk) },
        { sep: true },
        { label: `Open its ${n} channel${n === 1 ? '' : 's'} in a new chart`, disabled: !n, run: () => newPaneBelowSelected(chs) },
        { label: `Add its ${n} channel${n === 1 ? '' : 's'} to the selected pane`, disabled: !n || !stack.panes.length, run: () => addChannels(chs) },
        { sep: true },
        // the other sets, in place of this list (owner, Nov 29: no simple way to move a check between sets)
        { label: 'Move to set ▸', data: { ckmove: '' }, keep: true, disabled: checks.sets.length < 2, tip: checks.sets.length < 2 ? 'There is no other set' : undefined, run: () => (menu = menu && { ...menu, label: 'Move to set', items: moveItems(set, i) }) },
      ],
    };
  }
  /** In a browser tab, which has no Share: sets as files, the ones a folder's `.tlmbench/checks/` holds. */
  const fileItems = (): MenuItem[] =>
    !ui.browserOnly
      ? []
      : [
          { sep: true },
          { label: 'Import sets…', data: { cm: 'import' }, tip: 'Add sets from .toml files', run: actions.checkSetsImport },
          { label: 'Export a set ▸', data: { cm: 'export' }, keep: true, disabled: !checks.sets.length, tip: 'A .toml file: a folder’s .tlmbench/checks/ holds the same', run: () => (menu = menu && { ...menu, label: 'Export a set', items: [{ heading: 'Export a set' }, ...checks.sets.map((s) => ({ label: s.name, data: { ckout: s.name }, run: () => actions.checkSetExport(s.name) }))] }) },
        ];
  /** The sets a check can move to: every other set, in the panel's order. */
  function moveItems(from: string, i: number): MenuItem[] {
    return [{ heading: 'Move to set' }, ...checks.sets.filter((s) => s.name !== from).map((s) => ({ label: s.name, data: { ckto: s.name }, run: () => void moveCheck(from, i, s.name) }))];
  }
  /** Moves check `i` of set `from` to the end of set `to`, in its group: `to` is saved with it first, then `from` without
   * it, so a failed save loses nothing. Undo puts it back where it was. */
  async function moveCheck(from: string, i: number, to: string): Promise<void> {
    const a = checks.sets.find((s) => s.name === from);
    const b = checks.sets.find((s) => s.name === to);
    const k = a?.check[i];
    if (!a || !b || !k) return;
    const copy = <T,>(v: T): T => structuredClone($state.snapshot(v)) as T;
    const err = (await actions.checkSave({ ...copy(b), check: [...copy(b.check), copy(k)] }, b.name)) ?? (await actions.checkSave({ ...copy(a), check: copy(a.check).filter((_, n) => n !== i) }, a.name));
    if (err) return note(`Couldn't move ${k.name}: ${err}`);
    note(`Moved ${k.name} to ${to}`, () => void moveBack(to, from, i, k.name));
  }
  /** Undo of a move: the check (the last of `to` by that name) back to its place in `from`. */
  async function moveBack(to: string, from: string, at: number, name: string): Promise<void> {
    const b = checks.sets.find((s) => s.name === to);
    const a = checks.sets.find((s) => s.name === from);
    const j = b ? b.check.map((k) => k.name).lastIndexOf(name) : -1;
    if (!a || !b || j < 0) return;
    const copy = <T,>(v: T): T => structuredClone($state.snapshot(v)) as T;
    const back = copy(a.check);
    back.splice(at, 0, copy(b.check[j]));
    const err = (await actions.checkSave({ ...copy(a), check: back }, a.name)) ?? (await actions.checkSave({ ...copy(b), check: copy(b.check).filter((_, n) => n !== j) }, b.name));
    if (err) note(`Couldn't move ${name} back: ${err}`);
  }
  function attach(cpath: string, set: string) {
    const A = settings.checkAttach;
    setSetting('checkAttach', { ...A, files: { ...A.files, [cpath]: [...new Set([...(A.files[cpath] ?? []), set])] } });
  }
  function detach(cpath: string, set: string) {
    const A = settings.checkAttach;
    setSetting('checkAttach', { ...A, files: { ...A.files, [cpath]: (A.files[cpath] ?? []).filter((n) => n !== set) } });
  }
  function bg(e: MouseEvent) {
    if (!(e.target as HTMLElement).closest('.crow, button, .cset')) checks.sel = null;
  }
  function esc(e: KeyboardEvent) {
    if (e.key === 'Escape' && checks.sel && !menu) checks.sel = null;
  }
</script>

<svelte:window onkeydown={esc} />

{#snippet fileBody(cpath: string, ckey: string, pre: string)}
  {@const results = checks.runs[ckey] ?? {}}
  {@const applied = setsFor(cpath, layout).filter((s) => !notForFile(s, results[s.name]))}
  {@const idle = checks.sets.filter((s) => !applied.includes(s))}
  {#if checks.running && !Object.keys(results).length}<p class="cknote" data-cprog>Checking…</p>{/if}
  {#each applied as s (s.name)}
    {@const r = results[s.name]}
    {@const open = !checks.closed.includes(pre + s.name)}
    <div class="cset" data-cset={s.name}>
      <div class="csethd">
        <button class="cshead" aria-expanded={open} onclick={() => toggle(pre + s.name)}><span class="chv" class:shut={!open}>{@html ICON.chev}</span><span class="csn">{s.name}</span></button>
        {#if r}<span class="cv {r.rollup.verdict}" data-cv>{ICONCH[r.rollup.verdict]} <small>{setText(r.rollup)}</small></span>{/if}
        <button class="cedit" data-cedit={s.name} aria-label="Edit {s.name}" data-tip="Edit this set" onclick={() => actions.checkEditor(s.name)}>{@html ICON.edit}</button>
      </div>
      {#if open && r}
        {@const folded = cantCount(s, r)}
        {#each r.rollup.groups.filter((g) => !unrunnable(g) || checks.closed.includes(`?${pre}${s.name}`)) as g (g.name)}
          {@const gk = `${pre}${s.name}/${g.name}`}
          {@const gopen = g.info ? checks.closed.includes('+' + gk) : !checks.closed.includes(gk)}
          <button class="cgrp" data-cgrp={g.name} aria-expanded={gopen} onclick={() => toggle(g.info ? '+' + gk : gk)}>
            <span class="chv" class:shut={!gopen}>{@html ICON.chev}</span><span class="cv {g.verdict}">{ICONCH[g.verdict]}</span><span class="cgn">{g.name}</span>
            {#if g.info}<span class="muted">info only</span>{/if}
            <span class="muted cgs">{groupText(g, s.check.filter((k) => k.group === g.name).length)}</span>
          </button>
          {#if gopen}
            {#each s.check as k, i (i)}
              {#if k.group === g.name}
                {@const o = r.outcomes[i]}
                {@const kk = pre + key(s.name, i)}
                <!-- svelte-ignore a11y_click_events_have_key_events -->
                <div class="crow v-{o?.verdict ?? 'na'}" class:sel={checks.sel === kk} class:off={!k.enabled} role="button" tabindex="0" aria-pressed={checks.sel === kk} data-tip={tip(k, o)} draggable={k.kind === 'check' && !ui.viewer} ondragstart={(e) => e.dataTransfer?.setData('application/x-tlm-check', JSON.stringify({ set: s.name, check: k.name }))} onclick={() => pick(kk, o)} ondblclick={() => actions.checkEditor(s.name, i)} oncontextmenu={(e) => rowMenu(e, s.name, i, kk, o)} onkeydown={(e) => e.key === 'Enter' && pick(kk, o)}>
                  <span class="cv {o?.verdict ?? 'na'}">{k.kind === 'rule' && o?.verdict !== 'off' ? '⚑' : ICONCH[o?.verdict ?? 'na']}</span>
                  <span class="ckn">{k.name}</span>
                  <span class="ckd muted">{o ? outcomeText(o, at, secs) : ''}</span>
                  <span class="ckacts">
                    {#if places(o).length > 1}
                      <button class="cstep" data-cprev aria-label="Previous violation" data-tip="Previous" onclick={(e) => (e.stopPropagation(), go(kk, o, (at_[kk] ?? 0) - 1))}>▲</button>
                      <button class="cstep" data-cnext aria-label="Next violation" data-tip="Next" onclick={(e) => (e.stopPropagation(), go(kk, o, (at_[kk] ?? -1) + 1))}>▼</button>
                    {/if}
                    {#if o?.channels.length}<button class="cstep" data-cchan aria-label="Open its channels" data-tip="Open its channels" onclick={(e) => (e.stopPropagation(), chanMenu(e, o))}>{@html ICON.vchart}</button>{/if}
                  </span>
                </div>
                {#if k.kind === 'check' && o && (o.verdict === 'cant' || o.verdict === 'err' || o.verdict === 'na') && o.message}<div class="cmsg muted">{o.message}</div>{/if}
              {/if}
            {/each}
          {/if}
        {/each}
        {#if folded}
          <button class="cgrp cfold" data-cfold={s.name} aria-expanded={checks.closed.includes(`?${pre}${s.name}`)} onclick={() => toggle(`?${pre}${s.name}`)}>
            <span class="cv cant">{ICONCH.cant}</span><span class="muted">{folded} {folded === 1 ? "check can't" : "checks can't"} run here</span>
          </button>
        {/if}
      {/if}
    </div>
  {/each}
  {#if idle.length}
    <div class="cother">
      <div class="muted cotitle">Not running on this file</div>
      {#each idle as s (s.name)}
        <div class="coset" data-cother={s.name}><span class="csn">{s.name}</span>{#if !isFor(s, cpath)}<span class="muted" data-cfor={s.name} data-tip="Only for files named {(s.files ?? []).join(', ')}. Edit the set to change it.">For other files</span>{:else if notForFile(s, results[s.name])}<span class="muted" data-cnotfor={s.name} data-tip="It runs on files with its channels. None of its checks can run on this one.">Not for this file</span>{:else}<button class="linkbtn" data-cattach={s.name} onclick={() => attach(cpath, s.name)}>Run here</button>{/if}<button class="cedit show" data-cedit={s.name} aria-label="Edit {s.name}" onclick={() => actions.checkEditor(s.name)}>{@html ICON.edit}</button></div>
      {/each}
    </div>
  {/if}
  {#if applied.some((s) => !s.runs_on_any_file && (settings.checkAttach.files[cpath] ?? []).includes(s.name))}
    <div class="cother">
      {#each applied.filter((s) => !s.runs_on_any_file && (settings.checkAttach.files[cpath] ?? []).includes(s.name)) as s (s.name)}
        <div class="coset"><span class="muted">{s.name} runs on this file</span><button class="linkbtn" data-cdetach={s.name} onclick={() => detach(cpath, s.name)}>Stop</button></div>
      {/each}
    </div>
  {/if}
{/snippet}


<div class="ckin" id="checksPanel">
  <div class="phd" role="presentation" draggable="true" ondragstart={(e) => startPanelDrag(e, 'checks')} ondragend={endPanelDrag}>
    <button class="phtog" aria-expanded={!closed} data-tip="Collapse or expand. Drag the title to move this panel." onclick={() => setPanelOpen('checks', closed)}><span class="chv" class:shut={closed}>{@html ICON.chev}</span>Rules & checks</button>
    {#if sum && !closed}<span class="cbadge" class:bad={sum.failed > 0} data-cn="{sum.failed ? '✗ ' + sum.failed : sum.warned ? '! ' + sum.warned : '✓ ' + sum.passed}">{sum.failed ? `✗ ${sum.failed}` : sum.warned ? `! ${sum.warned}` : `✓ ${sum.passed}`}</span>{/if}
    <span class="spacer"></span>
    {#if !closed}<button class="ibtn" data-cmore aria-label="More set actions" aria-haspopup="menu" data-tip={ui.browserOnly ? 'Check against limits, import or export sets' : 'Check against limits, save a report'} onclick={(e) => {
          const anchor = e.currentTarget as HTMLElement;
          const items: MenuItem[] = [{ label: 'Check against limits…', data: { cm: 'limits' }, disabled: !ui.path, run: () => actions.checkEditor(null, -1, false, true) }, ...fileItems()];
          if (!ui.browserOnly && !ui.viewer) items.push({ label: 'Save report…', data: { cm: 'report' }, disabled: !sum || live || !!ui.task, tip: live ? 'Open the recording when the source has ended' : undefined, run: () => (saving = anchor) });
          menu = { anchor, label: 'Sets', items };
        }}>{@html ICON.more}</button>{/if}
    <button class="ibtn pmove" data-pmove aria-label="Move Rules & checks to the {other} sidebar" data-tip="Move to the {other} sidebar" onclick={() => movePanel('checks', other)}>{@html ICON.swap}</button>
  </div>
  {#if !closed}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div id="checksBody" class="ckbody" onclick={bg}>
      <div class="ckbar">
        <button class="tbtn" data-cnew onclick={() => actions.checkEditor(null)}>{@html ICON.plus}New set</button>
        <button class="tbtn" data-cnewrule onclick={() => actions.checkEditor(null, -1, true)}>{@html ICON.plus}Rule</button>
        {#if ui.canFolder}<button class="tbtn" data-cfolder disabled={!ui.folder} data-tip="Run a set on every recording in a folder" onclick={() => actions.openReport()}>Run on folder…</button>{/if}
      </div>
      {#if ui.report}
        <p class="cknote" data-creport>The report has its own results. Open a file from it to see its checks here.</p>
      {:else if !ui.path}
        <p class="cknote">Open a recording to run checks on it.</p>
      {:else if !checks.sets.length}
        <div class="cknote" data-cempty>
          <p>No sets yet. A set holds checks and rules for files with the same channels.</p>
          <p><b>Check</b>: {KIND_HELP.check.replace(/^A check /, '')}</p>
          <p><b>Rule</b>: {KIND_HELP.rule.replace(/^A rule /, '')}</p>
        </div>
      {/if}
      {#if ui.path && multi}
        {#each ui.slots as sl, n (sl.key)}
          {@const fo = fileOpen(sl.key, n)}
          {@const fs = fileSum(sl.key)}
          <div class="cfile" data-cfile={sl.key}>
            <button class="cfhead" aria-expanded={fo} onclick={() => (toggle(`f:${sl.key}`), fileOpen(sl.key, n) && (checks.file = sl.key))}
              ><span class="chv" class:shut={!fo}>{@html ICON.chev}</span><span class="cfslot num">{sl.slot}</span><span class="csn">{sl.name}</span>{#if fs}<span class="cbadge" class:bad={fs.failed > 0} data-cfsum>{fs.failed ? `✗ ${fs.failed}` : fs.warned ? `! ${fs.warned}` : `✓ ${fs.passed}`}</span>{/if}</button
            >
            {#if fo}<div class="cfbody">{@render fileBody(sl.path, sl.key, `${sl.key}|`)}</div>{/if}
          </div>
        {/each}
      {:else if ui.path}
        {@render fileBody(ui.path, ui.path, '')}
      {/if}
    </div>
  {/if}
</div>
{#if menu}<Menu class="chmenu" label={menu?.label} anchor={menu?.anchor} at={menu?.at} items={menu?.items} onclose={() => (menu = null)} />{/if}
{#if saving}<ReportMenu of="tab" anchor={saving} onclose={() => (saving = null)} />{/if}

<style>
  .ckin {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 0 0 8px;
  }
  .cbadge {
    margin-left: 6px;
    padding: 0 6px;
    border-radius: 999px;
    background: var(--raised);
    font-size: 11px;
  }
  .cbadge.bad {
    background: color-mix(in srgb, var(--danger) 25%, transparent);
  }
  .ckbar {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    padding: 4px 12px;
  }
  .ckbar :global(svg) {
    width: 11px;
    height: 11px;
    margin-right: 4px;
  }
  /* a tab of several files: a row per file folding to its sets (W2) */
  .cfhead {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    min-height: 30px;
    padding: 0 12px;
    border: 0;
    background: transparent;
    color: var(--fg);
    font: 13px var(--font-ui);
    text-align: left;
    cursor: pointer;
  }
  .cfhead:hover {
    background: var(--raised);
  }
  .cfslot {
    color: var(--fg-muted);
    font-size: 11px;
  }
  .cfhead .cbadge {
    margin-left: auto;
  }
  .cfbody {
    padding-left: 10px;
  }
  .cknote {
    margin: 4px 12px;
    color: var(--fg-muted);
    font-size: 11.5px;
  }
  .cknote p {
    margin: 0 0 4px;
  }
  .cknote b {
    color: var(--fg);
    font-weight: 600;
  }
  .csethd {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-right: 8px;
  }
  .cshead,
  .cgrp {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 12px;
    border: 0;
    background: transparent;
    color: var(--fg);
    font: 12px var(--font-ui);
    text-align: left;
  }
  .cshead {
    flex: 1;
    min-width: 0;
  }
  /* full-width headings don't shrink when pressed: it moved the chevron out from under the pointer (owner's 5.10) */
  .cshead:active,
  .cgrp:active {
    transform: none;
  }
  .cgrp {
    width: 100%;
    padding-left: 22px;
  }
  .csn {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .cgn {
    flex: none;
  }
  .cgs {
    margin-left: auto;
    font-size: 11px;
    white-space: nowrap;
  }
  .chv {
    display: inline-flex;
    width: 10px;
  }
  .chv.shut {
    transform: rotate(-90deg);
  }
  .cv {
    flex: none;
    width: 14px;
    text-align: center;
    font-size: 12px;
  }
  .csethd .cv {
    width: auto;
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
  .cv.mark {
    color: var(--accent);
  }
  .cv.na,
  .cv.off,
  .cv.cant,
  .cv.err {
    color: var(--fg-muted);
  }
  .crow {
    display: flex;
    align-items: center;
    gap: 6px;
    min-height: 28px;
    margin: 0 6px 0 28px;
    padding: 0 6px;
    border-radius: 4px;
    font-size: 12px;
    cursor: pointer;
  }
  .crow:hover,
  .crow.sel {
    background: var(--raised);
  }
  .crow.sel {
    outline: 1px solid var(--accent);
  }
  .crow.off {
    opacity: 0.55;
  }
  .ckn {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ckd {
    flex: none;
    max-width: 45%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11px;
  }
  .ckacts {
    display: flex;
    flex: none;
    order: 3;
    opacity: 0;
  }
  /* as the prototype's .crow: a violation's detail takes a line of its own under the name, so the name keeps its room
     in the tree of files (audit Nov 22: "Roll s…" beside "1× · 1.0000 s · first …"); a pass stays on one line */
  .crow {
    flex-wrap: wrap;
    row-gap: 1px;
  }
  .crow:not(.v-pass, .v-na) .ckd {
    order: 4;
    flex: 1 0 100%;
    max-width: none;
    padding: 0 0 4px 20px;
  }
  .crow:hover .ckacts,
  .crow.sel .ckacts,
  .crow:focus-within .ckacts {
    opacity: 1;
  }
  .cstep {
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    padding: 0;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--fg-muted);
    font-size: 11px;
  }
  .cstep:hover {
    background: var(--border);
    color: var(--fg);
  }
  .cstep :global(svg) {
    width: 12px;
    height: 12px;
  }
  .cmsg {
    margin: 0 12px 2px 52px;
    font-size: 11px;
  }
  .cedit {
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--fg-muted);
    opacity: 0;
  }
  .csethd:hover .cedit,
  .cedit:focus-visible,
  .cedit.show {
    opacity: 1;
  }
  .cedit :global(svg) {
    width: 12px;
    height: 12px;
  }
  .cother {
    margin: 6px 12px 0;
    font-size: 11.5px;
  }
  .cotitle {
    margin-bottom: 2px;
    font-size: 11px;
  }
  .coset {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 26px;
  }
  .coset .csn {
    flex: 1;
    font-weight: 400;
  }
</style>
