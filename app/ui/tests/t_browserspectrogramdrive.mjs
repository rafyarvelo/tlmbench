// A spectrogram in a browser tab, without a browser: the page's own command over the real WASM core (browserhost.mjs), as a
// Spectrogram pane asks for it and reads it (src/spectrogram.ts): of one file, of a derived channel, of a tab of two files,
// without the rows a table's filter leaves out of the charts, and of a view too short for one. The interface's side is in
// t_spectrogram.js, the picture's in t_spectrumpicture.mjs, the mathematics' in crates/expr/tests/spectrogram.rs.
// Needs the core as WASM (just viewer); without it the test says so and passes.
import { boot, checker, Dir, needsCore } from './browserhost.mjs';

needsCore('browserspectrogramdrive');
const { check, failure, done } = checker('browserspectrogramdrive');
const { ampAt, decodeSpectrogram, shows } = await import('../src/spectrogram.ts');

const S = 1e9;
// 100 samples a second for 60 s: 5 Hz for the first half, 20 Hz for the second
const csv = (k) => `t,v\n${Array.from({ length: 6000 }, (_, i) => `${i / 100},${(k * Math.sin(2 * Math.PI * (i < 3000 ? 5 : 20) * (i / 100))).toFixed(6)}`).join('\n')}\n`;
const folder = new Dir('runs', { 'a.csv': csv(2), 'b.csv': csv(3) });
const p = await boot({ folder });
await p.openFolder();
const a = await p.open('local://runs/a.csv');
const v = a.info.channels.findIndex((c) => c.name === 'v');
const ask = { cols: 60, rows: 100, window: null, hz: null };
const get = async (args) => decodeSpectrogram(await p.invoke('spectrogram', { tab: 'x', channel: v, t0: '0', t1: String(60 * S), ask, ...args }));
/** The strongest within a window's step of a frequency, at a time. */
const tone = (s, sec, hz) => Math.max(0, ...[-1, 0, 1].map((k) => ampAt(s, BigInt(sec * S), hz + (k * s.rate) / s.window) ?? 0));

const s = await get({ file: a.id });
check('a file: a column a second, up to half its rate', s.cols === 60 && s.rows <= 100 && Math.abs(s.rate - 100) < 0.01 && s.lo <= 0 && Math.abs(s.hi - 50) <= (s.hi - s.lo) / s.rows && s.read === 1, [s.cols, s.rows, s.rate, s.window, s.lo, s.hi, s.read]);
check('the tone changes where the data does, at its amplitude', tone(s, 10.5, 5) > 1.5 && tone(s, 10.5, 20) < 0.1 && tone(s, 50.5, 20) > 1.5 && tone(s, 50.5, 5) < 0.1, [tone(s, 10.5, 5), tone(s, 50.5, 20)]);
check('the strongest cell is one of them', Math.abs(s.peak.amp - 2) < 0.4 && [5, 20].some((hz) => Math.abs(s.peak.hz - hz) < 1.5), s.peak && [s.peak.hz, s.peak.amp]);
const z = await get({ file: a.id, ask: { ...ask, window: 256, hz: [10, 30] } });
check('a picked window and part of the frequencies', z.window === 256 && Math.abs(z.lo - 10) < 0.5 && Math.abs(z.hi - 30) < 0.5, [z.window, z.lo, z.hi]);
check('a view too short says so with no columns', (await get({ file: a.id, t1: String(0.05 * S) })).cols === 0);
check('a view with no samples has nothing to show', !shows(await get({ file: a.id, t0: String(100 * S), t1: String(200 * S) })));
// another file of the same tab, 10 s later on its timeline, is read through its time map
const b = await p.open('local://runs/b.csv');
const g = await p.invoke('group_set', { group: null, progress: null, members: [{ file: a.id, knots: [] }, { file: b.id, knots: [['0', String(10 * S)]] }] });
const n = a.info.channels.length;
const two = await get({ file: g.id, channel: n + v, t1: String(70 * S) });
check('a second file is drawn where it is on the tab’s timeline', ampAt(two, BigInt(5 * S), 5) === null && tone(two, 20.5, 5) > 2.2 && tone(two, 60.5, 20) > 2.2, [ampAt(two, BigInt(5 * S), 5), tone(two, 20.5, 5), tone(two, 60.5, 20)]);
check('a channel that is not there is refused, or has no picture', await get({ file: a.id, channel: 99 }).then((x) => x.cols === 0, () => true));
check('a file that is not open is refused', !!(await failure(() => get({ file: 9999 }))));
done();
