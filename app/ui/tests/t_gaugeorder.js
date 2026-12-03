// Gauges keep the pane's channel order (owner, Dec 3): Lat, Lon, Alt start as an XY dot (Lat + Lon) and Alt; once the
// dot is separated, the widgets read Lat, Lon, Alt as the pane header does, not Lat, Alt, Lon (a pair's partner was
// laid out last).
import { run } from './lib.js';

run(
  'gaugeorder',
  async ({ p, check, until }) => {
    await p.focus('#explorer .row.chan[data-ch="0"]');
    await p.keyboard.press('ControlOrMeta+a');
    await p.click('#selBar [data-sel="chart"]');
    const pane = await p.evaluate(() => window.__tlmApp.sel());
    check('the pane holds Lat, Lon, Alt in that order', JSON.stringify(await p.evaluate(() => window.__tlmApp.panes()[window.__tlmApp.sel()])) === '[0,1,2]');
    await p.click(`#stack [data-pane="${pane}"] [data-vmenu]`);
    await p.click('.menu [data-vm="gauges"]');
    const cards = () => p.$$eval(`#stack [data-pane="${pane}"] [data-gw]`, (e) => e.map((g) => `${g.dataset.gw}:${g.dataset.gtype}`));
    check('Lat and Lon start as one XY dot, then Alt', await until(() => document.querySelectorAll('#stack [data-gw]').length === 2) && JSON.stringify((await cards()).map((c) => c.split(':')[0])) === '["gps_lat","gps_alt"]', await cards());
    await p.click(`#stack [data-pane="${pane}"] [data-gwt="gps_lat"]`);
    await p.locator('.widgetmenu .mi', { hasText: /^Separate/ }).click();
    check('separated, the widgets read Lat, Lon, Alt as the header does', await until(() => document.querySelectorAll('#stack [data-gw]').length === 3) && JSON.stringify((await cards()).map((c) => c.split(':')[0])) === '["gps_lat","gps_lon","gps_alt"]', await cards());
  },
  { files: { '/data/gps.tlm': { channels: ['gps_lat', 'gps_lon', 'gps_alt'], units: ['deg', 'deg', 'm'] } } },
);
