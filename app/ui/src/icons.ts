// Icons from the prototype (prototype/plotter.html), as SVG markup for {@html}: the same paths and stroke widths, so
// `tests/parity/icons.mjs` finds them equal. Sizes are set per use, as the prototype's CSS sets them.

const s = (body: string, extra = 'fill="none" stroke="currentColor" stroke-width="2"') => `<svg viewBox="0 0 24 24" ${extra} aria-hidden="true">${body}</svg>`;

export const ICON = {
  /** The prototype's pane grip (LV_GRIP): six dots. */
  grip: s('<circle cx="9" cy="6" r="1.5"/><circle cx="15" cy="6" r="1.5"/><circle cx="9" cy="12" r="1.5"/><circle cx="15" cy="12" r="1.5"/><circle cx="9" cy="18" r="1.5"/><circle cx="15" cy="18" r="1.5"/>', 'fill="currentColor"'),
  logo: s(
    '<path d="M4 3v17h17" stroke="var(--fg-muted)" stroke-width="1.75"/><path d="M7 14.5c1.1-4 2.2-6 3.3-6s2 6 3.3 6 2.1-4.5 3.3-4.5 1.6 1.4 2.4 2.4" stroke="var(--accent)" stroke-width="2"/>',
    'fill="none" stroke-linecap="round" stroke-linejoin="round"',
  ),
  explorer: s('<path d="M6 3h8l4 4v14H6z"/><path d="M14 3v4h4M9 12h6M9 16h6"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"'),
  live: s('<circle cx="12" cy="12" r="2.5"/><path d="M7.5 7.5a6.4 6.4 0 000 9M16.5 7.5a6.4 6.4 0 010 9M4.6 4.6a10.5 10.5 0 000 14.8M19.4 4.6a10.5 10.5 0 010 14.8"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"'),
  measure: s('<path d="M8 3v18M16 3v18M8 12h8"/><path d="M10.5 9.5L8 12l2.5 2.5M13.5 9.5L16 12l-2.5 2.5"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"'),
  settings: s('<path d="M4 6h10M18 6h2M4 12h4M12 12h8M4 18h12M20 18h0"/><circle cx="16" cy="6" r="2"/><circle cx="10" cy="12" r="2"/><circle cx="18" cy="18" r="2"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"'),
  box: s('<rect x="4" y="4" width="16" height="16" rx="1" stroke-dasharray="3 3"/>'),
  pan: s('<path d="M12 3v18M3 12h18M8 7l4-4 4 4M8 17l4 4 4-4"/>'),
  cursor: s('<path d="M8 3v18M16 3v18"/>'),
  clear: s('<path d="M8 3v8M16 3v8M8 21v-2M16 21v-2"/><path d="M9 12l6 6M15 12l-6 6"/>'),
  back: s('<path d="M9 14L4 9l5-5M4 9h11a5 5 0 010 10h-3"/>'),
  fit: s('<path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"/>'),
  check: s('<path d="M5 12.5l4.5 4.5L19 7.5"/>', 'fill="none" stroke="currentColor" stroke-width="3.5" stroke-linecap="round" stroke-linejoin="round"'),
  lock: s('<rect x="5" y="11" width="14" height="9" rx="2"/><path d="M8 11V8a4 4 0 018 0v3"/>'),
  /** The lock with its shackle open, as the prototype draws an unlocked view. */
  unlock: s('<rect x="5" y="11" width="14" height="9" rx="2"/><path d="M8 11V8a4 4 0 017.75-1.4"/>'),
  vchart: s('<path d="M4 4v16h16"/><path d="M7 15l3.5-5 3 3 4.5-6"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"'),
  /** One pane each (the selection bar): in a grid, side by side in a row, or stacked one under another. */
  eachgrid: s('<rect x="4" y="4" width="7" height="7" rx="1.5"/><rect x="13" y="4" width="7" height="7" rx="1.5"/><rect x="4" y="13" width="7" height="7" rx="1.5"/><rect x="13" y="13" width="7" height="7" rx="1.5"/>'),
  eachrow: s('<rect x="3.5" y="5" width="4.5" height="14" rx="1.25"/><rect x="9.75" y="5" width="4.5" height="14" rx="1.25"/><rect x="16" y="5" width="4.5" height="14" rx="1.25"/>'),
  eachstacked: s('<rect x="5" y="3.5" width="14" height="4.5" rx="1.25"/><rect x="5" y="9.75" width="14" height="4.5" rx="1.25"/><rect x="5" y="16" width="14" height="4.5" rx="1.25"/>'),
  /** Remove from the selected pane (the selection bar): a pane with a minus. */
  unpane: s('<rect x="3.5" y="4.5" width="17" height="15" rx="1.5"/><path d="M8.5 12h7"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"'),
  vtable: s('<rect x="3.5" y="4.5" width="17" height="15" rx="1.5"/><path d="M3.5 9.5h17M3.5 14.5h17M9.5 4.5v15"/>'),
  vboth: s('<path d="M4 3.5v8h16"/><path d="M7 9l3-3 3 2 4-4"/><rect x="3.5" y="14" width="17" height="6.5" rx="1"/><path d="M3.5 17.25h17"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"'),
  vchecks: s('<path d="M4 6h16M4 12h16M4 18h16"/><path d="M6 6l1 1 2-2M6 12l1 1 2-2M6 18l1 1 2-2"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"'),
  vgauges: s('<path d="M4 17a8 8 0 0116 0"/><path d="M12 17l4-5"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"'),
  vxy: s('<path d="M4 4v16h16"/><path d="M7 16c2-6 4-2 6-6s3-1 5-4"/><circle cx="18" cy="6" r="1.6" fill="currentColor"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"'),
  vspectrum: s('<path d="M4 4v16h16"/><path d="M7 19v-5M10 19V8M13 19v-9M16 19v-4M19 19v-2"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"'),
  vspectrogram: s('<path d="M4 4v16h16"/><path d="M8 16h3M8 12h6M13 16h6M16 12h3M8 8h2M12 8h7"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"'),
  vstats: s('<path d="M4 6h4M4 12h4M4 18h4"/><path d="M12 6h8M12 12h5M12 18h7"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"'),
  vvalues: s('<rect x="3" y="5" width="8" height="6" rx="1.2"/><rect x="13" y="5" width="8" height="6" rx="1.2"/><rect x="3" y="13" width="8" height="6" rx="1.2"/><rect x="13" y="13" width="8" height="6" rx="1.2"/>'),
  more: s('<circle cx="5" cy="12" r="1.7"/><circle cx="12" cy="12" r="1.7"/><circle cx="19" cy="12" r="1.7"/>', 'fill="currentColor"'),
  /** the top bar's ⋯ */
  moreBar: s('<circle cx="5" cy="12" r="1.6"/><circle cx="12" cy="12" r="1.6"/><circle cx="19" cy="12" r="1.6"/>', 'fill="currentColor"'),
  file: s('<path d="M6 3h8l4 4v14H6z"/><path d="M14 3v4h4"/>'),
  /** a tab's menu */
  chevron: s('<path d="M6 9l6 6 6-6"/>', 'fill="none" stroke="currentColor" stroke-width="2.4"'),
  /** everywhere else: folds (turned -90° when shut), the view button, Add pane's kinds, the folder button */
  chev: s('<path d="M6 9l6 6 6-6"/>', 'fill="none" stroke="currentColor" stroke-width="2.5"'),
  play: s('<path d="M8 5v14l11-7z"/>', 'fill="currentColor"'),
  pause: s('<path d="M7 5h4v14H7zM13 5h4v14h-4z"/>', 'fill="currentColor"'),
  close: s('<path d="M6 6l12 12M18 6L6 18"/>', 'fill="none" stroke="currentColor" stroke-width="2.4"'),
  folder: s('<path d="M3 7h6l2 2h10v10H3z"/>'),
  expand: s('<path d="M7 15l5 5 5-5M7 9l5-5 5 5"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"'),
  collapse: s('<path d="M7 20l5-5 5 5M7 4l5 5 5-5"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"'),
  /** A pane's Duplicate and Split, as the prototype's */
  dup: s('<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V5.5A1.5 1.5 0 0014.5 4h-9A1.5 1.5 0 004 5.5v9A1.5 1.5 0 005.5 16H8"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"'),
  split: s('<rect x="3" y="4" width="18" height="16" rx="2"/><path d="M12 4v16"/>', 'fill="none" stroke="currentColor" stroke-width="2"'),
  /** Export: a tray with an arrow out of it */
  export: s('<path d="M12 15V3M7 8l5-5 5 5M5 13v6a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-6"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"'),
  /** Explorer: list only the open files (a funnel) */
  onlyOpen: s('<path d="M4 5h16l-6 7.5V18l-4 2v-7.5z"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"'),
  /** move a sidebar panel to the other side */
  swap: s('<path d="M4 8h14l-3-3M20 16H6l3 3"/>'),
  events: s('<path d="M5 21V4M5 4h11l-2 4 2 4H5"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"'),
  checks: s('<path d="M9 11l2.5 2.5L16 9"/><path d="M12 3l7 3v5c0 4.5-3 8.5-7 10-4-1.5-7-5.5-7-10V6z"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"'),
  layout: s('<rect x="3.5" y="4.5" width="17" height="15" rx="1.5"/><path d="M3.5 11h17M12 11v8.5"/>', 'fill="none" stroke="currentColor" stroke-width="2"'),
  pin: s('<path d="M9 4h6l-1 6 3 3H7l3-3zM12 13v7"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"'),
  note: s('<path d="M5 4h14v16H5z"/><path d="M8.5 9h7M8.5 12.5h7M8.5 16h4"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"'),
  edit: s('<path d="M4 20h4L19 9l-4-4L4 16z"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"'),
  plus: s('<path d="M12 5v14M5 12h14"/>', 'fill="none" stroke="currentColor" stroke-width="2.2"'),
  /** Explorer's add-the-shown-channels */
  add: s('<path d="M12 5v14M5 12h14"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"'),
  /** Explorer's categories on/off */
  cats: s('<path d="M4 5h6M4 12h0M8 12h12M8 19h12M7 5v14"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"'),
  /** the top bar's Remove every channel and Remove every pane */
  clearChannels: s('<path d="M3 17l5-6 4 4 3-4"/><path d="M15 15l6 6M21 15l-6 6"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"'),
  removePanes: s('<rect x="3" y="4" width="18" height="6" rx="1"/><path d="M3 15h7M3 19h7"/><path d="M15 14l6 6M21 14l-6 6"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"'),
  /** a folder's session on the start page */
  session: s('<path d="M3.5 12a8.5 8.5 0 102.5-6"/><path d="M3 3.5V8h4.5"/><path d="M12 7.5V12l3 2"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"'),
  trash: s('<path d="M5 7h14M10 7V4h4v3M7 7l1 13h8l1-13"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round"'),
  open: s('<path d="M6 3h8l4 4v14H6z"/><path d="M14 3v4h4M12 11v6M9 14l3 3 3-3"/>', 'fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round" stroke-linecap="round"'),
};

import { cfg } from './share.svelte';
import { settings } from './settings.svelte';
import { sanitizeSvg } from './widgets';

/** The icons you can pick: yours, then the folder's that you don't have by name. */
export const iconList = (): { name: string; svg: string }[] => [...settings.userIcons, ...cfg.icons.filter((i) => !settings.userIcons.some((u) => u.name === i.name))];

/** An icon by name as markup sized for a button or a chip (the SVG made safe), or '' for none. */
export function userIcon(name: string | undefined, size = 14): string {
  const found = name ? iconList().find((i) => i.name === name) : undefined;
  return found ? sanitizeSvg(found.svg).replace('<svg', `<svg width="${size}" height="${size}"`) : '';
}
