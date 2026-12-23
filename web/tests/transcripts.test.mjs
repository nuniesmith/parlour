// P2.0-2: the transcript view's rules (`src/lib/transcripts.ts`).
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { hitHref, passageAt, pickTranscript } from '../src/lib/transcripts.ts';

test('the current passage is the last timed one that has started', () => {
  const at = (start_ms) => ({ start_ms, end_ms: null, speaker: null, text: 'x' });
  const list = [at(null), at(1000), at(null), at(5000)];
  assert.deepEqual(
    [0, 999, 1000, 4999, 5000, 9e9].map((ms) => passageAt(list, ms)),
    [-1, -1, 1, 1, 3, 3],
  );
  assert.equal(passageAt([at(null)], 5), -1);
});

test('a search hit opens its own transcript, others the reader’s language', () => {
  const t = (id, language, ready = true) => ({ id, language, ready, kind: 'transcript', timed: true });
  const list = [t('a', 'en', false), t('b', 'es'), t('c', 'en-GB')];
  const pick = (wanted, languages) => pickTranscript(list, wanted, languages)?.id ?? null;
  assert.equal(pick('b', ['en-US']), 'b');
  assert.equal(pick(null, ['fr', 'en-US']), 'c');
  assert.equal(pick('a', ['fr']), 'b', 'one not fetched is never opened');
  assert.equal(pickTranscript([t('a', 'en', false)], 'a', ['en']), null);
});

test('a hit links to its passage, with a time only when it has one', () => {
  const hit = { episode_id: 'e', transcript_id: 't', passage: 0, start_ms: 0 };
  assert.equal(hitHref(hit), '/episode/e?transcript=t&passage=0&t=0');
  assert.equal(hitHref({ ...hit, passage: 4, start_ms: null }), '/episode/e?transcript=t&passage=4');
});
