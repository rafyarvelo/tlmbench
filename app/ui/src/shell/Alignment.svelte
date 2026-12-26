<!-- One file's Alignment: how it lines up with the primary (file 1). A method, what it found (residuals, quality), a
     look at the result before it stays (Keep or Undo), a nudge on top of any method, a lock, and the file's channel
     prefix. Everything reads through the file's time map; nothing in the data is rewritten. -->
<script lang="ts">
  import { duration } from '../axes';
  import { ui, actions, ruleFrom, sameRule, type AlignMethod, type SlotRow } from '../ui.svelte';
  import { estimators, readPlugins } from '../plugins.svelte';
  import { settings } from '../settings.svelte';
  import { events } from '../events.svelte';

  let { slot }: { slot: SlotRow } = $props();
  const a = $derived(slot.align);
  const m = $derived(a.method);
  let step = $state(0.01);
  let seconds = $state<number | null>(null);
  // alignment plugins, listed after the built-in methods
  $effect(() => void readPlugins());
  const plug = $derived(estimators());
  /** The select's value: a built-in method, or `plugin:<name>` (a plugin that isn't loaded now stays listed). */
  const choice = $derived(m === 'plugin' ? `plugin:${a.plugin ?? ''}` : m);

  const METHODS: [AlignMethod, string][] = [
    ['starts', 'Align starts'],
    ['clock', 'Same clock'],
    ['timesrc', 'Time channel'],
    ['xcorr', 'Cross-correlation'],
    ['events', 'Event matching'],
    ['sync', 'Sync points'],
    ['manual', 'Offset'],
  ];
  /** Channels this file has under a name the primary has too (what a method can match on). */
  const shared = $derived.by(() => {
    const prim = ui.slots[0];
    const mine = new Set(ui.channels.slice(slot.first, slot.first + slot.count).map((c) => c.name.replace(new RegExp(`·${slot.slot}$`), '')));
    return ui.channels.slice(prim.first, prim.first + prim.count).map((c) => c.name).filter((n) => mine.has(n));
  });
  /** The events both files have by the same name, of those kept with each file: what Event matching pairs. */
  const sharedEvents = $derived.by(() => {
    const of = (n: number) => new Set(events.mine.filter((e) => e.slot === n).map((e) => e.name));
    const mine = of(slot.slot);
    return [...of(1)].filter((n) => mine.has(n)).sort((x, y) => x.localeCompare(y));
  });
  /** What the picker lists: event names or channels; a choice made before that both no longer have stays listed. */
  const names = $derived(m === 'events' ? sharedEvents : shared);
  /** Every channel of file 1, and of this file (its own names, without the ·N the tab gives them). */
  const primNames = $derived(ui.channels.slice(ui.slots[0].first, ui.slots[0].first + ui.slots[0].count).map((c) => c.name));
  const ownNames = $derived(ui.channels.slice(slot.first, slot.first + slot.count).map((c) => c.name.replace(new RegExp(`·${slot.slot}$`), '')));
  const signed = (s: number) => `${s < 0 ? '−' : '+'}${duration(Math.abs(s) * 1e9)}`;
  const pct = (q: number) => `${Math.round(q * 100)}%`;
  const clean = (n: string) => n;
  /** The methods a rule for new files can be (a pair's own offset or sync points don't carry to other files). */
  const RULED: AlignMethod[] = ['starts', 'clock', 'timesrc', 'xcorr', 'events', 'plugin'];
  /** This file's alignment is your rule for new files from the folder. */
  const ruleOn = $derived(sameRule(settings.alignRules[settings.folder], ruleFrom(a)));

  function choose(e: Event) {
    const raw = (e.currentTarget as HTMLSelectElement).value;
    if (raw.startsWith('plugin:')) return actions.alignSet(slot.slot, 'plugin', { plugin: raw.slice(7), params: a.plugin === raw.slice(7) ? a.params : '' });
    const v = raw as AlignMethod;
    actions.alignSet(slot.slot, v, { seconds: v === 'manual' ? a.offset : undefined, channel: (v === 'xcorr' || v === 'timesrc') && m !== 'events' ? a.channel : undefined });
  }
  /** The residuals as a small plot: time across, residual up (ms), a line at zero, and their range as two numbers (audit,
   *  owner Nov 17). */
  const ms = (v: number) => `${v > 0 ? '+' : v < 0 ? '−' : ''}${Math.abs(v) < 10 ? Math.abs(v).toFixed(2) : Math.abs(v).toFixed(0)}`;
  const plot = $derived.by(() => {
    const r = a.residuals;
    if (r.length < 2) return null;
    const xs = r.map((p) => p[0]);
    const [x0, x1] = [Math.min(...xs), Math.max(...xs)];
    const worst = Math.max(...r.map((p) => Math.abs(p[1])), 0.001);
    const pts = r.map((p) => [4 + ((p[0] - x0) / Math.max(1e-9, x1 - x0)) * 212, 20 - (p[1] / worst) * 16] as const);
    const ys = r.map((p) => p[1]);
    return { pts, worst, hi: Math.max(...ys), lo: Math.min(...ys) };
  });
