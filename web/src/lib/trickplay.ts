// T28 (D90): the scrub bar's thumbnails. Free of the DOM and of imports,
// so `npm test` runs it under plain Node.
//
// The server tiles one thumbnail every `interval_ms`, the first at 0,
// `columns` × `rows` to a sheet, left to right then down.

export interface Trickplay {
  interval_ms: number;
  width: number;
  height: number;
  columns: number;
  rows: number;
  count: number;
  /** Each sheet's address, in order. */
  sheets: string[];
}

/** The thumbnail shown at `ms`: its sheet and its tile's top-left
 *  pixel. A time between two thumbnails shows the earlier; one past the
 *  end, the last. */
export function tileAt(tp: Trickplay, ms: number): { url: string; x: number; y: number } {
  const n = Math.max(0, Math.min(Math.floor(ms / tp.interval_ms), tp.count - 1));
  const per = tp.columns * tp.rows;
  const tile = n % per;
  return {
    url: tp.sheets[Math.floor(n / per)] ?? tp.sheets[tp.sheets.length - 1],
    x: (tile % tp.columns) * tp.width,
    y: Math.floor(tile / tp.columns) * tp.height,
  };
}

/** The time under a pointer `x` px into a bar `width` px wide, for a
 *  film of `durationMs`, kept inside the film. */
export function timeAt(x: number, width: number, durationMs: number): number {
  if (width <= 0 || durationMs <= 0) return 0;
  return Math.round(Math.max(0, Math.min(1, x / width)) * durationMs);
}
