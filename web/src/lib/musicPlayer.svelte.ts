// The music player (D147). One for the whole app, outside the pages, so
// music plays on from page to page. `MusicBar.svelte` shows it; the
// queue's rules are in `music.ts`.
//
// - A song the browser can't open comes as the server's AAC copy, whose
//   address answers 503 until it is made. The next song's copy is asked
//   for as each song starts.
// - A song's address works for 6 hours; an older one is asked for again.
// - Starting any other sound or video in the page pauses the music, and
//   the music pauses that.

import { api } from './api';
import { dropMediaKeys, hasMediaKeys, takeMediaKeys } from './mediaKeys.svelte';
import {
  added,
  artistNames,
  following,
  gainOf,
  NO_QUEUE,
  queueOf,
  removed,
  setShuffle,
  testedFormats,
  type Entry,
  type Queue,
  type Repeat,
  type Track,
} from './music';
import { deviceLabel, posterUrl } from './types';

const REPORT_EVERY_MS = 15_000;
/** Ask for a new address this long after the last one. */
const FRESH_FOR_MS = 5 * 60 * 60_000;
const VOLUME_KEY = 'parlour.music.volume';
const LEVEL_KEY = 'parlour.music.level';

interface Playback {
  track: Track;
  id: string | null;
  opened: Promise<void>;
}

const me = Symbol('music');

/** `client=` and `plays=` for the music routes. */
export function playerQuery(): string {
  const probe = document.createElement('audio');
  const plays = testedFormats((type) => probe.canPlayType(type));
  return `client=web&plays=${encodeURIComponent(plays)}`;
}

function savedVolume(): number {
  try {
    const kept = localStorage.getItem(VOLUME_KEY);
    const value = kept === null ? 1 : Number(kept);
    return value >= 0 && value <= 1 ? value : 1;
  } catch {
    return 1;
  }
}

function savedLevel(): boolean {
  try {
    return localStorage.getItem(LEVEL_KEY) !== 'off';
  } catch {
    return true;
  }
}

class MusicPlayer {
  queue = $state.raw<Queue>(NO_QUEUE);
  repeat = $state<Repeat>('off');
  /** What the listener wants: playing, or paused. */
  playing = $state(false);
  position = $state(0);
  duration = $state(0);
  volume = $state(savedVolume());
  /** Songs are turned down to sound equally loud (D152). */
  level = $state(savedLevel());
  /** Waiting for the server's copy of the song. */
  preparing = $state(false);
  problem = $state<string | null>(null);
  /** Likes changed since the lists on screen were loaded. */
  #likes = $state<Record<string, boolean>>({});

  current = $derived<Entry | null>(this.queue.entries[this.queue.index] ?? null);
  shuffled = $derived(this.queue.unshuffled !== null);

  #audio: HTMLAudioElement | null = null;
  #seq = 0;
  #retried = false;
  /** The song's gain in dB, settled when it starts. */
  #gain = 0;
  #session: Playback | null = null;
  #timer: ReturnType<typeof setInterval> | null = null;

  // --------------------------------------------------------- the queue

  play(tracks: Track[], index: number | null = 0, shuffle = false): void {
    if (tracks.length === 0) return;
    this.queue = queueOf(tracks, index, shuffle, Date.now());
    this.#retried = false;
    this.#load(true);
  }

  add(tracks: Track[], where: 'next' | 'last'): void {
    if (this.queue.entries.length === 0) return this.play(tracks);
    this.queue = added(this.queue, tracks, where, Date.now());
    this.#prepareNext();
  }

  remove(key: number): void {
    this.queue = removed(this.queue, key);
  }

  jump(key: number): void {
    const index = this.queue.entries.findIndex((e) => e.key === key);
    if (index >= 0) this.#go(index);
  }

  next(): void {
    const index = following(this.queue, this.repeat, false);
    if (index !== null) this.#go(index);
  }

  /** The song's start, or the song before when it has only just begun. */
  previous(): void {
    if (this.position > 3000 || this.queue.index === 0) this.seek(0);
    else this.#go(this.queue.index - 1);
  }

