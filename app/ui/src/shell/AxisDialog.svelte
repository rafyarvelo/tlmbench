<!-- A pane's axes ("Axis and scale…" in its ⋯ menu): for each unit's axis (the first on the left, a second on the
     right) its range, decimals, label and log scale; for a Spectrogram pane its window, the colours' span and the
     frequencies shown. Changes apply as they're made and are kept with the pane. -->
<script lang="ts">
  import { duration } from '../axes';
  import { bandOf, hzText, SPAN_DB, SPANS_DB, WINDOWS } from '../spectrogram';
  import { type AxisKey, axisOf, isSpec, resetAxes, setAxis, setSpec, stack, units } from '../stack.svelte';
  import { actions, ui } from '../ui.svelte';
  import { settings } from '../settings.svelte';

  let { i, x, y, onclose }: { i: number; x: number; y: number; onclose: () => void } = $props();

  const axes = $derived((units(i).length ? units(i) : ['']).map((unit, k) => ({ unit, key: `u${k}` as AxisKey, ax: axisOf(i, `u${k}` as AxisKey) })));
  const num = (v: string) => (v.trim() === '' || !Number.isFinite(Number(v)) ? undefined : Number(v));

  function range(key: AxisKey, v: string) {
    const ax = axisOf(i, key);
    const range = (v || undefined) as 'robust' | 'zero' | 'fixed' | undefined;
    // a fixed range starts from what the axis shows now
    const now = range === 'fixed' && (ax.min == null || ax.max == null) ? actions.axisRange(i, key) : null;
    setAxis(i, key, now ? { range, min: +now[0].toPrecision(4), max: +now[1].toPrecision(4) } : { range });
  }

  const spec = $derived(stack.panes[i]?.spec ?? {});
  /** The window and the rate of what the pane asked for last, once it has an answer. */
  const now = $derived.by(() => {
    const s = ui.specs[i];
    return s && 'window' in s ? { window: s.window, rate: 2 * s.top, top: s.top } : null;
  });
  /** What a window of `n` samples tells apart. */
  const tells = (n: number) => (now ? ` · ${duration((n / now.rate) * 1e9)}, ${hzText(now.rate / n)} apart` : '');
  /** The lowest or highest frequency typed: empty is all the way. */
  function band(end: 0 | 1, v: string) {
    const top = now!.top;
    const [lo, hi] = spec.hz ?? [0, top];
    const x = num(v);
    setSpec(i, { hz: end ? bandOf(lo, x ?? top, top) : bandOf(x ?? 0, hi, top) });
  }
</script>

