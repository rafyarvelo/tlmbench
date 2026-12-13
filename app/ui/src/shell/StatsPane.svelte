<!-- The Stats pane view (owner, Dec 12; D-ui-89): the pane's channels down, Count, Min, Max, Mean, Std and Missing
     across, exact (the core's stats query, as Measure), over the whole file, the view or A–B (kept with the layout). A
     min or max says where it is; a click puts cursor A there. The numbers come from app.ts (refreshPaneStats). -->
<script lang="ts">
  import { chCss, chName, chUnit } from '../display.svelte';
  import { OVER_WORDS, setStatsOver, stack, type StatOver } from '../stack.svelte';
  import { actions, ui } from '../ui.svelte';

  let { i, locked }: { i: number; locked: boolean } = $props();
  const p = $derived(stack.panes[i]);
  const over = $derived<StatOver>(p?.over ?? 'view');
  const got = $derived(stack.stats[over]);
  // what it shows changed (its channels or span, or the pane came): ask for the numbers
  $effect(() => {
    void [p?.channels.join(), over];
    actions.paneStatsSoon();
  });
  const COLS = [['count', 'Count'], ['min', 'Min'], ['max', 'Max'], ['mean', 'Mean'], ['std', 'Std'], ['missing', 'Missing']] as const;
</script>

<div class="stpane" data-stats={i} style:height={p?.h ? `${p.h}px` : undefined}>
  <div class="stover" role="radiogroup" aria-label="Statistics over">
    {#each OVER_WORDS as [k, word] (k)}
      <button
        role="radio"
        aria-checked={over === k}
        class:on={over === k}
        data-over={k}
        disabled={locked || (k === 'ab' && !ui.cursors)}
        data-tip={k === 'ab' && !ui.cursors ? 'Place cursors A and B first' : `Statistics over ${word.toLowerCase()}`}
        onclick={() => setStatsOver(i, k)}>{word}</button>
    {/each}
  </div>
  {#if p?.channels.length}
    <table class="sttab">
      <thead><tr><th class="stch">Channel</th>{#each COLS as [k, word] (k)}<th data-col={k}>{word}</th>{/each}</tr></thead>
      <tbody>
        {#each p.channels as ch (ch)}
          {@const r = got?.rows[ch]}
          <tr data-strow={ch}>
            <td class="stch"><span class="sw" style="background: {chCss(ch)}"></span>{chName(ch)}{#if chUnit(ch)}<span class="stunit">{chUnit(ch)}</span>{/if}</td>
            {#each COLS as [k] (k)}
              <td class="num" data-c={k}>
                {#if r && (k === 'min' || k === 'max') && r[k === 'min' ? 'minT' : 'maxT']}
                  <button class="stat" data-at={k} data-tip="At {r[k === 'min' ? 'minAt' : 'maxAt']} · click to put cursor A there" onclick={() => actions.cursorAAt(r[k === 'min' ? 'minT' : 'maxT']!)}>{r[k]}</button>
                {:else}{r ? r[k] : '–'}{/if}
              </td>
            {/each}
          </tr>
        {/each}
      </tbody>
    </table>
    <p class="stfoot" data-stfoot>{got?.span ?? ''}</p>
  {:else}
    <span class="mnote">Tick channels on the left to show their statistics here</span>
  {/if}
</div>

<style>
  .stpane {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-height: 0;
    padding: 6px 10px 8px;
    overflow: auto;
  }
  .stover {
    display: inline-flex;
    align-self: flex-start;
    border: 1px solid var(--border);
    border-radius: 8px;
    overflow: hidden;
  }
  .stover button {
    min-height: 24px;
    padding: 0 10px;
    border: 0;
    background: transparent;
    color: var(--fg-muted);
    font-size: 11.5px;
  }
  .stover button + button {
    border-left: 1px solid var(--border);
  }
  .stover button.on {
    background: var(--accent-soft);
    color: var(--accent);
    font-weight: 600;
  }
  .stover button:disabled {
    opacity: 0.5;
  }
  .sttab {
    border-collapse: collapse;
    font-size: 12px;
  }
  .sttab th {
    padding: 4px 10px;
    border-bottom: 1px solid var(--grid);
    color: var(--fg-muted);
    font-size: 11.5px;
    font-weight: 500;
    text-align: right;
  }
  .sttab td {
    padding: 3px 10px;
    border-bottom: 1px solid color-mix(in srgb, var(--grid) 50%, transparent);
    text-align: right;
    white-space: nowrap;
  }
  .sttab .stch {
    text-align: left;
  }
  .num {
    font-family: var(--font-data);
  }
  .sw {
    display: inline-block;
    width: 8px;
    height: 8px;
    margin-right: 6px;
    border-radius: 50%;
  }
  .stunit {
    margin-left: 6px;
    color: var(--fg-muted);
    font: 11px var(--font-data);
  }
  .stat {
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .stat:hover {
    color: var(--accent);
    text-decoration: underline dotted;
  }
  .stfoot {
    margin: 0;
    color: var(--fg-muted);
    font-size: 11.5px;
  }
  .mnote {
    color: var(--fg-muted);
    font-size: 12px;
  }
</style>