</script>

<div class="align" data-align={slot.slot} aria-label="Alignment of {slot.name}">
  <label class="arow">
    <span>Alignment</span>
    <select class="sel" data-falign={slot.slot} value={choice} disabled={a.locked} aria-label="Alignment for {slot.name}" onchange={choose}>
      {#each METHODS as [id, label] (id)}<option value={id}>{label}</option>{/each}
      {#each plug as p (p.path)}<option value="plugin:{p.name}">{p.name} (plugin)</option>{/each}
      {#if m === 'plugin' && !plug.some((p) => p.name === a.plugin)}<option value="plugin:{a.plugin ?? ''}">{a.plugin} (not loaded)</option>{/if}
    </select>
  </label>
  {#if a.rule}<small class="anote" data-rule={a.rule}>{a.rule === 'folder' ? "From the folder's rule for new files" : 'From your rule for new files in this folder'}</small>{/if}

  {#if m === 'manual'}
    <label class="arow">
      <span>Seconds after file 1 starts</span>
      <input class="sel" type="number" step="0.1" data-foff={slot.slot} disabled={a.locked} value={seconds ?? a.offset} aria-label="Offset in seconds for {slot.name}"
        onchange={(e) => ((seconds = +e.currentTarget.value), actions.alignSet(slot.slot, 'manual', { seconds: +e.currentTarget.value }))} />
    </label>
  {/if}

  {#if m === 'timesrc'}
    <!-- each file's own time channel: often named otherwise in each (gps_time, GPS_TOW; owner, Dec 3) -->
    <label class="arow">
      <span>In file 1</span>
      <select class="sel" data-fchan={slot.slot} disabled={a.locked} value={a.channel ?? ''} aria-label="Time channel in file 1"
        onchange={(e) => actions.alignSet(slot.slot, m, { channel: e.currentTarget.value || undefined, inTarget: a.inTarget })}>
        <option value="">Automatic</option>
        {#each primNames as n (n)}<option value={n}>{n}</option>{/each}
      </select>
    </label>
    <label class="arow">
      <span>In this file</span>
      <select class="sel" data-ftarget={slot.slot} disabled={a.locked || !a.channel} value={a.inTarget ?? ''} aria-label="Time channel in this file"
        onchange={(e) => actions.alignSet(slot.slot, m, { channel: a.channel, inTarget: e.currentTarget.value || undefined })}>
        <option value="">Same name</option>
        {#each ownNames as n (n)}<option value={n}>{n}</option>{/each}
      </select>
    </label>
  {:else if m === 'xcorr' || m === 'events'}
    <label class="arow">
      <span>{m === 'events' ? 'Event name' : 'Channel'}</span>
      <select class="sel" data-fchan={slot.slot} disabled={a.locked} value={a.channel ?? ''} aria-label="{m === 'events' ? 'Event' : 'Channel'} to match on"
        onchange={(e) => actions.alignSet(slot.slot, m, { channel: e.currentTarget.value || undefined })}>
        <option value="">Automatic</option>
        {#each names as n (n)}<option value={n}>{clean(n)}</option>{/each}
        {#if a.channel && !names.includes(a.channel)}<option value={a.channel}>{clean(a.channel)} (not in both files)</option>{/if}
      </select>
    </label>
  {/if}

  {#if m === 'plugin'}
    <label class="arow">
      <span>Parameters</span>
      <input class="sel" data-fparams={slot.slot} disabled={a.locked} value={a.params ?? ''} placeholder={'{"channel": "name"}'} spellcheck="false" aria-label="Parameters for {a.plugin}"
        onchange={(e) => actions.alignSet(slot.slot, 'plugin', { plugin: a.plugin, params: e.currentTarget.value.trim() })} />
    </label>
  {/if}

  {#if m === 'sync'}
    <div class="pairs" data-pairs>
      {#each a.pairs as p, i (i)}
        <div class="pair"><span class="num">{p[0].toFixed(2)} s → {p[1].toFixed(2)} s</span><button class="x" aria-label="Remove point {i + 1}" data-tip="Remove this point" onclick={() => actions.alignPairs(slot.slot, a.pairs.filter((_, k) => k !== i))}>×</button></div>
      {/each}
      <button class="linkbtn" data-addpair disabled={a.locked || !ui.cursors} data-tip="Put cursor A on a moment in file 1 and cursor B on the same moment in this file" onclick={() => actions.alignPair(slot.slot)}>Add a point from cursors A and B</button>
    </div>
  {/if}

  {#if RULED.includes(m) && settings.folder && !a.locked}
    <button class="linkbtn" data-userule={ruleOn ? 'on' : 'off'} data-tip={ruleOn ? 'New pairs of files from this folder stop lining up this way' : `New pairs of files from this folder line up this way when they weren't aligned before.${ui.browserOnly ? '' : ' Share writes it for the folder'}`} onclick={() => actions.alignRuleToggle(slot.slot)}>{ruleOn ? 'Stop using for new files' : 'Use for new files in this folder'}</button>
  {/if}
  {#if a.note}<small class="anote" class:bad={a.quality == null && /^(No|The |Both|Not|A file|Couldn)/.test(a.note)}>{a.note}</small>{/if}
  {#if a.quality != null}
    <div class="fit" data-fit>
      <span class="q" data-quality title="How well the points fit">Fit {pct(a.quality)}</span>
      {#if plot}
        <svg viewBox="0 0 220 40" width="100%" height="40" role="img" aria-label="Residuals, up to ±{plot.worst.toFixed(2)} ms">
          <line x1="4" x2="216" y1="20" y2="20" class="zero" />
          {#each plot.pts as p, i (i)}<circle cx={p[0]} cy={p[1]} r="2" />{/each}
        </svg>
        <span class="rng" data-resrange data-tip="The residuals' range: how far the points sit from the fit, highest and lowest"><span class="num">{ms(plot.hi)}</span><span class="num">{ms(plot.lo)} ms</span></span>
      {/if}
    </div>
  {/if}
  {#if a.preview}
    <div class="keep" data-preview>
      <span>Showing the result.</span>
      <button class="tbtn act" data-keep onclick={() => actions.alignApply(slot.slot)}>Keep</button>
      <button class="tbtn" data-undo onclick={() => actions.alignDiscard(slot.slot)}>Undo</button>
    </div>
  {/if}

  <div class="arow facts">
    <span>Now</span>
    <span class="num" data-offset>{signed(a.offset)}{a.drift ? ` · ${a.drift > 0 ? '+' : '−'}${Math.abs(a.drift).toFixed(1)} ppm` : ''}</span>
  </div>
  <div class="arow">
    <span>Nudge</span>
    <span class="nudge">
      <button class="tbtn" data-nudge="-" disabled={a.locked} aria-label="Earlier by {step} s" onclick={() => actions.alignNudge(slot.slot, -step)}>−</button>
      <input class="sel" type="number" min="0.001" step="0.01" bind:value={step} aria-label="Nudge step in seconds" />
      <span class="u">s</span>
      <button class="tbtn" data-nudge="+" disabled={a.locked} aria-label="Later by {step} s" onclick={() => actions.alignNudge(slot.slot, step)}>+</button>
    </span>
  </div>
  <label class="arow">
    <span>Lock</span>
    <input type="checkbox" data-lock={slot.slot} checked={a.locked} onchange={(e) => actions.alignLock(slot.slot, e.currentTarget.checked)} aria-label="Lock the alignment of {slot.name}" />
  </label>
  <label class="arow">
    <span>Channel prefix</span>
    <input class="sel" type="text" data-prefix={slot.slot} placeholder={slot.path.split(/[\\/]/).pop()?.replace(/\.[^.]*$/, '')} value={slot.name === slot.path.split(/[\\/]/).pop()?.replace(/\.[^.]*$/, '') ? '' : slot.name} aria-label="Channel prefix for {slot.name}"
      onchange={(e) => actions.setPrefix(slot.path, e.currentTarget.value)} />
  </label>
</div>

<style>
  /* sidebar controls at the panel's size, as the prototype's (24 px, 12 px) */
  .sel {
    height: 24px;
    min-height: 24px;
    padding: 0 6px;
    font-size: 12px;
  }
  .align {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin: 2px 8px 6px 30px;
    padding: 8px;
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 11.5px;
  }
  .arow {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    color: var(--fg-muted);
    min-width: 0;
  }
  .arow > :global(select),
  .arow > :global(input[type='text']),
  .arow > :global(input[type='number']) {
    min-width: 0;
    max-width: 60%;
    font-size: 11.5px;
  }
  .nudge {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .nudge input {
    width: 60px;
    font-size: 11.5px;
  }
  .u {
    color: var(--fg-muted);
  }
  .num {
    font-family: var(--font-data);
    color: var(--fg);
  }
  /* a link under the method lines up with the section's text, not centred */
  .align > .linkbtn {
    align-self: flex-start;
    padding: 0;
    text-align: left;
  }
  .anote {
    color: var(--fg-muted);
    line-height: 1.35;
  }
  .anote.bad {
    color: var(--warn);
  }
  .fit {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .fit svg {
    flex: 1;
    min-width: 0;
    color: var(--accent);
  }
  .fit .zero {
    stroke: var(--fg-muted);
    stroke-dasharray: 2 2;
    stroke-width: 1;
    opacity: 0.6;
  }
  .rng {
    display: flex;
    flex: none;
    flex-direction: column;
    justify-content: space-between;
    height: 40px;
    color: var(--fg-muted);
    font-size: 11px;
    text-align: right;
  }
  .rng .num {
    font-family: var(--font-data);
  }
  .fit circle {
    fill: currentColor;
  }
  .q {
    font-family: var(--font-data);
    color: var(--fg);
  }
  .keep {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--fg-muted);
  }
  .keep span {
    flex: 1;
  }
  .pairs {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .pair {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }
  .x {
    background: none;
    border: 0;
    color: var(--fg-muted);
    cursor: pointer;
    font-size: 13px;
  }
</style>
