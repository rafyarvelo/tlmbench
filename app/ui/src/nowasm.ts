// The core runs as WebAssembly in browser-only mode and in an HTML export. A browser can have it turned off: Chrome's
// "Don't allow sites to use the V8 optimizer" (Settings › Privacy and security › Security › Manage V8 security, or an
// administrator's policy) and Safari's Lockdown Mode both leave `WebAssembly` undefined. The page then says so in place of
// a blank page and a ReferenceError (owner, Nov 30, Chrome).

/** True when the page can't run the core: it has shown why, and the caller stops. */
export function showNoWasm(): boolean {
  if (typeof WebAssembly !== 'undefined') return false;
  const p = document.createElement('p');
  p.id = 'noWasm';
  p.textContent =
    'TelemetryBench needs WebAssembly, and this browser has it turned off for this site. In Chrome: Settings › Privacy and security › Security › Manage V8 security, and allow this site to use the V8 optimizer (or ask whoever manages this browser). Safari turns it off in Lockdown Mode. Then reload the page.';
  document.body.replaceChildren(p);
  document.body.style.cssText = 'font:13px/1.5 system-ui,sans-serif;max-width:60ch;margin:12vh auto;padding:0 16px';
  return true;
}
