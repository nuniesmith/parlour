// T28 (D90): the scrub bar's thumbnails (`src/lib/trickplay.ts`), run
// with `npm test` under plain Node.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { tileAt, timeAt } from '../src/lib/trickplay.ts';

// A two-hour film at 1920×800: 720 thumbnails, 320×134, 8 sheets.
const film = {
  interval_ms: 10_000,
  width: 320,
  height: 134,
  columns: 10,
  rows: 10,
  count: 720,
  sheets: Array.from({ length: 8 }, (_, n) => `s${n}`),
};

test('a time finds its sheet, row and column, as the server tiles them', () => {
  assert.deepEqual(tileAt(film, 0), { url: 's0', x: 0, y: 0 });
  // 19.999 s is still the 0th-from-10 s thumbnail: the earlier one.
  assert.deepEqual(tileAt(film, 19_999), { url: 's0', x: 320, y: 0 });
  // The 101st thumbnail opens the second sheet; the 112th is its second row.
  assert.deepEqual(tileAt(film, 1_000_000), { url: 's1', x: 0, y: 0 });
  assert.deepEqual(tileAt(film, 1_110_000), { url: 's1', x: 320, y: 134 });
  // Past the end: the last thumbnail (the 720th: sheet 8, row 2, column 10).
  assert.deepEqual(tileAt(film, 9_000_000), { url: 's7', x: 2880, y: 134 });
  assert.deepEqual(tileAt(film, -5), { url: 's0', x: 0, y: 0 });
});

test('the pointer maps to a time inside the film', () => {
  assert.equal(timeAt(250, 1000, 7_200_000), 1_800_000);
  assert.equal(timeAt(-20, 1000, 7_200_000), 0);
  assert.equal(timeAt(1200, 1000, 7_200_000), 7_200_000);
  assert.equal(timeAt(10, 0, 7_200_000), 0);
});
