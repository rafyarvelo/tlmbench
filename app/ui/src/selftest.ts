// The app's self-test in the real window (D-test-05): `TLMBENCH_SELFTEST=<recording> tlmbench-app` opens the recording
// in the webview of the system it runs on (WKWebView, WebView2 or WebKitGTK), drives the interface with the real core
// and renderer, prints a JSON report and exits 0 when every check passed (`gate_report`). CI runs it on macOS, Windows
// and Linux (`just app-selftest`); the UI tests (`app/ui/tests`) run the same interface in Chromium against a fake core.
// Input is synthetic (DOM events), so it checks what the page does with them, not the OS's pointer or keyboard.
//
// It changes the page's settings while it runs and puts them back before it reports; run it on a profile you don't mind
// (CI's is fresh).
import { invoke } from './busy.svelte';
import type { GateApi } from './gate';

type Check = { name: string; ok: boolean; detail?: unknown; ms: number };
type Hooks = Record<string, (...a: unknown[]) => unknown>;

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
/** Polls `f` (every 50 ms, timers only: a background window may not run animation frames) until it is truthy. */
async function until<T>(f: () => T, ms = 10_000): Promise<T | false> {
  const end = performance.now() + ms;
  for (;;) {
    try {
      const v = f();
      if (v) return v;
    } catch {
      /* not there yet */
    }
    if (performance.now() > end) return false;
    await sleep(50);
  }
}
const $ = <T extends Element = HTMLElement>(s: string) => document.querySelector<T>(s);
const $$ = (s: string) => [...document.querySelectorAll<HTMLElement>(s)];
const click = (el: Element | null) => (el as HTMLElement | null)?.click();
const key = (k: string, init: KeyboardEventInit = {}) => document.body.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true, cancelable: true, ...init }));
const near = (el: Element) => {
  const r = el.getBoundingClientRect();
  return { clientX: r.left + r.width / 2, clientY: r.top + r.height / 2, bubbles: true, cancelable: true };
};

/** Pixels in a canvas region that aren't the background (read in the same task as a draw, for WebGL). */
function inked(src: HTMLCanvasElement, r: DOMRect): number {
  const k = src.width / (src.getBoundingClientRect().width || 1);
  const box = src.getBoundingClientRect();
  const w = Math.max(1, Math.round(r.width * k));
  const h = Math.max(1, Math.round(r.height * k));
  const c = document.createElement('canvas');
  [c.width, c.height] = [w, h];
  const g = c.getContext('2d', { willReadFrequently: true })!;
  g.drawImage(src, (r.left - box.left) * k, (r.top - box.top) * k, w, h, 0, 0, w, h);
  const d = g.getImageData(0, 0, w, h).data;
  const [r0, g0, b0] = [d[0], d[1], d[2]];
  let n = 0;
  for (let i = 0; i < d.length; i += 4) if (d[i + 3] > 0 && Math.abs(d[i] - r0) + Math.abs(d[i + 1] - g0) + Math.abs(d[i + 2] - b0) > 60) n++;
  return n;
}

/** Switches pane `i` to a view from its view menu, as a click would. */
async function viewAs(i: number, vm: string): Promise<boolean> {
  const head = $(`#stack [data-pane="${i}"] .phead`);
  head?.dispatchEvent(new MouseEvent('mouseenter', { bubbles: true }));
  click($(`#stack [data-pane="${i}"] [data-vmenu]`));
  const item = await until(() => $(`.menu [data-vm="${vm}"]`));
  click(item || null);
  return !!item;
}