  toggleShuffle(): void {
    this.queue = setShuffle(this.queue, !this.shuffled);
    this.#prepareNext();
  }

  cycleRepeat(): void {
    this.repeat = this.repeat === 'off' ? 'all' : this.repeat === 'all' ? 'one' : 'off';
  }

  toggle(): void {
    if (this.playing) this.pause();
    else if (this.problem || !this.#audio?.src) {
      this.#retried = false;
      this.#load(true, this.position);
    } else this.#start();
  }

  pause(): void {
    this.playing = false;
    this.#audio?.pause();
  }

  seek(ms: number): void {
    if (!this.#audio?.src) return;
    this.position = ms;
    this.#audio.currentTime = ms / 1000;
  }

  setVolume(value: number): void {
    this.volume = value;
    this.#setLoudness();
    try {
      localStorage.setItem(VOLUME_KEY, String(value));
    } catch {
      // Private windows may refuse; it still holds for this visit.
    }
  }

  setLevel(on: boolean): void {
    this.level = on;
    this.#setLoudness();
    try {
      localStorage.setItem(LEVEL_KEY, on ? 'on' : 'off');
    } catch {
      // As for the volume.
    }
  }

  #setLoudness(): void {
    if (this.#audio) this.#audio.volume = this.volume * (this.level ? 10 ** (this.#gain / 20) : 1);
  }

  /** Stop, and take the bar away. */
  close(): void {
    this.#seq++;
    this.#endSession();
    this.playing = false;
    this.preparing = false;
    this.problem = null;
    this.queue = NO_QUEUE;
    this.#unload();
    dropMediaKeys(me);
  }

  /** Another profile, or nobody, is using the app now. */
  forget(): void {
    this.close();
    this.#likes = {};
  }

  // ------------------------------------------------------------- likes

  liked(item: { id: string; is_favorite: boolean }): boolean {
    return this.#likes[item.id] ?? item.is_favorite;
  }

  async toggleLike(item: { id: string; is_favorite: boolean }): Promise<void> {
    const was = this.liked(item);
    this.#likes[item.id] = !was;
    const { status } = await api(`/api/v1/items/${item.id}/mark`, {
      method: 'POST',
      body: JSON.stringify({ favorite: !was }),
    });
    if (status < 200 || status >= 300) this.#likes[item.id] = was;
  }

  // ----------------------------------------------------------- playing

  #element(): HTMLAudioElement {
    if (this.#audio) return this.#audio;
    const audio = new Audio();
    audio.addEventListener('timeupdate', () => {
      if (audio.ended || !audio.src) return;
      this.position = Math.round(audio.currentTime * 1000);
      if (!audio.paused) this.#openSession();
    });
    audio.addEventListener('durationchange', () => {
      if (Number.isFinite(audio.duration)) this.duration = Math.round(audio.duration * 1000);
    });
    audio.addEventListener('playing', () => {
      this.playing = true;
      this.#openSession();
    });
    // The system can pause it: a call, or headphones pulled out.
    audio.addEventListener('pause', () => {
      if (!audio.ended && audio.src) this.playing = false;
    });
    audio.addEventListener('ended', () => this.#ended());
    audio.addEventListener('error', () => {
      if (audio.src) void this.#failed();
    });
    // Media events don't bubble, but they can be caught on the way down.
    // This element isn't in the document, so these are other players, and
    // the system's keys are theirs from now on, also after paused music.
    document.addEventListener(
      'play',
      () => {
        if (this.playing) this.pause();
        dropMediaKeys(me);
      },
      true,
    );
    window.addEventListener('pagehide', () => this.#endSession(true));
    this.#audio = audio;
    return audio;
  }

  #unload(): void {
    if (!this.#audio) return;
    this.#audio.pause();
    this.#audio.removeAttribute('src');
    this.#audio.load();
  }

  #go(index: number): void {
    this.#endSession();
    this.queue = { ...this.queue, index };
    this.#retried = false;
    this.#load(true);
  }

  #ended(): void {
    this.position = this.duration;
    this.#endSession();
    const index = following(this.queue, this.repeat, true);
    if (index !== null) return this.#go(index);
    // Play starts the last song again.
    this.playing = false;
  }

  #start(): void {
    const audio = this.#element();
    for (const other of document.querySelectorAll<HTMLMediaElement>('audio, video')) other.pause();
    takeMediaKeys(me);
    this.playing = true;
    audio.play().catch((e: unknown) => {
      // Refused without a click; a failed source is the error event's.
      if (e instanceof DOMException && e.name === 'NotAllowedError') this.playing = false;
    });
  }

