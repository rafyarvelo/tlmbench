<!-- The line under a Spectrogram pane's plot: the colour scale with the amplitudes at its ends, the strongest frequency and
     when (a click puts cursor A there), the window its columns are made of, and how much was read when the view holds more
     samples than one answer reads; or why there is nothing to show. app.ts writes what it says (ui.specs). -->
<script lang="ts">
  import { duration, value } from '../axes';
  import { chUnit } from '../display.svelte';
  import { hzText, ramp, rgbOf } from '../spectrogram';
  import { specChannelOf } from '../stack.svelte';
  import { actions, ui } from '../ui.svelte';

  let { i }: { i: number } = $props();

  const s = $derived(ui.specs[i]);
  const ch = $derived(specChannelOf(i));
  const unit = $derived((ch != null && chUnit(ch)) || '');
  let scale = $state<HTMLCanvasElement>();

  // drawn rather than a CSS gradient, so that it is in a saved image too
  $effect(() => {
    void ui.themeTick;
    const g = scale?.getContext('2d');
    if (!g) return;
    const css = getComputedStyle(document.documentElement);
    const rgb = (name: string) => rgbOf(css.getPropertyValue(name));
    ramp([rgb('--plot-bg'), rgb('--accent'), rgb('--fg')], 64).forEach((c, x) => {
      g.fillStyle = `rgb(${c.join(',')})`;
      g.fillRect(x, 0, 1, 8);
    });
  });
  const WHY = {
    empty: 'Tick channels on the left to see a spectrogram',
    asking: 'Computing the spectrogram…',
    failed: "Couldn't draw the spectrogram",
    short: 'Zoom out: a spectrogram needs at least 16 values of the channel in view',
    none: 'Too few values of the channel in view',
    uneven: 'The samples in view come too unevenly for a spectrogram',
    absent: "This export doesn't have the samples in view",
  };
</script>

<div class="specline" data-specline data-state={s?.state ?? 'asking'}>
  {#if s?.state === 'shown'}
    {#if s.scale}
      <span class="sl" data-specscale data-tip="Amplitude: a tone of amplitude 1 reads about 1. The colours start at the strongest in view."><span class="num">{value(+s.scale.lo.toPrecision(2))}</span><canvas bind:this={scale} width="64" height="8" aria-hidden="true"></canvas><span class="num">{value(+s.scale.hi.toPrecision(3))}{unit ? ` ${unit}` : ''}</span></span>
    {/if}
    {#if s.peak}
      <button class="speak" data-specpeak data-tip="Put cursor A there" onclick={() => actions.cursorAAt(s.peak!.t)}>strongest <span class="num">{hzText(s.peak.hz, s.step)}</span> at <span class="num">{s.peak.at}</span></button>
    {:else}
      <span data-specflat>The channel doesn't change in view</span>
    {/if}
    <span data-specwin data-tip="Each column is the spectrum of this many samples around its time. Change it in the pane's settings."><span class="num">{s.window.toLocaleString('en-US')}</span> samples a column (<span class="num">{duration(s.secs * 1e9)}</span>)</span>
    {#if s.read < 1}
      <span data-specread data-tip="The view holds more samples than one spectrogram reads, so each column is from a few windows spread over its time. Zoom in to read them all.">reads <span class="num">{s.read < 0.01 ? '<1' : Math.round(s.read * 100)}%</span> of the view</span>
    {/if}
    {#if s.uneven > 0}
      <span data-specuneven data-tip="These samples come at another rate, or at none. Zoom in to them to see them at their own."><span class="num">{s.uneven < 0.01 ? '<1' : Math.round(s.uneven * 100)}%</span> left out as unevenly sampled</span>
    {/if}
  {:else}
    <span data-specwhy>{WHY[s?.state ?? 'asking']}</span>
  {/if}
</div>

<style>
  .specline {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 2px 14px;
    min-height: 24px;
    padding: 2px 14px 4px;
    color: var(--fg-muted);
    font-size: 12px;
  }
  .sl {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .sl canvas {
    width: 64px;
    height: 8px;
  }
  .speak {
    padding: 0;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    cursor: pointer;
  }
  .speak:hover {
    color: var(--fg);
  }
  .num {
    font-family: var(--font-data);
  }
</style>
