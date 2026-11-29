// Golden images (D-test-02): known series drawn headlessly through the app's own WebGL path, compared pixel by pixel with
// the images stored in `golden/`. Only plot areas are compared (no text: fonts differ between systems), and the browser
// draws with SwiftShader, the same software renderer on every system, as the app's quads (what a GPU draws; software GL
// would otherwise pick one-pixel lines). A pixel differs when a channel is off by more than 40 of 255; an image matches
// when under 0.3% of its pixels differ. `TLMBENCH_BLESS=1 ./run.sh t_golden` stores them again: look at each before
// committing. A mismatch writes `out/golden_<name>_got.png` and `_diff.png` (differing pixels in magenta).
import { run, DEFAULT_FILE } from "./lib.js";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const here = path.dirname(fileURLToPath(import.meta.url));
const GOLD = path.join(here, "golden");
const BLESS = !!process.env.TLMBENCH_BLESS;
const PIXEL = 40;
const SHARE = 0.003;

run(
  "golden",
  async ({ p, check, until, wait, fake }) => {
    const app = (f, ...a) =>
      p.evaluate(([f, a]) => window.__tlmApp[f](...a), [f, a]);
    // a plot's area without its axis labels
    const plot = (i, inset = { l: 60, t: 4, r: 12, b: 4 }) =>
      p.evaluate(
        ([i, s]) => {
          const r = document
            .querySelector(`#stack [data-pane="${i}"] .plot`)
            .getBoundingClientRect();
          return {
            x: Math.round(r.left + s.l),
            y: Math.round(r.top + s.t),
            width: Math.round(r.width - s.l - s.r),
            height: Math.round(r.height - s.t - s.b),
          };
        },
        [i, inset],
      );
    const settle = async () => {
      await p.mouse.move(2, 890);
      await wait(400);
      await p.evaluate(
        () =>
          new Promise((r) =>
            requestAnimationFrame(() => requestAnimationFrame(r)),
          ),
      );
    };
    /** Compares a region with golden/<name>.png; returns the share of pixels that differ. */
    const compare = async (name, clip) => {
      const got = await p.screenshot({ clip });
      const file = path.join(GOLD, `${name}.png`);
      if (BLESS) {
        fs.mkdirSync(GOLD, { recursive: true });
        fs.writeFileSync(file, got);
        return 0;
      }
      if (!fs.existsSync(file)) return { missing: true };
      const r = await p.evaluate(
        async ([a, b, PIXEL]) => {
          const load = async (s) => {
            const img = new Image();
            img.src = "data:image/png;base64," + s;
            await img.decode();
            const c = document.createElement("canvas");
            [c.width, c.height] = [img.width, img.height];
            const g = c.getContext("2d");
            g.drawImage(img, 0, 0);
            return { c, g, d: g.getImageData(0, 0, img.width, img.height) };
          };
          const [x, y] = [await load(a), await load(b)];
          if (x.c.width !== y.c.width || x.c.height !== y.c.height)
            return { size: [x.c.width, x.c.height, y.c.width, y.c.height] };
          const out = x.g.createImageData(x.c.width, x.c.height);
          let n = 0;
          for (let i = 0; i < x.d.data.length; i += 4) {
            const off = Math.max(
              Math.abs(x.d.data[i] - y.d.data[i]),
              Math.abs(x.d.data[i + 1] - y.d.data[i + 1]),
              Math.abs(x.d.data[i + 2] - y.d.data[i + 2]),
            );
            const bad = off > PIXEL;
            n += bad;
            out.data.set(
              bad
                ? [255, 0, 255, 255]
                : [
                    x.d.data[i] / 3,
                    x.d.data[i + 1] / 3,
                    x.d.data[i + 2] / 3,
                    255,
                  ],
              i,
            );
          }
          x.g.putImageData(out, 0, 0);
          return {
            share: n / (x.d.data.length / 4),
            diff: x.c.toDataURL("image/png").split(",")[1],
          };
        },
        [
          got.toString("base64"),
          fs.readFileSync(file).toString("base64"),
          PIXEL,
        ],
      );
      if (r.share > SHARE || r.size) {
        fs.mkdirSync(path.join(here, "out"), { recursive: true });
        fs.writeFileSync(path.join(here, "out", `golden_${name}_got.png`), got);
        if (r.diff)
          fs.writeFileSync(
            path.join(here, "out", `golden_${name}_diff.png`),
            Buffer.from(r.diff, "base64"),
          );
      }
      return r.size ? { size: r.size } : r.share;
    };
    const same = async (name, clip, what) => {
      const r = await compare(name, clip);
      console.log(
        `  ${name}: ${typeof r === "number" ? (r * 100).toFixed(3) + "% of pixels differ" : JSON.stringify(r)}`,
      );
      check(
        `${what} (${name}) draws as stored`,
        typeof r === "number" && r <= SHARE,
        r,
      );
    };

    check(
      "(drawn by SwiftShader)",
      /SwiftShader/.test(
        await p.evaluate(() => {
          const g = document.createElement("canvas").getContext("webgl2");
          return g.getParameter(
            g.getExtension("WEBGL_debug_renderer_info").UNMASKED_RENDERER_WEBGL,
          );
        }),
      ),
    );
    const v = await app("view");
    const [t0, t1] = [BigInt(v.t0), BigInt(v.t1)];
    await settle();

    // the whole recording: many samples per pixel (min/max per column), three panes of two traces
    // (the last pane's time labels are inside its plot: left out)
    for (const i of [0, 1, 2])
      await same(
        `whole_${i}`,
        await plot(i, { l: 60, t: 4, r: 12, b: i === 2 ? 26 : 4 }),
        `pane ${i + 1} over the whole recording`,
      );
    await same(
      "overview",
      await p.evaluate(() => {
        const r = document
          .querySelector(".overview .ovplot")
          .getBoundingClientRect();
        return {
          x: Math.round(r.left + 2),
          y: Math.round(r.top + 2),
          width: Math.round(r.width - 4),
          height: Math.round(r.height - 4),
        };
      }),
      "the overview's band and midline",
    );

    // one channel zoomed in to 120 samples: lines between samples, and a ring on each
    await app("setPanes", [
      { channels: [0] },
      { channels: [2, 3] },
      { channels: [4, 5] },
    ]);
    await app(
      "setView",
      String(t0 + 40_000_000_000n),
      String(t0 + 40_120_000_000n),
    );
    check(
      "(markers drawn)",
      await until(() => window.__tlmApp.markers()[0] > 0),
      await app("markers"),
    );
    await settle();
    await same("markers", await plot(0), "a view of 80 samples, with markers");

    // a gap in the data (the line stops and starts again)
    await fake(() => (window.__tlmFake.gapAt = 100000));
    await app(
      "setView",
      String(t0 + 99_950_000_000n),
      String(t0 + 100_050_000_000n),
    );
    await settle();
    await same("gap", await plot(1), "a gap");

    // cursors A and B and the span between them
    await app("setView", String(t0), String(t1));
    await app("setCursor", "A", String(t0 + (t1 - t0) / 3n));
    await app("setCursor", "B", String(t0 + ((t1 - t0) * 2n) / 3n));
    await settle();
    // (their flags, which hold the letters, left out)
    await same(
      "cursors",
      await plot(1, { l: 60, t: 22, r: 12, b: 4 }),
      "cursors A and B",
    );
    await p.keyboard.press("Escape");
    check(
      "(cursors cleared)",
      await until(() => window.__tlmApp.cursors().A == null),
    );

    // the light theme
    await p.emulateMedia({ colorScheme: "light" });
    await settle();
    await same("light", await plot(0), "the light theme");
    await p.emulateMedia({ colorScheme: "dark" });

    // XY and Spectrum panes
    for (const [vm, name] of [
      ["xy", "xy"],
      ["spectrum", "spectrum"],
    ]) {
      await p.hover('#stack [data-pane="1"] .phead');
      await p.click('#stack [data-pane="1"] [data-vmenu]');
      await p.click(`.menu [data-vm="${vm}"]`);
      await until(
        () => !!document.querySelector('#stack [data-pane="1"] canvas'),
      );
      await settle();
      // (the title line and the axis labels left out)
      const clip = await p.evaluate(() => {
        const r = document
          .querySelector('#stack [data-pane="1"] canvas')
          .getBoundingClientRect();
        return {
          x: Math.round(r.left + 60),
          y: Math.round(r.top + 24),
          width: Math.round(r.width - 80),
          height: Math.round(r.height - 54),
        };
      });
      await same(name, clip, `an ${vm === "xy" ? "XY" : "Spectrum"} pane`);
    }

    // the comparison sees a change: one-pixel lines instead of the quads fail against the stored image
    if (!BLESS) {
      await p.evaluate(() => localStorage.setItem("golden.lines", "strip"));
      await p.reload();
      await until(
        () => document.querySelectorAll("#stack section.pane").length >= 3,
        null,
        15000,
      );
      await settle();
      const r = await compare("whole_0", await plot(0));
      check(
        "one-pixel lines don't pass for the stored quads (the comparison sees a change)",
        typeof r === "number" && r > SHARE,
        r,
      );
      fs.rmSync(path.join(here, "out", "golden_whole_0_got.png"), {
        force: true,
      });
      fs.rmSync(path.join(here, "out", "golden_whole_0_diff.png"), {
        force: true,
      });
    }
  },
  {
    files: { [DEFAULT_FILE]: {} },
    launchArgs: [
      "--use-gl=angle",
      "--use-angle=swiftshader",
      "--enable-unsafe-swiftshader",
      "--font-render-hinting=none",
    ],
    viewport: { width: 1440, height: 900 },
    // the app's quads (a GPU's lines), unless the sensitivity check asks for one-pixel lines
    setup: () =>
      (window.__tlmLines = localStorage.getItem("golden.lines") || "quads"),
  },
);