export async function runSelftest(api: GateApi, file: string): Promise<void> {
  const app = (window as unknown as { __tlmApp: Hooks }).__tlmApp;
  const saved = Object.fromEntries(Object.keys(localStorage).map((k) => [k, localStorage.getItem(k)]));
  const checks: Check[] = [];
  const check = async (name: string, f: () => Promise<unknown> | unknown) => {
    const t = performance.now();
    let ok = false;
    let detail: unknown;
    try {
      const r = await Promise.race([f(), sleep(20_000).then(() => ({ ok: false, detail: 'took over 20 s' }))]);
      ok = typeof r === 'object' && r !== null && 'ok' in r ? !!(r as { ok: unknown }).ok : !!r;
      detail = typeof r === 'object' && r !== null && 'detail' in r ? (r as { detail: unknown }).detail : undefined;
    } catch (e) {
      detail = String(e);
    }
    checks.push({ name, ok, detail, ms: Math.round(performance.now() - t) });
  };

  let renderer = 'unknown';
  await check('the window: the rail, Explorer and the stack', () => !!($('#stack') && $('[data-rail="explorer"]') && $('#explorer')));
  await check('the CSS the interface uses (color-mix, :has, nesting-free grid, scrollbar styling or its standard)', () => {
    const need = { 'color-mix': CSS.supports('color', 'color-mix(in srgb, red 50%, transparent)'), has: CSS.supports('selector(:has(*))'), grid: CSS.supports('display', 'grid'), inset: CSS.supports('inset', '0') };
    return { ok: Object.values(need).every(Boolean), detail: need };
  });
  await check('a recording opens in a tab, with its channels in Explorer', async () => {
    await api.open(file);
    const ok = await until(() => api.file && $$('#stack section.pane').length > 0 && $$('#explorer .row.chan').length >= 2);
    return { ok, detail: { panes: $$('#stack section.pane').length, channels: $$('#explorer .row.chan').length } };
  });
  // the checks below are of charts: a profile whose new files open as one table or values (Settings) still gets them
  app.setPanes([{ channels: [0, 1] }, { channels: [2] }]);
  await sleep(300);
  await check('the core sends views and the panes hold traces', async () => {
    const drawn = await until(() => (app.drawn() as (number[] | null)[]).some((l) => l && l.length > 0));
    return { ok: !!drawn, detail: app.drawn() };
  });
  await check('WebGL draws the traces (pixels in the first plot)', async () => {
    const gl = $<HTMLCanvasElement>('#gl');
    const plot = $('#stack [data-pane="0"] .plot');
    if (!gl || !plot) return { ok: false, detail: 'no GL canvas or plot' };
    const ctx = gl.getContext('webgl2') ?? gl.getContext('webgl');
    const info = ctx?.getExtension('WEBGL_debug_renderer_info');
    renderer = ctx ? String(info ? ctx.getParameter(info.UNMASKED_RENDERER_WEBGL) : ctx.getParameter(ctx.RENDERER)) : 'no WebGL (Canvas2D)';
    await sleep(300);
    api.draw(); // a GL canvas is only readable in the task that drew it
    const n = inked(gl, plot.getBoundingClientRect());
    return { ok: n > 200, detail: { pixels: n, renderer } };
  });
  await check('the keyboard zooms (+ halves the view)', async () => {
    const before = app.view() as { t0: string; t1: string };
    (document.activeElement as HTMLElement | null)?.blur();
    key('+');
    const after = await until(() => {
      const v = app.view() as { t0: string; t1: string };
      return BigInt(v.t1) - BigInt(v.t0) < BigInt(before.t1) - BigInt(before.t0) && v;
    });
    key('-');
    return { ok: !!after, detail: { before, after } };
  });
  await check('readouts under the pointer come from the core', async () => {
    const v = app.view() as { t0: string; t1: string };
    const chip = () => $('#stack [data-pane="0"] .chip')?.textContent ?? '';
    const was = chip();
    app.hoverAt(String((BigInt(v.t0) + BigInt(v.t1)) / 2n));
    const got = await until(() => /\d/.test(chip()) && chip() !== was && chip());
    app.hoverAt(null);
    return { ok: !!got, detail: got || chip() };
  });
  await check('a right-click on a chart opens its menu', async () => {
    const plot = $('#stack [data-pane="0"] .plot');
    plot?.dispatchEvent(new MouseEvent('contextmenu', { ...near(plot), button: 2 }));
    const menu = await until(() => $('.panemenu'));
    key('Escape');
    await until(() => !$('.panemenu'), 2000);
    return { ok: !!menu, detail: menu ? $$('.panemenu .mi').length : 'no menu' };
  });
  await check('Explorer\'s filter takes typing', async () => {
    const input = $<HTMLInputElement>('#explorer input');
    if (!input) return { ok: false, detail: 'no filter' };
    const all = $$('#explorer .row.chan').length;
    const first = $$('#explorer .row.chan')[0]?.textContent?.trim() ?? '';
    input.value = first.slice(0, Math.max(2, first.length - 1));
    input.dispatchEvent(new Event('input', { bubbles: true }));
    const fewer = await until(() => $$('#explorer .row.chan').length < all && $$('#explorer .row.chan').length);
    input.value = '';
    input.dispatchEvent(new Event('input', { bubbles: true }));
    await until(() => $$('#explorer .row.chan').length === all, 3000);
    return { ok: !!fewer || all === 1, detail: { all, filtered: fewer } };
  });
  const second = () => ($$('#stack section.pane').length > 1 ? 1 : 0);
  await check('a table of the samples', async () => {
    if (!(await viewAs(second(), 'table'))) return { ok: false, detail: 'no Table in the view menu' };
    const rows = await until(() => $$(`#stack [data-pane="${second()}"] [data-table] [data-row]`).filter((r) => /\d/.test(r.textContent ?? '')).length >= 3);
    return { ok: !!rows, detail: $$(`#stack [data-pane="${second()}"] [data-table] [data-row]`).length };
  });
  await check('gauges with values', async () => {
    if (!(await viewAs(second(), 'gauges'))) return { ok: false, detail: 'no Gauges in the view menu' };
    const n = await until(() => $$(`#stack [data-pane="${second()}"] [data-gw] svg`).length);
    const text = await until(() => $$(`#stack [data-pane="${second()}"] [data-gw]`).some((g) => /\d/.test(g.textContent ?? '')));
    return { ok: !!n && !!text, detail: { widgets: n } };
  });
  for (const [vm, name] of [['xy', 'an XY plot'], ['spectrum', 'a spectrum']]) {
    await check(`${name} draws`, async () => {
      if (!(await viewAs(second(), vm))) return { ok: false, detail: `no ${vm} in the view menu` };
      const cv = await until(() => $<HTMLCanvasElement>(`#stack [data-pane="${second()}"] canvas`));
      if (!cv) return { ok: false, detail: 'no canvas' };
      const n = await until(() => inked(cv, cv.getBoundingClientRect()) > 100 && inked(cv, cv.getBoundingClientRect()));
      return { ok: !!n, detail: { pixels: n } };
    });
  }
  await check('a spectrogram draws', async () => {
    if (!(await viewAs(second(), 'spectrogram'))) return { ok: false, detail: 'no spectrogram in the view menu' };
    const line = () => $(`#stack [data-pane="${second()}"] [data-specline]`);
    await until(() => line()?.dataset.state === 'shown');
    return { ok: line()?.dataset.state === 'shown', detail: line()?.textContent };
  });
  await check('Settings opens and closes', async () => {
    const shown = () => ($('#setPanel')?.getBoundingClientRect().width ?? 0) > 0;
    const was = shown();
    click($('#b-settings'));
    const open = await until(() => shown() !== was && shown());
    click($('#b-settings'));
    const closed = await until(() => shown() === was, 3000);
    return { ok: !!open && !!closed, detail: { open: !!open, closed: !!closed } };
  });

  // the settings as they were
  for (const k of Object.keys(localStorage)) if (!(k in saved)) localStorage.removeItem(k);
  for (const [k, v] of Object.entries(saved)) if (v != null) localStorage.setItem(k, v);
  const pass = checks.every((c) => c.ok);
  await invoke('gate_report', { report: { gate: 'self', pass, userAgent: navigator.userAgent, renderer, checks } });
}
