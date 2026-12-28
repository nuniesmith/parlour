// T24 (D65): the video player's recovery ladder and hls.js config
// (`src/lib/recovery.ts`), run with `npm test` under plain Node.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import Hls from 'hls.js';
import {
  HEALTHY_MS,
  Ladder,
  RELOAD_GAP_MS,
  hlsFault,
  outOfTries,
  videoFault,
  vodHlsConfig,
  wholeFilm,
} from '../src/lib/recovery.ts';

test('TV keeps the bandwidth estimate but limits retained media', () => {
  const config = vodHlsConfig(1234567, true);
  assert.equal(config.abrEwmaDefaultEstimate, 1234567);
  assert.equal(config.maxBufferLength, 12);
  assert.equal(config.maxMaxBufferLength, 24);
  assert.equal(config.maxBufferSize, 24000000);
  assert.equal(config.backBufferLength, 6);
});

test('hls.js error types map to faults', () => {
  assert.equal(hlsFault('networkError', 'fragLoadError'), 'network');
  assert.equal(hlsFault('networkError', 'levelLoadTimeOut'), 'network');
  assert.equal(hlsFault('mediaError', 'bufferAppendError'), 'media');
  assert.equal(hlsFault('mediaError', 'mediaSourceRequiresReset'), 'media');
  assert.equal(hlsFault('muxError', 'fragParsingError'), 'other');
  assert.equal(hlsFault('keySystemError', 'keySystemNoKeys'), 'other');
  assert.equal(hlsFault('otherError', 'internalException'), 'other');
});

test('a request the server refused goes straight to a reload', () => {
  // A token that has expired, a remux copy that has gone: hls.js has
  // asked six times already, so a seventh won't help, but a fresh
  // stream may.
  for (const status of [401, 403, 404, 410]) {
    assert.equal(hlsFault('networkError', 'fragLoadError', status), 'other', `${status}`);
  }
  // Cut off, the server failing, too many requests, too slow: those may
  // pass, so they load again first.
  for (const status of [0, 408, 429, 500, 503, null, undefined]) {
    assert.equal(hlsFault('networkError', 'fragLoadError', status), 'network', `${status}`);
  }
  assert.equal(hlsFault('mediaError', 'bufferAppendError', 404), 'media', 'a status says nothing of a media error');
  const ladder = new Ladder();
  assert.equal(ladder.next(hlsFault('networkError', 'fragLoadError', 403), 0, true), 'reload');
  assert.equal(ladder.next(hlsFault('networkError', 'fragLoadError', 403), 1_000, true), 'give-up');
});

test('an error about the playlist itself goes straight to a reload', () => {
  // startLoad doesn't load the playlist again, so it would wait forever.
  for (const details of [
    'manifestLoadError',
    'manifestLoadTimeOut',
    'manifestParsingError',
    'manifestIncompatibleCodecsError',
    'levelEmptyError',
  ]) {
    assert.equal(hlsFault('networkError', details), 'other', details);
  }
  const ladder = new Ladder();
  assert.equal(ladder.next(hlsFault('networkError', 'manifestLoadError'), 0, true), 'reload');
});

test('only network and decode errors of the <video> itself are worth a reload', () => {
  assert.equal(videoFault(1), null, 'an abort is the page’s own doing');
  assert.equal(videoFault(2), 'network');
  assert.equal(videoFault(3), 'media');
  assert.equal(videoFault(4), null, 'a source it can’t play won’t play the second time');
  assert.equal(videoFault(undefined), null);
  assert.equal(videoFault(null), null);
});

test('a network error loads again, then reloads, then gives up', () => {
  const ladder = new Ladder();
  assert.equal(ladder.next('network', 0, true), 'start-load');
  assert.equal(ladder.next('network', 1_000, true), 'reload');
  assert.equal(ladder.next('network', 2_000, true), 'give-up');
  assert.equal(ladder.steps, 2, 'giving up is no step');
});

test('a media error recovers, swaps the audio codec, reloads, then gives up', () => {
  const ladder = new Ladder();
  assert.equal(ladder.next('media', 0, true), 'recover-media');
  assert.equal(ladder.next('media', 100, true), 'swap-audio');
  assert.equal(ladder.next('media', 200, true), 'reload');
  assert.equal(ladder.next('media', 300, true), 'give-up');
  assert.equal(ladder.steps, 3);
});

test('any other error goes straight to the reload', () => {
  const ladder = new Ladder();
  assert.equal(ladder.next('other', 0, true), 'reload');
  assert.equal(ladder.next('other', 1, true), 'give-up');
});

test('without hls.js only a reload can help', () => {
  const ladder = new Ladder();
  assert.equal(ladder.next('network', 0, false), 'reload');
  assert.equal(ladder.next('media', 1, false), 'give-up');
});

test('each kind of fault has its own first steps; the reload is shared', () => {
  const ladder = new Ladder();
  assert.equal(ladder.next('network', 0, true), 'start-load');
  assert.equal(ladder.next('media', 10, true), 'recover-media');
  assert.equal(ladder.next('network', 20, true), 'reload');
  assert.equal(ladder.next('media', 30, true), 'swap-audio');
  assert.equal(ladder.next('media', 40, true), 'give-up');
});

