// T24 (D65): what the video player does when playback breaks, and the
// hls.js config it plays with (STREAMING §5 item 10). It imports types
// only, so `npm test` runs it under plain Node.
//
// hls.js 1.7.4 retries a failed load by itself and resets the media
// source by itself after a decode error. On a stream with one rung (all
// of them until T10) it loads a failed segment again up to 6 times, 31 s
// in all, whatever the failure was: cut off, 5xx, even 4xx. It calls an
// error fatal only once that has failed, and stops loading. Each fatal
// error then takes the next step of this ladder:
//
// 1. a network error: load again from the playhead (`startLoad`), unless
//    the server refused the request (a 4xx: a token that has expired, a
//    remux copy that has gone), which asking again won't change;
// 2. a media error: `recoverMediaError`, then that again with the audio
//    codec swapped (`swapAudioCodec`);
// 3. any error: reload. Ask for the stream again (a fresh token, and a
//    remux started again if its copy has gone) and go on from where it
//    was;
// 4. give up: a plain message and Try again.
//
// Each step is taken once per spell of trouble. A spell ends once 10 s
// have played since its last step. A reload comes at most once a
// minute, so a file that breaks at the same place each time ends with
// the message rather than in a loop. Without hls.js (a direct-play file,
// or the browser's own HLS) only a reload can help.
//
// A film the server still prepares has a playlist that grows, as live
// TV's does. There hls.js leaves out a segment it can't load and goes on
// with the next: a short cut in the connection skipped part of the film,
// and a long one was never fatal (R25-87). `wholeFilm` has it ask for the
// same segment again, and `outOfTries` says when that has failed as often
// as on any other film.
import type { ErrorData, LoadPolicy, RetryConfig } from 'hls.js';

/** What broke. */
export type Fault = 'network' | 'media' | 'other';

/** What the player does about it. */
export type Step = 'start-load' | 'recover-media' | 'swap-audio' | 'reload' | 'give-up';

/** Media time that has to play after a step before the trouble counts
 *  as over. */
export const HEALTHY_MS = 10_000;

/** At most one reload in this long. */
export const RELOAD_GAP_MS = 60_000;

/** hls.js errors about the playlist itself. `startLoad` doesn't load a
 *  playlist again, so only a reload can help with these. */
const PLAYLIST_ERRORS = new Set([
  'manifestLoadError',
  'manifestLoadTimeOut',
  'manifestParsingError',
  'manifestIncompatibleCodecsError',
  'levelEmptyError',
]);

/** An hls.js error, by its type and details and the HTTP status of the
 *  load that failed (when there was one), as a fault. The server
 *  refusing a request (a 4xx, but for a timeout or too many requests) is
 *  no network fault: only a reload asks it differently. */
export function hlsFault(type: string, details: string, status?: number | null): Fault {
  if (PLAYLIST_ERRORS.has(details)) return 'other';
  if (type === 'networkError') return refused(status) ? 'other' : 'network';
  if (type === 'mediaError') return 'media';
  return 'other';
}

function refused(status: number | null | undefined): boolean {
  return typeof status === 'number' && status >= 400 && status < 500 && status !== 408 && status !== 429;
}

/** A `<video>` error (`MediaError.code`) as a fault, for a direct-play
 *  file or the browser's own HLS. Null for an error a reload can't fix:
 *  an abort is the page's own doing, and a source the browser can't play
 *  (code 4) won't play the second time either. */
export function videoFault(code: number | null | undefined): Fault | null {
  if (code === 2) return 'network';
  if (code === 3) return 'media';
  return null;
}

/** `policy` for a film that is still being prepared: no segment is left out. */
export function wholeFilm({ default: load }: LoadPolicy): LoadPolicy {
  const always = (retry: RetryConfig | null) => retry && { ...retry, shouldRetry: () => true };
  return {
    default: {
      ...load,
      timeoutRetry: always(load.timeoutRetry),
      errorRetry: always(load.errorRetry),
    },
  };
}

/** An error hls.js gave up on, or would have without `wholeFilm`. */
export function outOfTries({ fatal, errorAction }: Pick<ErrorData, 'fatal' | 'errorAction'>): boolean {
  const { retryConfig, retryCount = 0 } = errorAction ?? {};
  return fatal || (!!retryConfig?.shouldRetry && retryCount >= retryConfig.maxNumRetry);
}

