// The music queue's rules (`src/lib/music.ts`).
import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  added,
  following,
  gainOf,
  queueOf,
  removed,
  setShuffle,
  testedFormats,
} from '../src/lib/music.ts';

const songs = (...ids) => ids.map((id) => ({ id }));
const ids = (list) => list.map((e) => e.track.id).join('');
/** Always 0: every shuffle turns a list in the same known way. */
const low = () => 0;

test('shuffling moves only what is still to come, and can be undone', () => {
  let q = queueOf(songs('a', 'b', 'c', 'd', 'e'), 1, false, 0);
  q = setShuffle(q, true, low);
  assert.equal(ids(q.entries), 'abdec');
  assert.equal(q.index, 1);
  q = setShuffle({ ...q, index: 3 }, false);
  assert.equal(ids(q.entries), 'abcde');
  assert.equal(q.index, 4, 'still on e');
});

test('a shuffled start keeps the song picked first', () => {
  const picked = queueOf(songs('a', 'b', 'c', 'd'), 2, true, 0, low);
  assert.equal(ids(picked.entries), 'cbda');
  assert.equal(setShuffle(picked, false).index, 2);
  assert.equal(ids(queueOf(songs('a', 'b', 'c'), null, true, 0, low).entries), 'bca');
});

test('songs are added next or last, also under a shuffle', () => {
  let q = queueOf(songs('a', 'b', 'c'), 0, true, 0, low);
  assert.equal(ids(q.entries), 'acb');
  q = added(q, songs('x', 'y'), 'next', 0);
  q = added(q, songs('z'), 'last', 0);
  assert.equal(ids(q.entries), 'axycbz');
  assert.equal(ids(setShuffle(q, false).entries), 'axybcz');
});

test('the same song twice is two places in the queue', () => {
  const q = queueOf(songs('a', 'b', 'a'), 2, false, 0);
  const left = removed(q, q.entries[0].key);
  assert.equal(ids(left.entries), 'ba');
  assert.equal(left.index, 1, 'the second a still plays');
  assert.equal(removed(q, q.entries[2].key), q, 'the one playing stays');
});

test('repeating one song holds it at its end, not when Next is pressed', () => {
  const q = queueOf(songs('a', 'b'), 1, false, 0);
  assert.equal(following(q, 'off', true), null);
  assert.equal(following(q, 'all', true), 0);
  assert.equal(following(q, 'one', true), 1);
  assert.equal(following(q, 'one', false), 0);
  assert.equal(following({ ...q, index: 0 }, 'one', false), 1);
});

test('an album keeps its balance, and other songs get their own gain', () => {
  const song = (album_id, gain_db, album_gain_db) => ({ album_id, gain_db, album_gain_db });
  const tracks = [song('x', -9, -4), song('x', -1, -4), song('y', -7, -2), song('z', null, null)];
  const at = (index, q = queueOf(tracks, 0, false, 0)) => gainOf({ ...q, index });
  assert.deepEqual([at(0), at(1), at(2), at(3)], [-4, -4, -7, 0]);
  const shuffled = queueOf(tracks.slice(0, 2), 0, true, 0, low);
  assert.deepEqual([at(0, shuffled), at(1, shuffled)], [-9, -1]);
  assert.equal(gainOf(queueOf([song('x', -9, null), song('x', -3, null)], 0, false, 0)), -9);
});

test('a browser names the formats it can play', () => {
  const chrome = (t) => (t.includes('ogg') || t.includes('flac') ? 'probably' : '');
  assert.equal(testedFormats(chrome), 'flac,opus,vorbis');
  assert.equal(testedFormats((t) => (t === 'audio/flac' ? 'maybe' : '')), 'flac');
});
