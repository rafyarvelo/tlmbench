<!-- The Checks pane view: what the rules and checks found on the open file, as a pane, so a layout can carry it. With
     channels in the pane it shows only the checks that read them; with none, every set that ran, by group. It keeps its
     height (the grip under it) and scrolls; a set or a group folds to a line with its counts, kept with the pane (owner,
     Nov 29: it grew too tall for many checks). With no channels it also lists the sets not running on this file, each
     with Run here, as the sidebar does (owner, Dec 1). -->
<script lang="ts">
  import { duration, readoutTime } from '../axes';
  import { checks, ICONCH, isFor, notForFile, outcomeText, places, setsFor, WORD } from '../checks.svelte';
  import { setSetting, settings } from '../settings.svelte';
  import { setFold, stack } from '../stack.svelte';
  import { tabs } from '../tabs.svelte';
  import { actions, ui } from '../ui.svelte';
  import { ICON } from '../icons';

  let { i }: { i: number } = $props();
  const names = $derived((stack.panes[i]?.channels ?? []).map((c) => ui.channels[c]?.name).filter(Boolean));
  const cur = $derived(ui.slots.length > 1 ? (ui.slots.find((s) => s.key === checks.file) ?? ui.slots[0]) : null);
  const results = $derived(checks.runs[cur ? cur.key : ui.path] ?? {});
  const span = $derived(Math.max(1, Number(BigInt(ui.view.t1) - BigInt(ui.view.t0))));
  const at = (ns: string) => readoutTime(BigInt(ns), span);
  const secs = (s: number) => duration(s * 1e9);
  /** The sets that ran, each with its rows (those that read the pane's channels, when it has some). */
  const shown = $derived(
    checks.sets
      .filter((s) => results[s.name] && !notForFile(s, results[s.name]))
      .map((s) => ({
        set: s,
        r: results[s.name],
        rows: s.check.map((k, n) => ({ k, o: results[s.name].outcomes[n], n })).filter((x) => x.k.kind === 'check' && (!names.length || x.o?.channels.some((c) => names.includes(c)))),
      }))
      .filter((x) => x.rows.length),
  );
  const fold = $derived(new Set(stack.panes[i]?.fold ?? []));
  /** The file the pane reports on (a tab of several: the one Checks shows), and the sets not running on it. */
  const cpath = $derived(cur ? cur.path : ui.path);
  const layout = $derived(tabs.list.find((t) => t.key === tabs.active)?.ws ?? null);
  const idle = $derived(ui.path && !names.length ? checks.sets.filter((s) => !setsFor(cpath, layout).includes(s) || notForFile(s, results[s.name])) : []);
  function runHere(set: string) {
    const A = settings.checkAttach;
    setSetting('checkAttach', { ...A, files: { ...A.files, [cpath]: [...new Set([...(A.files[cpath] ?? []), set])] } });
  }
  /** A folded heading's line: how many of its checks failed, warned, passed or couldn't run. */
  function counts(rows: { o?: { verdict: string } }[]): string {
    const n = (v: string) => rows.filter((x) => (x.o?.verdict ?? 'na') === v).length;
    const parts: [number, string][] = [[n('fail'), 'fail'], [n('warn'), 'warn'], [n('pass'), 'pass'], [n('cant') + n('na'), "can't run"]];
    return parts.filter(([k]) => k).map(([k, w]) => `${k} ${w}`).join(' · ');
  }
</script>

