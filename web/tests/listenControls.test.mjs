// The sleep timer's rule (`src/lib/listenControls.ts`).
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { sleepAfter } from '../src/lib/listenControls.ts';

test('a timer counts only the time played, then stops once', () => {
  let sleep = { left: 1000 };
  let stop;
  ({ sleep, stop } = sleepAfter(sleep, 600, 0, 9000));
  assert.deepEqual([sleep, stop], [{ left: 400 }, false]);
  ({ sleep, stop } = sleepAfter(sleep, 400, 0, 9000));
  assert.deepEqual([sleep, stop], [null, true]);
  assert.deepEqual(sleepAfter(sleep, 5000, 0, 9000), { sleep: null, stop: false });
});

test('the end of a chapter stops there, however long it takes', () => {
  assert.deepEqual(sleepAfter('chapter', 60_000, 8999, 9000), { sleep: 'chapter', stop: false });
  assert.deepEqual(sleepAfter('chapter', 0, 9000, 9000), { sleep: null, stop: true });
});
