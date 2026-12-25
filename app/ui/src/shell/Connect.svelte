<!-- Connect a live source: file playback (a recording replayed as if it were arriving now), a serial port, TCP (the app
     connects to the device), UDP (it listens) or a growing file (followed from its start), with the frames' descriptor
     (or a decoder plugin) for the sockets and a preview of how they decode. It opens a live tab, or adds a source to the session in front,
     recording into the Recordings folder unless the switch is off. -->
<script lang="ts">
  import type { Preview } from '../live.svelte';
  import { live, liveActions, LIVE_SPEEDS } from '../live.svelte';
  import { ICON } from '../icons';
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import { type ConnectForm, settings } from '../settings.svelte';
  import { actions } from '../ui.svelte';
  import { pluginsState, readPlugins } from '../plugins.svelte';

  type Kind = ConnectForm['kind'];
  /** The kinds as the prototype lists them: an icon, the name and what it's for. */
  const KINDS: [Kind, string, string][] = [
    ['playback', 'File playback', 'Replay a recording (demo)'],
    ['serial', 'Serial port', 'USB or RS-232 adapter'],
    ['udp', 'UDP', 'Datagrams on a port'],
    ['tcp', 'TCP', 'Connect to a server'],
    ['file', 'Tail a file', 'A file still being written'],
  ];
  const KIND_ICON: Record<Kind, string> = {
    playback: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M6 3h8l4 4v14H6z"/><path d="M10 11v6l5-3z" fill="currentColor"/></svg>',
    serial: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M4 8h16l-2 8H6z"/><circle cx="9" cy="12" r=".8" fill="currentColor"/><circle cx="12" cy="12" r=".8" fill="currentColor"/><circle cx="15" cy="12" r=".8" fill="currentColor"/></svg>',
    udp: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><path d="M5 12.5a10 10 0 0114 0M8 15.5a5.5 5.5 0 018 0"/><circle cx="12" cy="19" r="1.2" fill="currentColor"/></svg>',
    tcp: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" aria-hidden="true"><path d="M8 12h8M10 8l-4 4 4 4M14 8l4 4-4 4"/></svg>',
    file: '<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" aria-hidden="true"><path d="M6 3h8l4 4v14H6z"/><path d="M9 13h6M9 17h4"/></svg>',
  };
  const base = (p: string) => p.split(/[\\/]/).pop() ?? p;

  const start: ConnectForm = {
    kind: 'playback',
    name: '',
    record: true,
    port: '',
    baud: '115200',
    address: '127.0.0.1:9000',
    path: '',
    descriptor: '',
    recording: '',
    speed: 2,
    startAt: 0,
    loop: true,
    reconnect: true,
    recordTo: '',
    ext: '',
    plugin: '',
    ...settings.liveForm,
    ...live.preset,
  };
  let kind = $state<Kind>(start.kind);
  let name = $state(start.name);
  let nameEdited = $state(!!live.preset?.name);
  let record = $state(start.record);
  let port = $state(start.port);
  let baud = $state(start.baud);
  let address = $state(start.address);
  let path = $state(start.path);
  let descriptor = $state(start.descriptor);
  let recording = $state(start.recording);
  let speed = $state(start.speed);
  let startAt = $state(start.startAt);
  let loop = $state(start.loop);
  let reconnect = $state(start.reconnect ?? true);
  let recordTo = $state(start.recordTo || settings.recordTo || '');
  /** A stream recorded raw (a packet description's): its file's extension; empty is the descriptor's own. */
  let ext = $state(start.ext ?? '');
  /** A decoder plugin decodes the stream instead of a descriptor (owner, Dec 1): its name, empty for the descriptor. */
  let plugin = $state(start.plugin ?? '');
  void readPlugins();
  /** The decoder plugins that are loaded, and one a saved form names that isn't (connecting says why). */
  const decoders = $derived([
    ...new Set([...pluginsState.list.filter((p) => p.kind === 'decoder' && p.status.state === 'loaded').map((p) => p.name), ...(plugin ? [plugin] : [])]),
  ]);
  let save = $state(false);
  const fromSaved = !!live.preset?.id;
  /** Where it opens: a new live tab, or as another source of a session (the tab's key). */
  let target = $state<number | null>(live.addTo);
  const adding = $derived(target != null);

  const endpoint = $derived(
    kind === 'playback'
      ? `replay://${recording}?speed=${speed}&start=${startAt}&loop=${loop ? 1 : 0}`
      : kind === 'file'
        ? `file://${path}`
        : kind === 'serial'
          ? `serial://${port}?baud=${baud}`
          : `${kind}://${address}`,
  );
  const needsDescriptor = $derived(kind === 'serial' || kind === 'udp' || kind === 'tcp');
  /** The plugin that decodes this stream, when one is chosen (sockets and serial ports only). */
  const byPlugin = $derived(needsDescriptor ? plugin : '');
  const ready = $derived(
    kind === 'playback' ? !!recording.trim() : kind === 'file' ? !!path.trim() : (!!byPlugin || !!descriptor.trim()) && !!(kind === 'serial' ? port : address).trim(),
  );
  const auto = $derived(
    kind === 'playback' ? (recording ? `${base(recording)} playback` : 'File playback') : kind === 'file' ? base(path) : kind === 'serial' ? base(port) : address,
  );
  const shownName = $derived(nameEdited ? name : auto);

  /** How the frames decode, asked of the core once the form says where they come from. */
  let preview = $state<Preview | string>('');
  /** The descriptor's default extension when the stream is recorded raw (owner, Dec 1); empty when it records .tlm. */
  /** Every recording is raw (owner, Dec 1): the extension it gets by default. A socket's comes with the preview (its
   * descriptor's or plugin's own), a followed file keeps its own, a replay's records are bin. */
  const ownExt = (p: string) => (/\.([A-Za-z0-9_-]{1,16})$/.exec(base(p))?.[1] ?? 'bin');
  const rawExt = $derived(
    needsDescriptor ? (preview && typeof preview !== 'string' ? (preview.raw_ext ?? '') : '') : kind === 'file' ? (path.trim() ? ownExt(path.trim()) : '') : recording.trim() ? 'bin' : '',
  );
  const extShown = $derived(ext.trim().replace(/^\.+/, '') || rawExt);
  /** A read of the stream is running (S5.5-02: a second, only when asked). */
  let reading = $state(false);
  async function readStream() {
    reading = true;
    const ep = endpoint;
    const r = await liveActions.preview(ep, descriptor, true);
    reading = false;
    if (ep === endpoint) preview = r;
  }
  let previewTimer = 0;
  $effect(() => {
    const [ep, d, pl, can] = [endpoint, descriptor, byPlugin, kind === 'playback' ? !!recording : kind === 'file' ? !!path : !!descriptor || !!byPlugin];
    clearTimeout(previewTimer);
    if (!can) {
      preview = '';
      return;
    }
    previewTimer = window.setTimeout(async () => {
      const r = await liveActions.preview(ep, needsDescriptor && !pl ? d : '', false, pl);
      if (ep === endpoint) preview = r;
    }, 250);
  });

  async function choose(which: 'path' | 'descriptor' | 'recording') {
    const p = await actions.pickFile(which === 'descriptor' ? ['toml'] : which === 'recording' ? ['tlm', 'csv', 'tsv', 'txt', 'bin'] : ['csv', 'tsv', 'txt', 'tlm']);
    if (!p) return;
    if (which === 'path') path = p;
    else if (which === 'recording') recording = p;
    else descriptor = p;
  }
  // host:port, split at the last colon (an IPv6 host is in brackets: [::1]:9000)
  const hostOf = (a: string) => (a.includes(':') ? a.slice(0, a.lastIndexOf(':')) : a);
  const portOf = (a: string) => (a.includes(':') ? a.slice(a.lastIndexOf(':') + 1) : '');
  const joinAddr = (h: string, p: string) => `${h.trim()}:${p.trim()}`;
  async function chooseDir() {
    const p = await openDialog({ directory: true, title: 'Save recordings to' });
    if (typeof p === 'string' && p) recordTo = p;
  }
  function form(): ConnectForm {
    return { kind, name: shownName, record, port, baud, address, path, descriptor, recording, speed, startAt, loop, reconnect, recordTo: recordTo === settings.recordTo ? '' : recordTo, ext: ext.trim(), plugin };
  }
  function key(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      e.stopPropagation();
      live.connect = false;
    }
  }
