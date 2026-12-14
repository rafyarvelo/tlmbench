<!-- Recipes: the library of derived-channel recipes the app keeps. Each row says what it computes and where it applies;
     edit, duplicate, delete (with Undo) and "any file with these channels" on or off. Export… shows the recipes as the
     shared TOML text (the same one Share writes to .tlmbench/recipes/); Import… takes it back. -->
<script lang="ts">
  import { ICON } from '../icons';
  import { actions, ui } from '../ui.svelte';
  import { manager, recipes } from '../derive.svelte';
  import { cfg } from '../share.svelte';
  import { settings } from '../settings.svelte';
  import { prefixFor } from '../imports.svelte';

  let paste = $state('');
  function key(e: KeyboardEvent) {
    if (e.key !== 'Escape') return;
    e.stopPropagation();
    if (manager.panel) manager.panel = '';
    else actions.recipesClose();
  }
</script>

<svelte:window onkeydowncapture={(e) => manager.open && key(e)} />

{#if manager.open}
  <div class="scrim" role="presentation" onclick={actions.recipesClose}></div>
  <div class="dlg recdlg" id="recipesDlg" role="dialog" aria-modal="true" aria-label="Recipes">
    <header><b>Recipes</b><span class="spacer"></span><button class="dclose" aria-label="Close" onclick={actions.recipesClose}>{@html ICON.close}</button></header>
    <div class="recbody">
      {#if manager.panel === 'export'}
        <p class="hint">Copy this text and keep it as a .toml file, or send it to someone. Importing it elsewhere adds these recipes.</p>
        <textarea class="sel txt" id="recText" readonly rows="12" value={manager.text}></textarea>
      {:else if manager.panel === 'import'}
        <p class="hint">Paste recipes exported from TelemetryBench (TOML: one [[recipe]] table each). A recipe with the same name is replaced.</p>
        <textarea class="sel txt" id="recPaste" rows="12" spellcheck="false" bind:value={paste}></textarea>
        {#if manager.error}<p class="bad" id="recErr">{manager.error}</p>{/if}
      {:else if manager.tab === 'profiles'}
        <div class="bar"><span class="seg sm" role="tablist"><button role="tab" data-mtab="recipes" aria-selected="false" onclick={() => (manager.tab = 'recipes')}>Recipes</button><button role="tab" data-mtab="profiles" aria-selected="true">Import profiles</button></span></div>
        <p class="hint">A profile is what you decided for a CSV header, or an HDF5 or MAT file's arrays: its columns, time and rate. It also holds the recipes its files get, a starter layout, how its files open and the channel prefix. Files with the header open with it, without asking.</p>
        {#if manager.error}<p class="bad" id="profErr">{manager.error}</p>{/if}
        <div class="list" id="profList">
          {#each manager.profiles as sp (sp.header.join('\u0000'))}
            {@const h = sp.header}
            <div class="rrow" data-prof={h.join(',')}>
              <div class="main">
                <input class="sel pname" data-pname value={sp.profile.name ?? ''} placeholder={h.slice(0, 3).join(', ')} aria-label="Name of the profile for {h.join(', ')}" onchange={(e) => actions.profileChange(h, { name: e.currentTarget.value.trim() })} />
                <span class="cat">{h.length} columns</span>
              </div>
              <span class="muted prow">{h.join(', ')}</span>
              <div class="chips" role="group" aria-label="Recipes its files get">
                {#each recipes.list as r (r.name)}
                  <button class="chip" data-precipe={r.name} aria-pressed={(sp.profile.recipes ?? []).includes(r.name)} data-tip={r.expr} onclick={() => actions.profileChange(h, { recipes: (sp.profile.recipes ?? []).includes(r.name) ? (sp.profile.recipes ?? []).filter((n) => n !== r.name) : [...(sp.profile.recipes ?? []), r.name] })}>ƒ {r.name}</button>
                {:else}<span class="muted">No recipes yet.</span>{/each}
              </div>
              <div class="act">
                <!-- saved layouts come after v1 in a browser tab -->
                {#if !ui.browserOnly}
                <label class="chk">Opens with
                  <select class="sel" data-player value={sp.profile.layout ?? ''} onchange={(e) => actions.profileChange(h, { layout: e.currentTarget.value })}>
                    <option value="">Settings' choice</option>
                    {#each settings.workspaces as w (w.name)}<option value={w.name}>{w.name}</option>{/each}
                  </select></label>
                <button class="linkbtn" data-ptab data-tip="Keep the panes of the tab in front as this profile's layout" onclick={() => actions.profileLayoutFromTab(h)}>Use the tab in front</button>
                {/if}
                <span class="spacer"></span>
                <button class="linkbtn" data-pdel data-tip="Forget it: the import dialog comes back for files with these columns" onclick={() => actions.profileForget(h)}>Delete</button>
              </div>
              {#if sp.profile.prefix}<span class="muted prow">Channel prefix: {prefixFor(sp.profile.prefix, 'example_1.csv')} for example_1.csv</span>{/if}
            </div>
          {:else}
            <p class="hint" id="profNone">None yet. A CSV's import settings are kept by its columns (an HDF5 or MAT file's by its arrays) the first time it opens.</p>
          {/each}
        </div>
      {:else}
        <div class="bar">
          <span class="seg sm" role="tablist"><button role="tab" data-mtab="recipes" aria-selected="true">Recipes</button><button role="tab" data-mtab="profiles" aria-selected="false" onclick={() => (manager.tab = 'profiles')}>Import profiles</button></span>
          <button class="tbtn" id="recExport" disabled={!recipes.list.length} onclick={actions.recipesExport}>Export…</button>
          <button class="tbtn" id="recImport" onclick={() => ((paste = ''), (manager.error = ''), (manager.panel = 'import'))}>Import…</button>
        </div>
        <div class="list" id="recList">
          {#each recipes.list as r (r.name)}
            <div class="rrow" data-recipe={r.name}>
              <div class="main"><b>ƒ {r.name}</b>{#if r.unit}<span class="muted">{r.unit}</span>{/if}<span class="cat">{r.category || 'Derived'}</span>{#if cfg.recipes.includes(r.name)}<span class="cat" data-tip="The folder's .tlmbench/recipes has a recipe of this name">Shared</span>{/if}</div>
              <code>{r.expr}</code>
              <div class="act">
                <label class="chk"><input type="checkbox" data-auto checked={r.automatic} onchange={(e) => actions.recipeAuto(r.name, e.currentTarget.checked)} />Any file with these channels</label>
                <span class="spacer"></span>
                {#if ui.file}<button class="linkbtn" data-tofile data-tip="Add it to the file in front" onclick={() => actions.recipeToFront(r.name)}>Add to this file</button>{/if}
                <button class="linkbtn" data-edit onclick={() => (actions.recipesClose(), actions.recipeEdit(r.name))}>Edit</button>
                <button class="linkbtn" data-pin aria-pressed={settings.pins.some((p) => p.kind === 'recipe' && p.name === r.name)} onclick={() => actions.togglePin('recipe', r.name)}>{settings.pins.some((p) => p.kind === 'recipe' && p.name === r.name) ? 'Unpin' : 'Pin to the top bar'}</button>
                <button class="linkbtn" data-dup onclick={() => actions.recipeDuplicate(r.name)}>Duplicate</button>
                <button class="linkbtn" data-del onclick={() => actions.recipeDelete(r.name)}>Delete</button>
              </div>
            </div>
          {:else}
            <p class="hint" id="recNone">No recipes yet. Select a channel in Explorer and press ƒ, or Derive….</p>
          {/each}
        </div>
        <p class="hint">A recipe applies to a file when it is marked "Any file with these channels", or was added to that file, and only if every channel it needs exists. Kept in the app cache; Export makes a file you can share.</p>
      {/if}
    </div>
    <footer><span class="spacer"></span>
      {#if manager.panel === 'import'}
        <button class="tbtn" onclick={() => (manager.panel = '')}>Cancel</button>
        <button class="tbtn primary" id="recImportGo" disabled={!paste.trim()} onclick={() => actions.recipesImport(paste)}>Import</button>
      {:else if manager.panel === 'export'}
        <button class="tbtn" onclick={() => (manager.panel = '')}>Back</button>
      {:else}
        <button class="tbtn" onclick={actions.recipesClose}>Done</button>
      {/if}
    </footer>
  </div>
{/if}

<style>
  .recdlg {
    width: min(640px, calc(100vw - 32px));
  }
  .recbody {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: 8px;
    min-height: 0;
    padding: 10px 14px;
    overflow-y: auto;
  }
  .recbody p {
    margin: 0;
  }
  .hint,
  .muted {
    color: var(--fg-muted);
    font-size: 12px;
  }
  .bad {
    color: var(--danger);
    font-size: 12px;
  }
  .bar {
    display: flex;
    gap: 6px;
  }
  .pname {
    flex: 1;
    min-height: 28px;
  }
  .prow {
    overflow-wrap: anywhere;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .chip {
    padding: 2px 8px;
    border: 1px solid var(--border);
    border-radius: 999px;
    background: transparent;
    color: var(--fg-muted);
    font: 11.5px var(--font-ui);
    cursor: pointer;
  }
  .chip[aria-pressed='true'] {
    border-color: var(--accent-line);
    background: var(--accent-soft);
    color: var(--fg);
  }
  .list {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .rrow {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: 8px;
  }
  .main {
    display: flex;
    gap: 8px;
    align-items: baseline;
  }
  .cat {
    margin-left: auto;
    color: var(--fg-muted);
    font-size: 11.5px;
  }
  code {
    font-family: var(--font-data);
    font-size: 12px;
    overflow-wrap: anywhere;
  }
  .act {
    display: flex;
    gap: 10px;
    align-items: center;
    font-size: 12px;
  }
  .chk {
    display: flex;
    gap: 6px;
    align-items: center;
    color: var(--fg-muted);
  }
  .txt {
    width: 100%;
    padding: 6px 8px;
    font-family: var(--font-data);
    font-size: 12px;
    resize: vertical;
  }
</style>