<div class="fchecks" data-fchecks style:height="{stack.panes[i]?.h ?? 240}px">
  {#if !ui.path}
    <p class="note">Open a recording to see its checks.</p>
  {:else if !shown.length}
    <p class="note">{names.length ? 'No checks use these channels.' : idle.length ? 'No checks ran on this file.' : 'No checks ran on this file. Attach a set in Rules & checks.'}</p>
  {/if}
  {#each shown as { set, r, rows } (set.name)}
    {@const sk = `s:${set.name}`}
    <section class="cps" data-cps={set.name}>
      <button class="cph" data-cpfold={sk} aria-expanded={!fold.has(sk)} data-tip={fold.has(sk) ? 'Show its checks' : 'Fold to one line'} onclick={() => setFold(i, sk, !fold.has(sk))}
        ><span class="tw" class:shut={fold.has(sk)}>{@html ICON.chev}</span><span class="cv {r.rollup.verdict}">{ICONCH[r.rollup.verdict]}</span> <b>{set.name}</b>{#if fold.has(sk)}<span class="muted cpc" data-cpcount>{counts(rows)}</span>{/if}</button>
      {#if !fold.has(sk)}
      {#each [...new Set(rows.map((x) => x.k.group))] as g (g)}
        {@const gk = `g:${set.name} › ${g}`}
        {@const gr = rows.filter((x) => x.k.group === g)}
        <button class="cpg" data-cpfold={gk} aria-expanded={!fold.has(gk)} data-tip={fold.has(gk) ? 'Show its checks' : 'Fold to one line'} onclick={() => setFold(i, gk, !fold.has(gk))}
          ><span class="tw" class:shut={fold.has(gk)}>{@html ICON.chev}</span>{g}{#if set.info_groups.includes(g)} <span class="muted">info only</span>{/if}{#if fold.has(gk)}<span class="muted cpc" data-cpcount>{counts(gr)}</span>{/if}</button>
        {#if !fold.has(gk)}
        {#each gr as { k, o, n } (n)}
          <button class="cpr" onclick={() => (places(o)[0] ? actions.checkShow(places(o)[0].start, places(o)[0].end) : actions.checkEditor(set.name, n))}>
            <span class="cv {o?.verdict ?? 'na'}" data-tip={WORD[o?.verdict ?? 'na']}>{ICONCH[o?.verdict ?? 'na']}</span>
            <span class="cpn">{k.name}</span>
            <span class="muted cpd">{o ? outcomeText(o, at, secs) : ''}</span>
          </button>
        {/each}
        {/if}
      {/each}
      {/if}
    </section>
  {/each}
  {#if idle.length}
    <div class="cpother" data-cpother>
      <div class="muted cpot">Not running on this file</div>
      {#each idle as s (s.name)}
        <div class="cpos" data-cpidle={s.name}><span>{s.name}</span>{#if !isFor(s, cpath) || notForFile(s, results[s.name])}<span class="muted" data-cpnotfor={s.name}>{isFor(s, cpath) ? 'Not for this file' : 'For other files'}</span>{:else}<button class="linkbtn" data-cprun={s.name} onclick={() => runHere(s.name)}>Run here</button>{/if}</div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .fchecks {
    flex: none;
    min-height: 60px;
    padding: 8px 12px;
    overflow: auto;
    font-size: 12px;
  }
  /* a set's and a group's heading fold what is under them */
  .cph,
  .cpg {
    display: flex;
    align-items: center;
    gap: 4px;
    width: 100%;
    padding: 2px 4px;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--fg);
    text-align: left;
  }
  .cph {
    margin: 6px 0 2px;
    font: 13px var(--font-ui);
  }
  /* a heading as wide as the pane doesn't shrink when pressed: the press scale moved its ends ~15 px, off the ▸ under
     the pointer, so the click missed (owner's 5.10, Dec 14) */
  .cph:active,
  .cpg:active {
    transform: none;
  }
  .cph:hover,
  .cpg:hover {
    background: var(--raised);
  }
  /* the sidebar's chevron, a full-height mark to click (owner's 5.10, Dec 14: the ▸ glyph drew as a dot) */
  .tw {
    display: inline-flex;
    flex: none;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    color: var(--fg-muted);
  }
  .tw.shut {
    transform: rotate(-90deg);
  }
  .cpc {
    margin-left: auto;
    font-size: 11px;
  }
  .note {
    color: var(--fg-muted);
  }
  .cpother {
    margin: 8px 4px 0;
    font-size: 11.5px;
  }
  .cpot {
    margin-bottom: 2px;
    font-size: 11px;
  }
  .cpos {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 26px;
  }
  .cpg {
    margin: 4px 0 2px;
    color: var(--fg-muted);
    font: 11.5px var(--font-ui);
  }
  .cpr {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-height: 26px;
    padding: 0 6px;
    border: 0;
    border-radius: 4px;
    background: transparent;
    color: var(--fg);
    font: 12px var(--font-ui);
    text-align: left;
  }
  .cpr:hover {
    background: var(--raised);
  }
  .cpn {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .cpd {
    font-size: 11px;
    white-space: nowrap;
  }
  .cv {
    width: 14px;
    text-align: center;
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
</style>
