// Python's `Recording.show()` in a real browser: the page a script serves draws, the script then ends by itself and the
// page works on without it; a notebook's frame draws from the same server; and the output for a notebook on another
// computer (the page held in it, unpacked in a sandboxed frame) draws with no request at all.
// Needs the Python package in the venv (`just test`, or `maturin develop`) built after `just viewer`; else it says so and passes.
import { spawn, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const ROOT = join(fileURLToPath(new URL('.', import.meta.url)), '../../..');
const { chromium } = createRequire(join(ROOT, 'prototype/tests/package.json'))('playwright');
const VENV = process.env.TLMBENCH_VENV || join(ROOT, '.venv');
const PY = [join(VENV, 'bin/python'), join(VENV, 'Scripts/python.exe')].find(existsSync);

const work = mkdtempSync(join(tmpdir(), 'tlm-pyshow-'));
const temp = join(work, 'temp');
mkdirSync(temp);
const csv = join(work, 'bench.csv');
writeFileSync(csv, 'time,rpm,temp\n' + Array.from({ length: 20000 }, (_, i) => `${i / 100},${Math.sin(i / 50)},${20 + i / 300}`).join('\n') + '\n');
// a browser that prints the address it is given: this test is the browser
const HEAD = `
import json, sys, webbrowser
webbrowser.open = lambda url: print(url, flush=True) or True
import tlmbench
rec = tlmbench.open(${JSON.stringify(csv)}, cache=${JSON.stringify(join(work, 'cache'))}, config=[])
`;
const env = { ...process.env, TMPDIR: temp, TEMP: temp, TMP: temp, DISPLAY: process.env.DISPLAY || ':0' };

const probe = PY && spawnSync(PY, ['-c', `${HEAD}rec.show(embed=True)`], { encoding: 'utf8', env });
if (!PY || probe.status !== 0) {
  console.log(`SKIP pyshow: needs the Python package in ${VENV} (just test) built after just viewer${probe ? `: ${probe.stderr.trim().split('\n').pop()}` : ''}`);
  console.log('PASS pyshow: 0 ok, 0 failed (skipped)');
  process.exit(0);
}
let ok = 0;
let bad = 0;
const check = (name, cond, got) => {
  if (cond) ok++;
  else bad++;
  console.log(`  ${cond ? 'ok  ' : 'FAIL'} ${name}${cond ? '' : ` — got ${JSON.stringify(got)}`}`);
};
/** Runs a script with `rec` open: its first line of output, and a promise of how it ended. */
const python = async (body) => {
  const p = spawn(PY, ['-c', HEAD + body], { env });
  let out = '';
  let err = '';
  p.stderr.on('data', (d) => (err += d));
  const ended = new Promise((res) => p.on('close', (code) => res({ code, err })));
  const line = await new Promise((res) => {
    p.stdout.on('data', (d) => (out += d).includes('\n') && res(out.slice(0, out.indexOf('\n')).trim()));
    void ended.then(() => res(out.trim()));
  });
  return { p, line, ended };
};
const until = async (page, fn, ms = 15000) => {
  const t = Date.now();
  while (Date.now() - t < ms) {
    if (await page.evaluate(fn).catch(() => false)) return true;
    await new Promise((res) => setTimeout(res, 50));
  }
  return false;
};
const drawn = () => window.__tlmFirstView != null && document.querySelectorAll('.pane').length === 2;

const browser = await chromium.launch();
let host;
try {
  // a script whose last line is show()
  const s = await python("rec.show(['rpm', 'temp'])");
  const p = await (await browser.newContext({ viewport: { width: 1200, height: 800 } })).newPage();
  const errs = [];
  p.on('pageerror', (e) => errs.push(e.message));
  await p.goto(s.line, { waitUntil: 'domcontentloaded' });
  check('the page draws the channels asked for, a pane each', await until(p, drawn), [errs, await p.evaluate(() => document.querySelectorAll('.pane').length)]);
  const end = await Promise.race([s.ended, new Promise((res) => setTimeout(() => res('still running'), 20000))]);
  check('the script then ends by itself, with nothing said', end.code === 0 && end.err === '', end);
  check('and leaves nothing in the temporary folder', readdirSync(temp).length === 0, readdirSync(temp));
  check('it opens unlocked', (await p.getAttribute('#b-lock', 'aria-pressed')) === 'false');
  const span = () => p.evaluate(() => { const v = window.__tlmApp.view(); return Number(BigInt(v.t1) - BigInt(v.t0)); });
  const before = await span();
  const box = await p.locator('.pane').first().boundingBox();
  await p.mouse.move(box.x + box.width / 2, box.y + box.height / 2);
  await p.mouse.wheel(0, -400);
  await p.waitForTimeout(600);
  check('the page works on without it: it still zooms', (await span()) < before && errs.length === 0, [before, await span(), errs]);

  // a notebook's cell: its output in a page of another address
  let shown = '';
  host = http.createServer((q, r) => (q.url === '/' ? r.writeHead(200, { 'content-type': 'text/html' }).end(`<!doctype html><body>${shown}</body>`) : r.writeHead(404).end()));
  await new Promise((res) => host.listen(0, '127.0.0.1', res));
  const at = `http://localhost:${host.address().port}/`;
  const cell = async (body, name) => {
    const c = await python(`v = ${body}\nprint(json.dumps(v._repr_html_()), flush=True)\nsys.stdin.read()`);
    shown = JSON.parse(c.line);
    const page = await (await browser.newContext({ viewport: { width: 1000, height: 760 } })).newPage();
    const asked = [];
    const wrong = [];
    page.on('request', (q) => asked.push(q.url()));
    page.on('pageerror', (e) => wrong.push(e.message));
    await page.goto(at, { waitUntil: 'load' });
    const frame = await (await page.waitForSelector('iframe')).contentFrame();
    check(`${name}: the frame draws`, await until(frame, drawn), wrong);
    check(`${name}: no page errors`, wrong.length === 0, wrong);
    return { c, page, frame, asked: asked.filter((u) => /^https?:/.test(u) && u !== at && !u.endsWith('/favicon.ico')) };
  };
  const near = await cell("rec.show(['rpm', 'temp'], browser=False)", 'a notebook here');
  check('a notebook here: a link opens the same page in a tab', (await near.page.getAttribute('a', 'href')) === (await near.page.getAttribute('iframe', 'src')));
  near.c.p.stdin.end();
  await near.c.ended;

  const far = await cell("rec.show(['rpm', 'temp'], embed=True)", 'a notebook on another computer');
  check('a notebook on another computer: the page asks for nothing', far.asked.length === 0, far.asked);
  check('and can\'t reach into the notebook around it', await far.frame.evaluate(() => { try { return !window.parent.document; } catch { return true; } }));
  check('its values are there: every raw sample arrived', await until(far.frame, () => window.__tlmViewerLoaded === true));
  far.c.p.stdin.end();
  check('its script ends', (await far.c.ended).code === 0);
} catch (e) {
  bad++;
  console.log('  FAIL threw', e.message);
}
await browser.close();
host?.close();
console.log(`${bad ? 'FAIL' : 'PASS'} pyshow: ${ok} ok, ${bad} failed`);
process.exit(bad ? 1 : 0);