test('ten seconds of playback after a step ends the spell of trouble', () => {
  const ladder = new Ladder();
  assert.equal(ladder.next('network', 0, true), 'start-load');
  ladder.played(HEALTHY_MS - 1);
  assert.equal(ladder.next('network', 5_000, true), 'reload', 'not quite healthy yet');
  ladder.played(4_000);
  ladder.played(6_000);
  // Healthy again: a fresh error starts at the bottom of the ladder.
  assert.equal(ladder.next('network', 30_000, true), 'start-load');
});

test('the played time counts from the latest step', () => {
  const ladder = new Ladder();
  ladder.next('media', 0, true);
  ladder.played(9_000);
  ladder.next('media', 100, true); // swap-audio: the count starts over
  ladder.played(9_000);
  assert.equal(ladder.next('media', 200, true), 'reload');
});

test('nothing played, or playback with no trouble, changes nothing', () => {
  const ladder = new Ladder();
  ladder.played(HEALTHY_MS * 10);
  assert.equal(ladder.next('network', 0, true), 'start-load');
  ladder.played(0);
  ladder.played(-5_000);
  ladder.played(Number.NaN);
  assert.equal(ladder.next('network', 1, true), 'reload');
});

test('a reload comes at most once a minute, even across spells of trouble', () => {
  const ladder = new Ladder();
  assert.equal(ladder.next('other', 0, true), 'reload');
  ladder.played(HEALTHY_MS);
  // A new spell: it may climb again, but the reload is too soon.
  assert.equal(ladder.next('other', RELOAD_GAP_MS - 1, true), 'give-up');
  const later = new Ladder();
  assert.equal(later.next('other', 0, true), 'reload');
  later.played(HEALTHY_MS);
  assert.equal(later.next('other', RELOAD_GAP_MS, true), 'reload', 'a minute on, it may');
});

test('one reload a spell, however long the trouble takes', () => {
  // A server that hangs: each try can take longer than the minute
  // between reloads, so only the spell stops a loop of reloads.
  const ladder = new Ladder();
  assert.equal(ladder.next('network', 0, true), 'start-load');
  assert.equal(ladder.next('network', 40_000, true), 'reload');
  ladder.played(HEALTHY_MS - 1);
  assert.equal(ladder.next('network', 40_000 + RELOAD_GAP_MS * 2, true), 'give-up');
});

test('a film still being prepared asks for the same segment as often as any other film (R25-87)', () => {
  const policy = Hls.DefaultConfig.fragLoadPolicy;
  const before = structuredClone(policy);
  const whole = wholeFilm(policy).default;
  assert.deepEqual(policy, before, 'Live TV plays with this policy, and does leave a segment out');
  for (const kind of ['errorRetry', 'timeoutRetry']) {
    const { shouldRetry, ...tries } = whole[kind];
    assert.deepEqual(tries, before.default[kind]);
    const failed = (retryCount) => {
      // The status hls.js would not ask again for, and its own answer: no.
      const again = shouldRetry(whole[kind], retryCount, false, { code: 404 }, false);
      assert.equal(again, true, 'or hls.js takes the segment for a gap');
      return outOfTries({ fatal: false, errorAction: { retryConfig: whole[kind], retryCount } });
    };
    assert.equal(failed(0), false);
    assert.equal(failed(tries.maxNumRetry - 1), false);
    assert.equal(failed(tries.maxNumRetry), true);
  }
});

test('on any other film, hls.js says itself when it is out of tries', () => {
  const { errorRetry } = Hls.DefaultConfig.fragLoadPolicy.default;
  const last = { retryConfig: errorRetry, retryCount: errorRetry.maxNumRetry };
  assert.equal(outOfTries({ fatal: true, errorAction: last }), true);
  assert.equal(outOfTries({ fatal: false, errorAction: last }), false, 'it goes on with another rung');
  assert.equal(outOfTries({ fatal: true }), true);
  assert.equal(outOfTries({ fatal: false }), false, 'a stall it gets over');
});

test("the config caps the rung at the player and holds T15's buffer", () => {
  assert.deepEqual(vodHlsConfig(null), {
    startPosition: 0,
    capLevelToPlayerSize: true,
    capLevelOnFPSDrop: true,
    maxBufferLength: 90,
    maxMaxBufferLength: 120,
    maxBufferSize: 250_000_000,
    backBufferLength: 30,
  });
});

test('the byte cap holds 90 s of the top rung, where the default would not (T15)', () => {
  // The ladder's top rung, 1080p, peaks at 8 Mbit/s, with 128 kbit/s of sound.
  const bytes = ((8_000 + 128) * 1000 * 90) / 8;
  assert.ok(bytes > 60_000_000, 'hls.js 1.7.4 default');
  assert.ok(bytes <= vodHlsConfig(null).maxBufferSize);
});

test('the config sets a starting estimate only when there is one', () => {
  assert.equal(vodHlsConfig(8_000_000.4).abrEwmaDefaultEstimate, 8_000_000);
  // Setting any estimate turns hls.js's own first-rung rule off, so
  // nothing is set without a real one.
  for (const none of [null, 0, -1, Number.NaN, Number.POSITIVE_INFINITY]) {
    assert.equal('abrEwmaDefaultEstimate' in vodHlsConfig(none), false, String(none));
  }
});
