// Following live sends only what changed (D-live-09): while a live tab follows at a fixed zoom, each pane asks with
// `since` (its newest real point), the core sends only the points from that point's bucket on, and the pane appends
// them to what it holds; what it holds is what a whole view of the same data would be. A zoom asks for the whole view.
import { run } from "./lib.js";

const TCP = "tcp://127.0.0.1:9000";
run("livetail", async ({ p, check, until, fake, wait }) => {
  await fake(
    (e) =>
      (window.__tlmFake.sources[e] = {
        channels: ["rpm", "temp", "volts"],
        rate: 1000,
        already: 40,
      }),
    TCP,
  );
  await p.click('[data-rail="live"]');
  await p.click('#liveDlg [data-kind="tcp"]');
  await p.fill("#lvHost", "127.0.0.1");
  await p.fill("#lvPortNo", "9000");
  await p.fill("#lvDesc", "/data/frames.toml");
  await p.click("#lvConnect");
  check(
    "(a live tab, following)",
    await until(
      () =>
        document.querySelector("#wsTabs [aria-selected=true]")?.dataset.tip ===
        "tcp://127.0.0.1:9000",
    ),
  );
  await p.mouse.move(2, 890);

  // following: the panes ask with since and get only the newest buckets
  check(
    "following, a pane asks only for what changed since its newest point",
    await until(
      () => window.__tlmFake.views.filter((v) => v.since != null).length >= 10,
      null,
      8000,
    ),
    await fake(() => window.__tlmFake.views.slice(-3)),
  );
  const views = await fake(() =>
    window.__tlmFake.views.filter((v) => v.id === 0),
  );
  const whole = views.filter((v) => v.since == null).at(-1);
  const tails = views.filter((v) => v.since != null);
  const med = tails.map((v) => v.points).sort((a, b) => a - b)[
    tails.length >> 1
  ];
  check(
    "...which is a few points, not the whole view",
    whole && med * 10 < whole.points,
    { whole: whole?.points, tail: med },
  );
  const joins = await p.evaluate(() =>
    window.__tlmApp.liveTail().filter((x) => x.pane === 0),
  );
  check(
    "...and each one joins what the pane holds",
    joins.length >= 5 && joins.every((x) => x.joined),
    joins.slice(-5),
  );

  // what a pane holds is the whole view of the same data, from the view's first bucket up to the newest one it holds
  const cmp = await p.evaluate(() => {
    const F = window.__tlmFake;
    const id = [...F.open.entries()].find(
      ([, o]) => o.r.path === "tcp://127.0.0.1:9000",
    )[0];
    const out = [];
    for (
      let pane = 0;
      pane < document.querySelectorAll("#stack section.pane").length;
      pane++
    ) {
      const last = F.views
        .filter((v) => v.id === pane && v.since != null)
        .at(-1);
      const held = window.__tlmApp.heldPoints(pane);
      if (!last || !held) continue;
      const bw = (BigInt(last.t1) - BigInt(last.t0)) / BigInt(last.widthPx);
      for (const h of held) {
        const w = F.wholeView(id, h.channel, last.t0, last.t1, last.widthPx);
        const real = h.t.filter((_, k) => !Number.isNaN(h.y[k])).map(BigInt);
        const upTo = (real.at(-1) / bw) * bw; // the newest bucket may have grown since: compared before it
        const from = (BigInt(last.t0) / bw) * bw;
        const pick = (t, y) =>
          t
            .map((x, k) => [BigInt(x), y[k]])
            .filter(([x]) => x >= from && x < upTo);
        const a = pick(h.t, h.y);
        const b = pick(w.t, w.y);
        const same =
          a.length === b.length &&
          a.every(
            ([t, y], k) =>
              (t > b[k][0] ? t - b[k][0] : b[k][0] - t) <= bw / 100n &&
              (Number.isNaN(y)
                ? Number.isNaN(b[k][1])
                : Math.abs(y - Math.fround(b[k][1])) < 1e-5),
          );
        out.push({
          pane,
          channel: h.channel,
          kind: h.kind,
          held: a.length,
          whole: b.length,
          same,
        });
      }
    }
    return out;
  });
  check(
    "what each pane holds after many tails is the whole view of the same data",
    cmp.length >= 3 && cmp.every((c) => c.same && c.held > 100),
    cmp,
  );

  // a zoom (which holds the view), then Jump to live: the whole view at the new zoom first, then only what changed
  const plot = await p.evaluate(() => {
    const r = document
      .querySelector('#stack [data-pane="0"] .plot')
      .getBoundingClientRect();
    return { x: r.left + r.width / 2, y: r.top + r.height / 2 };
  });
  await p.mouse.move(plot.x, plot.y);
  await p.mouse.wheel(0, -300);
  await wait(300);
  await p.mouse.move(2, 890);
  const n = await fake(() => window.__tlmFake.views.length);
  await p.click("#lvFollow");
  check(
    "following again at a new zoom asks for the whole view first",
    await until(
      (n) =>
        window.__tlmFake.views.slice(n).find((v) => v.id === 0)?.since === null,
      n,
    ),
    await fake((n) => window.__tlmFake.views.slice(n, n + 3), n),
  );
  check(
    "...then only what changed",
    await until(
      (n) =>
        window.__tlmFake.views
          .slice(n)
          .some((v) => v.id === 0 && v.since != null),
      n,
      8000,
    ),
  );
});
