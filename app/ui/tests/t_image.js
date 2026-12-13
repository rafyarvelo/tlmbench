// Save the view as an image…: from the ⋯ menu's Export group; PNG (as on screen or twice as sharp) or SVG, every pane or
// the selected one, written where the person chooses. The SVG holds the axes the screen draws, each trace as a line, the
// cursors and a legend; the PNG is a real PNG of the panes. Choices are remembered.
import { run } from './lib.js';

run(
  'image',
  async ({ p, check, text, until, fake, visible, settingsLS }) => {
    const saved = () => fake(() => window.__tlmFake.saved_files.map((f) => ({ path: f.path, n: f.bytes.length, head: f.bytes.slice(0, 8), text: f.bytes[0] === 60 ? new TextDecoder().decode(new Uint8Array(f.bytes)) : '' })));
    await p.click('#b-export');
    await p.click('.exportmenu [data-xm="image"]');
    check('the dialog opens', await until(() => !!document.querySelector('#imageDlg')));
    check('every pane by default, as a PNG', (await p.inputValue('#imWhat')) === 'all' && (await p.inputValue('#imFormat')) === 'png' && /3 panes/.test(await text('.exfiles')), await text('.exfiles'));
    check('named after the recording', /flight\.png/.test(await text('.exfiles')), await text('.exfiles'));

    await fake(() => (window.__tlmFake.savePick = '/out/flight.png'));
    await p.click('#imGo');
    check('Save writes a PNG where chosen', await until(() => window.__tlmFake.saved_files.length === 1));
    let f = (await saved())[0];
    check('at the path chosen', f.path === '/out/flight.png', f.path);
    check('with the PNG signature', f.head.join() === '137,80,78,71,13,10,26,10', f.head);
    check('it closes and says so, with Show in…', await until(() => !document.querySelector('#imageDlg') && /Saved flight\.png \(3 panes\)/.test(document.querySelector('#wsNote .txt')?.textContent ?? '') && /Show in/.test(document.querySelector('#wsNote')?.textContent ?? '')), await text('#wsNote'));
    await p.click('#b-export');
    await p.click('.exportmenu [data-xm="image"]');
    await until(() => !!document.querySelector('#imageDlg'));

    // the selected pane as SVG
    await p.selectOption('#imFormat', 'svg');
    await p.selectOption('#imWhat', 'sel');
    check('the name follows the choices', /flight-pane-1\.svg/.test(await text('.exfiles')), await text('.exfiles'));
    check('the size only matters for PNG', !(await visible('#imScale')));
    await fake(() => (window.__tlmFake.savePick = '/out/flight-pane-1.svg'));
    await p.click('#imGo');
    check('Save writes the SVG', await until(() => window.__tlmFake.saved_files.length === 2));
    f = (await saved())[1];
    check('an SVG document', /^<svg xmlns="http:\/\/www\.w3\.org\/2000\/svg"/.test(f.text), f.text.slice(0, 80));
    check('with the axes (grid lines and value labels)', /<path d="M[\d.]+ [\d.]+L[\d.]+ [\d.]+"/.test(f.text) && /<text [^>]*text-anchor="end"/.test(f.text));
    check('a line for each trace of the pane', (f.text.match(/<polyline/g) ?? []).length === 2, (f.text.match(/<polyline/g) ?? []).length);
    check('the legend names the channels', /accel_x/.test(f.text) && /accel_y/.test(f.text));
    check('one pane only', !/roll/.test(f.text));

    // every pane as SVG; cursors appear (the dialog closed after the save: open it again)
    await p.click('#b-export');
    await p.click('.exportmenu [data-xm="image"]');
    await until(() => !!document.querySelector('#imageDlg'));
    await p.selectOption('#imWhat', 'all');
    await p.click('#imGo');
    await until(() => window.__tlmFake.saved_files.length === 3);
    f = (await saved())[2];
    check('every pane: six traces', (f.text.match(/<polyline/g) ?? []).length === 6, (f.text.match(/<polyline/g) ?? []).length);

    check('the choices are remembered', (await settingsLS()).exportImage?.format === 'svg' && (await settingsLS()).exportImage?.what === 'all');
    // cancelling the file dialog writes nothing
    await p.click('#b-export');
    await p.click('.exportmenu [data-xm="image"]');
    await until(() => !!document.querySelector('#imageDlg'));
    await fake(() => (window.__tlmFake.savePick = null));
    await p.click('#imGo');
    await p.waitForTimeout(300);
    check('cancelling writes nothing', (await saved()).length === 3);
    await p.keyboard.press('Escape');
    check('Escape closes it', !(await visible('#imageDlg')));

    // the image is the layout as on screen, every view (rc.3 test plan 10.4: Gauges were left out and the charts stacked):
    // pane 2 as Gauges beside pane 1, pane 3 under both
    const ps = await p.evaluate(() => window.__tlmApp.panes());
    await p.evaluate((ps) => window.__tlmApp.setPanes([{ channels: ps[0] }, { channels: ps[1], beside: true, mode: 'gauges' }, { channels: ps[2] }]), ps);
    check('(set up: Gauges beside a chart)', await until(() => document.querySelectorAll('#stack [data-pane="1"] [data-gw] svg').length > 0), await text('#stack [data-pane="1"]'));
    const want = await p.evaluate(() => {
      const r = [0, 1, 2].map((i) => document.querySelector(`#stack section.pane[data-pane="${i}"]`).getBoundingClientRect());
      const g = document.querySelector('#stack [data-pane="1"] [data-gw] svg').getBoundingClientRect();
      const x0 = Math.min(...r.map((q) => q.left));
      const y0 = Math.min(...r.map((q) => q.top));
      return { x0, y0, w: Math.max(...r.map((q) => q.right)) - x0, h: Math.max(...r.map((q) => q.bottom)) - y0, gauge: { x: g.left - x0, y: g.top - y0, w: g.width, h: g.height }, beside: r[1].left - x0 };
    });
    const openImage = async () => {
      await p.click('#b-export');
      await p.click('.exportmenu [data-xm="image"]');
      await until(() => !!document.querySelector('#imageDlg'));
    };
    await openImage();
    await p.selectOption('#imFormat', 'png');
    await p.selectOption('#imWhat', 'all');
    await fake(() => (window.__tlmFake.savePick = '/out/layout.png'));
    // while it saves, the button says so (apple-design audit, Dec 12: a tall layout takes a moment)
    await fake(() => ((window.__tlmFake.slow ??= {}).save_file = 600));
    await p.click('#imGo');
    check('the button says Saving… while it works', await until(() => document.querySelector('#imGo')?.textContent === 'Saving…'), await text('#imGo'));
    await until(() => window.__tlmFake.saved_files.length === 4);
    await fake(() => delete window.__tlmFake.slow.save_file);
    const png = await p.evaluate(() => ({ w: window.__tlmImage.width, h: window.__tlmImage.height }));
    const scale = (await settingsLS()).exportImage?.scale ?? 2;
    check('the PNG is the panes\' area as laid out: two rows, not three panes stacked', Math.abs(png.w - want.w * scale) <= 2 * scale && Math.abs(png.h - want.h * scale) <= 2 * scale, [png, want, scale]);
    const inked = await p.evaluate(({ gauge, scale }) => {
      const c = window.__tlmImage.getContext('2d');
      const d = c.getImageData(Math.round(gauge.x * scale), Math.round(gauge.y * scale), Math.max(1, Math.round(gauge.w * scale)), Math.max(1, Math.round(gauge.h * scale))).data;
      const seen = new Set();
      for (let k = 0; k < d.length; k += 4) seen.add(`${d[k]},${d[k + 1]},${d[k + 2]}`);
      return seen.size;
    }, { gauge: want.gauge, scale });
    check('and the Gauges pane is drawn where it sits (a widget\'s pixels are not blank)', inked > 8, inked);
    // the selected pane's accent bar is the screen's, not the picture's (audit, Dec 11)
    const accent = await p.evaluate(() => {
      const el = document.querySelector('#stack section.pane.sel');
      return el ? { pane: +el.dataset.pane, rgb: getComputedStyle(el).borderLeftColor.match(/\d+/g).slice(0, 3).map(Number), x: el.getBoundingClientRect().left, y: el.getBoundingClientRect().top + el.getBoundingClientRect().height / 2 } : null;
    });
    check('(set up: a pane is selected, its bar in the accent)', !!accent && accent.rgb.join() !== '0,0,0', accent);
    const bar = await p.evaluate(({ a, x0, y0, scale }) => {
      const d = window.__tlmImage.getContext('2d').getImageData(Math.round((a.x - x0) * scale), Math.round((a.y - y0) * scale), Math.round(2 * scale), 1).data;
      let near = 0;
      for (let k = 0; k < d.length; k += 4) if (Math.abs(d[k] - a.rgb[0]) + Math.abs(d[k + 1] - a.rgb[1]) + Math.abs(d[k + 2] - a.rgb[2]) < 40) near++;
      return near;
    }, { a: accent, x0: want.x0, y0: want.y0, scale });
    check('the image leaves the selection out: no accent bar on the selected pane', bar === 0, bar);
    check('and the screen keeps it', await p.evaluate((n) => document.querySelector('#stack section.pane.sel')?.dataset.pane === String(n), accent.pane));
    await openImage();
    await p.selectOption('#imFormat', 'svg');
    await fake(() => (window.__tlmFake.savePick = '/out/layout.svg'));
    await p.click('#imGo');
    await until(() => window.__tlmFake.saved_files.length === 5);
    f = (await saved())[4];
    const nested = [...f.text.matchAll(/<svg [^>]*\bx="([\d.]+)" y="([\d.]+)"/g)].map((m) => +m[1]);
    const gauges = await p.evaluate(() => document.querySelectorAll('#stack [data-pane="1"] [data-gw] svg').length);
    check('the SVG has the Gauges pane\'s widgets, beside the chart', nested.filter((x) => x >= want.beside - 1).length >= gauges, [nested, gauges, want.beside]);
    check('...the two charts as lines (four traces)', (f.text.match(/<polyline/g) ?? []).length === 4, (f.text.match(/<polyline/g) ?? []).length);
    check('...and the panes\' headers as text', (await p.evaluate(() => window.__tlmApp.panes()[2].map((ch) => document.querySelector(`#stack [data-pane="2"] .chip[data-ch="${ch}"]`)?.firstChild?.textContent?.trim()))).every((n) => n && f.text.includes(`>${n}</text>`)), f.text.length);
    const dims = /^<svg [^>]*width="([\d.]+)" height="([\d.]+)"/.exec(f.text);
    check('...sized as the layout', !!dims && Math.abs(+dims[1] - want.w) <= 2 && Math.abs(+dims[2] - want.h) <= 2, [dims?.slice(1), want]);

    // a layout taller than the window is saved whole, the panes scrolled out of view too (owner, Dec 6: rc.5 test plan
    // 10.4 saved only what showed), and the stack is left scrolled where it was
    const chs = (await p.evaluate(() => window.__tlmApp.panes())).flat();
    await p.evaluate((chs) => window.__tlmApp.setPanes(Array.from({ length: 10 }, (_, i) => ({ channels: [chs[i % chs.length]] }))), chs);
    await until(() => document.querySelectorAll('#stack section.pane').length === 10);
    const tall = await p.evaluate(() => {
      const st = document.querySelector('#stack');
      st.scrollTop = Math.round((st.scrollHeight - st.clientHeight) / 2);
      const r = [...document.querySelectorAll('#stack section.pane')].map((e) => e.getBoundingClientRect());
      const last = r[r.length - 1];
      return { h: Math.max(...r.map((q) => q.bottom)) - Math.min(...r.map((q) => q.top)), view: st.clientHeight, top: st.scrollTop, lastTop: last.top - Math.min(...r.map((q) => q.top)), lastH: last.height };
    });
    check('(set up: ten panes, taller than the window, scrolled halfway)', tall.h > tall.view * 1.5 && tall.top > 0, tall);
    await openImage();
    await p.selectOption('#imFormat', 'png');
    await fake(() => (window.__tlmFake.savePick = '/out/tall.png'));
    await p.click('#imGo');
    await until(() => window.__tlmFake.saved_files.length === 6);
    const big = await p.evaluate(() => ({ h: window.__tlmImage.height, top: document.querySelector('#stack').scrollTop }));
    check('the PNG holds every pane, not the window\'s height', Math.abs(big.h - tall.h * scale) <= 2 * scale, [big, tall, scale]);
    check('the stack is scrolled back where it was', big.top === tall.top, [big.top, tall.top]);
    const lastInk = await p.evaluate(({ y, h, scale }) => {
      const c = window.__tlmImage.getContext('2d');
      const d = c.getImageData(0, Math.round(y * scale), c.canvas.width, Math.max(1, Math.round(Math.min(h, 40) * scale))).data;
      const seen = new Set();
      for (let k = 0; k < d.length; k += 4) seen.add(`${d[k]},${d[k + 1]},${d[k + 2]}`);
      return seen.size;
    }, { y: tall.lastTop, h: tall.lastH, scale });
    check('...the last pane, out of view, is drawn (its header is not blank)', lastInk > 4, lastInk);
    await openImage();
    await p.selectOption('#imFormat', 'svg');
    await fake(() => (window.__tlmFake.savePick = '/out/tall.svg'));
    await p.click('#imGo');
    await until(() => window.__tlmFake.saved_files.length === 7);
    f = (await saved())[6];
    check('the SVG has a line for every pane\'s trace', (f.text.match(/<polyline/g) ?? []).length === 10, (f.text.match(/<polyline/g) ?? []).length);
  },
);
