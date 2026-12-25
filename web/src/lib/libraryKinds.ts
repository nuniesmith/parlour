// The library kinds the Server → Library form offers: exactly the ones
// the server accepts (`LIBRARY_KINDS` in crates/server/src/libraries.rs,
// the `libraries.kind` CHECK), in its order. `tests/libraryKinds.test.mjs`
// holds this list to the server's. Review/fix loop (LTV10 discrepancy 1):
// "Mixed", which the server refuses, is gone and Live TV is offered.

import type { IconName } from './icons';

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
  { value: 'music', label: 'Music', noFolders: false },
  { value: 'podcasts', label: 'Podcasts', noFolders: false },
  { value: 'livetv', label: 'Live TV (no folders)', noFolders: true },
  { value: 'radio', label: 'Radio (no folders)', noFolders: true },
];

/** Whether a library of this kind takes no root folders. */
export function kindHasNoFolders(kind: string): boolean {
  return LIBRARY_KIND_OPTIONS.some((k) => k.value === kind && k.noFolders);
}

/** A library's icon and colour, the same as in the phone apps. */
const LOOKS: Record<string, { icon: IconName; colour: string }> = {
  movies: { icon: 'film', colour: '#6b4a34' },
  shows: { icon: 'tv', colour: '#35506b' },
  audiobooks: { icon: 'book', colour: '#5c4a6e' },
  ebooks: { icon: 'book', colour: '#5c4a6e' },
  music: { icon: 'note', colour: '#2f5f57' },
  podcasts: { icon: 'microphone', colour: '#6e3f55' },
  livetv: { icon: 'signal', colour: '#4b5a35' },
  radio: { icon: 'radio', colour: '#6a5a2e' },
};

export const kindLook = (kind: string) => LOOKS[kind] ?? LOOKS.movies;

const COUNTED: Record<string, [string, string]> = {
  movies: ['film', 'films'],
  shows: ['show', 'shows'],
  podcasts: ['show', 'shows'],
  music: ['album', 'albums'],
  livetv: ['channel', 'channels'],
  radio: ['station', 'stations'],
};

/** What a library holds, in a few words: "130 films". */
export function countLabel(kind: string, count: number): string {
  const [one, many] = COUNTED[kind] ?? ['book', 'books'];
  return `${count.toLocaleString()} ${count === 1 ? one : many}`;
}
