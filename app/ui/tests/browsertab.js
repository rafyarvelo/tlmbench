// Browser-only mode's built page in a real Chromium, for the t_browser*.js tests that need the interface: serves
// app/browser/dist, and gives the page's folder picker a real directory handle (the browser's private storage) in place of the
// native one, which headless Chromium can't drive.
import { createReadStream, existsSync, statSync } from 'node:fs';
import http from 'node:http';
import { createRequire } from 'node:module';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

export const ROOT = fileURLToPath(new URL('../../..', import.meta.url));
const SITE = join(ROOT, 'app/browser/dist');
const TYPES = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.wasm': 'application/wasm', '.woff2': 'font/woff2' };

/** Runs `fn(t)` on the page; without the built page (just viewer) the test says so and passes. `files` ({path: text or
 *  bytes}) is what the folder `folder` holds. `t.log` is every failure the page had, checked at the end. */
export async function runTab(test, { folder = 'runs', files = {} }, fn) {
  if (!existsSync(join(SITE, 'index.html')) || !existsSync(join(SITE, 'tlmbench_web.wasm'))) {
    console.log(`SKIP ${test}: needs the page (just viewer)`);
    console.log(`PASS ${test}: 0 ok, 0 failed (skipped)`);
    process.exit(0);
  }
  let ok = 0;
  let bad = 0;
  const check = (name, cond, got) => {
    if (cond) ok++;
    else bad++;
    console.log(`  ${cond ? 'ok  ' : 'FAIL'} ${name}${cond ? '' : ` — got ${JSON.stringify(got)?.slice(0, 600)}`}`);
  };
  const { chromium } = createRequire(join(ROOT, 'prototype/tests/package.json'))('playwright');
  const server = http.createServer((q, s) => {
    const p = join(SITE, decodeURIComponent(new URL(q.url, 'http://x').pathname));
    if (!p.startsWith(SITE) || !existsSync(p) || statSync(p).isDirectory()) return s.writeHead(404).end();
    s.writeHead(200, { 'content-type': TYPES[extname(p)] ?? 'application/octet-stream' });
    createReadStream(p).pipe(s);
  });
  await new Promise((r) => server.listen(0, '127.0.0.1', r));
  const browser = await chromium.launch();
  try {
    const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, acceptDownloads: true });
    const p = await ctx.newPage();
    p.setDefaultTimeout(15000);
    const errs = [];
    p.on('pageerror', (e) => errs.push(e.message));
    p.on('dialog', (d) => d.accept());
    const given = Object.fromEntries(Object.entries(files).map(([n, v]) => [n, Buffer.from(v).toString('base64')]));
    await p.addInitScript(
      ([name, given]) => {
        window.showDirectoryPicker = async () => {
          const root = await (await navigator.storage.getDirectory()).getDirectoryHandle(name, { create: true });
          for (const [path, b64] of Object.entries(given)) {
            const at = path.split('/');
            let d = root;
            for (const n of at.slice(0, -1)) d = await d.getDirectoryHandle(n, { create: true });
            const w = await (await d.getFileHandle(at.at(-1), { create: true })).createWritable();
            await w.write(Uint8Array.from(atob(b64), (c) => c.charCodeAt(0)));
            await w.close();
          }
          return root;
        };
      },
      [folder, given],
    );
    await p.goto(`http://127.0.0.1:${server.address().port}/index.html`, { waitUntil: 'domcontentloaded' });
    const until = async (f, arg, ms = 15000) => {
      const t = Date.now();
      while (Date.now() - t < ms) {
        const r = await p.evaluate(f, arg).catch(() => null);
        if (r) return r;
        await p.waitForTimeout(50);
      }
      return null;
    };
    const rail = async (which) => {
      if (!(await p.$(`[data-panel="${which}"]:not([hidden])`))) await p.click(`[data-rail="${which}"]`);
    };
    const at = (name) => `local://${folder}/${name}`;
    const row = (name) => `#explorer .row.file[data-path="${at(name)}"]`;
    /** Answers the import dialog as detected, for each file that asks, until `done` holds. */
    const imports = (done, arg) =>
      until(
        ([f, a]) => {
          document.getElementById('impGo')?.click();
          return !document.getElementById('impGo') && new Function(`return (${f})`)()(a);
        },
        [String(done), arg],
        30000,
      );
    await fn({
      p,
      check,
      until,
      rail,
      at,
      row,
      imports,
      errs,
      text: (sel) => p.$eval(sel, (e) => e.innerText).catch(() => null),
      settings: () => p.evaluate(() => JSON.parse(localStorage.getItem('tlmbench.settings') ?? '{}')),
      tabs: () => p.$$eval('#wsTabs .wstab .nm', (t) => t.map((x) => x.textContent)),
      /** Open folder…, and its files listed. */
      async openFolder() {
        await p.click((await p.$('#startPage [data-start="folder"]')) ? '#startPage [data-start="folder"]' : '#exFolder');
        return until(() => document.querySelectorAll('#explorer .row.file').length > 0);
      },
      /** Opens a file of the folder in a tab of its own. */
      async open(name) {
        await rail('explorer');
        await p.dblclick(row(name));
        return imports((n) => [...document.querySelectorAll('#wsTabs .wstab .nm')].some((x) => x.textContent === n) && document.querySelectorAll('#stack section.pane').length > 0, name.split('/').pop());
      },
      /** What the folder holds now, to see that nothing was written to it. */
      folder: () =>
        p.evaluate(async (name) => {
          const out = [];
          const walk = async (d, at) => {
            for await (const [n, h] of d.entries()) h.kind === 'directory' ? await walk(h, `${at}${n}/`) : out.push(`${at}${n}`);
          };
          await walk(await (await navigator.storage.getDirectory()).getDirectoryHandle(name), '');
          return out.sort();
        }, folder),
      async reload() {
        // what settings keep is written a moment after the change
        await p.waitForTimeout(600);
        await p.reload({ waitUntil: 'domcontentloaded' });
        // whichever panel was open (Explorer may not be)
        await until(() => document.querySelectorAll('#wsTabs .wstab').length > 0);
        if (await p.$('#startPage.overlay')) await p.click('#startPage.overlay [aria-label="Close the start page"]');
      },
    });
    check('with no script error', errs.length === 0, errs);
  } catch (e) {
    check(`the test runs to its end (${String(e).slice(0, 300)})`, false);
  }
  await browser.close();
  server.close();
  console.log(`${bad ? 'FAIL' : 'PASS'} ${test}: ${ok} ok, ${bad} failed`);
  process.exit(bad ? 1 : 0);
}
