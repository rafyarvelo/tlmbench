// Focus stays in an open dialog (audit, Dec 11): Tab and Shift+Tab go round its controls and never reach the window
// behind its scrim. One rule for every dialog marked `aria-modal="true"`; popovers (an axis's, the trigger's) aren't.

const FOCUSABLE = 'a[href], button, input, select, textarea, iframe, [tabindex]';

/** The dialog that has the keyboard: the one holding the focus, else the last one opened (the topmost). */
function topDialog(): HTMLElement | null {
  const open = [...document.querySelectorAll<HTMLElement>('[role="dialog"][aria-modal="true"]')].filter((d) => d.getClientRects().length);
  return open.find((d) => d.contains(document.activeElement)) ?? open.at(-1) ?? null;
}

/** What Tab stops at in `d`, in order: enabled, shown, not taken out of the order. */
function stops(d: HTMLElement): HTMLElement[] {
  const all = [...d.querySelectorAll<HTMLElement>(FOCUSABLE)].filter((e) => !(e as HTMLButtonElement).disabled && e.tabIndex >= 0 && e.getClientRects().length > 0);
  // a radio group is one stop: its checked radio, else its first
  return all.filter((e) => {
    if (!(e instanceof HTMLInputElement) || e.type !== 'radio' || !e.name) return true;
    const group = all.filter((r): r is HTMLInputElement => r instanceof HTMLInputElement && r.type === 'radio' && r.name === e.name);
    return e.checked || (!group.some((r) => r.checked) && group[0] === e);
  });
}

let tabbing: { back: boolean; at: number } | null = null;

/** A window keydown (capture): Tab past either end of the open dialog wraps round; from outside it, it goes in. */
export function holdFocus(e: KeyboardEvent): void {
  if (e.key !== 'Tab' || e.defaultPrevented || e.altKey || e.ctrlKey || e.metaKey) return;
  const d = topDialog();
  if (!d) return;
  tabbing = { back: e.shiftKey, at: performance.now() };
  const list = stops(d);
  const at = document.activeElement as HTMLElement | null;
  if (!list.length) {
    e.preventDefault();
    return;
  }
  const first = list[0];
  const last = list[list.length - 1];
  if (!at || !d.contains(at)) {
    e.preventDefault();
    (e.shiftKey ? last : first).focus();
  } else if (!e.shiftKey && at === last) {
    e.preventDefault();
    first.focus();
  } else if (e.shiftKey && at === first) {
    e.preventDefault();
    last.focus();
  }
}

/** A window focusin (capture): Tab that got out of the dialog anyway (an order the list above didn't foresee) is put
 *  back at the end it left by. */
export function keepFocus(e: FocusEvent): void {
  if (!tabbing || performance.now() - tabbing.at > 200) return;
  const d = topDialog();
  const t = e.target as Node | null;
  if (!d || !t || d.contains(t)) return;
  const list = stops(d);
  (tabbing.back ? list.at(-1) : list[0])?.focus();
}