/** The ladder for one playback. */
export class Ladder {
  /** The steps taken in this spell of trouble. */
  private taken: Step[] = [];
  /** Media time played since the last step. */
  private sinceStep = 0;
  private lastReload: number | null = null;
  /** How many steps were taken in all, for the QoE report. */
  steps = 0;

  /** `ms` of media time played. Enough of it since the last step ends
   *  the spell of trouble. */
  played(ms: number): void {
    if (this.taken.length === 0 || !(ms > 0)) return;
    this.sinceStep += ms;
    if (this.sinceStep >= HEALTHY_MS) {
      this.taken = [];
      this.sinceStep = 0;
    }
  }

  /** The step for a fatal error at `now` (ms). `hlsjs` says whether
   *  hls.js plays the stream. */
  next(fault: Fault, now: number, hlsjs: boolean): Step {
    const step = this.pick(fault, now, hlsjs);
    if (step !== 'give-up') {
      this.taken.push(step);
      this.sinceStep = 0;
      this.steps += 1;
      if (step === 'reload') this.lastReload = now;
    }
    return step;
  }

  private pick(fault: Fault, now: number, hlsjs: boolean): Step {
    const tried = (step: Step) => this.taken.includes(step);
    if (hlsjs && fault === 'network' && !tried('start-load')) return 'start-load';
    if (hlsjs && fault === 'media' && !tried('recover-media')) return 'recover-media';
    if (hlsjs && fault === 'media' && !tried('swap-audio')) return 'swap-audio';
    const reloadedLately = this.lastReload !== null && now - this.lastReload < RELOAD_GAP_MS;
    if (!tried('reload') && !reloadedLately) return 'reload';
    return 'give-up';
  }
}

/** The video player's hls.js config (T24, T15). */
export interface VodConfig {
  startPosition: number;
  capLevelToPlayerSize: boolean;
  capLevelOnFPSDrop: boolean;
  maxBufferLength: number;
  maxMaxBufferLength: number;
  maxBufferSize: number;
  backBufferLength: number;
  abrEwmaDefaultEstimate?: number;
}

/** T15 (D85): how much the player holds. 90 s ahead lets a slow
 *  stretch on the network drop a rung before the picture stops; up to
 *  120 s when hls.js grows it after a stall. 250 MB, since hls.js's
 *  60 MB default would cut 90 s of a 1080p rung short. 30 s behind, so
 *  a short jump back is instant and the rest is freed. hls.js 1.7.4's
 *  own: 30 s, 600 s, 60 MB and everything behind. */
export const BUFFER_AHEAD_SECS = 90;
export const BUFFER_AHEAD_MAX_SECS = 120;
export const BUFFER_BYTES = 250 * 1000 * 1000;
export const BUFFER_BEHIND_SECS = 30;

/** The video player's hls.js config: from the beginning of the playlist,
 *  as the playlist itself says (T20); no rung taller than the player
 *  shows; a lower rung when frames drop (§5 item 10). The bandwidth
 *  estimate starts at `startBps` when there is one. Without one hls.js
 *  keeps its own rule (start at the first rung's bitrate, up to 5 Mbit/s),
 *  which setting any estimate would turn off. T15's buffer
 *  profile holds 90 s ahead and 30 s behind. */
export const TV_BUFFER = {
  maxBufferLength: 12,
  maxMaxBufferLength: 24,
  maxBufferSize: 24_000_000,
  backBufferLength: 6,
};

export function vodHlsConfig(startBps: number | null, tv = false): VodConfig {
  const config: VodConfig = {
    startPosition: 0,
    capLevelToPlayerSize: true,
    capLevelOnFPSDrop: true,
    maxBufferLength: BUFFER_AHEAD_SECS,
    maxMaxBufferLength: BUFFER_AHEAD_MAX_SECS,
    maxBufferSize: BUFFER_BYTES,
    backBufferLength: BUFFER_BEHIND_SECS,
    ...(tv ? TV_BUFFER : {}),
  };
  if (startBps !== null && Number.isFinite(startBps) && startBps > 0) {
    config.abrEwmaDefaultEstimate = Math.round(startBps);
  }
  return config;
}
