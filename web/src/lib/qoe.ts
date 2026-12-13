// T24 (D65): what a video playback measured, its quality of experience
// (STREAMING §5 item 12), sent with the stopped report and kept on the
// server; and where the bandwidth estimate starts (§5 item 11, S-7). No
// imports, so `npm test` runs it under plain Node.

/** The numbers, as the stopped report's `qoe` carries them. */
export interface QoeReport {
  /** From the viewer asking to play to the first frame playing; null
   *  when it never played. */
  startup_ms: number | null;
  /** Media time that played: seeks and jumps aren't counted. */
  played_ms: number;
  /** Stalls after the first frame, and their time. A seek's own wait
   *  isn't one, and a seek or a pause ends one. */
  rebuffer_count: number;
  rebuffer_ms: number;
  /** Changes of rung after the first. */
  switch_count: number;
  /** Frames dropped, and in all; null when the browser can't count them. */
  dropped_frames: number | null;
  total_frames: number | null;
  /** The bits of media loaded over the seconds of media they hold; null
   *  without segments (direct play). */
  avg_bitrate_kbps: number | null;
  /** hls.js's estimate of the link at the end, once it has measured
   *  segments; null otherwise. Where this device's next start begins. */
  bandwidth_kbps: number | null;
  /** Steps of the recovery ladder taken (`$lib/recovery`). */
  recoveries: number;
  /** Why playback stopped, when it ended on an error. */
  error: string | null;
}

/** A playhead step longer than this is a jump, not playback. */
export const MAX_PLAY_STEP_MS = 2_000;

/** Segments measured before hls.js's estimate counts as a measurement
 *  rather than its starting guess. */
export const MIN_MEASURED_SEGMENTS = 2;

/** Where the bandwidth estimate starts, in bit/s (§5 item 11): what this
 *  device last measured on this kind of network, as the server keeps it
 *  (kbps); else the browser's own guess, `navigator.connection.downlink`
 *  (Mbit/s, Chromium only, which reports at most 10); else null. */
export function startEstimateBps(
  lastKbps: number | null | undefined,
  downlinkMbps: number | null | undefined,
): number | null {
  if (typeof lastKbps === 'number' && Number.isFinite(lastKbps) && lastKbps > 0) {
    return Math.round(lastKbps * 1000);
  }
  if (typeof downlinkMbps === 'number' && Number.isFinite(downlinkMbps) && downlinkMbps > 0) {
    return Math.round(downlinkMbps * 1_000_000);
  }
  return null;
}

/** The meter for one playback session: the page feeds it the player's
 *  events, with the time (ms, `performance.now()`) they happened. */
export class QoeMeter {
  private askedAt: number | null = null;
  private startupMs: number | null = null;
  private stallFrom: number | null = null;
  private stalls = 0;
  private stalledMs = 0;
  private lastPlayhead: number | null = null;
  private playedMs = 0;
  private level: number | null = null;
  private switches = 0;
  private bits = 0;
  private mediaSecs = 0;
  private segments = 0;
  private frameBase = { dropped: 0, total: 0 };
  private frameLast: { dropped: number; total: number } | null = null;
  private steps = 0;
  private error: string | null = null;

  /** The viewer asked to play: Start, Resume, the play button, or a roll.
   *  Startup is timed from the first ask. */
  asked(now: number): void {
    if (this.askedAt === null) this.askedAt = now;
  }

  /** The video plays: the first time, startup ends; after a stall, the
   *  stall does. */
  playing(now: number): void {
    if (this.startupMs === null && this.askedAt !== null) {
      this.startupMs = Math.max(0, now - this.askedAt);
    }
    this.endStall(now);
  }

  /** The video waits for data. Before the first frame that is startup,
   *  and while seeking it is the seek's own wait. */
  waiting(now: number, seeking: boolean): void {
    if (this.startupMs === null || seeking || this.stallFrom !== null) return;
    this.stallFrom = now;
    this.stalls += 1;
  }

  /** A seek or a pause: a stall ends there. What follows is the seek's
   *  own wait, or the viewer's choice. */
  interrupted(now: number): void {
    this.endStall(now);
  }

  private endStall(now: number): void {
    if (this.stallFrom === null) return;
    this.stalledMs += Math.max(0, now - this.stallFrom);
    this.stallFrom = null;
  }

  /** The playhead is at `playheadMs` (a timeupdate). A small step forward
   *  is playback; returns how much played, for the recovery ladder. */
  playhead(playheadMs: number, seeking: boolean): number {
    const last = this.lastPlayhead;
    this.lastPlayhead = playheadMs;
    if (last === null || seeking) return 0;
    const step = playheadMs - last;
    if (!(step > 0) || step > MAX_PLAY_STEP_MS) return 0;
    this.playedMs += step;
    return step;
  }

  /** The playhead jumped (a seek, or a reload's fresh start): the next
   *  reading starts afresh. */
  jumped(): void {
    this.lastPlayhead = null;
  }

