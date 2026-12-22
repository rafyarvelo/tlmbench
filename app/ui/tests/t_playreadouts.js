// While Play runs, the playhead wins (owner's 1.0.0 pass, test plan 7.5): with the pointer resting on a chart, gauges and
// tiles read at the playhead and keep moving, and the Stats pane's "in view" follows the view as it moves; paused, the
// pointer reads again.
import { run } from './lib.js';

const A = '/data/work/flight.tlm';

run(
  'playreadouts',
  async ({ p, check, until, wait }) => {
    const ro = () => p.evaluate(() => window.__tlmPlay.readouts());
    await p.evaluate(() => window.__tlmApp.setPanes([{ channels: [0] }, { channels: [0], mode: 'gauges' }, { channels: [0], mode: 'stats' }]));
    await until(() => !!window.__tlmPlay.readouts().statsView, null, 5000);
    await p.click('#b-play');
    await until(() => !!document.querySelector('#playStrip [data-pplay]'));

    // the pointer resting on the chart
    const box = await p.locator('#stack section.pane').first().boundingBox();
    await p.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
    await p.mouse.move(box.x + box.width / 2 + 2, box.y + box.height / 2);
    check('paused, the pointer is what gauges read', await until(() => { const r = window.__tlmPlay.readouts(); return r.hover != null && r.readAt === r.hover; }, null, 3000), await ro());

    await p.evaluate(() => window.__tlmPlay.speed(4));
    await p.click('#playStrip [data-pplay]');
    await wait(400);
    const r1 = await ro();
    await wait(900);
    const r2 = await ro();
    check('playing, gauges read at the playhead though the pointer rests on a chart', r2.readAt !== r1.readAt && r2.readAt !== r2.hover, [r1, r2]);
    check("the Stats pane's numbers over the view follow while playing", r2.statsView !== r1.statsView, [r1.statsView, r2.statsView]);
    await wait(700);
    const r3 = await ro();
    check('...and keeps following', r3.statsView !== r2.statsView && r3.readAt !== r2.readAt, [r2.readAt, r3.readAt]);

    await p.click('#playStrip [data-pplay]');
    await p.mouse.move(box.x + box.width / 2 + 6, box.y + box.height / 2);
    check('paused again, the pointer reads', await until(() => { const r = window.__tlmPlay.readouts(); return r.hover != null && r.readAt === r.hover; }, null, 3000), await ro());
  },
  { files: { [A]: { samples: 600000, rate: 100 } }, launch: A },
);
