// Radio (LTV10): the station page's rules, kept free of the DOM and of
// imports so `npm test` can run them under plain Node.
//
// A station is a live channel with no picture (LTV6's runner, D44): it
// plays on the station page itself, in a player bar, and like any live
// channel it has none of the item player's machinery and keeps no
// position. What it is playing comes from its stream's ICY title, which
// the server reads while someone listens.

/** How often the player bar asks what the station is playing. */
export const NOW_PLAYING_POLL_MS = 10_000;

/** How often a progress report keeps the session in Now Playing. */
export const PROGRESS_MS = 10_000;

/** A failed station is asked for again at most this often (LTV7
 *  reading 12's rule, for the live player). */
export const RESTART_GAP_MS = 60_000;

/** What the rules read of a station. */
export interface StationLike {
  name: string;
  group: string | null;
  favourite: boolean;
}

/** The groups the stations name, each once, sorted. */
export function stationGroups(stations: readonly StationLike[]): string[] {
  const groups = new Set<string>();
  for (const s of stations) if (s.group) groups.add(s.group);
  return [...groups].sort((a, b) => a.localeCompare(b));
}

/** The page's two lists, in the server's order (channel order):
 *  the starred stations, then every station. `group` ('' for all)
 *  narrows both. */
export function stationSections<T extends StationLike>(
  stations: readonly T[],
  group: string,
): { favourites: T[]; all: T[] } {
  const all = stations.filter((s) => !group || s.group === group);
  return { favourites: all.filter((s) => s.favourite), all };
}

/** The title to show, or null for none (blank titles say nothing). */
export function nowPlayingText(np: { title: string | null } | null | undefined): string | null {
  const t = np?.title?.trim();
  return t ? t : null;
}

/** Whether a failed station may be asked for again now. */
export function mayRestart(lastRestart: number, now: number): boolean {
  return now - lastRestart >= RESTART_GAP_MS;
}

/** What the page says when playback-info refuses a station. */
export function refusalText(status: number, error: string | null): string {
  if (status === 422) return `This station can't play in your browser. ${error ?? ''}`.trim();
  if (status === 404) return 'This station isn’t available.';
  return error ?? 'The station could not be started.';
}

/** Now Playing's line for a live session, by its library's kind
 *  (review/fix loop, LTV10 discrepancy 2): a station is listened to,
 *  a TV channel watched. */
export function liveSessionLine(libraryKind: string | null | undefined): string {
  return libraryKind === 'radio' ? 'Listening · radio' : 'Watching · live TV';
}

/** Where Now Playing's card links for a live session: the admin page
 *  that manages it. */
export function liveSessionHref(libraryKind: string | null | undefined): string {
  return libraryKind === 'radio' ? '/admin/livetv/radio' : '/admin/livetv/channels';
}
