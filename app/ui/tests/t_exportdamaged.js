// An export whose files didn't all arrive as they were written (a cut upload, a stale copy, a file left out, one of
// another export): the page says which file and why, and never draws data that doesn't match the export's checksums.
// Written by the CLI, damaged here, then served by a plain file server, as t_viewer.js does.
// Needs the CLI (cargo build -p tlmbench) and the built viewer (just viewer); without either the test says so and passes.
import { spawnSync } from 'node:child_process';
import { cpSync, createReadStream, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from 'node:fs';
import http from 'node:http';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { extname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const DIR = fileURLToPath(new URL('.', import.meta.url));
const ROOT = join(DIR, '../../..');
const CLI = [join(ROOT, 'target/release/tlmbench'), join(ROOT, 'target/debug/tlmbench')].filter(existsSync).sort((a, b) => statSync(b).mtimeMs - statSync(a).mtimeMs)[0];
const VIEWER = join(ROOT, 'app/viewer/dist');
const { chromium } = createRequire(join(ROOT, 'prototype/tests/package.json'))('playwright');

if (!CLI || !existsSync(join(VIEWER, 'index.html')) || !existsSync(join(VIEWER, 'tlmbench_web.wasm'))) {
  console.log('SKIP exportdamaged: needs the CLI (cargo build -p tlmbench) and the viewer (just viewer)');
  console.log('PASS exportdamaged: 0 ok, 0 failed (skipped)');
  process.exit(0);
}
let ok = 0;
let bad = 0;
const check = (name, cond, got) => {
  if (cond) ok++;
  else bad++;
  console.log(`  ${cond ? 'ok  ' : 'FAIL'} ${name}${cond ? '' : ` — got ${JSON.stringify(got)}`}`);
};

const work = mkdtempSync(join(tmpdir(), 'tlm-damaged-'));
const csv = join(work, 'bench.csv');
writeFileSync(csv, 'time,rpm\n' + Array.from({ length: 20000 }, (_, i) => `${i / 100},${Math.sin(i / 50)}`).join('\n') + '\n');
const good = join(work, 'good');
const made = spawnSync(CLI, ['export', 'html', csv, '--cache', join(work, 'cache'), '--out', good, '--viewer', VIEWER], { encoding: 'utf8' });
check('the CLI writes the export', made.status === 0, made.stderr);
const manifest = JSON.parse(readFileSync(join(good, 'export.json'), 'utf8'));
const files = Object.keys(manifest.checksums);
const raw = files.find((f) => /c\d+\.\d+\.bin$/.test(f));
const pyramid = files.find((f) => /\.pyr\.bin$/.test(f));
const times = files.find((f) => /\/t\.\d+\.bin$/.test(f));
check('it holds times, a pyramid and raw samples, each with a checksum', !!raw && !!pyramid && !!times && files.length === readdirSync(join(good, 'data/f0')).length, files);

let site = good;
const types = { '.html': 'text/html', '.js': 'text/javascript', '.css': 'text/css', '.json': 'application/json', '.wasm': 'application/wasm', '.woff2': 'font/woff2' };
const server = http.createServer((q, s) => {
  const p = join(site, decodeURIComponent(new URL(q.url, 'http://x').pathname));
  if (!p.startsWith(site) || !existsSync(p) || statSync(p).isDirectory()) return s.writeHead(404).end();
  s.writeHead(200, { 'content-type': types[extname(p)] ?? 'application/octet-stream' });
  createReadStream(p).pipe(s);
});
await new Promise((res) => server.listen(0, '127.0.0.1', res));
const url = `http://127.0.0.1:${server.address().port}/index.html`;
const browser = await chromium.launch();

/** Opens a copy of the export that `damage` changed; the page, and what it says once `says` matches (or time is up). */
let n = 0;
async function opened(damage, says) {
  site = join(work, `site${n++}`);
  cpSync(good, site, { recursive: true });
  damage(site);
  const p = await (await browser.newContext({ viewport: { width: 1200, height: 800 } })).newPage();
  await p.goto(url, { waitUntil: 'domcontentloaded' });
  let text = '';
  for (let i = 0; i < 100 && !says.test(text); i++) {
    await p.waitForTimeout(100);
    text = await p.evaluate(() => document.body.innerText.replace(/\s+/g, ' ')).catch(() => '');
  }
  return { p, text };
}
const name = (f) => f.split('/').pop().replace(/\./g, '\\.');

try {
  // no export.json: nothing to show, and the page says so in place of an empty window
  {
    const { p, text } = await opened((s) => rmSync(join(s, 'export.json')), /couldn.t be loaded/);
    check('without its export.json the page says the export couldn\'t be loaded, and why', /This export couldn.t be loaded: export\.json: 404/.test(text), text.slice(0, 200));
    check('...and draws nothing', await p.evaluate(() => window.__tlmFirstView == null && !document.querySelector('#stack')));
    await p.close();
  }
  // a pyramid cut short in an upload: the view would open on it, so the file doesn't open
  {
    const { p, text } = await opened((s) => writeFileSync(join(s, pyramid), readFileSync(join(s, pyramid)).subarray(0, 88)), new RegExp(`${name(pyramid)}.*doesn.t match the export`));
    check('a data file cut short is named, not drawn', new RegExp(`${name(pyramid)}: doesn.t match the export \\(the file is damaged or from another export\\)`).test(text), text.slice(0, 400));
    check('...and its recording doesn\'t open', await p.evaluate(() => document.querySelectorAll('#wsTabs .wstab').length === 0 && window.__tlmFirstView == null));
    await p.close();
  }
  // times left out of the upload
  {
    const { p, text } = await opened((s) => rmSync(join(s, times)), new RegExp(`${name(times)}: 404`));
    check('a data file that isn\'t there is named', new RegExp(`${name(times)}: 404`).test(text), text.slice(0, 400));
    await p.close();
  }
  // one bit of the raw samples: the view opens on the pyramid, and the page says the rest couldn't be read
  {
    const { p, text } = await opened((s) => {
      const b = readFileSync(join(s, raw));
      b[7] ^= 1;
      writeFileSync(join(s, raw), b);
    }, /Couldn.t read .* to the end/);
    check('raw samples with one bit changed: the page says it couldn\'t read the file to the end, and which part', new RegExp(`Couldn.t read .* to the end: .*${name(raw)}: doesn.t match the export`).test(text), text.slice(0, 600));
    check('...the overview still draws, from the summaries that match', await p.evaluate(() => window.__tlmFirstView != null && document.querySelectorAll('#stack section.pane').length > 0));
    check('...and the export never says it is loaded', !(await p.evaluate(() => window.__tlmViewerLoaded)));
    await p.close();
  }
  // a file the export gives no checksum for isn't trusted either
  {
    const { p, text } = await opened((s) => {
      const m = JSON.parse(readFileSync(join(s, 'export.json'), 'utf8'));
      delete m.checksums[pyramid];
      writeFileSync(join(s, 'export.json'), JSON.stringify(m));
    }, /has no checksum/);
    check('a data file without a checksum is not used', new RegExp(`${name(pyramid)}: the export has no checksum for it`).test(text), text.slice(0, 400));
    await p.close();
  }
  // the export as it was written opens, so what the pages above said came from the damage
  {
    const { p } = await opened(() => {}, /rpm/);
    let loaded = false;
    for (let i = 0; i < 100 && !loaded; i++) {
      loaded = await p.evaluate(() => window.__tlmViewerLoaded === true).catch(() => false);
      await p.waitForTimeout(80);
    }
    check('undamaged, it opens whole', loaded);
    await p.close();
  }
} catch (e) {
  bad++;
  console.log(`  FAIL script: ${String(e.message ?? e).split('\n')[0]}`);
}
await browser.close();
server.close();
rmSync(work, { recursive: true, force: true });
console.log(`${bad ? 'FAIL' : 'PASS'} exportdamaged: ${ok} ok, ${bad} failed`);
process.exit(bad ? 1 : 0);
