// The library kinds the Server → Library form offers: exactly the ones
// the server accepts (`LIBRARY_KINDS` in crates/server/src/libraries.rs,
// the `libraries.kind` CHECK), in its order. `tests/libraryKinds.test.mjs`
// holds this list to the server's. Review/fix loop (LTV10 discrepancy 1):
// "Mixed", which the server refuses, is gone and Live TV is offered.

export type LibraryKindOption = {
  value: string;
  label: string;
  /** Live TV and radio libraries have no root folders (LTV1, LTV10). */
  noFolders: boolean;
};

export const LIBRARY_KIND_OPTIONS: LibraryKindOption[] = [
  { value: 'movies', label: 'Movies', noFolders: false },
  { value: 'shows', label: 'Shows', noFolders: false },
  { value: 'audiobooks', label: 'Audiobooks', noFolders: false },
  // Sullivan finding A: accepted, but not catalogued yet; a scan says so.
  { value: 'ebooks', label: 'Ebooks (not catalogued yet)', noFolders: false },
  { value: 'music', label: 'Music (not catalogued yet)', noFolders: false },
  { value: 'podcasts', label: 'Podcasts', noFolders: false },
  { value: 'livetv', label: 'Live TV (no folders)', noFolders: true },
  { value: 'radio', label: 'Radio (no folders)', noFolders: true },
];

/** Whether a library of this kind takes no root folders. */
export function kindHasNoFolders(kind: string): boolean {
  return LIBRARY_KIND_OPTIONS.some((k) => k.value === kind && k.noFolders);
}
