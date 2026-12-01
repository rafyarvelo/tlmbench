// A live packet stream (ledger D-ingest-11, owner Nov 16): one connection, a source per packet type, each in a live tab
// of its own named for its type. It is recorded raw (owner, Dec 1): one `source-N.<ext>`, the extension chosen in the
// Connect dialog (a field shown only for a packet description, defaulted from its file pattern); a fixed-width
// descriptor records .tlm and shows no such field. The fake core stands in for tlmbench-live (its own tests:
// packets::tests, raw::tests).
import { run } from './lib.js';

const TCP = 'tcp://127.0.0.1:9100';
const FIXED = 'tcp://127.0.0.1:9101';

run('livepackets', async ({ p, check, text, fake, until }) => {
  await fake((e) => (window.__tlmFake.sources[e] = { channels: ['count', 'half'], rate: 100, already: 5, types: ['imu', 'status'], rawExt: 'bcn' }), TCP);
  await fake((e) => (window.__tlmFake.sources[e] = { channels: ['rpm', 'temp'], rate: 100, already: 5 }), FIXED);
  await p.click('[data-rail="live"]');
  await p.click('#liveDlg [data-kind="tcp"]');
  await p.fill('#lvHost', '127.0.0.1');
  await p.fill('#lvPortNo', '9101');
  await p.fill('#lvDesc', '/data/frames.toml');
  await until(() => /bytes a frame/.test(document.getElementById('lvPreview')?.textContent ?? ''));
  check('a fixed-width stream records .tlm: no extension field', !(await p.$('#lvExt')));
  await p.fill('#lvPortNo', '9100');
  await p.fill('#lvDesc', '/data/rover.toml');
  check('a packet description shows the file extension field', await until(() => !!document.getElementById('lvExt')), await text('#lvPreview'));
  check("...defaulted from the descriptor's own file pattern", (await p.getAttribute('#lvExt', 'placeholder')) === 'bcn' && (await text('#lvExtNote')).includes('source-N.bcn'), await text('#lvExtNote'));
  await p.fill('#lvExt', '.pkt');
  check('...and the note follows what is typed', await until(() => document.getElementById('lvExtNote')?.textContent.includes('source-N.pkt')), await text('#lvExtNote'));
  await p.click('#lvConnect');
  const tabs = () => p.$$eval('#wsTabs [role="tab"]', (t) => t.map((x) => x.textContent.replace(/\s+/g, ' ').trim()));
  await until(() => document.querySelectorAll('[data-live-tab]').length === 2);
  const names = await tabs();
  check('a tab per packet type, each named for its type', names.some((t) => t.includes('127.0.0.1:9100 · imu')) && names.some((t) => t.includes('127.0.0.1:9100 · status')), names);
  const connects = await fake(() => window.__tlmFake.liveConnects);
  check('from one connection', connects.length === 1, connects);
  check('...asked to record with the extension typed', connects[0].ext === '.pkt', connects);
  check('both are live tabs, the first in front', (await p.$$('[data-live-tab]')).length === 2 && /imu/.test(await text('#wsTabs [aria-selected=true]')), await tabs());
  await p.click('#lvSrcBtn');
  check('Sources names the raw recording', await until(() => document.getElementById('lvFile')?.textContent === 'source-1.pkt'), await text('#lvSources'));
  await p.keyboard.press('Escape');
  await p.click('#wsTabs [role="tab"]:has-text("status")');
  check("the other type's tab follows its own source", await until(() => window.__tlmApp.drawn().every((d) => d && d.length)));
});
