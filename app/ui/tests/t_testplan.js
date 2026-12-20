// The release test plan's guided runner (tools/testplan.py --runner, tools/testplan_runner.html): written for the
// macOS copy, opened from disk; it shows one item at a time with what automated tests cover and what only a person
// can judge, filters to the items that need a person, keeps a Pass, a Fail and a note across a reload (by version),
// and saves results as the lines `tools/testplan.py --apply` reads. Needs python3; no app, no core.
import { execFileSync } from 'node:child_process';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { createRequire } from 'node:module';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

const DIR = fileURLToPath(new URL('.', import.meta.url));
const ROOT = join(DIR, '../../..');
const { chromium } = createRequire(join(ROOT, 'prototype/tests/package.json'))('playwright');

let ok = 0;
let bad = 0;
const check = (name, cond, got) => {
  if (cond) ok++;
  else bad++;
  console.log(`  ${cond ? 'ok  ' : 'FAIL'} ${name}${cond ? '' : ` — got ${JSON.stringify(got)}`}`);
};

const tmp = mkdtempSync(join(tmpdir(), 'tlm-testplan-'));
const page_ = join(tmp, 'runner-mac.html');
execFileSync('python3', [join(ROOT, 'tools/testplan.py'), '--runner', 'mac', page_], { stdio: 'pipe' });

const browser = await chromium.launch();
try {
  const ctx = await browser.newContext({ acceptDownloads: true });
  const page = await ctx.newPage();
  const errors = [];
  page.on('pageerror', (e) => errors.push(e.message));
  await page.goto(pathToFileURL(page_).href);
  check('the title names the system', (await page.textContent('#title')) === 'Test plan: macOS', await page.textContent('#title'));
  check('section 0 shows first', (await page.textContent('#intro')).includes('Before you start'));

  // the list starts with the items that need a person; every item is one choice away
  const personRows = await page.$$eval('#list li:not(.sec) .n', (ns) => ns.map((n) => n.textContent));
  check('1.2 (the first open of an unsigned app) needs a person', personRows.includes('1.2'), personRows.slice(0, 5));
  check('2.3 (fully automated) is left out of that list', !personRows.includes('2.3'));
  await page.selectOption('#show', 'all');
  const allRows = await page.$$eval('#list li:not(.sec) .n', (ns) => ns.map((n) => n.textContent));
  check('Every item lists them all', allRows.length > personRows.length && allRows.includes('2.3'), allRows.length);
  check('no Windows or Linux item in the macOS copy', !allRows.includes('1.3') && !allRows.includes('1.5'));

  await page.fill('#ver', '1.0.0-rc.11');
  await page.dispatchEvent('#ver', 'change');
  await page.click('#list li:not(.sec):has(.n:text-is("2.3"))');
  check('an item shows its number and text', (await page.textContent('#inum')) === '2.3' && (await page.textContent('#itext')).includes('flight-2.csv'));
  check('a fully automated item says so', (await page.textContent('#iauto')).includes('t_import') && (await page.textContent('#iauto')).includes('Nothing here needs a person'));
  check('and has no person box', await page.$eval('#iperson', (e) => e.classList.contains('hidden')));
  await page.keyboard.press('p');
  check('P passes it', (await page.getAttribute('#bP', 'aria-pressed')) === 'true');
  await page.keyboard.press('ArrowRight');
  check('→ goes to the next item', (await page.textContent('#inum')) === '2.4', await page.textContent('#inum'));
  await page.click('#bF');
  await page.fill('#note', 'the  descriptor\nwas not found');
  await page.dispatchEvent('#note', 'input');
  await page.click('#list li:not(.sec):has(.n:text-is("1.2"))');
  check('an item for a person names what to judge', (await page.textContent('#iperson')).includes('Privacy & Security'));
  await page.click('#bS');

  // a reload keeps them, by version
  await page.reload();
  check('the version is kept', (await page.inputValue('#ver')) === '1.0.0-rc.11');
  check('the progress counts the three', (await page.textContent('#progress')).startsWith('3 of '), await page.textContent('#progress'));
  await page.selectOption('#show', 'all');
  await page.click('#list li:not(.sec):has(.n:text-is("2.4"))');
  check('the Fail and its note are kept', (await page.getAttribute('#bF', 'aria-pressed')) === 'true' && (await page.inputValue('#note')).includes('descriptor'));
  await page.selectOption('#show', 'todo');
  const todo = await page.$$eval('#list li:not(.sec) .n', (ns) => ns.map((n) => n.textContent));
  check('Not done yet leaves out the three', !todo.includes('2.3') && !todo.includes('2.4') && !todo.includes('1.2') && todo.includes('2.5'));

  // the results file, as --apply reads it
  const [dl] = await Promise.all([page.waitForEvent('download'), page.click('#save')]);
  const text = readFileSync(await dl.path(), 'utf8');
  check('the file is named for the system and version', dl.suggestedFilename() === 'results-mac-1.0.0-rc.11.txt', dl.suggestedFilename());
  check('one line an item, in the plan\'s order', /\n1\.2: –\n2\.3: P\n2\.4: F the descriptor was not found\n$/.test(text), text);
  check('no page errors', errors.length === 0, errors);
} finally {
  await browser.close();
  rmSync(tmp, { recursive: true, force: true });
}
console.log(`${bad ? 'FAIL' : 'PASS'} testplan: ${ok} ok, ${bad} failed`);
process.exit(bad ? 1 : 0);
