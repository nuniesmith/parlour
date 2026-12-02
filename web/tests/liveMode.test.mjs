// LTV7: the live player's rules (`src/lib/liveMode.ts`), run with
// `npm test` under plain Node (its type stripping reads the .ts file).
import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  LIVE_MODE,
  atLive,
  behindLabel,
  behindLive,
  channelKey,
  clampToWindow,
  daySpan,
  guideDays,
  liveEdge,
  liveWindow,
  placeInSpan,
  programmeProgress,
} from '../src/lib/liveMode.ts';

const ranges = (pairs) => ({
  length: pairs.length,
  start: (i) => pairs[i][0],
  end: (i) => pairs[i][1],
});

test('live mode has none of the item player features', () => {
  assert.deepEqual(Object.values(LIVE_MODE), [false, false, false, false, false]);
});

test('the window is the last seekable range', () => {
  assert.equal(liveWindow(ranges([])), null);
  assert.deepEqual(liveWindow(ranges([[100, 124]])), { start: 100, end: 124 });
  assert.deepEqual(liveWindow(ranges([[0, 4], [100, 124]])), { start: 100, end: 124 });
  assert.equal(liveWindow(ranges([[0, Infinity]])), null);
});

test('seeking never leaves the live window', () => {
  const w = { start: 100, end: 124 };
  assert.equal(clampToWindow(90, 110, w), 100, 'not before the window');
  assert.equal(clampToWindow(200, 110, w), 124, 'not past live');
  assert.equal(clampToWindow(112, 110, w), 112);
  assert.equal(clampToWindow(50, 110, null), 110, 'no window yet: stay put');
  assert.equal(clampToWindow(NaN, 110, w), 110);
});

test('live, and how far behind it', () => {
  const w = { start: 100, end: 124 };
  assert.equal(behindLive(116, w), 8);
  assert.equal(behindLive(130, w), 0);
  assert.equal(atLive(116, w), true, 'where hls.js holds it');
  assert.equal(atLive(112, w), true, 'within the leeway');
  assert.equal(atLive(111, w), false);
  assert.equal(behindLabel(118, w), 'LIVE');
  assert.equal(behindLabel(102, w), '−22 s');
  assert.equal(behindLabel(10, { start: 0, end: 75 }), '−1:05');
  assert.equal(liveEdge(w), 116);
  assert.equal(liveEdge({ start: 100, end: 104 }), 100);
});

test('channel keys', () => {
  assert.equal(channelKey('ChannelUp'), 'up');
  assert.equal(channelKey('PageUp'), 'up');
  assert.equal(channelKey('ChannelDown'), 'down');
  assert.equal(channelKey('PageDown'), 'down');
  assert.equal(channelKey('ArrowUp'), null, 'arrows are not channel keys');
});

test('programme progress', () => {
  const s = '2026-12-02T20:00:00Z';
  const e = '2026-12-02T21:00:00Z';
  assert.equal(programmeProgress(s, e, Date.parse('2026-12-02T20:15:00Z')), 0.25);
  assert.equal(programmeProgress(s, e, Date.parse('2026-12-02T19:00:00Z')), 0);
  assert.equal(programmeProgress(s, e, Date.parse('2026-12-02T22:00:00Z')), 1);
  assert.equal(programmeProgress(e, s, 0), 0);
});

test('programmes placed on the time line', () => {
  const from = Date.parse('2026-12-02T20:00:00Z');
  const to = Date.parse('2026-12-02T22:00:00Z');
  assert.deepEqual(placeInSpan('2026-12-02T20:30:00Z', '2026-12-02T21:00:00Z', from, to), {
    left: 25,
    width: 25,
    clippedStart: false,
    clippedEnd: false,
  });
  assert.deepEqual(placeInSpan('2026-12-02T19:00:00Z', '2026-12-02T20:30:00Z', from, to), {
    left: 0,
    width: 25,
    clippedStart: true,
    clippedEnd: false,
  });
  const late = placeInSpan('2026-12-02T21:30:00Z', '2026-12-03T00:00:00Z', from, to);
  assert.equal(late.clippedEnd, true);
  assert.equal(late.left + late.width, 100);
  assert.equal(placeInSpan('2026-12-02T22:00:00Z', '2026-12-02T23:00:00Z', from, to), null);
  assert.equal(placeInSpan('2026-12-02T19:00:00Z', '2026-12-02T20:00:00Z', from, to), null);
});

test('the day picker offers today and the days the guide reaches', () => {
  const now = new Date(2026, 11, 2, 20, 47).getTime();
  const today = guideDays(now, null);
  assert.equal(today.length, 1, 'today even with no guide');
  assert.equal(today[0].key, '2026-12-02');
  const three = guideDays(now, new Date(2026, 11, 4, 6, 0).getTime());
  assert.deepEqual(three.map((d) => d.key), ['2026-12-02', '2026-12-03', '2026-12-04']);
  assert.equal(three[1].start, new Date(2026, 11, 3).getTime());
  const capped = guideDays(now, new Date(2027, 0, 30).getTime(), 8);
  assert.equal(capped.length, 8);
  // A guide ending exactly at midnight doesn't add the day after.
  assert.equal(guideDays(now, new Date(2026, 11, 3).getTime()).length, 1);
});

test('the grid shows today from just before now, and later days whole', () => {
  const now = new Date(2026, 11, 2, 20, 47).getTime();
  const [today, tomorrow] = guideDays(now, new Date(2026, 11, 5).getTime());
  const span = daySpan(today, now);
  assert.ok(span.from <= now - 30 * 60 * 1000 + 1 && span.from > now - 60 * 60 * 1000);
  assert.equal(span.to, today.end);
  assert.deepEqual(daySpan(tomorrow, now), { from: tomorrow.start, to: tomorrow.end });
  const late = new Date(2026, 11, 2, 23, 50).getTime();
  const lateSpan = daySpan(guideDays(late, null)[0], late);
  assert.ok(lateSpan.to - lateSpan.from >= 3 * 3600 * 1000, 'at least three hours');
});