  /** Put the current song in the player. Nothing is waited for when its
   *  address is ready, because a browser may only start sound while it
   *  handles the click. */
  #load(play: boolean, from = 0): void {
    const entry = this.current;
    if (!entry) return;
    const seq = ++this.#seq;
    this.#endSession();
    this.problem = null;
    this.position = from;
    this.duration = entry.track.duration_ms ?? 0;
    this.playing = play;
    this.preparing = false;
    this.#element();
    if (this.#ready(entry)) this.#open(entry.track, from);
    else {
      this.#unload();
      void this.#prepare(entry, seq, from);
    }
  }

  #ready(entry: Entry): boolean {
    return (
      entry.track.plan?.action === 'DirectPlay' && Date.now() - entry.at < FRESH_FOR_MS
    );
  }

  #open(track: Track, from: number): void {
    const audio = this.#element();
    this.#gain = gainOf(this.queue);
    this.#setLoudness();
    audio.src = track.stream_url;
    if (from > 0) audio.currentTime = from / 1000;
    if (this.playing) this.#start();
    this.#prepareNext();
  }

  /** Ask for a new address when needed, then wait for a copy. */
  async #prepare(entry: Entry, seq: number, from: number): Promise<void> {
    this.preparing = true;
    const fresh = await this.#fresh(entry);
    const ok = fresh && (await this.#waitForCopy(fresh.track, () => seq === this.#seq));
    if (seq !== this.#seq) return;
    this.preparing = false;
    if (fresh && ok) this.#open(fresh.track, from);
    else this.#giveUp(entry.track);
  }

  #giveUp(track: Track): void {
    this.playing = false;
    this.problem = `“${track.title}” can't be played right now.`;
    this.#endSession();
  }

  async #fresh(entry: Entry): Promise<Entry | null> {
    if (entry.track.plan && Date.now() - entry.at < FRESH_FOR_MS) return entry;
    const { data } = await api<Track[]>(
      `/api/v1/music/tracks?ids=${entry.track.id}&${playerQuery()}`,
    );
    if (!data?.[0]) return null;
    const now: Entry = { key: entry.key, track: data[0], at: Date.now() };
    const swap = (list: Entry[]) => list.map((e) => (e.key === now.key ? now : e));
    this.queue = {
      entries: swap(this.queue.entries),
      index: this.queue.index,
      unshuffled: this.queue.unshuffled && swap(this.queue.unshuffled),
    };
    return now;
  }

  async #waitForCopy(track: Track, wanted: () => boolean): Promise<boolean> {
    if (track.plan?.action === 'DirectPlay') return true;
    while (wanted()) {
      const res = await fetch(track.stream_url, { method: 'HEAD' }).catch(() => null);
      if (res?.ok) return true;
      if (res?.status !== 503) return false;
      const wait = Number(res.headers.get('retry-after')) || 2;
      await new Promise((done) => setTimeout(done, wait * 1000));
    }
    return false;
  }

  /** Have the next song's address and copy ready when this one ends. */
  #prepareNext(): void {
    const index = following(this.queue, this.repeat, false);
    const entry = index === null ? null : this.queue.entries[index];
    if (!entry || index === this.queue.index || this.#ready(entry)) return;
    void this.#fresh(entry).then((next) => {
      if (next && next.track.plan?.action !== 'DirectPlay') {
        void fetch(next.track.stream_url, { method: 'HEAD' }).catch(() => {});
      }
    });
  }

  /** The song stopped loading. Once, that may be an address that ended
   *  early, so ask for a new one and go on from here. */
  async #failed(): Promise<void> {
    const entry = this.current;
    if (!entry) return;
    if (this.#retried) return this.#giveUp(entry.track);
    this.#retried = true;
    const stale = { ...entry, at: 0 };
    this.queue = {
      ...this.queue,
      entries: this.queue.entries.map((e) => (e.key === entry.key ? stale : e)),
    };
    this.#load(this.playing, this.position);
  }

  // ----------------------------------------------------------- reports

  #body(playback: Playback): string {
    return JSON.stringify({
      item_id: playback.track.id,
      file_id: playback.track.file_id,
      session_id: playback.id ?? undefined,
      position_ms: Math.round(this.position),
      duration_ms: this.duration > 0 ? this.duration : undefined,
      client_name: 'Parlour Web',
      device_name: deviceLabel(navigator.userAgent),
    });
  }

  #openSession(): void {
    const track = this.current?.track;
    if (this.#session || !track) return;
    const session: Playback = { track, id: null, opened: Promise.resolve() };
    session.opened = api<{ session_id: string }>('/api/v1/playback/start', {
      method: 'POST',
      body: this.#body(session),
    }).then(({ data }) => {
      session.id = data?.session_id ?? null;
    });
    this.#session = session;
    this.#timer = setInterval(() => void this.#report(session), REPORT_EVERY_MS);
  }

  async #report(session: Playback): Promise<void> {
    if (!session.id) return;
    const { status } = await api('/api/v1/playback/progress', {
      method: 'POST',
      body: this.#body(session),
    });
    if (status !== 409 || this.#session !== session) return;
    this.#session = null;
    if (this.#timer) clearInterval(this.#timer);
    this.#seq++;
    this.#unload();
    this.playing = false;
    this.problem = 'An administrator stopped the music.';
  }

  #endSession(leaving = false): void {
    const session = this.#session;
    if (!session) return;
    this.#session = null;
    if (this.#timer) clearInterval(this.#timer);
    this.#timer = null;
    // Where it stopped, before the next song moves the position.
    const body = this.#body(session);
    const send = () =>
      session.id &&
      void api('/api/v1/playback/stopped', {
        method: 'POST',
        body: JSON.stringify({ ...JSON.parse(body), session_id: session.id }),
        keepalive: leaving,
      });
    if (session.id) send();
    else void session.opened.then(send);
  }

  // ------------------------------------------------- the system's keys

  /** Run by the bar inside an effect. */
  showOnSystem(): void {
    const track = this.current?.track;
    if (!('mediaSession' in navigator) || !track || !hasMediaKeys(me)) return;
    navigator.mediaSession.metadata = new MediaMetadata({
      title: track.title,
      artist: artistNames(track.artists),
      album: track.album,
      artwork: track.has_cover ? [{ src: posterUrl(track.album_id, true) }] : [],
    });
    const actions: [MediaSessionAction, MediaSessionActionHandler][] = [
      ['play', () => !this.playing && this.toggle()],
      ['pause', () => this.pause()],
      ['previoustrack', () => this.previous()],
      ['nexttrack', () => this.next()],
      ['seekto', (d) => d.seekTime !== undefined && this.seek(d.seekTime * 1000)],
    ];
    for (const [action, handler] of actions) {
      navigator.mediaSession.setActionHandler(action, handler);
    }
  }

  showPlaceOnSystem(): void {
    if (!('mediaSession' in navigator) || !hasMediaKeys(me)) return;
    navigator.mediaSession.playbackState = this.playing ? 'playing' : 'paused';
    if (this.duration > 0) {
      navigator.mediaSession.setPositionState({
        duration: this.duration / 1000,
        position: Math.min(this.position, this.duration) / 1000,
        playbackRate: 1,
      });
    }
  }
}

export const music = new MusicPlayer();
