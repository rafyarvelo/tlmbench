// Live recordings on the start page (D-live-05, design Live: recordings "are your data, not cache: the start page lists
// them and you delete them"): the sessions in the recordings folder, newest first, with their files and size; one still
// recording can't be deleted; Delete asks first and deletes only on yes; a session opens its sources together.
import { run } from './lib.js';

const S = (name, started, files, bytes, recording = false) => ({ path: `/rec/${name}`, name, started, files: files.map((f) => `/rec/${name}/${f}`), bytes, recording });
run('liverecs', async ({ p, check, until, fake }) => {
  const rows = () => p.$$eval('#startPage [data-recording]', (e) => e.map((x) => ({ name: x.dataset.recording, text: x.textContent.replace(/\s+/g, ' ').trim(), del: !!x.querySelector('[data-recdel]') })));
  check('the start page lists the recorded sessions, newest first', await until(() => document.querySelectorAll('#startPage [data-recording]').length === 3), await rows());
  const r = await rows();
  check('...in the order the core gives (newest first)', r.map((x) => x.name).join() === 'session-c,session-b,session-a', r);
  check('...each with its files by name and size', /source-1\.tlm, source-2\.tlm · 2\.5 MB/.test(r[1].text) && /source-1\.tlm · 1\.2 GB/.test(r[2].text), r);
  // a packet stream recorded raw (owner, Dec 1): its file's real name
  check('...a raw recording under its own name', /source-1\.pkt · 3 kB/.test(r[0].text), r);
  check('the one still recording says so and has no Delete', /recording/.test(r[0].text) && !r[0].del && r[1].del, r);
  check('the list comes from the folder set in Settings', (await fake(() => window.__tlmFake.recordingsAsked.at(-1))) === '/Volumes/Bench/rec');

  // Delete asks first: no keeps it
  await fake(() => (window.__tlmFake.answer = false));
  await p.click('#startPage [data-recording="session-a"] [data-recdel]');
  check('Delete asks first, naming what goes', await until(() => /deleted from disk/.test(window.__tlmFake.asked ?? '') && /1 file, 1\.2 GB/.test(window.__tlmFake.asked)), await fake(() => window.__tlmFake.asked));
  check('...and Keep it deletes nothing', !(await fake(() => window.__tlmFake.recordingDeletes?.length)) && (await rows()).length === 3);
  await fake(() => (window.__tlmFake.answer = true));
  await p.click('#startPage [data-recording="session-a"] [data-recdel]');
  check('...yes deletes it in the recordings folder, and the list follows', await until(() => document.querySelectorAll('#startPage [data-recording]').length === 2) && JSON.stringify(await fake(() => window.__tlmFake.recordingDeletes.at(-1))) === JSON.stringify({ path: '/rec/session-a', dir: '/Volumes/Bench/rec' }), await fake(() => window.__tlmFake.recordingDeletes));

  // a session of two sources opens them together in one tab
  await p.click('#startPage [data-recording="session-b"] .connopen');
  check('a session opens its sources together', await until(() => document.querySelectorAll('#wsTabs .wstab').length === 1 && document.querySelectorAll('#explorer .row.slot').length === 2, null, 6000), await p.evaluate(() => document.querySelectorAll('#explorer .row.slot').length));
}, {
  files: { '/rec/session-b/source-1.tlm': {}, '/rec/session-b/source-2.tlm': {}, '/rec/session-a/source-1.tlm': {} },
  launch: null,
  settings: { showStart: true, recordTo: '/Volumes/Bench/rec' },
  setupArg: [S('session-c', '2026-11-30T10:00:00Z', ['source-1.pkt'], 3000, true), S('session-b', '2026-11-29T09:00:00Z', ['source-1.tlm', 'source-2.tlm'], 2_500_000), S('session-a', '2026-11-01T08:00:00Z', ['source-1.tlm'], 1_200_000_000)],
  setup: (fake, recs) => (fake.recordings = recs),
});
