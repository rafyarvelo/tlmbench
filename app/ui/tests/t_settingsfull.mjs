// Settings a browser has no room for (src/settings.svelte.ts in Node, compiled as Vite compiles it): the page is told once, the
// settings go on working, and the ones kept before stay.
import { readFileSync } from 'node:fs';
import { registerHooks, stripTypeScriptTypes } from 'node:module';
import { fileURLToPath } from 'node:url';
import { compileModule } from 'svelte/compiler';

let ok = 0;
let bad = 0;
const check = (name, cond, got) => {
  if (cond) ok++;
  else bad++;
  console.log(`  ${cond ? 'ok  ' : 'FAIL'} ${name}${cond ? '' : ` — got ${JSON.stringify(got)?.slice(0, 500)}`}`);
};

const ROOM = 100_000;
const store = new Map();
globalThis.window = globalThis;
globalThis.localStorage = {
  getItem: (k) => store.get(k) ?? null,
  setItem(k, v) {
    if (v.length > ROOM) throw new DOMException('full', 'QuotaExceededError');
    store.set(k, v);
  },
};
const sent = [];
globalThis.__TAURI_INTERNALS__ = { invoke: async (cmd, a) => void sent.push([cmd, a]), transformCallback: () => 0, metadata: { currentWindow: { label: 'main' }, currentWebview: { label: 'main' } } };
registerHooks({
  resolve: (s, c, next) => (s.startsWith('./') && c.parentURL?.includes('/ui/src/') && !/\.ts$/.test(s) ? next(`${s}.ts`, c) : next(s, c)),
  load(url, c, next) {
    if (!url.endsWith('.svelte.ts')) return next(url, c);
    const js = stripTypeScriptTypes(readFileSync(fileURLToPath(url), 'utf8'));
    return { format: 'module', shortCircuit: true, source: compileModule(js, { filename: url, generate: 'client' }).js.code };
  },
});
const { onUnsaved, setSetting, settings } = await import('../src/settings.svelte.ts');
const kept = () => JSON.parse(store.get('tlmbench.settings'));
let told = 0;
onUnsaved(() => told++);

setSetting('lineWidth', '2');
check('a setting is kept', kept().lineWidth === '2' && !told, told);
setSetting('recordTo', 'x'.repeat(ROOM));
check('settings with no room left are said', told === 1, told);
check('and the ones kept before stay', kept().lineWidth === '2' && !kept().recordTo);
setSetting('lineWidth', '3');
check('once, while they go on working', told === 1 && settings.lineWidth === '3' && sent.filter(([cmd]) => cmd === 'settings_save').length === 3, [told, settings.lineWidth, sent.length]);
setSetting('recordTo', '');
check('they are kept again once there is room', kept().lineWidth === '3', kept().lineWidth);

console.log(`${bad ? 'FAIL' : 'PASS'} settingsfull: ${ok} ok, ${bad} failed`);
process.exit(bad ? 1 : 0);
