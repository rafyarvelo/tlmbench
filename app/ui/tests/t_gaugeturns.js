// Widgets in turns (D-gauge-04): when bringing every widget on screen up to a frame would take over 4 ms, a frame updates
// half of them, the other half follows on the next animation frame, and widgets off screen wait until they scroll into
// view; what ends on screen is the same as without turns. The 4 ms is lowered through `__tlmGauges.budgetMs` to make the
// headless page take turns (its 40 widgets are far under 4 ms here). Off-screen widgets wait with or without turns
// (D-gauge-05).
import { run } from './lib.js';

const N = 40;
const letters = (k) => String.fromCharCode(97 + Math.floor(k / 26), 97 + (k % 26));
const names = Array.from({ length: N }, (_, k) => `chan_${letters(k)}`);

run(
  'gaugeturns',
  async ({ p, check, until }) => {
    await p.focus('#explorer .row.chan[data-ch="0"]');
    await p.keyboard.press('ControlOrMeta+a');
    await p.click('#selBar [data-sel="chart"]');
    const idx = await p.evaluate(() => window.__tlmApp.sel());
    await p.click(`#stack [data-pane="${idx}"] [data-vmenu]`);
    await p.click('.menu [data-vm="gauges"]');
    await until((n) => document.querySelectorAll('#stack [data-gw] svg').length >= n, N, 15000);
    // only this pane, as tall as the stack: some widgets are below it
    await p.evaluate(() => document.activeElement?.blur());
    const [t0, t1] = await p.evaluate(() => [BigInt(window.__tlmApp.view().t0), BigInt(window.__tlmApp.view().t1)]);
    const at = (f) => String(t0 + BigInt(Math.round(Number(t1 - t0) * f)));
    const g = (f) => p.evaluate(f);
    // on screen as the page sees it: inside the window and every box that scrolls it (the pane's grid scrolls too)
    const onScreen = () => p.evaluate(() => new Promise((ok) => {
      const cards = [...document.querySelectorAll('#stack [data-gw]')];
      const io = new IntersectionObserver((es) => (io.disconnect(), ok(es.filter((e) => e.isIntersecting).map((e) => Number(e.target.dataset.gch)))));
      cards.forEach((c) => io.observe(c));
    }));
    const now = () => g(() => Object.fromEntries([...document.querySelectorAll('#stack [data-gw]')].map((e) => [e.dataset.gch, e.querySelector('.gwb').textContent])));
    const hover = async (f) => {
      await g(() => ((window.__tlmGauges.turns.length = 0), (window.__tlmFake.frames.length = 0)));
      await p.evaluate((t) => window.__tlmApp.hoverAt(t), at(f));
    };
    // the reading at f has landed: the core was asked for that time (and a second before it, for a number widget's
    // change), and no turn has come for ten frames. A pause in the text isn't enough: on a slow runner it fell between
    // the two asks (Linux CI, Nov 30)
    const settle = async (f) => {
      const t = at(f);
      await until((t) => window.__tlmFake.frames.some((x) => String(x.t) === t), t);
      await until((t) => window.__tlmFake.frames.some((x) => String(x.t) === String(BigInt(t) - 1000000000n)), t, 3000);
      await p.evaluate(async () => {
        let quiet = 0;
        let n = window.__tlmGauges.turns.length;
        while (quiet < 10) {
          await new Promise((r) => requestAnimationFrame(r));
          const m = window.__tlmGauges.turns.length;
          quiet = m === n ? quiet + 1 : 0;
          n = m;
        }
      });
      return now();
    };

    // what the widgets show at 0.7 without turns (and the cost of a card measured); the budget set out of reach, since a
    // slow runner takes over 4 ms for 40 widgets and rightly takes turns (Linux CI, Nov 29)
    await g(() => (window.__tlmGauges.budgetMs = 1e9));
    await hover(0.3);
    await until(() => window.__tlmGauges.turns.length > 0);
    await hover(0.7);
    await until(() => window.__tlmGauges.turns.length > 0);
    const want = await settle(0.7);
    const seen = await onScreen();
    check('(some widgets are on screen and some below it)', seen.length >= 4 && seen.length < N, seen.length);
    const under = await g(() => window.__tlmGauges.turns);
    check('a frame under the budget updates every widget on screen at once', under.every((x) => !x.on) && under.some((x) => seen.every((c) => x.ch.includes(c))), under.map((x) => x.ch.length));
    // D-gauge-05: off-screen cards are skipped, turns or not, and drawn when they scroll in (below)
    check('...and none off screen', under.every((x) => x.ch.every((c) => seen.includes(c))), under.map((x) => x.ch.filter((c) => !seen.includes(c))));

    // over the budget: half the widgets on screen per frame, then the other half, none off screen
    await g(() => (window.__tlmGauges.budgetMs = 0));
    await hover(0.4);
    check('over the budget, a frame takes turns', await until((seen) => { const on = window.__tlmGauges.turns.filter((x) => x.on); return on.length >= 2 && seen.every((c) => on.some((x) => x.ch.includes(c))); }, seen));
    const log = (await g(() => window.__tlmGauges.turns)).filter((x) => x.on);
    const half = Math.ceil(seen.length / 2);
    const a = log[0];
    // a new reading can run the same half again before the other's turn: the other half is the next pass that differs
    const b = log.find((x) => x.ch.some((c) => !a.ch.includes(c)));
    check('...the first updates half of the widgets on screen', Math.abs(a.ch.length - half) <= 1 && a.ch.every((c) => seen.includes(c)), [a.ch.length, seen.length]);
    check('...and a later turn the other half', !!b && b.ch.every((c) => seen.includes(c)) && seen.every((c) => a.ch.includes(c) || b.ch.includes(c)), log.map((x) => x.ch));
    check('...and no widget off screen', log.every((x) => x.ch.every((c) => seen.includes(c))));
    // once every widget on screen has caught up, the turns stop: 30 animation frames with nothing new pass no turn (after
    // the reading's second ask: on a slow runner it landed in those frames, GitHub Dec 24)
    await settle(0.4);
    const quiet = await p.evaluate(async () => {
      const n = window.__tlmGauges.turns.length;
      for (let f = 0; f < 30; f++) await new Promise((r) => requestAnimationFrame(r));
      return window.__tlmGauges.turns.length - n;
    });
    check('...and stop once every widget on screen has caught up', quiet === 0, quiet);

    // back to 0.7 in turns: what ends on screen is what it was without them
    await hover(0.7);
    await until(() => window.__tlmGauges.turns.filter((x) => x.on).length >= 2);
    const got = await settle(0.7);
    check('what ends on screen is the same as without turns', seen.every((c) => got[c] === want[c]), seen.filter((c) => got[c] !== want[c]).map((c) => [want[c], got[c]]).slice(0, 2));

    // a widget below the stack waits, and is brought up to date when it scrolls into view
    const below = (await g(() => [...document.querySelectorAll('#stack [data-gw]')].map((e) => Number(e.dataset.gch)))).filter((c) => !seen.includes(c)).at(-1);
    await hover(0.2);
    await until(() => window.__tlmGauges.turns.filter((x) => x.on).length >= 2);
    check('a widget off screen is not updated meanwhile', (await g(() => window.__tlmGauges.turns)).every((x) => !x.ch.includes(below) || !x.on), below);
    await g(() => (window.__tlmGauges.turns.length = 0));
    await p.evaluate((c) => document.querySelector(`#stack [data-gch="${c}"]`).scrollIntoView(), below);
    check('...and is updated once it scrolls into view', await until((c) => window.__tlmGauges.turns.some((x) => x.ch.includes(c)), below));

    // the same without turns (D-gauge-05): a card off screen is skipped, then drawn with the reading when it scrolls in
    await g(() => (window.__tlmGauges.budgetMs = 1e9));
    await p.evaluate(() => document.querySelector('#stack [data-gw]').scrollIntoView());
    const top = await onScreen();
    const far = (await g(() => [...document.querySelectorAll('#stack [data-gw]')].map((e) => Number(e.dataset.gch)))).filter((c) => !top.includes(c)).at(-1);
    await hover(0.55);
    const atTop = await settle(0.55);
    check('without turns too, a card off screen is not updated', (await g(() => window.__tlmGauges.turns)).every((x) => !x.ch.includes(far)) && top.every((c) => atTop[c] !== undefined), far);
    await g(() => (window.__tlmGauges.turns.length = 0));
    await p.evaluate((c) => document.querySelector(`#stack [data-gch="${c}"]`).scrollIntoView(), far);
    check('...and is drawn when it scrolls in', await until((c) => window.__tlmGauges.turns.some((x) => !x.on && x.ch.includes(c)), far));
  },
  { files: { '/data/many.tlm': { channels: names } }, launch: '/data/many.tlm', viewport: { width: 1200, height: 640 } },
);
