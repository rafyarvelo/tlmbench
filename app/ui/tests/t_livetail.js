// Following live sends only what changed (D-live-09): while a live tab follows at a fixed zoom, each pane asks with
// `since` (its newest real point), the core sends only the points from that point's bucket on, and the pane appends
// them to what it holds; what it holds is what a whole view of the same data would be. A zoom asks for the whole view.
import { run } from './lib.js';

const TCP = 'tcp://127.0.0.1:9000';
run('livetail', async ({ p, check, until, fake, wait }) => {
  await fake((e) => (window.__tlmFake.sources[e] = { channels: ['rpm', 'temp', 'volts'], rate: 1000, already: 40 }), TCP);
  await p.click('[data-rail="live"]');
  await p.click('#liveDlg [data-kind="tcp"]');
  await p.fill('#lvHost', '127.0.0.1');
  await p.fill('#lvPortNo', '9000');
  await p.fill('#lvDesc', '/data/frames.toml');
  await p.click('#lvConnect');
  check('(a live tab, following)', await until(() => document.querySelector('#wsTabs [aria-selected=true]')?.dataset.tip === 'tcp://127.0.0.1:9000'));
  await p.mouse.move(2, 890);

  // following: the panes ask with since and get only the newest buckets
  check('following, a pane asks only for what changed since its newest point', await until(() => window.__tlmFake.views.filter((v) => v.since != null).length >= 10, null, 8000), await fake(() => window.__tlmFake.views.slice(-3)));
  const views = await fake(() => window.__tlmFake.views.filter((v) => v.id === 0));
  const whole = views.filter((v) => v.since == null).at(-1);
  const tails = views.filter((v) => v.since != null);
  const med = tails.map((v) => v.points).sort((a, b) => a - b)[tails.length >> 1];
  check('...which is a few points, not the whole view', whole && med * 10 < whole.points, { whole: whole?.points, tail: med });
  // the views above are every pane's: on a slow runner the first pane had joined only four by then (52057780817)
  await until(() => window.__tlmApp.liveTail().filter((x) => x.pane === 0).length >= 5, null, 8000);
  const joins = await p.evaluate(() => window.__tlmApp.liveTail().filter((x) => x.pane === 0));
  check('...and each one joins what the pane holds', joins.length >= 5 && joins.every((x) => x.joined), joins.slice(-5));

  // D-live-10: the view asked for while following ends past the end the last poll saw (moved on by the time since), so
  // the core answers with every sample it holds and the poll's period isn't part of the time to the screen; and it is
  // asked on each frame, about once a frame, not on a timer of its own. Judged against the page's frames over the same
  // time (the suite's load stretches them). Some, not all: the fake notes the newest poll's end as it replies, before
  // the page has read it, so a view asked in between ends before it; with the end held at the last poll's, none did
  const k0 = await fake(() => window.__tlmFake.views.length);
  const frames = await p.evaluate(() => new Promise((ok) => { const ts = []; const f = (t) => (ts.push(t), ts.length < 40 ? requestAnimationFrame(f) : ok(ts)); requestAnimationFrame(f); }));
  const asked = (await fake((k) => window.__tlmFake.views.slice(k), k0)).filter((v) => v.id === 0 && v.since != null);
  const median = (a) => [...a].sort((x, y) => x - y)[a.length >> 1];
  const fms = median(frames.slice(1).map((t, i) => t - frames[i]));
  const gap = median(asked.slice(1).map((v, i) => v.at - asked[i].at));
  const past = asked.filter((v) => v.polledEnd != null && BigInt(v.t1) > BigInt(v.polledEnd) + 1n).length;
  check('following, the view asked for ends past the last poll\'s end', asked.length >= 5 && past >= 3, { asked: asked.length, past });
  check('...and is asked for about once a frame', asked.length >= 5 && gap >= 0.6 * fms && gap <= 2.5 * fms, { gapMs: gap && Math.round(gap), frameMs: Math.round(fms), asked: asked.length });

  // what each pane holds is the whole view of the same data, from the view's first bucket up to the newest one it holds.
  // A pane holds nothing while a whole view it asked for is on its way, and every pane does after a reply slower than
  // 150 ms (the next view is a coarse one), so on a loaded runner the wait and the read are one step in the page: read
  // apart, CI found nothing to compare twice (46494403634, 51642530954)
  const cmp = await p.evaluate(async () => {
    const count = document.querySelectorAll('#stack section.pane').length;
    const end = performance.now() + 5000;
    while (![...Array(count).keys()].every((i) => window.__tlmApp.heldPoints(i)) && performance.now() < end) await new Promise((ok) => requestAnimationFrame(ok));
    const F = window.__tlmFake;
    const id = [...F.open.entries()].find(([, o]) => o.r.path === 'tcp://127.0.0.1:9000')[0];
    const out = [];
    for (let pane = 0; pane < count; pane++) {
      // the newest view asked for, whole or a tail: after a slow reply the pane holds a whole one, which begins later than
      // the last tail did (52057780817)
      const last = F.views.filter((v) => v.id === pane).at(-1);
      const held = window.__tlmApp.heldPoints(pane);
      if (!last || !held) continue;
      const bw = (BigInt(last.t1) - BigInt(last.t0)) / BigInt(last.widthPx);
      for (const h of held) {
        const w = F.wholeView(id, h.channel, last.t0, last.t1, last.widthPx);
        const real = h.t.filter((_, k) => !Number.isNaN(h.y[k])).map(BigInt);
        const upTo = (real.at(-1) / bw) * bw; // the newest bucket may have grown since: compared before it
        const from = (BigInt(last.t0) / bw) * bw;
        const pick = (t, y) => t.map((x, k) => [BigInt(x), y[k]]).filter(([x]) => x >= from && x < upTo);
        const a = pick(h.t, h.y);
        const b = pick(w.t, w.y);
        const near = (t, u) => (t > u ? t - u : u - t) <= bw / 100n;
        const same = a.length === b.length && a.every(([t, y], k) => near(t, b[k][0]) && (Number.isNaN(y) ? Number.isNaN(b[k][1]) : Math.abs(y - Math.fround(b[k][1])) < 1e-5));
        out.push({ pane, channel: h.channel, kind: h.kind, held: a.length, whole: b.length, same });
      }
    }
    return out;
  });
  check('what each pane holds after many tails is the whole view of the same data', cmp.length >= 3 && cmp.every((c) => c.same && c.held > 100), cmp);

  // a zoom (which holds the view), then Jump to live: the whole view at the new zoom first, then only what changed
  const plot = await p.evaluate(() => { const r = document.querySelector('#stack [data-pane="0"] .plot').getBoundingClientRect(); return { x: r.left + r.width / 2, y: r.top + r.height / 2 }; });
  await p.mouse.move(plot.x, plot.y);
  await p.mouse.wheel(0, -300);
  await wait(300);
  await p.mouse.move(2, 890);
  const n = await fake(() => window.__tlmFake.views.length);
  await p.click('#lvFollow');
  check('following again at a new zoom asks for the whole view first', await until((n) => window.__tlmFake.views.slice(n).find((v) => v.id === 0)?.since === null, n), await fake((n) => window.__tlmFake.views.slice(n, n + 3), n));
  check('...then only what changed', await until((n) => window.__tlmFake.views.slice(n).some((v) => v.id === 0 && v.since != null), n, 8000));
});
