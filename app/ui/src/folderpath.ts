// Paths of files in the folder Explorer shows, against the relative ones a shared view or a time map holds (`day 1/run.csv`,
// always with `/`). A folder opened in a browser tab is `local-folder://runs`, and its files are `local://runs/…`.

/** What stands between the parts of a path like `path`. */
export const sep = (path: string): string => (path.includes('\\') && !path.includes('/') ? '\\' : '/');
/** What the paths of `folder`'s files start with. */
const base = (folder: string): string => folder.replace(/^local-folder:\/\//, 'local://').replace(/[\\/]$/, '') + sep(folder);

/** The file `rel` of `folder`. */
export const fileIn = (folder: string, rel: string): string => base(folder) + rel.split('/').join(sep(folder));

/** `path` relative to `folder`, or null when it isn't in it. */
export function relIn(folder: string, path: string): string | null {
  const b = base(folder);
  return folder && path.startsWith(b) ? path.slice(b.length).split(sep(folder)).join('/') : null;
}
