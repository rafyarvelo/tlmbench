// What browser-only mode lends a plugin (browser-plugins.ts and browser-folder.ts), without a browser: which file a name
// stands for, what a missing or oversized one says, the choices kept per plugin, and what makes a decode another one.
// A Worker that records its job stands in for the plugin's own (t_browserasking runs the real one), folders in memory
// for the browser's private storage and the folder picker.
let failed = 0;
let passed = 0;
const check = (label, cond, got) => {
  if (cond) passed++;
  else failed++;
  console.log(`  ${cond ? 'ok  ' : 'FAIL'} ${label}${cond || got === undefined ? '' : ' — got ' + JSON.stringify(got)}`);
};
const fails = async (f) => f().then(() => 'no error', (e) => e.message);

/** A folder handle over a Map: a string is a file, a Map a folder. */
const folder = (name, map) => ({
  kind: 'directory',
  name,
  queryPermission: async () => 'granted',
  async getDirectoryHandle(n, o) {
    if (!map.has(n) && o?.create) map.set(n, new Map());
    if (!(map.get(n) instanceof Map)) throw new Error(`no folder ${n}`);
    return folder(n, map.get(n));
  },
  async getFileHandle(n, o) {
    if (!map.has(n) && !o?.create) throw new Error(`no file ${n}`);
    return {
      kind: 'file',
      name: n,
      getFile: async () => new File([map.get(n)], n),
      createWritable: async () => ({ write: async (b) => void map.set(n, b), close: async () => {} }),
    };
  },
  async removeEntry(n) {
    map.delete(n);
  },
  async *values() {
    for (const [n, v] of map) yield v instanceof Map ? folder(n, v) : await this.getFileHandle(n);
  },
});
const store = new Map();
const local = new Map();
Object.defineProperty(globalThis, 'navigator', { configurable: true, value: { storage: { getDirectory: async () => folder('', store) } } });
globalThis.localStorage = { getItem: (k) => local.get(k) ?? null, setItem: (k, v) => void local.set(k, v) };
globalThis.window = globalThis;

const NEEDS = {
  files: [
    { id: 'companion', name: '*.def', label: 'Definition', required: true },
    { id: 'table', name: '', label: 'Offset table', required: false },
  ],
  settings: [
    { key: 'gain', label: 'Gain', help: null, kind: 'number', default: '1' },
    { key: 'hold', label: 'Hold', help: null, kind: 'toggle', default: 'true' },
    { key: 'unit', label: 'Unit', help: null, kind: 'choice', choices: ['V', 'mV'], default: 'V' },
    { key: 'who', label: 'Who', help: null, kind: 'text', default: 'me', personal: true },
  ],
};
// a plugin's "bytes" are its name: `asking`, `plain` (asks for nothing) or `strict` (needs a file only ever chosen)
const abouts = {
  asking: { name: 'asking', version: '1', files: ['*.ask'], needs: NEEDS },
  plain: { name: 'plain', version: '1', files: ['*.pln'] },
  strict: { name: 'strict', version: '1', files: ['*.str'], needs: { files: [{ id: 'cal', name: '', label: 'Calibration', required: true }], settings: [] } },
};
const jobs = [];
globalThis.Worker = class {
  postMessage(job) {
    jobs.push(job);
    const about = abouts[new TextDecoder().decode(job.wasm)];
    const answer = job.op === 'about' ? { kind: 'about', about, is: 'decoder' } : job.op === 'decode' ? { kind: 'decoded', meta: {}, bin: new ArrayBuffer(0) } : { kind: 'values', bin: new ArrayBuffer(0) };
    queueMicrotask(() => this.onmessage({ data: answer }));
  }
  terminate() {}
};

const plugins = await import('../src/browser-plugins.ts');
const folders = await import('../src/browser-folder.ts');
const text = (b) => new TextDecoder().decode(b);
const nowhere = { beside: async () => null };
const beside = (name, body) => ({ beside: async () => new File([body], name) });

