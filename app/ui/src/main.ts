// Mounts the window, then starts the app (app.ts finds its elements by id).
// The settings every window shares come from the core first: the settings module reads them when it loads.

import { invoke } from './busy.svelte';

// a shortcut pressed while the window starts (⌘O before app.ts binds the keys) is held and run once the app is in, not
// lost: the shell shows before the app's code has loaded (Linux CI, Dec 13: an Open pressed then never asked)
const held: KeyboardEventInit[] = [];
const hold = (e: KeyboardEvent) => {
  if (!(e.metaKey || e.ctrlKey) || e.repeat) return;
  e.preventDefault();
  e.stopImmediatePropagation();
  const { key, code, metaKey, ctrlKey, altKey, shiftKey } = e;
  held.push({ key, code, metaKey, ctrlKey, altKey, shiftKey, bubbles: true, cancelable: true });
};
window.addEventListener('keydown', hold, true);

// in a browser tab the commands go to the daemon (the app's own window has Tauri's IPC)
if (!('__TAURI_INTERNALS__' in window)) await (await import('./browser')).installBrowserCore();
// the app's own window takes Finder drops natively, which stops the page's own drags: drive those by the mouse
else (await import('./dnd')).installPointerDnd();

try {
  const text = await invoke<string | null>('settings_get');
  if (text) localStorage.setItem('tlmbench.settings', text);
} catch {
  /* the browser's copy stands */
}

const { mount } = await import('svelte');
const { default: App } = await import('./App.svelte');
const { followOtherWindows } = await import('./settings.svelte');

mount(App, { target: document.body });
// following the other windows before the app starts: its startup saves come after any change made meanwhile
await followOtherWindows();
// tests hold the start here to press a key in the gap (t_startkeys)
await (window as { __tlmHoldStart?: Promise<void> }).__tlmHoldStart;
await import('./app');
window.removeEventListener('keydown', hold, true);
for (const init of held.splice(0)) document.body.dispatchEvent(new KeyboardEvent('keydown', init));
