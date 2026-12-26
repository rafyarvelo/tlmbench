// The Derive dialog's ready-made expressions with channel names that hold the letters the templates stand on ("Phase A",
// "Phase B", "X"): each name goes in whole, once, in its quotes, and the expression is one the core accepts.
import { run } from './lib.js';

run(
  'derivenames',
  async ({ p, check, until }) => {
    const ch = (n) => `#explorer .row.chan[data-ch="${n}"]`;
    const dlg = '#deriveDlg';
    const field = (k) => p.inputValue(`${dlg} [data-r="${k}"]`);
    const fine = () => until(() => /samples|One number/.test(document.querySelector('#recStat')?.textContent ?? '') && !document.querySelector('#deriveDlg [data-ok]').disabled);
    const close = async () => {
      await p.keyboard.press('Escape');
      await until(() => !document.querySelector('#deriveDlg'));
    };
    const one = async (n) => {
      await p.click(`${ch(n)} .nm`, { button: 'right' });
      await p.click('.chanmenu [data-cm="derive"]');
      await until(() => !!document.querySelector('#deriveDlg'));
    };
    const two = async (a, b) => {
      await p.click(`${ch(a)} .nm`);
      await p.click(`${ch(b)} .nm`, { modifiers: ['ControlOrMeta'] });
      await p.click('#selBar [data-sel="derive"]');
      await until(() => !!document.querySelector('#deriveDlg'));
    };

    await one(0);
    check('from "Phase A": its name goes in once, in quotes', (await field('expr')) === 'delta("Phase A")', await field('expr'));
    check('...and the core takes it', await fine(), await p.textContent('#recStat'));
    await p.selectOption(`${dlg} [data-r="tpl"]`, 'log');
    check('a template that names the channel twice has it twice', (await field('expr')) === 'ln("Phase A" / prev("Phase A"))', await field('expr'));
    await close();

    await two(0, 1);
    check('from "Phase A" and "Phase B": A − B', (await field('expr')) === '"Phase A" - "Phase B"', await field('expr'));
    check('...which the core takes', await fine(), await p.textContent('#recStat'));
    await close();

    await two(1, 2);
    check('from "Phase B" and X', (await field('expr')) === '"Phase B" - X', await field('expr'));
    check('...which the core takes too', await fine(), await p.textContent('#recStat'));
    await close();
  },
  { files: { '/data/phases.tlm': { channels: ['Phase A', 'Phase B', 'X'], units: ['A', 'A', 'A'] } } },
);
