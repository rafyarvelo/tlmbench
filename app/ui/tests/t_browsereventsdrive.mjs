// Events in a browser tab, without a browser: the page itself over the real WASM core (browserhost.mjs). Yours are kept in this
// browser by what the file holds (a renamed copy, a reload, an import profile's other choices), the folder's
// `.tlmbench/events/` are read beside them and never written, a marked column or field makes its own, and Event matching
// lines two files up by yours. The interface's side is in t_browserevents.js.
// Needs the core as WASM (just viewer); without it the test says so and passes.
import { boot, checker, Dir, needsCore } from './browserhost.mjs';

needsCore('browsereventsdrive');
const { check, failure, done } = checker('browsereventsdrive');

const csv = (n) => `t,v,mode\n${Array.from({ length: n }, (_, i) => `${i / 10},${i * 2},${i < 20 ? 1 : i < 50 ? 3 : 2}`).join('\n')}\n`;
const shared = 'schema = 1\nrecording = "day 1/a.csv"\nidentity = "someone-elses"\n\n[[event]]\nid = "s1"\nname = "Takeoff"\nnote = "Gusts from the west.\\nSee run 12."\nstart = 1500000001\nchannels = ["v"]\nby = "Ana"\n\n[[event]]\nid = "s2"\nname = "Turn"\nstart = 500000000\nduration = 1000000000\ncategory = "mode"\n';
const folder = new Dir('runs', { 'day 1': { 'a.csv': csv(100) }, 'b.csv': csv(80), '.tlmbench': { events: { 'a.toml': shared, 'old.toml': shared.replace('schema = 1', 'schema = 9').replace('day 1/a.csv', 'b.csv') } } });
const p = await boot({ folder });
const { path } = await p.openFolder();
const [A, B] = ['local://runs/day 1/a.csv', 'local://runs/b.csv'];
const [a, b] = [await p.open(A), await p.open(B)];
const list = (file, q = p) => q.invoke('events_list', { file });
const save = (file, event, q = p) => q.invoke('event_save', { file, event });
const ev = (id, start, more = {}) => ({ id, name: `E ${id}`, start, duration: '0', category: '', source: 'user', channels: [], ...more });
const ids = (l) => l.map((e) => e.id).join();

// ---------- the folder's ----------
const theirs = await list(a.id);
check("the folder's events for the file, in start order and read-only", ids(theirs) === 's2,s1' && theirs.every((e) => e.source === 'shared') && theirs[1].start === '1500000001' && theirs[1].by === 'Ana', theirs);
check('none for a file they do not name, nor from a file of a newer format', (await list(b.id)).length === 0);

