// What follows a title that plays from a playlist (D189, `src/lib/types.ts`).
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { inPlaylist } from '../src/lib/types.ts';

const list = ['film', 'episode', 'last'].map((id) => ({ id: `entry of ${id}`, video: { id } }));
/** A plan whose own next title is another one, for a profile that has autoplay off. */
const plan = (item_id, more) => ({ item_id, next_episode: { id: 'own' }, autoplay_next: false, ...more });
const follows = (p) => [p.next_episode?.id, p.autoplay_next];

test('the list says what follows, also with autoplay off', () => {
  assert.deepEqual(follows(inPlaylist(plan('film'), list)), ['episode', true]);
  assert.deepEqual(follows(inPlaylist(plan('episode'), list)), ['last', true]);
});

test('nothing follows its last title', () => {
  assert.equal(inPlaylist(plan('last'), list).next_episode, null);
});

test('a title that has left the list, and a film’s next part, go on as they would', () => {
  for (const p of [plan('gone'), plan('film', { next_part: { index: 2 } })]) {
    assert.deepEqual(follows(inPlaylist(p, list)), ['own', false]);
  }
});