for (const n of Object.keys(abouts)) await plugins.addPlugin(new File([n], `${n}.wasm`));
const rec = new File(['x'], 'run.ask');
const asking = await plugins.claim(rec, []);
const row = async (name, trusted = []) => (await plugins.rows(trusted)).filter((r) => r.name === name);

// ---------- what a row says ----------
const [mine] = await row('asking');
check('a plugin that asks has its needs, no choice yet and its own key in its row', mine.needs.files.length === 2 && mine.choice_key === 'asking' && Object.keys(mine.choice).length === 0, mine);
check('one that asks for nothing has none of them', !('needs' in (await row('plain'))[0]) && !('choice_key' in (await row('plain'))[0]));

// ---------- the files ----------
check('a required file that is nowhere is named, with what to do', /asking: it needs the companion file "\*\.def": open the folder.*Settings › Plugins/.test(await fails(() => plugins.ready(asking, null, nowhere))), await fails(() => plugins.ready(asking, null, nowhere)));
const first = await plugins.ready(asking, null, beside('v1.def', 'one'));
check('a file beside the recording is lent under its id, an optional one with no file is left out', first.lent.files.length === 1 && first.lent.files[0].id === 'companion' && first.lent.files[0].name === 'v1.def' && text(first.lent.files[0].bytes) === 'one');
check("settings start at the plugin's defaults", JSON.stringify(first.lent.settings) === '{"gain":"1","hold":"true","unit":"V","who":"me"}', first.lent.settings);
const seen = [];
await plugins.ready(asking, 'telemetry.def', { beside: async (n) => (seen.push(n), new File(['d'], n)) });
check('the name a descriptor gives stands for the plugin\'s own companion', seen.join() === 'telemetry.def', seen);
await plugins.decode(first, rec);
check('the plugin is handed what was lent', jobs.at(-1).op === 'decode' && text(jobs.at(-1).lent.files[0].bytes) === 'one');
const huge = { beside: async () => ({ name: 'big.def', size: (64 << 20) + 1 }) };
check('a file over 64 MB is refused by name', /big\.def is over 64 MB/.test(await fails(() => plugins.ready(asking, null, huge))));

// ---------- what makes a decode another one ----------
const key = async (name, body) => (await plugins.ready(asking, null, beside(name, body))).key;
check('the same file again is the same decode', (await key('v1.def', 'one')) === first.key);
check('another content is another', (await key('v1.def', 'two')) !== first.key);
const plain = await plugins.ready(await plugins.claim(new File(['x'], 'a.pln'), []), null, nowhere);
check('a plugin that asks for nothing adds nothing', plain.key === '' && plain.lent.files.length === 0);

