// Saved layouts in browser-only mode, without a browser: the page itself over a folder's handle (browserhost.mjs). The views a
// folder shares are read from its `.tlmbench/views/` and never written, and their files are found under the names a browser tab
// gives a folder's files. The interface's side is in t_browserlayouts.js.
// Needs the core as WASM (just viewer); without it the test says so and passes.
import { boot, checker, Dir, needsCore } from './browserhost.mjs';

needsCore('browserlayoutsdrive');
const { check, done } = checker('browserlayoutsdrive');
const { fileIn, relIn, sep } = await import('../src/folderpath.ts');

// ---------- a file of the folder, and its name in a shared view ----------
for (const [folder, rel, path] of [
  ['local-folder://runs', 'day 1/a.csv', 'local://runs/day 1/a.csv'],
  ['/data/runs', 'day 1/a.csv', '/data/runs/day 1/a.csv'],
  ['/data/runs/', 'a.csv', '/data/runs/a.csv'],
  ['C:\\runs', 'day 1/a.csv', 'C:\\runs\\day 1\\a.csv'],
  ['C:\\', 'a.csv', 'C:\\a.csv'],
]) {
  check(`${path}: found from ${folder}, and named back`, fileIn(folder, rel) === path && relIn(folder, path) === rel, [fileIn(folder, rel), relIn(folder, path)]);
}
check('a file of another folder, a folder of the same start, and no folder: not in it', [['local-folder://runs', 'local://runs2/a.csv'], ['local-folder://runs', 'local://a.csv'], ['/data/runs', '/data/other/a.csv'], ['', '/a.csv']].every(([f, p]) => relIn(f, p) === null));
check('the separator follows the folder', sep('C:\\runs') === '\\' && sep('local-folder://runs') === '/' && sep('') === '/');

// ---------- the folder's shared views ----------
const view = { schema: 1, name: 'Speed', by: 'Ana', files: [{ path: 'day 1/a.csv', slot: 1 }], view: [1, 5], panes: [{ channels: ['speed'] }] };
const csv = `t,speed\n${Array.from({ length: 50 }, (_, i) => `${i / 10},${i}`).join('\n')}\n`;
const folder = new Dir('runs', { 'day 1': { 'a.csv': csv }, '.tlmbench': { views: { 'z.tlmview.json': '{ not json', 'speed.tlmview.json': JSON.stringify(view), 'notes.txt': 'x', old: { 'in.tlmview.json': '{}' } } } });
const p = await boot({ folder });
const { path } = await p.openFolder();
const seen = await p.invoke('shared_views', { folder: path });
check('every view in the folder by file name, other files left out', seen.map((v) => v.file).join() === 'speed.tlmview.json,z.tlmview.json', seen);
check('each with what it holds', JSON.stringify(seen[0].view) === JSON.stringify(view) && seen[0].error === null, seen[0]);
check('one that does not parse says why', seen[1].view === null && /JSON/.test(seen[1].error), seen[1]);
const o = await p.open(fileIn(path, view.files[0].path));
check('its file opens from the folder', o.info.channels.map((c) => c.name).join() === 't,speed', o.info);
folder.all.get('.tlmbench').all.get('views').all.set('new.tlmview.json', new Dir('', { x: '{}' }).all.get('x'));
folder.all.get('.tlmbench').all.get('views').all.get('new.tlmview.json').name = 'new.tlmview.json';
check('one shared since shows when they are read again', (await p.invoke('shared_views', { folder: path })).length === 3);
check('no folder, and a folder with none: no views', (await p.invoke('shared_views', { folder: '' })).length === 0 && (await p.invoke('shared_views', { folder: 'local-folder://elsewhere' })).length === 0);
const [dropped] = p.add({ 'Climb.tlmview.json': JSON.stringify(view) });
check('a layout file dropped on the page is read by its path', (await (await p.invoke('dropped_file', { path: dropped })).text()) === JSON.stringify(view));
check('a tab offers no Share', (await p.invoke('config_use', { folder: path })).writable === false);
done();
