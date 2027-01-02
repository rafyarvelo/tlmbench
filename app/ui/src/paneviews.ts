// The views a pane can have, and how the settings keep the ones that 1.1.0 doesn't have. 1.1.0 takes the panes in its settings as
// they are and can't draw one whose view it doesn't know, and both versions share one settings folder: there, a Spectrogram
// pane is a chart with a mark beside it. Nothing here touches the page.

export const PANE_MODES = ['chart', 'table', 'both', 'values', 'spectrum', 'spectrogram', 'checks', 'gauges', 'xy', 'cv', 'stats'] as const;
export type PaneMode = (typeof PANE_MODES)[number];

/** The mark: `spectrogram: 'mode'` where the view was `mode: 'spectrogram'` (`'view'` in a saved layout's pane). */
const MARK = 'spectrogram';
const isPane = (v: unknown): v is Record<string, unknown> => !!v && typeof v === 'object' && Array.isArray((v as { channels?: unknown }).channels);
const keyOf = (p: Record<string, unknown>): 'mode' | 'view' | null => ('mode' in p ? 'mode' : 'view' in p ? 'view' : null);

/** `v` as the settings' text. */
export const settingsText = (v: unknown): string =>
  JSON.stringify(v, (_k, x) => {
    const key = isPane(x) ? keyOf(x) : null;
    if (!key || x[key] !== 'spectrogram') return x;
    // in its place, so that the text of settings that didn't change stays the same
    return Object.fromEntries(Object.entries(x).map(([k, y]) => (k === key ? [MARK, key] : [k, y])));
  });

/** The settings in `text`: a pane with a view that this version doesn't know (a later one's) is a chart. */
export const settingsFrom = (text: string): Record<string, unknown> =>
  JSON.parse(text, (_k, x) => {
    if (!isPane(x)) return x;
    const key = keyOf(x);
    const mark = x[MARK];
    if (key) {
      // 1.1.0 gave it another view since
      delete x[MARK];
      if (!(PANE_MODES as readonly unknown[]).includes(x[key])) delete x[key];
      return x;
    }
    if (mark !== 'mode' && mark !== 'view') return x;
    return Object.fromEntries(Object.entries(x).map(([k, y]) => (k === MARK ? [mark, 'spectrogram'] : [k, y])));
  });
