// Settings › Cache's limits (owner, Dec 1): a size limit in GB (default 20) and "Keep the newest file's cache over the
// limit" (default on), both saved. The core gets them at launch (written to the cache's limits.json, which the CLI and
// Python read) and again on each change, when it trims at once: the size line shows the new limit. Clear cache ignores
// keep-newest: only the open files keep their cache, and the note says how many.
import { run } from './lib.js';

const GB = 2 ** 30;
run(
  'cachelimits',
  async ({ p, check, text, fake, settingsLS, until }) => {
    const calls = () => fake(() => window.__tlmFake.cacheLimits ?? []);
    check('the core gets the limits at launch, without a trim', await until(() => (window.__tlmFake.cacheLimits ?? []).length > 0) && JSON.stringify((await calls())[0]) === JSON.stringify({ capGb: 20, keepNewest: true, trim: false }), await calls());
    const s0 = await p.evaluate(() => [window.__tlmSettings.get('cacheCapGb'), window.__tlmSettings.get('cacheKeepNewest')]);
    check('defaults: 20 GB, keep the newest on', JSON.stringify(s0) === '[20,true]', s0);

    await p.click('#b-settings');
    await p.click('#setPanel [data-sv="all"]');
    check('Settings › Cache has the size limit and the switch', (await p.inputValue('#cacheCap')) === '20' && (await p.isChecked('#cacheKeepNewest')) && (await p.$eval('#cacheCap', (i) => i.closest('section').querySelector('h3').textContent)) === 'Cache');
    check('the size line reads against 20 GB', await until(() => document.getElementById('cacheSize')?.textContent === '4.1 GB of 20.0 GB'), await text('#cacheSize'));
    // a file built while Settings shows: the size follows within a few seconds (owner, Dec 13)
    await fake((GB) => window.__tlmFake.cache.push({ path: '/x/new.tlm', bytes: GB, opened: Date.now() }), GB);
    check('the size follows what the cache gains while Settings shows', await until(() => document.getElementById('cacheSize')?.textContent === '5.1 GB of 20.0 GB', null, 7000), await text('#cacheSize'));
    await fake(() => window.__tlmFake.cache.pop());
    await until(() => document.getElementById('cacheSize')?.textContent === '4.1 GB of 20.0 GB', null, 7000);

    await p.fill('#cacheCap', '2');
    await p.press('#cacheCap', 'Enter');
    const last = async () => (await calls()).at(-1);
    check('a new limit asks the core to trim at once', await until(() => JSON.stringify(window.__tlmFake.cacheLimits.at(-1)) === JSON.stringify({ capGb: 2, keepNewest: true, trim: true })), await last());
    check('kept newest: the older file went, the newest stays over the limit', await until(() => document.getElementById('cacheSize')?.textContent === '3.1 GB of 2.0 GB'), await text('#cacheSize'));
    check('the limit is saved', (await settingsLS()).cacheCapGb === 2);

    await p.fill('#cacheCap', '0');
    await p.press('#cacheCap', 'Enter');
    check('below 1 GB: the saved limit comes back', (await p.inputValue('#cacheCap')) === '2' && (await settingsLS()).cacheCapGb === 2, await p.inputValue('#cacheCap'));

    await p.click('#cacheKeepNewest');
    check('turning keep-newest off asks for a trim', await until(() => JSON.stringify(window.__tlmFake.cacheLimits.at(-1)) === JSON.stringify({ capGb: 2, keepNewest: false, trim: true })), await last());
    check('off: the closed newest goes, the open file stays', await until(() => document.getElementById('cacheSize')?.textContent === '64 MB of 2.0 GB'), await text('#cacheSize'));
    check('the switch is saved', (await settingsLS()).cacheKeepNewest === false);

    // a closed file opened last, over the limit: keep-newest on again keeps it; Clear cache ignores keep-newest
    await fake((GB) => (window.__tlmFake.cache = [{ bytes: 3 * GB, open: false }, { bytes: 64 * 2 ** 20, open: true }]), GB);
    await p.click('#cacheKeepNewest');
    check('on again: the trim keeps the newest', await until(() => document.getElementById('cacheSize')?.textContent === '3.1 GB of 2.0 GB'), await text('#cacheSize'));
    await p.click('#cacheClear');
    check("Clear cache removes the closed newest too, and names the open file's cache it kept", await until(() => document.getElementById('cacheNote')?.textContent === "Cleared 3.0 GB. Kept 1 open file's cache.") && (await text('#cacheSize')) === '64 MB of 2.0 GB', [await text('#cacheNote'), await text('#cacheSize')]);

    await p.reload();
    await until(() => !!window.__tlmSettings);
    const s1 = await p.evaluate(() => [window.__tlmSettings.get('cacheCapGb'), window.__tlmSettings.get('cacheKeepNewest')]);
    check('both are saved across a reload', JSON.stringify(s1) === '[2,true]', s1);
  },
  // newest first: a 3 GB closed file's cache (the one opened last), 1 GB older, and an open file's 64 MB
  { setup: (fake) => (fake.cache = [{ bytes: 3 * 2 ** 30, open: false }, { bytes: 2 ** 30, open: false }, { bytes: 64 * 2 ** 20, open: true }]) },
);