<div class="dlg axdlg" role="dialog" aria-label="Axes of pane {i + 1}" style="left: {x}px; top: {y}px">
  <header><b>Pane {i + 1} settings</b><span class="muted">{isSpec(i) ? 'spectrogram' : 'axes'}</span><span class="spacer"></span><button class="ibtn" data-close aria-label="Close" onclick={onclose}>×</button></header>
  <div class="dbody">
    {#if isSpec(i)}
      <section class="axsec">
        <label class="axf"
          ><span>Window</span>
          <select class="sel" data-sp="window" value={spec.window == null ? '' : String(spec.window)} onchange={(e) => setSpec(i, { window: num(e.currentTarget.value) })}>
            <option value="">Automatic{now && spec.window == null ? ` · ${now.window.toLocaleString('en-US')} samples now` : ''}</option>
            {#each WINDOWS as n (n)}<option value={String(n)}>{n.toLocaleString('en-US')} samples{tells(n)}</option>{/each}
          </select></label
        >
        <label class="axf"
          ><span>Colours</span>
          <select class="sel" data-sp="span" value={String(spec.span ?? SPAN_DB)} onchange={(e) => setSpec(i, { span: +e.currentTarget.value === SPAN_DB ? undefined : +e.currentTarget.value })}>
            {#each SPANS_DB as d (d)}<option value={String(d)}>{d} dB · from the strongest down to 1/{(10 ** (d / 20)).toLocaleString('en-US')} of it</option>{/each}
          </select></label
        >
        <div class="axrow">
          <label class="axf"
            ><span>Lowest (Hz)</span><input class="sel" type="number" min="0" step="any" data-sp="lo" disabled={!now} placeholder="0" value={spec.hz?.[0] ?? ''} onchange={(e) => band(0, e.currentTarget.value)} /></label
          >
          <label class="axf"
            ><span>Highest (Hz)</span><input class="sel" type="number" min="0" step="any" data-sp="hi" disabled={!now} placeholder={now ? String(+now.top.toPrecision(6)) : ''} value={spec.hz?.[1] ?? ''} onchange={(e) => band(1, e.currentTarget.value)} /></label
          >
        </div>
      </section>
      <p class="dnote">A longer window tells closer frequencies apart, a shorter one tells better when they change. Shift + scroll over the plot, or a drag on its Hz axis, zooms the frequencies; double-click the axis for all of them.</p>
    {:else}
    {#each axes as { unit, key, ax } (key)}
      <section class="axsec" data-axis={key}>
        <div class="axhead"><b>{key === 'u0' ? 'Left axis' : 'Right axis'}</b><span class="dsub">{unit || 'no unit'}</span></div>
        <div class="axrow">
          <label class="axf grow"
            ><span>Range</span>
            <select class="sel" data-ax="range" value={ax.range ?? ''} onchange={(e) => range(key, e.currentTarget.value)}>
              <option value="">Fit the data in view</option>
              <option value="robust">Fit, ignore outliers (spikes are clipped and marked)</option>
              <option value="zero">Fit, always include zero</option>
              <option value="fixed">Fixed</option>
            </select></label
          >
          <label class="axf"
            ><span>Decimals</span>
            <select class="sel" data-ax="dec" value={ax.dec == null ? '' : String(ax.dec)} onchange={(e) => setAxis(i, key, { dec: num(e.currentTarget.value) })}>
              <option value="">Auto</option>
              {#each [0, 1, 2, 3, 4, 5, 6] as n (n)}<option value={String(n)}>{n}</option>{/each}
            </select></label
          >
        </div>
        {#if ax.range === 'fixed'}
          <div class="axrow">
            <label class="axf grow"
              ><span>Min</span><input class="sel" type="number" step="any" data-ax="min" value={ax.min ?? ''} onchange={(e) => setAxis(i, key, { min: num(e.currentTarget.value) })} /></label
            >
            <label class="axf grow"
              ><span>Max</span><input class="sel" type="number" step="any" data-ax="max" value={ax.max ?? ''} onchange={(e) => setAxis(i, key, { max: num(e.currentTarget.value) })} /></label
            >
          </div>
        {/if}
        <div class="axrow">
          <label class="axf grow"
            ><span>Label</span><input
              class="sel"
              data-ax="label"
              value={ax.label ?? ''}
              placeholder={(settings.axisUnits && unit) || 'none'}
              onchange={(e) => setAxis(i, key, { label: e.currentTarget.value.trim() || undefined })}
            /></label
          >
          <div class="axf">
            <span>Scale</span>
            <label class="axchk"><input type="checkbox" data-ax="log" checked={!!ax.log} onchange={(e) => setAxis(i, key, { log: e.currentTarget.checked || undefined })} />Logarithmic</label>
          </div>
        </div>
      </section>
    {/each}
    <p class="dnote">Kept with the pane, so saved and shared layouts keep their axes. A fixed range turns off auto-fit; double-click still fits the time axis.</p>
    {/if}
  </div>
  <footer>
    <button class="tbtn" data-axreset onclick={() => (isSpec(i) ? setSpec(i, { window: undefined, span: undefined, hz: undefined }) : resetAxes(i))}>{isSpec(i) ? 'Reset' : 'Reset axes'}</button><span class="spacer"></span><button class="tbtn primary" data-close onclick={onclose}
      >Done</button
    >
  </footer>
</div>

<style>
  /* the prototype's .chpop.axpop: 360 px, a header row with a rule, small buttons */
  .axdlg {
    width: min(360px, calc(100vw - 32px));
    translate: none;
  }
  .axdlg header {
    align-items: center;
    padding: 8px 10px;
    border-bottom: 1px solid var(--grid);
  }
  .axdlg header b {
    font-weight: 600;
  }
  .axdlg header .ibtn {
    width: 26px;
    height: 26px;
    border-radius: 4px;
  }
  .axdlg footer .tbtn {
    min-height: 24px;
    padding: 0 8px;
    border-radius: 4px;
    font: 500 11.5px var(--font-ui);
  }
  .axdlg footer .tbtn.primary {
    border-color: var(--accent);
    background: var(--accent);
    color: #fff;
  }
  /* the body as the prototype's .tmbody: sections 10 px apart, each a column of 6 px; rows of two fields */
  .axdlg .dbody {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 8px 10px 10px;
  }
  .axsec {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding-bottom: 8px;
    border-bottom: 1px solid var(--grid);
  }
  /* as the prototype's: the axis's name and its unit each on a line */
  .axhead {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 13px;
  }
  .axrow {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  .axf {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
    font-size: 12px;
    color: var(--fg-muted);
  }
  .axf .sel {
    width: 100%;
    min-width: 0;
    min-height: 30px;
    color: var(--fg);
    font-size: 13px;
  }
  .axf input[type='number'] {
    font-family: var(--font-data);
  }
  .axchk {
    display: flex;
    align-items: center;
    gap: 7px;
    min-height: 30px;
    color: var(--fg);
    font-size: 12px;
  }
  .axdlg .dnote {
    margin: 0;
    font-size: 12px;
    line-height: 1.5;
  }
  .axdlg footer {
    padding: 0 10px 10px;
    border-top: 0;
  }
</style>