// ---------- choices ----------
const picked = new Map([['/pick/mine.def', new File(['chosen'], 'mine.def')], ['/pick/offset.bin', new File(['7'], 'offset.bin')]]);
const choose = (k, choice) => plugins.choose(k, choice, (p) => picked.get(p));
await choose('asking', { settings: { gain: '3' }, files: { companion: '/pick/mine.def', table: '/pick/offset.bin' } });
const chosen = await plugins.ready(asking, null, nowhere);
check('files chosen in Settings are used where the folder has none', chosen.lent.files.map((f) => `${f.id}:${f.name}:${text(f.bytes)}`).join() === 'companion:mine.def:chosen,table:offset.bin:7', chosen.lent.files.map((f) => f.name));
check("a folder's own file comes before the chosen one", text((await plugins.ready(asking, null, beside('v1.def', 'one'))).lent.files[0].bytes) === 'one');
check('a setting counts, and makes another decode', chosen.lent.settings.gain === '3' && (await key('v1.def', 'one')) !== first.key);
check('the row shows the names chosen', (await row('asking'))[0].choice.files.companion === 'mine.def');
await choose('asking', { settings: { gain: '3' }, files: { companion: 'mine.def' } });
check('a file kept already stays when something else changes, and one left out is forgotten', (await plugins.ready(asking, null, nowhere)).lent.files.map((f) => f.name).join() === 'mine.def' && [...store.get('tlmbench-plugins').keys()].filter((n) => n.startsWith('file-')).length === 1);
picked.set('/pick/huge', { name: 'huge.bin', size: (64 << 20) + 1 });
check('a chosen file over 64 MB is refused', /huge\.bin is over 64 MB/.test(await fails(() => choose('asking', { files: { table: '/pick/huge' } }))));
for (const [k, v] of [['gain', 'loud'], ['gain', ' '], ['hold', 'yes'], ['unit', 'kV']]) {
  await choose('asking', { settings: { [k]: v }, files: { companion: 'mine.def' } });
  const e = await fails(() => plugins.ready(asking, null, nowhere));
  check(`${k} can't be "${v}"`, e.includes(`can't be "${v}" (Settings › Plugins)`), e);
}
await choose('asking', { settings: { gain: '3' }, files: {} });
const tlm = 'local-folder://runs/.tlmbench';
const shares = (v) => ({ ...beside('v1.def', 'one'), dir: tlm, settings: { asking: v, other: { hold: 'false' } } });
const theirsNow = await plugins.ready(asking, null, shares({ gain: '9', who: 'them', gone: '1' }));
check("a folder's shared value comes before yours; a personal one, and one the plugin hasn't, never count", JSON.stringify(theirsNow.lent.settings) === '{"gain":"9","hold":"true","unit":"V","who":"me"}', theirsNow.lent.settings);
check('the value alone makes the decode: the same one set by you is the same', (await choose('asking', { settings: { gain: '9' } }), await plugins.ready(asking, null, beside('v1.def', 'one'))).key === theirsNow.key);
check("a folder's value that doesn't fit says where it is", /its setting Unit can't be "kV" \(the folder's \.tlmbench\/plugin-settings\/\)/.test(await fails(() => plugins.ready(asking, null, shares({ unit: 'kV' })))));
await choose('asking', { settings: { gain: '3' }, mine: [tlm] });
check('set aside, yours count in that folder', (await plugins.ready(asking, null, shares({ gain: '9' }))).lent.settings.gain === '3' && (await row('asking'))[0].choice.mine[0] === tlm);
await choose('asking', { mine: [tlm] });
check('a folder set aside is kept with nothing else chosen', JSON.parse(local.get('tlmbench.pluginChoices')).asking.mine.length === 1);
await choose('asking', { settings: {}, files: {} });
check('nothing chosen leaves nothing kept', local.get('tlmbench.pluginChoices') === '{}' && [...store.get('tlmbench-plugins').keys()].every((n) => !n.startsWith('file-')), local.get('tlmbench.pluginChoices'));
const strict = await plugins.claim(new File(['x'], 'a.str'), []);
check('a needed file that is only ever chosen says so', /strict: it needs a file you choose: Calibration in Settings › Plugins/.test(await fails(() => plugins.ready(strict, null, beside('any', 'x')))));
local.set('tlmbench.pluginChoices', 'not json');
check('choices that no longer read count as none', (await plugins.ready(asking, null, beside('v1.def', 'one'))).key === first.key);

// ---------- a folder's plugin of the same name ----------
await choose('asking', { settings: { gain: '5' } });
const dir = 'local-folder://runs/.tlmbench/plugins';
await plugins.setShared('local-folder://runs', [{ file: 'asking.wasm', bytes: new TextEncoder().encode('asking').buffer }], []);
check("untrusted, a folder's plugin shows no fields", !('needs' in (await row('asking'))[1]));
const theirs = (await row('asking', [dir]))[1];
check('trusted, it has choices of its own, none of yours', theirs.choice_key === `asking@${dir}` && Object.keys(theirs.choice).length === 0, theirs);
await plugins.removePlugin('asking.wasm');
const other = await plugins.claim(rec, [dir]);
check('and it is not lent what you chose for yours', other.folder === dir && (await plugins.ready(other, null, beside('v1.def', 'one'))).lent.settings.gain === '1');
check('a descriptor naming a plugin that is not here says to add it', /names the payload plugin "gone": add it/.test(await fails(() => plugins.payloadReady('gone', null, [], nowhere))));
const byName = await plugins.payloadReady('asking', 't.def', [dir], beside('t.def', 'd'));
await plugins.payloadRun(byName, { kind: 'fields', records: 0, fields: [], bin: new ArrayBuffer(0) });
check('a payload plugin is handed what was lent too', jobs.at(-1).op === 'payload' && jobs.at(-1).lent.files[0].name === 't.def');

