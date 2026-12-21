// R21-02: the folder choices an import is checked and applied with,
// kept free of the DOM and of imports so `npm test` can run it under
// plain Node. Apply must send exactly what the last successful check
// reported on, so both sides compare in one normal form.

export type ImportOptions = { library_paths: Record<string, string[]> };

/** The options for the folders typed on the page: one path per line,
 *  blank lines and surrounding spaces dropped, libraries left empty
 *  omitted, keys in a fixed order. */
export function importOptions(folders: Record<string, string | undefined>): ImportOptions {
  const library_paths: Record<string, string[]> = {};
  for (const name of Object.keys(folders).sort()) {
    const paths = (folders[name] ?? '')
      .split('\n')
      .map((p) => p.trim())
      .filter(Boolean);
    if (paths.length) library_paths[name] = paths;
  }
  return { library_paths };
}

/** Whether two option sets would import the same thing. */
export function sameOptions(a: ImportOptions, b: ImportOptions): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}
