// Typing an expression in the check editor with no recording open (owner's 1.0.0 pass, blocker): a row that starts
// empty is an expression only because its text doesn't parse yet; once typing made it parse it turned into Lists and
// the later keys were lost ("max(signal) < 10" saved as "max(signal) < 1"). A row you type in stays an expression, and a
// row shown as Lists lists its channel even when no open file has it.
import { run } from './lib.js';

run(
  'checktyping',
  async ({ p, check, until, fake, wait }) => {
    await p.click('[data-rail="checks"]');
    await until(() => !!document.querySelector('#checksPanel [data-cnew]'));
    await p.click('#checksPanel [data-cnew]');
    check('the editor opens with no recording', await until(() => !!document.querySelector('#recDlg')));
    await p.click('#recDlg [data-kadd]');
    const row = '#recDlg .ckrow[data-k="0"]';
    check('a new row with no channels to list is an expression', await until((s) => !!document.querySelector(`${s} [data-xt="expect"]`), row));
    await p.click(`${row} [data-xt="expect"]`);
    await p.keyboard.type('max(signal) < 10', { delay: 40 });
    check('it stays an expression while typing', !!(await p.$(`${row} [data-xt="expect"]`)) && !(await p.$(`${row} [data-xp="ch"]`)));
    check('every key is kept', (await p.inputValue(`${row} [data-xt="expect"]`).catch(() => '')) === 'max(signal) < 10', await p.inputValue(`${row} [data-xt="expect"]`).catch(() => 'no input'));
    // Lists (the ƒ button) shows its channel though no file has it, not a blank select; ƒ takes it back
    await p.click(`${row} [data-xm="expect"]`);
    const ch = await p.inputValue(`${row} [data-xp="ch"]`).catch(() => null);
    check('as Lists its channel shows, not a blank select', ch === 'signal', ch);
    await p.click(`${row} [data-xm="expect"]`);
    check('and back to the expression', (await p.inputValue(`${row} [data-xt="expect"]`).catch(() => '')) === 'max(signal) < 10');
    await p.fill(`${row} [data-kf="name"]`, 'Signal under 10');
    await p.fill('#recDlg [data-sname]', 'Typed');
    await p.click('#recDlg [data-ssave]');
    check('Save keeps it', await until(() => window.__tlmFake.checkSetSaves.length === 1));
    const saved = await fake(() => window.__tlmFake.checkSetSaves[0]);
    check('the stored text is exact', saved?.set.check[0]?.expect === 'max(signal) < 10', saved?.set.check.map((k) => k.expect));
  },
  { files: { '/data/flight.tlm': {} }, launch: null },
);
