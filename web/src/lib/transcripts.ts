// P2.0-2: podcast transcripts, as the episode and search pages use them.

/** One transcript of an episode, as the episode lists it. */
export interface ListedTranscript {
  id: string;
  language: string | null;
  kind: 'captions' | 'transcript';
  /** The server has fetched it. */
  ready: boolean;
  /** Its passages say when they are spoken. */
  timed: boolean;
}

export interface Passage {
  start_ms: number | null;
  end_ms: number | null;
  speaker: string | null;
  text: string;
}

/** `GET /api/v1/podcast-transcripts/{id}`. */
export interface TranscriptText {
  id: string;
  episode_id: string;
  passages: Passage[];
}

/** A row of `GET /api/v1/podcasts/transcript-search`. */
export interface TranscriptHit {
  episode_id: string;
  podcast_id: string;
  show_title: string;
  artwork_url: string | null;
  title: string;
  published_at: string | null;
  transcript_id: string;
  passage: number;
  start_ms: number | null;
  speaker: string | null;
  mentions: number;
  snippet: { text: string; hit: boolean }[];
}

/** The passage being spoken at `ms`: the last timed one that has started.
 *  -1 before the first, and when none is timed. */
export function passageAt(passages: Pick<Passage, 'start_ms'>[], ms: number): number {
  let found = -1;
  for (let i = 0; i < passages.length; i++) {
    const start = passages[i].start_ms;
    if (start === null) continue;
    if (start > ms) break;
    found = i;
  }
  return found;
}

/** Which transcript to open: the one asked for, else one in the
 *  reader's language, else the first. */
export function pickTranscript(
  list: ListedTranscript[],
  wanted: string | null,
  languages: readonly string[],
): ListedTranscript | null {
  const ready = list.filter((t) => t.ready);
  const base = (tag: string | null) => (tag ?? '').toLowerCase().split('-')[0];
  const asked = ready.find((t) => t.id === wanted);
  if (asked) return asked;
  for (const language of languages) {
    const match = ready.find((t) => base(t.language) === base(language));
    if (match) return match;
  }
  return ready[0] ?? null;
}

/** The episode page, opened at what a search found. */
export function hitHref(hit: TranscriptHit): string {
  const to = new URLSearchParams({
    transcript: hit.transcript_id,
    passage: String(hit.passage),
  });
  if (hit.start_ms !== null) to.set('t', String(hit.start_ms));
  return `/episode/${hit.episode_id}?${to}`;
}
