// The remux path (T20): the rules the item player follows while a file
// is remuxed for the browser, kept free of the DOM and of imports so
// `npm test` can run them under plain Node.
//
// The server writes a remux as an event playlist that grows while
// ffmpeg copies the file, and ends with #EXT-X-ENDLIST. Until its first
// segments exist the playlist answers 503 (with `remux_queued` while
// another remux holds the last slot); a remux that failed answers
// `conversion_failed`, and keeps answering it until the file changes.
// One the cache's disk has no room for answers 507 `cache_full` (T21)
// until the video is started again.

/** How far past the opening position the playlist must reach before
 *  the player starts: two segments of six seconds, so playback doesn't
 *  stall at once waiting for the next one. */
export const START_MARGIN_SECS = 12;

/** How long the player waits with nothing moving (no first segment,
 *  no new segment) before it gives up and says so. A slot that is
 *  still taken doesn't count: that wait is shown, and has its end. */
export const STUCK_MS = 60_000;

/** The media seconds a playlist lists so far: its #EXTINF durations. */
export function playlistSeconds(playlist: string): number {
  let total = 0;
  for (const line of playlist.split('\n')) {
    if (!line.startsWith('#EXTINF:')) continue;
    const secs = Number.parseFloat(line.slice('#EXTINF:'.length));
    if (Number.isFinite(secs) && secs > 0) total += secs;
  }
  return total;
}

/** A finished remux or a transcode master pointing to complete VOD playlists. */
export function playlistEnded(playlist: string): boolean {
  return playlist.split('\n').some((line) =>
    line.trim() === '#EXT-X-ENDLIST' || line.startsWith('#EXT-X-STREAM-INF:'),
  );
}

/** Whether a playlist is enough to start from `fromSecs`: it has ended,
 *  or it already reaches the opening position with the margin. */
export function readyToStart(playlist: string, fromSecs: number): boolean {
  return playlistEnded(playlist) || playlistSeconds(playlist) >= fromSecs + START_MARGIN_SECS;
}

/** What the player says while it waits for the playlist. Resuming
 *  part way in, it counts towards what it waits for: the opening
 *  position plus the margin, so "ready" never passes the total. */
export function preparingLabel(
  state: 'queued' | 'starting' | 'growing',
  readySecs = 0,
  fromSecs = 0,
): string {
  if (state === 'queued') return 'Waiting for another video to finish preparing…';
  if (state === 'growing' && fromSecs > 0) {
    const needed = fromSecs + START_MARGIN_SECS;
    return `Preparing the stream: ${clock(Math.min(readySecs, needed))} of ${clock(needed)} ready…`;
  }
  return 'Preparing the stream for this browser…';
}

/** The server's words as a sentence: a capital first, a stop last. The
 *  server writes most messages as lower-case phrases. */
export function asSentence(message: string): string {
  const text = message.trim();
  if (!text) return text;
  return `${text[0].toUpperCase()}${text.slice(1)}${/[.!?]$/.test(text) ? '' : '.'}`;
}

/** The message for a playlist answer that is neither 200 nor 503: the
 *  server's own words where it sent some (a remux that failed, a
 *  revoked or expired token), else the status. */
export function playlistErrorMessage(status: number, body: unknown): string {
  const message = (body as { error?: { message?: unknown } } | null)?.error?.message;
  if (typeof message === 'string' && message.trim()) return asSentence(message);
  return `The stream didn't start (the server answered ${status}).`;
}

/** What one look at a remux's playlist says, while the player waits for
 *  it to start.
 *
 *  - `playlist`: the playlist (200).
 *  - `queued` / `starting`: the remux is waiting for a slot, or hasn't
 *    written its first segments (503, by its error code).
 *  - `unreachable`: the request never reached the server, its answer
 *    was cut off (`status` null), or a gateway in front of the server
 *    couldn't reach it (502, 504). The player asks again, as it does
 *    while the remux starts, so a blip doesn't end playback before it
 *    begins (review 2026-12-13, D69).
 *  - `refused`: anything else, such as a failed remux (500), a full
 *    cache (507) or an expired token. The wait ends with the server's
 *    message. */
export type PollOutcome = 'playlist' | 'queued' | 'starting' | 'unreachable' | 'refused';

export function pollOutcome(status: number | null, code?: unknown): PollOutcome {
  if (status === null || status === 502 || status === 504) return 'unreachable';
  if (status >= 200 && status < 300) return 'playlist';
  if (status === 503) return code === 'remux_queued' || code === 'transcode_queued' ? 'queued' : 'starting';
  return 'refused';
}

/** What the viewer reads when nothing has moved for `STUCK_MS`: the
 *  server out of reach at the last look, or a stream that isn't
 *  growing. */
export function stuckMessage(unreachable: boolean): string {
  return unreachable
    ? "The server couldn't be reached while the stream was being prepared. Check the connection and try again."
    : 'The stream is taking too long to start. Try again in a bit.';
}

/** The line under the title saying how the video reaches this browser,
 *  from playback-info's `action` and `reason`. T22 converts a sound
 *  the browser can't decode; a video it can't decode never gets here
 *  (playback-info refuses it, with the reason). */
export function planLine(action: string, reason: string): string {
  if (action === 'DirectPlay') return 'Direct play';
  if (action === 'Remux') return "Remuxed for your browser, which can't open this file's container";
  if (action === 'Transcode' && reason === 'AudioCodecUnsupported') {
    return "Sound converted for your browser, which can't decode this file's sound";
  }
  return `${action} · ${reason}`;
}

/** The message for a `<video>` error, by `MediaError.code`; null for an
 *  abort, which is the page's own doing (a roll, leaving). */
export function mediaErrorMessage(code: number | null | undefined): string | null {
  switch (code) {
    case 1:
      return null;
    case 2:
      return 'The video stopped loading: the connection to the server failed.';
    case 3:
      return "This browser couldn't decode the video.";
    case 4:
      return "This browser can't play this video.";
    default:
      return 'The video stopped with an error.';
  }
}

/** The message for an hls.js error that stops playback, by its type. */
export function hlsErrorMessage(type: string, details: string): string {
  if (type === 'networkError') return 'The stream stopped loading: the connection to the server failed.';
  if (type === 'mediaError') return "This browser couldn't decode the stream.";
  return `The stream stopped with an error (${details}).`;
}

/** The media's length in ms for the player's reports and its end of
 *  media rules. While the playlist still grows, the browser measures
 *  only what is listed so far, so the file's own length stands in (null
 *  when the scan didn't measure one): a stop at 90 % of what was ready
 *  isn't 90 % of the film. */
export function mediaLengthMs(
  videoDurationSecs: number,
  growing: boolean,
  fileDurationMs: number | null,
): number | null {
  if (growing) return fileDurationMs !== null && fileDurationMs > 0 ? fileDurationMs : null;
  return Number.isFinite(videoDurationSecs) ? videoDurationSecs * 1000 : null;
}

function clock(secs: number): string {
  const total = Math.max(0, Math.floor(secs));
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  return h > 0
    ? `${h}:${String(m).padStart(2, '0')}:${String(s).padStart(2, '0')}`
    : `${m}:${String(s).padStart(2, '0')}`;
}
