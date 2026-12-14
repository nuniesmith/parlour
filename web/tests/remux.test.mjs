// T20: the item player's rules for a remux (`src/lib/remux.ts`), run
// with `npm test` under plain Node (its type stripping reads the .ts).
import assert from 'node:assert/strict';
import { test } from 'node:test';
import {
  START_MARGIN_SECS,
  asSentence,
  hlsErrorMessage,
  mediaErrorMessage,
  mediaLengthMs,
  planLine,
  playlistEnded,
  playlistErrorMessage,
  playlistSeconds,
  pollOutcome,
  preparingLabel,
  readyToStart,
  stuckMessage,
} from '../src/lib/remux.ts';

test('a transcode master is ready even when resuming far into the film', () => {
  const master = '#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=2128000\n540p/playlist.m3u8\n';
  assert.equal(readyToStart(master, 600), true);
  assert.equal(playlistEnded(master), true);
  assert.equal(pollOutcome(503, 'transcode_queued'), 'queued');
  assert.equal(pollOutcome(503, 'transcode_running'), 'starting');
});

const playlist = (segments, ended) =>
  [
    '#EXTM3U',
    '#EXT-X-START:TIME-OFFSET=0',
    '#EXT-X-VERSION:7',
    '#EXT-X-TARGETDURATION:6',
    '#EXT-X-PLAYLIST-TYPE:EVENT',
    '#EXT-X-MAP:URI="init.mp4"',
    ...segments.flatMap((secs, i) => [`#EXTINF:${secs.toFixed(6)},`, `seg-${String(i).padStart(5, '0')}.m4s`]),
    ...(ended ? ['#EXT-X-ENDLIST'] : []),
    '',
  ].join('\n');

test('a playlist lists its segments’ seconds, and says when it has ended', () => {
  assert.equal(playlistSeconds(playlist([], false)), 0);
  assert.equal(playlistSeconds(playlist([6, 6, 4.5], false)), 16.5);
  assert.equal(playlistEnded(playlist([6, 6], false)), false);
  assert.equal(playlistEnded(playlist([6, 6], true)), true);
  // Not a playlist at all: nothing listed, nothing ended.
  assert.equal(playlistSeconds('<html>'), 0);
  assert.equal(playlistEnded('<html>'), false);
});

test('playback starts once the playlist reaches the opening position with room', () => {
  const two = playlist([6, 6], false);
  assert.equal(readyToStart(two, 0), true, 'from the start: two segments are enough');
  assert.equal(readyToStart(playlist([6], false), 0), false);
  // A resume at 45 s waits for 57 s of segments…
  assert.equal(readyToStart(playlist(Array(9).fill(6), false), 45), false);
  assert.equal(readyToStart(playlist(Array(10).fill(6), false), 45), true);
  assert.equal(45 + START_MARGIN_SECS, 57);
  // …unless the remux has ended: then everything there is, is there.
  assert.equal(readyToStart(playlist([6, 3], true), 45), true);
});

test('the waiting line says what is happening', () => {
  assert.match(preparingLabel('queued'), /another video/);
  assert.equal(preparingLabel('starting'), 'Preparing the stream for this browser…');
  assert.equal(preparingLabel('growing', 0, 0), 'Preparing the stream for this browser…');
  // Resuming at 45:00, the player waits for 45:12 (the margin).
  assert.equal(
    preparingLabel('growing', 754, 2700),
    'Preparing the stream: 12:34 of 45:12 ready…',
  );
  assert.equal(
    preparingLabel('growing', 3725, 5400),
    'Preparing the stream: 1:02:05 of 1:30:12 ready…',
  );
  // Past the opening position but short of the margin: never "0:24 of 0:20".
  assert.equal(preparingLabel('growing', 24, 20), 'Preparing the stream: 0:24 of 0:32 ready…');
  assert.equal(preparingLabel('growing', 40, 20), 'Preparing the stream: 0:32 of 0:32 ready…');
});

