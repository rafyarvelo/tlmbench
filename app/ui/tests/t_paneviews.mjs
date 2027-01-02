// How the settings keep a pane's view (src/paneviews.ts): 1.1.0 shares the settings folder, takes the panes in it as they are and
// can't draw one whose view it doesn't know, so there a Spectrogram is a chart with a mark beside it; and a view that this
// version doesn't know is a chart here.
import { PANE_MODES, settingsFrom, settingsText } from '../src/paneviews.ts';

let ok = 0;
let bad = 0;
const check = (name, cond, got) => {
  if (cond) ok++;
  else bad++;
  console.log(`  ${cond ? 'ok  ' : 'FAIL'} ${name}${cond ? '' : ` — got ${JSON.stringify(got)?.slice(0, 500)}`}`);
};
const same = (a, b) => JSON.stringify(a) === JSON.stringify(b);

const all = {
  lineWidth: '2',
  layouts: { '/a.tlm': [{ channels: [0], mode: 'spectrogram', spec: { window: 256 } }, { channels: [1], mode: 'table' }, { channels: [2] }] },
  workspaces: [{ schema: 1, name: 'W', view: [0, 1], panes: [{ channels: ['a'], h: 90, view: 'spectrogram', name: 'N' }, { channels: [], view: 'values' }] }],
  other: { mode: 'spectrogram', view: null, channels: 3 },
};
const text = settingsText(all);
const kept = JSON.parse(text);
// the views 1.1.0 has
const old = ['chart', 'table', 'both', 'values', 'spectrum', 'checks', 'gauges', 'xy', 'cv', 'stats'];
const panes = [...kept.layouts['/a.tlm'], ...kept.workspaces[0].panes];
check('no pane in the settings has a view that 1.1.0 lacks', panes.every((p) => old.includes(p.mode ?? p.view ?? 'chart')), panes);
check('a spectrogram is marked, the rest of it kept', same(panes[0], { channels: [0], spectrogram: 'mode', spec: { window: 256 } }) && panes[3].spectrogram === 'view', panes);
check('what is no pane is left alone', same(kept.other, all.other) && same(kept.workspaces[0].view, [0, 1]), kept.other);
check('read again they are what they were, in the same order', same(settingsFrom(text), all), settingsFrom(text));
check('every view comes back', PANE_MODES.every((mode) => same(settingsFrom(settingsText({ l: [{ channels: [], mode }] })).l, [{ channels: [], mode }])));
const back = (p) => settingsFrom(JSON.stringify({ l: [p] })).l[0];
check('a view that 1.1.0 gave it since is the one', same(back({ channels: [0], spectrogram: 'mode', mode: 'table' }), { channels: [0], mode: 'table' }), back({ channels: [0], spectrogram: 'mode', mode: 'table' }));
check('a later version’s view is a chart', same(back({ channels: [0], mode: 'hologram', h: 3 }), { channels: [0], h: 3 }) && same(back({ channels: ['a'], view: 7 }), { channels: ['a'] }), back({ channels: [0], mode: 'hologram', h: 3 }));
check('a mark that says nothing is no view', back({ channels: [0], spectrogram: 'x' }).mode === undefined);

console.log(`${bad ? 'FAIL' : 'PASS'} paneviews: ${ok} ok, ${bad} failed`);
process.exit(bad ? 1 : 0);