// ---------- yours ----------
check('an event you add joins them where it starts', ids(await save(a.id, ev('m1', '1000000000'))) === 's2,m1,s1');
await save(a.id, ev('m0', '1', { duration: '9007199254740993' }));
check('times keep every nanosecond', (await list(a.id))[0].duration === '9007199254740993', await list(a.id));
const again = await save(a.id, ev('m1', '3000000000', { name: 'Moved' }));
check('saved again, it is changed and moves', ids(again) === 'm0,s2,s1,m1' && again[3].name === 'Moved', again);
check("one of the folder's you change is yours from then on", (await save(a.id, ev('s1', '7', { name: 'Mine' }))).filter((e) => e.id === 's1').map((e) => e.source).join() === 'user');
check('...and deleted, the folder’s is back', (await p.invoke('event_delete', { file: a.id, id: 's1' })).find((e) => e.id === 's1')?.name === 'Takeoff');
check('an event that lasts a negative time is refused, and nothing changes', /can't last a negative time/.test(await failure(() => save(a.id, ev('x', '5', { duration: '-1' })))) && (await list(a.id)).length === 4);
const noted = (await save(a.id, ev('m2', '4000000000', { note: '  Pump on.\r\nCheck the seal.\n' }))).find((e) => e.id === 'm2');
check('a note is kept with its line breaks, without the blank ends', noted.note === 'Pump on.\nCheck the seal.', noted);
check("the folder's notes are read too, and an event without one has none", (await list(a.id)).find((e) => e.id === 's1').note === 'Gusts from the west.\nSee run 12.' && !('note' in (await list(a.id)).find((e) => e.id === 'm1')));
check('a note past 10,000 characters is refused', /10,?000 characters/.test(await failure(() => save(a.id, ev('m3', '5', { note: 'x'.repeat(10_001) })))) && !(await list(a.id)).some((e) => e.id === 'm3'), await failure(() => save(a.id, ev('m3', '5', { note: 'x'.repeat(10_001) }))));
const asFile = (await p.invoke('events_text', { file: a.id })).text;
check('a note is in the file you save', /Pump on\.\\nCheck the seal\.|Pump on\.\nCheck the seal\./.test(asFile), asFile);
await p.invoke('event_delete', { file: a.id, id: 'm2' });
check('another file has its own', (await list(b.id)).length === 0);
await p.invoke('event_delete', { file: a.id, id: 'm0' });
check('nothing was written to the folder', folder.all.get('.tlmbench').all.get('events').all.size === 2 && folder.all.size === 3);

// ---------- yours as a file ----------
const out = await p.invoke('events_text', { file: a.id });
check("saved as a file, it is the folder's kind: named for the recording, by its path in the folder", out.file === 'day-1-a-csv.toml' && /^recording = "day 1\/a\.csv"$/m.test(out.text) && /^schema = 1$/m.test(out.text), out);
check('with yours and none of the folder’s', /^id = "m1"$/m.test(out.text) && /^name = "Moved"$/m.test(out.text) && !/Takeoff|Turn/.test(out.text), out.text);
const passed = new Dir('runs', { 'day 1': { 'a.csv': csv(100) }, '.tlmbench': { events: { [out.file]: out.text } } });

// ---------- the same file under another name, and after a reload ----------
const [copy] = p.add({ 'copy.csv': csv(100) });
check('a copy under another name has your events, and none of the folder’s', ids(await list((await p.open(copy)).id)) === 'm1');
check('of a file outside the folder, by its name', /^recording = "copy\.csv"$/m.test((await p.invoke('events_text', { file: (await p.open(copy)).id })).text));
await p.idle();
const q = await boot({ store: p.store, opfs: p.opfs });
const back = await q.open(A);
check('a reload brings them back with the file, and no picker', globalThis.__tlmCache === 'restored' && ids(await list(back.id, q)) === 'm1', await list(back.id, q));

// ---------- events the file makes ----------
const header = ['t', 'v', 'mode'];
const profile = { time: { type: 'auto' }, rate: { type: 'as_recorded' }, columns: [{ source: 'mode', name: 'State' }], event_columns: ['mode'], prefix: { type: 'custom', text: 'run' } };
const plain = p.store.get('tlmbench.events');
await p.invoke('profile_save', { header, profile: { time: { type: 'auto' }, rate: { type: 'as_recorded' }, columns: [], event_columns: ['mode'] } });
const m = await p.open(A);
check('a column its import profile marks makes events: the reply names the channel', m.event_channels.join() === 'mode' && m.profile?.event_columns?.join() === 'mode', [m.event_channels, m.profile]);
const made = await p.invoke('file_events', { file: m.id, channels: m.event_channels });
check('one at each change, named for the new value', made.map((e) => `${e.name}@${Number(e.start) / 1e9}`).join() === '3@2,2@5' && made.every((e) => e.source === 'file' && e.category === 'mode'), made);
check('choices that do not change how it is read leave your events with it', ids(await list(m.id)).includes('m1'));
await p.invoke('profile_save', { header, profile });
const n = await p.open(A);
check('a renamed column is marked by its new name', n.event_channels.join() === 'State', n.event_channels);
check('read another way, the file is another recording, as in the app', !ids(await list(n.id)).includes('m1') && p.store.get('tlmbench.events') === plain);
await p.idle();
const r = await boot({ store: p.store, opfs: p.opfs });
const rn = await r.open(A);
check('after a reload its profile is still known: marked columns, channel prefix', globalThis.__tlmCache === 'restored' && rn.event_channels.join() === 'State' && rn.profile.prefix.text === 'run', [globalThis.__tlmCache, rn.event_channels, rn.profile]);
const DESC = { schema: 1, name: 'Log', files: ['*.log'], endian: 'little', header_size: 0, record_size: 4, events: ['rpm', 'gone'], time: { source: 'rate', rate_hz: 10, t0_ns: 0 }, fields: [{ name: 'rpm', type: 'u32', offset: 0 }] };
r.store.set('tlmbench.descriptors', JSON.stringify([{ id: 'log', descriptor: DESC }]));
const [log] = r.add({ 'run.log': new Uint8Array(new Uint32Array([0, 0, 7, 7]).buffer) });
const l = await r.open(log);
check("a descriptor's marked fields do too", l.event_channels.join() === 'rpm' && (await r.invoke('file_events', { file: l.id, channels: l.event_channels })).map((e) => e.name).join() === '7', l.event_channels);

// ---------- Event matching ----------
const g = await p.invoke('group_set', { group: null, members: [a.id, b.id].map((file) => ({ file, knots: [] })) });
const match = (name = null) => p.invoke('align_estimate', { group: g.id, slot: 1, method: { method: 'events', name } });
check('with no events of your own in both, it says so', /No event with the same name in both files/.test(await failure(() => match())));
for (const [f, at] of [[a.id, 2], [b.id, 0.5]]) for (const k of [0, 1, 2]) await save(f, ev(`go${k}`, String((at + k * 2) * 1e9), { name: 'Go' }));
const found = await match();
check('three events of one name in each line the files up', found.note === 'Paired 3 “Go” events' && BigInt(found.knots[0][1]) - BigInt(found.knots[0][0]) === 1500000000n, found);
check("the folder's events are not matched on (they are nobody's here)", /No “Turn” events in both files/.test(await failure(() => match('Turn'))));

// ---------- storage that can't be read ----------
const kept = p.store.get('tlmbench.events');
for (const k of ['tlmbench.events', 'tlmbench.timemaps', 'tlmbench.localHeaders']) p.store.set(k, '{broken');
check("what can't be read back is nothing, not a failure", ids(await list(a.id)) === 's2,s1' && (await p.invoke('timemap_find', { folder: path, primary: a.id, file: b.id })) === null);
check('...and the next event is kept again', ids(await save(b.id, ev('n', '1'))) === 'n' && JSON.parse(p.store.get('tlmbench.events')) != null);
check('a file still opens', (await p.open(B)).profile?.prefix?.text === 'run' && JSON.parse(p.store.get('tlmbench.localHeaders')) != null);
p.store.set('tlmbench.events', kept);

// ---------- beside a folder's reports, which have a storage of their own ----------
const report = { folder: path, at: 5, files: [A], rows: {} };
const map = { folder: path, primary: a.id, file: b.id, method: 'manual', seconds: 2, knots: [['0', '2000000000']], locked: false, pairs: [] };
await p.invoke('timemap_save', { map });
const [mine, maps] = ['tlmbench.events', 'tlmbench.timemaps'].map((k) => p.store.get(k));
check('a report is kept with your events and alignments as they were', (await p.invoke('report_keep', { set: 'Mine', report })) === true && p.store.get('tlmbench.events') === mine && p.store.get('tlmbench.timemaps') === maps);
await p.invoke('reset_app', { kinds: ['reports'] });
check('Reset of the reports leaves both', (await p.invoke('report_read', { set: 'Mine' })) === null && p.store.get('tlmbench.events') === mine && p.store.get('tlmbench.timemaps') === maps);
await p.invoke('report_keep', { set: 'Mine', report });

// ---------- reset, and a full storage ----------
const { setItem } = localStorage;
localStorage.setItem = () => {
  throw new Error('QuotaExceededError');
};
check('a browser with no room left says the event is not kept', /isn't kept/.test(await failure(() => save(a.id, ev('z', '1')))));
check('...while a report still is', (await p.invoke('report_keep', { set: 'Mine', report: { ...report, at: 6 } })) === true);
localStorage.setItem = setItem;
await p.invoke('reset_app', { kinds: ['events'] });
check('Reset app forgets yours, not the folder’s', ids(await list(a.id)) === 's2,s1' && !p.store.has('tlmbench.events'));
check('...nor your alignments, nor the report', p.store.get('tlmbench.timemaps') === maps && (await p.invoke('report_read', { set: 'Mine' }))?.at === 6);
await p.invoke('reset_app', { kinds: ['alignments', 'reports'] });
check('all of it goes when all is asked', !p.store.has('tlmbench.timemaps') && (await p.invoke('report_read', { set: 'Mine' })) === null);

// ---------- the file in a colleague's folder ----------
const other = await boot({ folder: passed });
await other.openFolder();
const got = await list((await other.open(A)).id, other);
check('put in a folder’s .tlmbench/events/, it gives a colleague your events, read-only', ids(got) === 'm1' && got[0].source === 'shared' && got[0].start === '3000000000' && got[0].name === 'Moved', got);
done();
