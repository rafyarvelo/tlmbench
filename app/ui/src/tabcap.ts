/** How wide a tab's name may make its tab when the strip is crowded: a file's tab, and a layout's, which names its file too. */
export const TAB_MAX = 220;
export const LAYOUT_TAB_MAX = 300;

/** How far tabs may grow past those widths, so that no name is cut while there is room beside the strip: the widest cap at
 *  which every tab still fits. `natural`: each tab's width with its whole name; `base`: the most it takes in a crowded
 *  strip; `room`: what the strip can have. 0 when there is nothing to give; `over`: they don't fit even then, so they
 *  scroll (`most`: what a crowded strip can have, when that is more than names may grow into). */
export function tabCap(natural: number[], base: number[], room: number, most = room): { cap: number; over: boolean } {
  const total = (cap: number) => natural.reduce((sum, w, k) => sum + Math.min(w, Math.max(base[k], cap)), 0);
  if (total(0) >= room) return { cap: 0, over: total(0) > most };
  let [cap, hi] = [0, Math.max(0, ...natural.map(Math.ceil))];
  while (cap < hi) {
    const mid = Math.ceil((cap + hi) / 2);
    if (total(mid) <= room) cap = mid;
    else hi = mid - 1;
  }
  return { cap, over: false };
}