</script>

<svelte:window onkeydowncapture={(e) => live.connect && key(e)} />

<div class="scrim" role="presentation" onclick={() => (live.connect = false)}></div>
<div class="dlg livedlg" id="liveDlg" role="dialog" aria-modal="true" aria-label="Connect a live source">
  <header><b>{adding ? 'Add a source' : 'Connect a live source'}</b><span class="spacer"></span><button class="dclose" aria-label="Close" onclick={() => (live.connect = false)}>{@html ICON.close}</button></header>
  <div class="lvdlg">
    <div class="lvkinds" role="group" aria-label="Source type">
      {#each KINDS as [k, label, sub] (k)}
        <button class="lvkind" data-kind={k} aria-pressed={kind === k} onclick={() => (kind = k)}>{@html KIND_ICON[k]}<b>{label}</b><small>{sub}</small></button>
      {/each}
    </div>
    <div class="lvform">
      <label class="lvf"><span>Name</span><input class="sel" id="lvName" value={shownName} oninput={(e) => ((name = e.currentTarget.value), (nameEdited = true))} spellcheck="false" autocomplete="off" /></label>
      {#if kind === 'playback'}
        <label class="lvf"><span>Recording</span><div class="lvpick"><input class="sel" id="lvRecording" bind:value={recording} placeholder="/path/to/recording.csv" spellcheck="false" autocomplete="off" /><button class="tbtn" onclick={() => choose('recording')}>Choose…</button></div></label>
        <div class="lvrow">
          <label class="lvf"><span>Speed</span><select class="sel" id="lvSpeed" bind:value={speed}>
              {#each LIVE_SPEEDS as v (v)}<option value={v}>{v === 1 ? '1× (real time)' : `${v}×`}</option>{/each}
            </select></label>
          <label class="lvf"><span>Start at (seconds)</span><input class="sel" id="lvStart" type="number" min="0" step="any" bind:value={startAt} /></label>
        </div>
        <label class="lvchk"><input type="checkbox" id="lvLoop" bind:checked={loop} />Loop when the recording ends</label>
        <p class="lvnote">Plays the recording back as if it were arriving now, through the same pipeline a serial or UDP source uses. Pausing it is a real pause. Good for demos and for testing rules, checks and layouts without hardware.</p>
      {:else if kind === 'file'}
        <label class="lvf"><span>File</span><div class="lvpick"><input class="sel" id="lvPath" bind:value={path} placeholder="/path/to/log.csv" spellcheck="false" autocomplete="off" /><button class="tbtn" onclick={() => choose('path')}>Choose…</button></div><small>Follows a file another program is still writing, like tail -f. Recorded from its start; the file is only read.</small></label>
      {:else if kind === 'serial'}
        <label class="lvf"><span>Port</span><input class="sel" id="lvPort" bind:value={port} placeholder="/dev/tty.usbserial-1 or COM3" spellcheck="false" autocomplete="off" /></label>
        <label class="lvf"><span>Baud rate</span><select class="sel" id="lvBaud" bind:value={baud}>
            {#each ['9600', '19200', '38400', '57600', '115200', '230400', '460800', '921600', '2000000'] as b (b)}<option value={b}>{b}</option>{/each}
          </select></label>
        <label class="lvchk"><input type="checkbox" id="lvReconnect" bind:checked={reconnect} />Reconnect automatically if the link drops</label>
        {@render desc()}
      {:else}
        <!-- as the prototype's: the host and the port side by side (kept together as host:port) -->
        <div class="lvrow">
          <label class="lvf"><span>{kind === 'tcp' ? 'Host' : 'Listen on'}</span><input class="sel" id="lvHost" value={hostOf(address)} placeholder={kind === 'tcp' ? '192.168.1.40' : '0.0.0.0'} spellcheck="false" autocomplete="off" oninput={(e) => (address = joinAddr(e.currentTarget.value, portOf(address)))} /></label>
          <label class="lvf lvport"><span>Port</span><input class="sel" id="lvPortNo" value={portOf(address)} inputmode="numeric" placeholder="9000" spellcheck="false" autocomplete="off" oninput={(e) => (address = joinAddr(hostOf(address), e.currentTarget.value))} /></label>
        </div>
        {#if kind === 'tcp'}<label class="lvchk"><input type="checkbox" id="lvReconnect" bind:checked={reconnect} />Reconnect automatically if the link drops</label>{/if}
        {@render desc()}
      {/if}
      {#if preview}
        <div class="lvprev" id="lvPreview">
          {#if typeof preview === 'string'}<span class="muted">{preview}</span>
          {:else}<b>Decodes as</b><span class="muted">{preview.detail}</span>
            <div class="lvchips">{#each preview.channels as [c, u] (c)}<code>{c}{u ? ` [${u}]` : ''}</code>{/each}</div>
            {#if preview.values?.length}
              <b>{kind === 'playback' || kind === 'file' ? 'First values' : 'Latest frame'}{preview.seen_hz != null ? ` · ${+preview.seen_hz.toPrecision(3)} frames a second` : ''}</b>
              <div class="lvchips" id="lvValues">{#each preview.values as [c, v] (c)}<code>{c} = {+v.toPrecision(6)}</code>{/each}</div>
            {/if}{/if}
        {#if needsDescriptor && descriptor && !byPlugin}<div><button class="tbtn" id="lvRead" disabled={reading} data-tip="Reads the stream for a second to show a frame as it decodes: a UDP port is bound and a device opened for that second, nothing is kept" onclick={readStream}>{reading ? 'Reading…' : 'Preview a frame'}</button> <small class="muted">reads for a second</small></div>{/if}
        </div>
      {/if}
      {#if live.cards.length}
        <label class="lvf"><span>Open in</span><select class="sel" id="lvTarget" value={target == null ? '' : String(target)} onchange={(e) => (target = e.currentTarget.value === '' ? null : Number(e.currentTarget.value))}>
            <option value="">A new live tab</option>
            {#each live.cards as c (c.key)}<option value={String(c.key)}>{c.name} (add as a source)</option>{/each}
          </select><small>Sources in one session share its recording folder and clock.</small></label>
      {/if}
      {#if !adding}<label class="lvchk"><input type="checkbox" id="lvRecord" bind:checked={record} />Record while streaming</label>
        {#if record && rawExt}{@render extField()}{/if}
        {#if record}<label class="lvf"><span>Save recordings to</span><div class="lvpick"><input class="sel" id="lvRecordTo" bind:value={recordTo} placeholder="the Recordings folder" spellcheck="false" autocomplete="off" /><button class="tbtn" onclick={chooseDir}>Choose…</button></div><small>Default from Settings › Record live sessions to. Each session is a folder there.</small></label>{:else}<small class="muted lvwhere">Not kept: the recording goes when the source closes.</small>{/if}{/if}
      {#if adding && rawExt}{@render extField()}{/if}
      {#if !fromSaved}<label class="lvchk"><input type="checkbox" id="lvSave" bind:checked={save} />Save this connection on the start page</label>{/if}
    </div>
  </div>
  <!-- outside the part that scrolls: at the form's end it could be out of view, and Connect seemed to do nothing -->
  {#if live.error}<p class="lverr" id="lvErr" role="alert">{live.error}</p>{:else if live.waiting}<p class="lverr lvwait" id="lvWait" role="status">{live.waiting}</p>{/if}
  <footer>
    <span class="muted">{adding ? 'Joins this session as another source' : record ? 'Opens in a new live tab, recorded' : 'Opens in a new live tab'}</span><span class="spacer"></span>
    <button class="tbtn" onclick={() => (live.connect = false)}>Cancel</button>
    {#if fromSaved}<button class="tbtn" id="lvSaveChanges" data-tip="Keep these changes to the saved connection without connecting" onclick={() => liveActions.saveConnection(live.preset!.id!, form())}>Save changes</button>{/if}
    <button
      class="tbtn primary"
      id="lvConnect"
      disabled={!ready || live.connecting}
      onclick={() => ((live.addTo = target), liveActions.connect({ endpoint, descriptor: needsDescriptor && !byPlugin ? descriptor : '', plugin: byPlugin, name: shownName, record: adding ? true : record, reconnect: (kind === 'tcp' || kind === 'serial') && reconnect, recordTo: adding ? '' : recordTo.trim(), ext: rawExt ? ext.trim() : '' }, save, form()))}
      >{live.connecting ? 'Connecting…' : adding ? 'Add source' : 'Connect'}</button
    >
  </footer>
</div>

{#snippet extField()}
  <label class="lvf"><span>File extension</span><input class="sel lvext" id="lvExt" bind:value={ext} placeholder={rawExt} spellcheck="false" autocomplete="off" /><small id="lvExtNote">{kind === 'file' ? `Recorded as the file grows, to source-N.${extShown}. It reopens as the file does.` : kind === 'playback' ? `Recorded as played, to source-N.${extShown}, with its layout beside it.` : `Recorded as received, to source-N.${extShown}. It reopens through ${byPlugin ? `the plugin ${byPlugin}` : 'this descriptor'}.`}</small></label>
{/snippet}

{#snippet desc()}
  {#if decoders.length}
    <label class="lvf"><span>Decode with</span><select class="sel" id="lvDecoder" bind:value={plugin}>
        <option value="">A format descriptor</option>
        {#each decoders as d (d)}<option value={d}>The plugin {d}</option>{/each}
      </select></label>
  {/if}
  {#if byPlugin}<small class="muted lvwhere" id="lvPluginNote">It decodes the stream as it decodes its files. Its channels show once data arrives.</small>
  {:else}<label class="lvf"><span>Format descriptor</span><div class="lvpick"><input class="sel" id="lvDesc" bind:value={descriptor} placeholder="frames.toml" spellcheck="false" autocomplete="off" /><button class="tbtn" onclick={() => choose('descriptor')}>Choose…</button></div><small>The same descriptor decodes this logger's recorded files and its live stream.</small></label>{/if}
{/snippet}

<style>
  /* the prototype's .slotdlg.livedlg: kinds on the left, the form on the right */
  .livedlg {
    display: flex;
    flex-direction: column;
    width: min(680px, calc(100vw - 32px));
    max-height: 84vh;
    overflow: hidden;
    padding: 0;
    border-radius: 12px;
    box-shadow: 0 16px 48px rgba(0, 0, 0, 0.4);
    font-size: 13px;
  }
  .livedlg > header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 12px 14px;
    border-bottom: 1px solid var(--grid);
  }
  .livedlg > header b {
    font-weight: 600;
  }
  .lvf input.lvext {
    width: 120px;
    flex: none;
  }
  /* the body scrolls between the header and the buttons (a short window) */
  .lvdlg {
    display: grid;
    flex: 1;
    grid-template-columns: 190px minmax(0, 1fr);
    min-height: 0;
    overflow-y: auto;
  }
  @media (max-width: 600px) {
    .lvdlg {
      grid-template-columns: 1fr;
    }
  }
  .lvkinds {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 10px;
    border-right: 1px solid var(--grid);
  }
  .lvkind {
    display: grid;
    grid-template-columns: 18px 1fr;
    column-gap: 8px;
    align-items: center;
    padding: 7px 8px;
    border: 1px solid transparent;
    border-radius: 8px;
    background: transparent;
    color: var(--fg);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .lvkind :global(svg) {
    grid-row: span 2;
    width: 15px;
    height: 15px;
    color: var(--fg-muted);
  }
  .lvkind b {
    font-size: 13px;
    font-weight: 500;
  }
  .lvkind small {
    grid-column: 2;
    color: var(--fg-muted);
    font-size: 11px;
  }
  .lvkind:hover {
    background: var(--raised);
  }
  .lvkind[aria-pressed='true'] {
    border-color: var(--accent-line);
    background: var(--accent-soft);
  }
  .lvform {
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
    padding: 12px 14px;
  }
  .lvf {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
    font-size: 12px;
  }
  .lvf > span:first-child,
  .lvf small {
    color: var(--fg-muted);
  }
  .lvf small {
    font-size: 11px;
  }
  .lvf .sel {
    width: 100%;
    min-height: 30px;
    padding: 0 8px;
  }
  .lvpick {
    display: flex;
    gap: 6px;
  }
  .lvpick .sel {
    flex: 1;
  }
  .lvrow {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  .lvchk {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
  }
  .lvnote,
  .lvwhere {
    margin: 0;
    color: var(--fg-muted);
    font-size: 11.5px;
  }
  .lvprev {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 12px;
  }
  .lvchips {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .lvchips code {
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--raised);
    font: 11px var(--font-ui);
  }
  .lverr {
    margin: 0;
    padding: 8px 14px;
    border-top: 1px solid var(--grid);
    overflow-wrap: anywhere;
    color: var(--danger);
    font-size: 12px;
  }
  .lvwait {
    color: var(--fg-muted);
  }
  .livedlg > footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 14px;
    border-top: 1px solid var(--grid);
  }
  .livedlg > footer .muted {
    font-size: 12px;
  }
  .livedlg > footer .tbtn {
    min-height: 30px;
    padding: 0 12px;
    border-radius: 4px;
    font: 500 11.5px var(--font-ui);
  }
  .livedlg > footer .tbtn.primary {
    border-color: var(--accent);
    background: var(--accent);
    color: #fff;
  }
</style>