// ---------- which file a name stands for in a folder ----------
const matches = (pattern, name) => (pattern.includes('*') ? new RegExp(`^${pattern.split('*').map((s) => s.replace(/\W/g, '\\$&')).join('.*')}$`).test(name) : pattern === name);
const tree = new Map([
  ['run.ask', 'x'],
  ['v3.def', 'three'],
  ['._v3.def', "a mac's shadow file"],
  ['two', new Map([['b.ask', 'x'], ['a.def', '1'], ['b.def', '2']])],
  ['bare', new Map([['c.ask', 'x']])],
  ['.tlmbench', new Map([['decoders', new Map([['shared.def', 'team'], ['.hidden.def', 'no']])]])],
]);
globalThis.showDirectoryPicker = async () => folder('runs', tree);
await folders.listFolder(await folders.pickFolder());
const find = async (path, name) => folders.companionFor(`local://runs/${path}`, name, matches).then(async (f) => f && `${f.name}:${await f.text()}`);
check('a pattern finds the file beside the recording, hidden files aside', (await find('run.ask', '*.def')) === 'v3.def:three', await find('run.ask', '*.def'));
check("the recording isn't its own companion", (await find('run.ask', '*.ask')) === null);
check("with none beside it, the folder's .tlmbench/decoders/ is read", (await find('bare/c.ask', '*.def')) === 'shared.def:team', await find('bare/c.ask', '*.def'));
check('a name that is nowhere finds nothing', (await find('bare/c.ask', 'gone.def')) === null);
check('two that match are named, not guessed between', /2 files in its folder match .*a\.def, b\.def/.test(await fails(() => find('two/b.ask', '*.def'))), await fails(() => find('two/b.ask', '*.def')));
for (const bad of ['../v3.def', 'a\\b.def', 'C:x.def', '.env']) check(`"${bad}" is refused`, /must be a plain file name/.test(await fails(() => find('run.ask', bad))));
check('a file dropped on the page has no folder to look in', (await folders.companionFor('local://run.ask', '*.def', matches)) === null);
tree.delete('.tlmbench');
check('a folder with no .tlmbench/ finds nothing more', (await find('bare/c.ask', '*.def')) === null);

// ---------- a reload brings a tab back before its folder is listed ----------
const later = new Map([['sub', new Map([['x.ask', 'now'], ['x.def', 'beside'], ['.x.def', 'no']])]]);
let granted = 'prompt';
globalThis.showDirectoryPicker = async () => ({ ...folder('later', later), queryPermission: async () => granted });
await folders.pickFolder();
check("while the browser hasn't let the page read the folder, its file isn't there", (await folders.folderFile('local://later/sub/x.ask')) === null);
granted = 'granted';
const back = await folders.folderFile('local://later/sub/x.ask');
check('once it has, the file is found through the folder, as it is now', back && (await back.text()) === 'now');
const near = await folders.companionFor('local://later/sub/x.ask', '*.def', matches);
check('with the files beside it', near?.name === 'x.def' && (await near.text()) === 'beside');
check('a file that is gone, a folder never opened and a dropped file are not found', (await folders.folderFile('local://later/sub/gone.ask')) === null && (await folders.folderFile('local://never/x.ask')) === null && (await folders.folderFile('local://x.ask')) === null);
check("a file's folder is its path's first part", folders.folderOf('local://later/sub/x.ask') === 'local-folder://later' && folders.folderOf('local://x.ask') === null && folders.folderOf('/data/x.ask') === null);
const listing = folders.listFolder('local-folder://later');
check('a file opened while its folder is listed again still finds what is beside it', (await folders.companionFor('local://later/sub/x.ask', '*.def', matches))?.name === 'x.def');
await listing;

console.log(`${failed ? 'FAIL' : 'PASS'} companion: ${passed} ok, ${failed} failed`);
process.exit(failed ? 1 : 0);
