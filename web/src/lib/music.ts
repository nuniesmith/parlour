// Music (D147): the API's shapes and the play queue's rules, kept free of
// the DOM and of imports so `npm test` can run them under plain Node.

export interface ArtistRef {
  id: string;
  name: string;
}

export interface Album {
  id: string;
  library_id: string;
  title: string;
  artists: ArtistRef[];
  year: number | null;
  genres: string[];
  has_cover: boolean;
  track_count: number;
  duration_ms: number;
  is_favorite: boolean;
}

export interface Track {
  id: string;
  library_id: string;
  album_id: string;
  album: string;
  title: string;
  artists: ArtistRef[];
  disc: number | null;
  number: number | null;
  has_cover: boolean;
  is_favorite: boolean;
  play_count: number;
  file_id: string;
  duration_ms: number | null;
  content_type: string;
  stream_url: string;
  /** How far to turn the song down, in dB, so that songs sound equally
   *  loud (D152): among other albums' songs, and along with its album.
   *  Null until the server has measured it. */
  gain_db: number | null;
  album_gain_db: number | null;
  /** Null in search, which doesn't know the player: such a song is asked
   *  for again before it plays. */
  plan: { action: string } | null;
}

export interface AlbumDetail extends Album {
  tracks: Track[];
}

export interface Artist {
  id: string;
  name: string;
  album_count: number;
  cover_item_id: string | null;
}

export interface ArtistDetail {
  id: string;
  name: string;
  albums: Album[];
  appears_on: Album[];
}

export interface MusicHits {
  artists: Artist[];
  albums: Album[];
  tracks: Track[];
}

export const artistNames = (artists: ArtistRef[]) => artists.map((a) => a.name).join(', ');

/** A song in the queue. The same song can be in it twice, so each place
 *  has its own key. `at` is when the server handed out its address. */
export interface Entry {
  key: number;
  track: Track;
  at: number;
}

export type Repeat = 'off' | 'all' | 'one';

export interface Queue {
  entries: Entry[];
  index: number;
  /** The order before it was shuffled; null while it isn't. */
  unshuffled: Entry[] | null;
}

export const NO_QUEUE: Queue = { entries: [], index: 0, unshuffled: null };

let lastKey = 0;
const entriesOf = (tracks: Track[], at: number): Entry[] =>
  tracks.map((track) => ({ key: ++lastKey, track, at }));

function mixed<T>(list: T[], random: () => number): T[] {
  const out = [...list];
  for (let i = out.length - 1; i > 0; i--) {
    const j = Math.floor(random() * (i + 1));
    [out[i], out[j]] = [out[j], out[i]];
  }
  return out;
}

/** A queue of `tracks` that starts at the one at `index`. Shuffled, that
 *  one still comes first; without an index any of them may. */
export function queueOf(
  tracks: Track[],
  index: number | null,
  shuffle: boolean,
  now: number,
  random: () => number = Math.random,
): Queue {
  const entries = entriesOf(tracks, now);
  if (!shuffle) return { entries, index: index ?? 0, unshuffled: null };
  const first = index === null ? [] : [entries[index]];
  const rest = entries.filter((_, i) => i !== index);
  return { entries: [...first, ...mixed(rest, random)], index: 0, unshuffled: entries };
}

/** Shuffle what is still to come, or put the queue back in its own order.
 *  The song playing stays the song playing. */
export function setShuffle(q: Queue, on: boolean, random: () => number = Math.random): Queue {
  if (on === (q.unshuffled !== null)) return q;
  if (on) {
    const heard = q.entries.slice(0, q.index + 1);
    const rest = mixed(q.entries.slice(q.index + 1), random);
    return { entries: [...heard, ...rest], index: q.index, unshuffled: q.entries };
  }
  const entries = q.unshuffled ?? q.entries;
  const key = q.entries[q.index]?.key;
  return { entries, index: Math.max(0, entries.findIndex((e) => e.key === key)), unshuffled: null };
}

/** Add songs after the one playing, or at the end. */
export function added(q: Queue, tracks: Track[], where: 'next' | 'last', now: number): Queue {
  const more = entriesOf(tracks, now);
  const into = (list: Entry[], after: number) =>
    where === 'last' ? [...list, ...more] : [...list.slice(0, after + 1), ...more, ...list.slice(after + 1)];
  const key = q.entries[q.index]?.key;
  return {
    entries: into(q.entries, q.entries.length ? q.index : -1),
    index: q.index,
    unshuffled: q.unshuffled && into(q.unshuffled, q.unshuffled.findIndex((e) => e.key === key)),
  };
}

/** Take a song out. The one playing can't be taken out. */
export function removed(q: Queue, key: number): Queue {
  const at = q.entries.findIndex((e) => e.key === key);
  if (at < 0 || at === q.index) return q;
  return {
    entries: q.entries.filter((e) => e.key !== key),
    index: at < q.index ? q.index - 1 : q.index,
    unshuffled: q.unshuffled && q.unshuffled.filter((e) => e.key !== key),
  };
}

/** Where to go when a song ended, or when the listener pressed Next
 *  (`ended` false); null at the end of the queue. "Repeat one" is about
 *  songs that end: Next still moves on. */
export function following(q: Queue, repeat: Repeat, ended: boolean): number | null {
  if (q.entries.length === 0) return null;
  if (repeat === 'one' && ended) return q.index;
  if (q.index + 1 < q.entries.length) return q.index + 1;
  return repeat === 'off' ? null : 0;
}

/** How far to turn the current song down, in dB. A song next to another of
 *  its album takes the album's gain, so the album keeps its own balance. */
export function gainOf(q: Queue): number {
  const album = (at: number) => q.entries[at]?.track.album_id;
  const track = q.entries[q.index]?.track;
  if (!track) return 0;
  const along =
    q.unshuffled === null &&
    (album(q.index - 1) === track.album_id || album(q.index + 1) === track.album_id);
  return (along ? track.album_gain_db : null) ?? track.gain_db ?? 0;
}

/** The formats this browser plays beyond the web profile's, as the API's
 *  `plays` names them. */
export function testedFormats(canPlay: (type: string) => string): string {
  return [
    ['flac', 'audio/flac'],
    ['opus', 'audio/ogg; codecs="opus"'],
    ['vorbis', 'audio/ogg; codecs="vorbis"'],
  ]
    .filter(([, type]) => canPlay(type) !== '')
    .map(([name]) => name)
    .join(',');
}
