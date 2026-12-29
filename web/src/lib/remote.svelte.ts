// This browser as the remote of a TV (D190): films, episodes and channels
// play on the TV that was chosen, until it is let go of. The phone apps have
// the same rules in `clients/spike/src/commonMain/kotlin/Remote.kt`.

import { api } from './api';

const LOOK_EVERY_MS = 2_000;

/** What a TV plays, in its own words. */
export interface TvPlaying {
  title: string;
  line?: string | null;
  /** Its picture, as a path under `/api/v1/`. */
  artwork?: string | null;
  position_ms: number;
  /** None for what has no end, such as a channel. */
  duration_ms?: number | null;
  paused: boolean;
  loading: boolean;
  problem?: string | null;
  next: boolean;
}

export interface Tv {
  id: string;
  name: string;
  playing: TvPlaying | null;
}

type Order =
  | { action: 'watch'; item_id: string; file_id: string | null; playlist_id: string | null }
  | { action: 'tune'; channel_id: string }
  | { action: 'seek'; position_ms: number }
  | { action: 'pause' | 'resume' | 'next' | 'stop' };

/** Until the TV says what it is that starts. */
const STARTING: TvPlaying = {
  title: 'Starting…',
  position_ms: 0,
  paused: false,
  loading: false,
  next: false,
};

class Remote {
  /** The TVs that are on; null until the server said. */
  tvs = $state.raw<Tv[] | null>(null);
  /** The one that is controlled from here. */
  tv = $state.raw<Tv | null>(null);
  /** Why the last order wasn't done, or that the TV went off. */
  problem = $state<string | null>(null);
  /** Counts what began or ended there, for the pages that show how far it was watched. */
  changes = $state(0);

  private heard = 0;
  private failed = -Infinity;
  /** Orders given so far, and those the TV hasn't done yet. */
  private orders = 0;
  private waiting = 0;
  private line: Promise<unknown> = Promise.resolve();

  take(tv: Tv) {
    this.problem = null;
    this.hear(tv);
  }

  /** Plays here again. The TV goes on. */
  leave() {
    this.tv = null;
    this.problem = null;
  }

  /** Another profile has other TVs. */
  forget() {
    this.leave();
    this.tvs = null;
  }

  /** Keeps it current while the page is in view, until the answer is called. */
  follow(): () => void {
    let over = false;
    void (async () => {
      while (!over) {
        if (document.visibilityState === 'visible') await this.look();
        await new Promise((done) => setTimeout(done, LOOK_EVERY_MS));
      }
    })();
    return () => (over = true);
  }

  private async look() {
    const before = this.orders;
    const { data } = await api<Tv[]>('/api/v1/televisions');
    // The buttons already show what an order comes to; this may be from before it.
    if (!data || this.waiting || before !== this.orders) return;
    this.tvs = data;
    if (this.tv && performance.now() - this.failed > 5_000) this.problem = null;
    if (!this.tv) return;
    const now = data.find((t) => t.id === this.tv?.id);
    if (now) this.hear(now);
    else {
      this.problem = `${this.tv.name} is no longer on.`;
      this.tv = null;
      this.changes++;
    }
  }

  /** What a link to a player opens, on the TV instead. False when it plays here. */
  opens(route: string | null | undefined, id: string | undefined, search: URLSearchParams): boolean {
    if (!this.tv || !id) return false;
    if (route === '/watch/live/[id]') void this.give({ action: 'tune', channel_id: id }, STARTING);
    // A preview of a cut is for the screen it is made on.
    else if (route === '/watch/[id]' && !search.has('preview')) {
      const [file_id, playlist_id] = [search.get('file'), search.get('playlist')];
      void this.give({ action: 'watch', item_id: id, file_id, playlist_id }, STARTING);
    } else return false;
    return true;
  }

  toggle() {
    const p = this.tv?.playing;
    if (!p) return;
    const now = { ...p, position_ms: this.place(), paused: !p.paused, problem: null };
    void this.give({ action: p.paused ? 'resume' : 'pause' }, now);
  }

  seek(to: number) {
    const p = this.tv?.playing;
    if (!p) return;
    const position_ms = Math.round(Math.max(0, Math.min(to, p.duration_ms ?? Infinity)));
    void this.give({ action: 'seek', position_ms }, { ...p, position_ms });
  }

  skip(seconds: number) {
    this.seek(this.place() + seconds * 1000);
  }

  next() {
    const p = this.tv?.playing;
    if (p) void this.give({ action: 'next' }, { ...p, position_ms: this.place(), loading: true });
  }

  stop() {
    void this.give({ action: 'stop' }, null);
  }

  /** Where it is by now, in ms. */
  place(): number {
    const p = this.tv?.playing;
    if (!p) return 0;
    const since = p.paused || p.loading ? 0 : performance.now() - this.heard;
    return Math.min(p.position_ms + since, p.duration_ms ?? Infinity);
  }

  private hear(now: Tv) {
    const [was, is] = [this.tv?.playing, now.playing];
    if (was?.title !== is?.title || was?.line !== is?.line) this.changes++;
    this.heard = performance.now();
    this.tv = now;
  }

  /** `expected`: what the TV plays once it did it, shown at once. */
  private async give(order: Order, expected: TvPlaying | null) {
    const to = this.tv;
    if (!to) return;
    this.problem = null;
    this.orders++;
    this.waiting++;
    this.hear({ ...to, playing: expected });
    // One after another, as they were pressed.
    const answer = this.line.then(() =>
      api<Tv>(`/api/v1/televisions/${to.id}/orders`, {
        method: 'POST',
        body: JSON.stringify(order),
        // The server answers within 5 seconds; without a network nothing would.
        signal: AbortSignal.timeout(10_000),
      }),
    );
    this.line = answer;
    const { data } = await answer;
    this.waiting--;
    if (this.tv?.id !== to.id) return;
    if (!data) {
      this.failed = performance.now();
      this.problem = `${to.name} isn’t answering. Check that Parlour is open on it.`;
    } else if (!this.waiting) this.hear(data);
  }
}

export const remote = new Remote();

/** Calls `again` when something began or ended on the TV, once its last
 *  report has had time to arrive. For a page as it is set up. */
export function onTvChange(again: () => void) {
  let seen = remote.changes;
  $effect(() => {
    const now = remote.changes;
    if (now === seen) return;
    const timer = setTimeout(() => {
      seen = now;
      again();
    }, 1_000);
    return () => clearTimeout(timer);
  });
}
