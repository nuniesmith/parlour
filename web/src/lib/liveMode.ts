// Live mode (LTV7): the rules the live player follows, kept free of the
// DOM and of imports so `npm test` can run them under plain Node.
//
// A live channel is not an item. The player has none of the item
// player's machinery: no resume prompt, no Skip button, no next-episode
// card or autoplay, no "Still watching?", and nothing it reports is
// kept as a position (the server writes no watch state for a channel,
// LTV6). Seeking is held to the live window the server keeps (24
// seconds, LTV6 reading 2): there is no seek bar beyond it.

/** What the live player has of the item player's features: nothing. */
export const LIVE_MODE = {
  resumePrompt: false,
  skipSegments: false,
  autoplayNext: false,
  stillWatching: false,
  savesPosition: false,
} as const;

/** How far behind the newest segment hls.js holds playback, in
 *  segments (4 s each): close to live, with room to rewind. */
export const LIVE_SYNC_SEGMENTS = 2;

/** Leeway, in seconds, before playback counts as behind live. */
export const LIVE_SLACK_SECS = 4;

/** How long the now/next overlay stays up after a tune or a press. */
export const OVERLAY_MS = 6000;

/** The part of the channel the player can reach, in media seconds. */
export interface LiveWindow {
  start: number;
  end: number;
}

/** The live window from a media element's `seekable` ranges: the last
 *  range (a live stream has one), or null while there is none. */
export function liveWindow(ranges: {
  length: number;
  start(i: number): number;
  end(i: number): number;
}): LiveWindow | null {
  if (ranges.length === 0) return null;
  const start = ranges.start(ranges.length - 1);
  const end = ranges.end(ranges.length - 1);
  if (!Number.isFinite(start) || !Number.isFinite(end) || end < start) return null;
  return { start, end };
}

/** Where a seek to `target` lands: inside the window, never past its
 *  ends. With no window yet, the playhead stays where it is. */
export function clampToWindow(target: number, current: number, w: LiveWindow | null): number {
  if (!w || !Number.isFinite(target)) return current;
  return Math.min(Math.max(target, w.start), w.end);
}

/** Seconds behind the newest moment the window holds (0 or more). */
export function behindLive(current: number, w: LiveWindow | null): number {
  if (!w) return 0;
  return Math.max(0, w.end - current);
}

/** Playback is "live": no further behind than hls.js holds it anyway,
 *  plus the leeway. */
export function atLive(current: number, w: LiveWindow | null, segmentSecs = 4): boolean {
  return behindLive(current, w) <= LIVE_SYNC_SEGMENTS * segmentSecs + LIVE_SLACK_SECS;
}

/** Where "Go live" puts the playhead: the edge hls.js would hold. */
export function liveEdge(w: LiveWindow, segmentSecs = 4): number {
  return Math.max(w.start, w.end - LIVE_SYNC_SEGMENTS * segmentSecs);
}

/** "LIVE", or how far behind it: "−12 s", "−1:05". */
export function behindLabel(current: number, w: LiveWindow | null, segmentSecs = 4): string {
  if (atLive(current, w, segmentSecs)) return 'LIVE';
  const secs = Math.round(behindLive(current, w));
  if (secs < 60) return `−${secs} s`;
  return `−${Math.floor(secs / 60)}:${String(secs % 60).padStart(2, '0')}`;
}

/** Channel up / channel down from a key: the remote's own keys, or
 *  Page Up / Page Down. */
export function channelKey(key: string): 'up' | 'down' | null {
  switch (key) {
    case 'ChannelUp':
    case 'PageUp':
      return 'up';
    case 'ChannelDown':
    case 'PageDown':
      return 'down';
    default:
      return null;
  }
}

/** How far through a programme `nowMs` is, 0 to 1. */
export function programmeProgress(startsAt: string, endsAt: string, nowMs: number): number {
  const start = Date.parse(startsAt);
  const end = Date.parse(endsAt);
  if (!(end > start)) return 0;
  return Math.min(1, Math.max(0, (nowMs - start) / (end - start)));
}

/** A programme's place on the guide's time line, as percentages of the
 *  span `fromMs`..`toMs`; null when it falls outside. `clippedStart` /
 *  `clippedEnd` say it runs on past the span's edge. */
export function placeInSpan(
  startsAt: string,
  endsAt: string,
  fromMs: number,
  toMs: number,
): { left: number; width: number; clippedStart: boolean; clippedEnd: boolean } | null {
  const start = Date.parse(startsAt);
  const end = Date.parse(endsAt);
  if (!(toMs > fromMs) || !(end > start) || end <= fromMs || start >= toMs) return null;
  const a = Math.max(start, fromMs);
  const b = Math.min(end, toMs);
  const span = toMs - fromMs;
  return {
    left: ((a - fromMs) / span) * 100,
    width: ((b - a) / span) * 100,
    clippedStart: start < fromMs,
    clippedEnd: end > toMs,
  };
}

/** One day in the guide's day picker: local midnight to midnight. */
export interface GuideDay {
  /** `YYYY-MM-DD`, local. */
  key: string;
  start: number;
  end: number;
}

function dayKey(d: Date): string {
  const m = String(d.getMonth() + 1).padStart(2, '0');
  const day = String(d.getDate()).padStart(2, '0');
  return `${d.getFullYear()}-${m}-${day}`;
}

/** The days the picker offers: today, and each later day the guide has
 *  programmes on (up to `maxDays` in all), in the browser's time zone. */
export function guideDays(nowMs: number, lastEndMs: number | null, maxDays = 8): GuideDay[] {
  const days: GuideDay[] = [];
  const cursor = new Date(nowMs);
  cursor.setHours(0, 0, 0, 0);
  for (let i = 0; i < maxDays; i++) {
    const start = cursor.getTime();
    const next = new Date(cursor);
    next.setDate(next.getDate() + 1);
    // A later day only when the guide reaches into it.
    if (i > 0 && (lastEndMs === null || lastEndMs <= start)) break;
    days.push({ key: dayKey(cursor), start, end: next.getTime() });
    cursor.setTime(next.getTime());
  }
  return days;
}

/** The stretch the grid shows for a day: a later day whole; today from
 *  the half hour before now to midnight, and at least three hours. */
export function daySpan(day: GuideDay, nowMs: number): { from: number; to: number } {
  if (nowMs < day.start || nowMs >= day.end) return { from: day.start, to: day.end };
  const halfHour = 30 * 60 * 1000;
  const from = Math.max(day.start, Math.floor(nowMs / halfHour) * halfHour - halfHour);
  return { from, to: Math.max(day.end, from + 3 * 3600 * 1000) };
}