test('a failed playlist says what the server said', () => {
  assert.equal(
    playlistErrorMessage(500, {
      error: { code: 'conversion_failed', message: 'this video could not be prepared for the browser' },
    }),
    'This video could not be prepared for the browser.',
  );
  assert.equal(
    playlistErrorMessage(401, { error: { code: 'unauthorized', message: 'stream token expired.' } }),
    'Stream token expired.',
  );
  // T21: no room on the cache's disk for the copy.
  assert.equal(
    playlistErrorMessage(507, {
      error: { code: 'cache_full', message: "there isn't enough free space on the server to prepare this video" },
    }),
    "There isn't enough free space on the server to prepare this video.",
  );
  assert.equal(playlistErrorMessage(502, null), "The stream didn't start (the server answered 502).");
  assert.equal(playlistErrorMessage(500, { error: { message: '  ' } }), "The stream didn't start (the server answered 500).");
});

test('player errors read plainly, and an abort says nothing', () => {
  assert.equal(mediaErrorMessage(1), null);
  assert.match(mediaErrorMessage(2), /stopped loading/);
  assert.match(mediaErrorMessage(3), /decode/);
  assert.match(mediaErrorMessage(4), /can't play/);
  assert.match(mediaErrorMessage(undefined), /error/);
  assert.match(hlsErrorMessage('networkError', 'fragLoadError'), /stopped loading/);
  assert.match(hlsErrorMessage('mediaError', 'bufferAppendError'), /decode/);
  assert.equal(
    hlsErrorMessage('muxError', 'remuxAllocError'),
    'The stream stopped with an error (remuxAllocError).',
  );
});

test("while the playlist grows the file's own length stands in for the stream's", () => {
  // 5 minutes of a 90-minute film remuxed so far.
  assert.equal(mediaLengthMs(300, true, 5_400_000), 5_400_000);
  assert.equal(mediaLengthMs(300, true, null), null, 'unknown rather than short');
  // Once it has ended, the browser's measure is used, as before.
  assert.equal(mediaLengthMs(5_399.5, false, 5_400_000), 5_399_500);
  assert.equal(mediaLengthMs(Number.NaN, false, 5_400_000), null);
  assert.equal(mediaLengthMs(Number.POSITIVE_INFINITY, false, null), null);
});

test('server messages read as sentences', () => {
  assert.equal(asSentence('this item has no playable file yet'), 'This item has no playable file yet.');
  assert.equal(asSentence('  Already one.  '), 'Already one.');
  assert.equal(asSentence('is it?'), 'Is it?');
  assert.equal(asSentence('   '), '');
});

test("T22: the plan line says how the video reaches the browser", () => {
  assert.equal(planLine('DirectPlay', 'Direct'), 'Direct play');
  assert.match(planLine('Remux', 'ContainerUnsupported'), /^Remuxed for your browser, .*container$/);
  assert.equal(
    planLine('Transcode', 'AudioCodecUnsupported'),
    "Sound converted for your browser, which can't decode this file's sound",
  );
  // Anything newer still says something.
  assert.equal(planLine('Transcode', 'HdrToneMap'), 'Transcode · HdrToneMap');
});

test('review 2026-12-13: a look that never reached the server is tried again', () => {
  // The request failed, or a gateway in front of the server couldn't reach it.
  assert.equal(pollOutcome(null), 'unreachable');
  assert.equal(pollOutcome(502), 'unreachable');
  assert.equal(pollOutcome(504), 'unreachable');
  // The server's own answers, as before.
  assert.equal(pollOutcome(200), 'playlist');
  assert.equal(pollOutcome(503, 'remux_queued'), 'queued');
  assert.equal(pollOutcome(503, 'remux_running'), 'starting');
  assert.equal(pollOutcome(503), 'starting');
  // A failed remux, a full cache, a bad or expired token: the wait ends.
  for (const status of [500, 507, 404, 403, 401, 422]) {
    assert.equal(pollOutcome(status, 'conversion_failed'), 'refused', `${status}`);
  }
});

test('a stream that never starts says why', () => {
  assert.match(stuckMessage(true), /couldn't be reached/);
  assert.equal(stuckMessage(false), 'The stream is taking too long to start. Try again in a bit.');
});