  /** hls.js is on rung `level` now. The first rung isn't a switch, and
   *  nor is a reload going back to the rung it was on. */
  levelSwitched(level: number): void {
    if (this.level !== null && level !== this.level) this.switches += 1;
    this.level = level;
  }

  /** A segment of the main stream loaded: its bytes, and the seconds of
   *  media it holds. */
  segment(bytes: number, secs: number): void {
    if (!(bytes > 0) || !(secs > 0)) return;
    this.bits += bytes * 8;
    this.mediaSecs += secs;
    this.segments += 1;
  }

  /** Whether enough segments loaded for hls.js's estimate to be a
   *  measurement. */
  measured(): boolean {
    return this.segments >= MIN_MEASURED_SEGMENTS;
  }

  /** A reading of the browser's frame counts. They start again at 0 when
   *  the media loads again (a recovery, a reload), so a smaller total
   *  than last time means that happened, and the last reading is kept. */
  frames(dropped: number, total: number): void {
    if (!Number.isFinite(dropped) || !Number.isFinite(total)) return;
    if (this.frameLast && total < this.frameLast.total) {
      this.frameBase = {
        dropped: this.frameBase.dropped + this.frameLast.dropped,
        total: this.frameBase.total + this.frameLast.total,
      };
    }
    this.frameLast = { dropped, total };
  }

  /** A step of the recovery ladder was taken. */
  recovered(): void {
    this.steps += 1;
  }

  /** Playback ended on an error at `now`; the first reason stands. A
   *  stall ends there: what follows is the message, not a wait. */
  failed(reason: string, now: number): void {
    this.error ??= reason;
    this.endStall(now);
  }

  /** The numbers at `now`. A stall still going counts up to now, and
   *  goes on counting if playback does. `bandwidthBps` is hls.js's
   *  estimate, which counts only once segments have been measured. */
  report(now: number, bandwidthBps: number | null): QoeReport {
    const open = this.stallFrom === null ? 0 : Math.max(0, now - this.stallFrom);
    const frames = this.frameLast;
    const measuredBps =
      this.measured() && bandwidthBps !== null && Number.isFinite(bandwidthBps) && bandwidthBps > 0
        ? bandwidthBps
        : null;
    return {
      startup_ms: this.startupMs === null ? null : Math.round(this.startupMs),
      played_ms: Math.round(this.playedMs),
      rebuffer_count: this.stalls,
      rebuffer_ms: Math.round(this.stalledMs + open),
      switch_count: this.switches,
      dropped_frames: frames ? this.frameBase.dropped + frames.dropped : null,
      total_frames: frames ? this.frameBase.total + frames.total : null,
      avg_bitrate_kbps: this.mediaSecs > 0 ? Math.round(this.bits / this.mediaSecs / 1000) : null,
      bandwidth_kbps: measuredBps === null ? null : Math.round(measuredBps / 1000),
      recoveries: this.steps,
      error: this.error,
    };
  }
}

// ---------------------------------------------------------------------
// Server → Sessions: the numbers as an admin reads them.

/** A time in ms as seconds: "1.2 s", "< 0.1 s", or "—" when there is
 *  none. A start that takes no time at all is a stream that was ready
 *  before the viewer pressed play. */
export function secondsLabel(ms: number | null): string {
  if (ms === null || !Number.isFinite(ms) || ms < 0) return '—';
  if (ms < 100) return '< 0.1 s';
  return ms < 10_000 ? `${(ms / 1000).toFixed(1)} s` : `${Math.round(ms / 1000)} s`;
}

/** Stalls and their time: "None", or "2 · 3.4 s". */
export function stallsLabel(count: number, ms: number): string {
  return count > 0 ? `${count} · ${secondsLabel(ms)}` : 'None';
}

/** Dropped frames as a share of all frames: "0.3 %", or "—" when the
 *  browser couldn't count them. */
export function droppedLabel(dropped: number | null, total: number | null): string {
  if (dropped === null || total === null || total <= 0) return '—';
  if (dropped === 0) return '0 %';
  const share = (dropped / total) * 100;
  return share < 0.1 ? '< 0.1 %' : `${share.toFixed(1)} %`;
}

/** A rate in kbps: "4.2 Mbps", "850 kbps", "620 Mbps", or "—". */
export function rateLabel(kbps: number | null): string {
  if (kbps === null || !(kbps > 0)) return '—';
  if (kbps >= 100_000) return `${Math.round(kbps / 1000)} Mbps`;
  return kbps >= 1000 ? `${(kbps / 1000).toFixed(1)} Mbps` : `${kbps} kbps`;
}

/** How the stream was delivered, from the plan's delivery and action. */
export function deliveryLabel(delivery: string | null, action: string | null): string {
  if (delivery === 'file') return 'Direct play';
  if (delivery === 'hls') return action === 'Transcode' ? 'Remux, sound converted' : 'Remux';
  return '—';
}
