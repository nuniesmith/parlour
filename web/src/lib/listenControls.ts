// Playback speed and the sleep timer of the book and episode players.
// Both stay in this browser (D35), and offer what the phone apps offer.

export const SPEEDS = [0.8, 1, 1.2, 1.5, 1.75, 2, 2.5, 3];
export const SLEEP_MINUTES = [15, 30, 45, 60];

/** What is counting down: playing time left, or the current chapter's end. */
export type Sleep = { left: number } | 'chapter' | null;

/** The timer after `spentMs` more of playing, now at `position`, when the
 *  chapter playing until now ends at `chapterEnd`. `stop` says to pause. */
export function sleepAfter(
  sleep: Sleep,
  spentMs: number,
  position: number,
  chapterEnd: number,
): { sleep: Sleep; stop: boolean } {
  if (sleep === null) return { sleep, stop: false };
  if (sleep === 'chapter') {
    const stop = position >= chapterEnd;
    return { sleep: stop ? null : sleep, stop };
  }
  const left = sleep.left - spentMs;
  return left > 0 ? { sleep: { left }, stop: false } : { sleep: null, stop: true };
}

const key = (id: string) => `parlour.speed.${id}`;

/** The speed kept for a book or a show; 1 when there is none, or when the
 *  browser keeps nothing. */
export function savedSpeed(id: string): number {
  try {
    const value = Number(localStorage.getItem(key(id)));
    return SPEEDS.includes(value) ? value : 1;
  } catch {
    return 1;
  }
}

export function saveSpeed(id: string, speed: number) {
  try {
    localStorage.setItem(key(id), String(speed));
  } catch {
    // Private windows may refuse; the speed still holds for this visit.
  }
}
